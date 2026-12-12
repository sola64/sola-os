//! Sola Launcher : tous les jeux du PC au même endroit (Steam, Epic, Riot, Xbox, Ubisoft, GOG,
//! EA, Battle.net et tes propres .exe), avec le temps de jeu, les statistiques, le mode Boost,
//! le statut Discord et la manette.
//!
//! Fichiers (dans le dossier de Sola OS, sous `games/`) :
//! - `library.json` : favoris, jeux cachés, jeux ajoutés à la main ;
//! - `stats.json`   : temps de jeu par jeu et historique des parties ;
//! - `covers/`      : jaquettes téléchargées (une fois, puis gardées).

pub mod boost;
pub mod discord;
pub mod pad;
pub mod scan;
pub mod tracker;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

pub const CHANGED_EVENT: &str = "games://changed";
pub const RUNNING_EVENT: &str = "games://running";

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Game {
    /// « steam:730 », « riot:valorant », « custom:… »
    pub id: String,
    pub name: String,
    /// steam, epic, riot, xbox, ubisoft, gog, ea, battlenet, custom
    pub store: String,
    /// Adresse (steam://…) ou exe à ouvrir.
    pub launch: String,
    pub args: String,
    /// Dossier du jeu (minuscules) : un processus lancé d'ici = le jeu tourne.
    pub dir: String,
    /// Exe dont on prend l'icône.
    pub icon_path: String,
    /// Logo fourni par le jeu (Xbox).
    pub logo: String,
    pub steam_app: Option<u32>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
    pub custom: Vec<Game>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct GameStats {
    /// Secondes jouées (comptées par Sola OS + ce que Steam avait déjà compté).
    pub total: u64,
    /// Dernière partie (secondes Unix).
    pub last: i64,
    /// Temps déjà compté par Steam avant Sola OS (minutes), repris une fois.
    pub steam_minutes: u64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Session {
    pub game: String,
    /// Début (secondes Unix).
    pub start: i64,
    pub secs: u64,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Stats {
    pub games: HashMap<String, GameStats>,
    pub sessions: Vec<Session>,
}

const MAX_SESSIONS: usize = 5000;

static GAMES: Mutex<Vec<Game>> = Mutex::new(Vec::new());
static SCANNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SCANNING: Mutex<()> = Mutex::new(());

pub(crate) fn dir(app: &AppHandle) -> PathBuf {
    let d = crate::config::config_dir(app).join("games");
    let _ = std::fs::create_dir_all(d.join("covers"));
    d
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(p: &PathBuf) -> T {
    std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_json<T: Serialize>(p: &PathBuf, v: &T) {
    if let Ok(t) = serde_json::to_string(v) {
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, t).is_ok() {
            let _ = std::fs::rename(&tmp, p);
        }
    }
}

pub fn library(app: &AppHandle) -> Library {
    read_json(&dir(app).join("library.json"))
}

pub fn save_library(app: &AppHandle, l: &Library) {
    write_json(&dir(app).join("library.json"), l);
}

pub fn stats(app: &AppHandle) -> Stats {
    read_json(&dir(app).join("stats.json"))
}

static STATS_LOCK: Mutex<()> = Mutex::new(());

pub fn update_stats(app: &AppHandle, f: impl FnOnce(&mut Stats)) {
    let _g = STATS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let p = dir(app).join("stats.json");
    let mut s: Stats = read_json(&p);
    f(&mut s);
    if s.sessions.len() > MAX_SESSIONS {
        let cut = s.sessions.len() - MAX_SESSIONS;
        s.sessions.drain(..cut);
    }
    write_json(&p, &s);
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Jeux connus (trouvés + ajoutés à la main), cachés compris.
pub fn games() -> Vec<Game> {
    GAMES.lock().unwrap().clone()
}

/// Cherche à nouveau les jeux installés, puis les jaquettes manquantes (en arrière-plan).
pub fn rescan(app: &AppHandle) {
    let Ok(_g) = SCANNING.try_lock() else { return };
    let mut found = scan::all();
    found.extend(library(app).custom);
    // Temps déjà compté par Steam : repris une fois par jeu (les parties suivantes, c'est Sola OS).
    let steam = scan::steam_playtime();
    if !steam.is_empty() {
        update_stats(app, |s| {
            for g in &found {
                let Some(id) = g.steam_app else { continue };
                let Some(&(mins, last)) = steam.get(&id) else { continue };
                let e = s.games.entry(g.id.clone()).or_default();
                if mins > e.steam_minutes {
                    e.total += (mins - e.steam_minutes) * 60;
                    e.steam_minutes = mins;
                }
                e.last = e.last.max(last);
            }
        });
    }
    // Pages : droit de lire les jaquettes et les logos des jeux Xbox (hors du dossier de Sola OS).
    {
        use tauri::Manager;
        let scope = app.asset_protocol_scope();
        let _ = scope.allow_directory(dir(app).join("covers"), false);
        for g in found.iter().filter(|g| !g.logo.is_empty()) {
            let _ = scope.allow_file(&g.logo);
        }
    }
    *GAMES.lock().unwrap() = found;
    SCANNED.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = app.emit(CHANGED_EVENT, ());
    let app = app.clone();
    std::thread::spawn(move || covers(&app));
}

pub fn ensure_scanned(app: &AppHandle) {
    if !SCANNED.load(std::sync::atomic::Ordering::Relaxed) {
        rescan(app);
    }
}

// ---------------------------------------------------------------- Jaquettes

fn safe(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

pub fn cover_path(app: &AppHandle, id: &str) -> PathBuf {
    dir(app).join("covers").join(format!("{}.jpg", safe(id)))
}

pub fn hero_path(app: &AppHandle, id: &str) -> PathBuf {
    dir(app).join("covers").join(format!("{}-hero.jpg", safe(id)))
}

pub fn logo_path(app: &AppHandle, id: &str) -> PathBuf {
    dir(app).join("covers").join(format!("{}-logo.png", safe(id)))
}

pub fn wide_path(app: &AppHandle, id: &str) -> PathBuf {
    dir(app).join("covers").join(format!("{}-wide.jpg", safe(id)))
}

fn download(url: &str, to: &PathBuf) -> bool {
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(15)).user_agent("SolaOS/0.2 (lanceur de jeux)").build();
    let Ok(r) = agent.get(url).call() else { return false };
    let mut buf = Vec::new();
    use std::io::Read;
    if r.into_reader().take(12_000_000).read_to_end(&mut buf).is_err() || buf.len() < 2000 {
        return false;
    }
    std::fs::write(to, buf).is_ok()
}

/// Adresses des images d'un jeu Steam (les jeux récents les rangent dans des dossiers à part).
fn steam_assets(app: u32) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let input = format!(
        r#"{{"ids":[{{"appid":{app}}}],"context":{{"language":"french","country_code":"FR"}},"data_request":{{"include_assets":true}}}}"#
    );
    let enc: String = input.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let url = format!("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json={enc}");
    let Ok(t) = crate::services::winrt::http_get(&url) else { return out };
    let Ok(j) = serde_json::from_str::<serde_json::Value>(&t) else { return out };
    let a = &j["response"]["store_items"][0]["assets"];
    let Some(fmt) = a["asset_url_format"].as_str() else { return out };
    for (key, kind) in [("library_capsule", "library_600x900.jpg"), ("library_hero", "library_hero.jpg"), ("library_logo", "logo.png"), ("header", "header.jpg")] {
        if let Some(f) = a[key].as_str() {
            out.insert(kind.to_string(), format!("https://shared.cloudflare.steamstatic.com/store_item_assets/{}", fmt.replace("${FILENAME}", f)));
        }
    }
    out
}

/// Image d'un jeu Steam : `kind` = « library_600x900.jpg », « library_hero.jpg », « logo.png », « header.jpg ».
fn steam_art(app: u32, kind: &str, to: &PathBuf, assets: &HashMap<String, String>) -> bool {
    if to.exists() {
        return true;
    }
    // D'abord le cache local de Steam (aucun téléchargement).
    if let Some(root) = scan::steam_root() {
        let cache = root.join("appcache").join("librarycache");
        let own = cache.join(app.to_string());
        let mut spots = vec![own.join(kind), cache.join(format!("{app}_{kind}"))];
        // Steam récent : une image par sous-dossier (« <app>/<empreinte>/logo.png »).
        let names = if kind == "header.jpg" { vec!["header.jpg", "library_header.jpg"] } else { vec![kind] };
        if let Ok(rd) = std::fs::read_dir(&own) {
            for d in rd.flatten().filter(|d| d.path().is_dir()) {
                spots.extend(names.iter().map(|n| d.path().join(n)));
            }
        }
        for p in spots {
            if p.exists() && std::fs::copy(&p, to).is_ok() {
                return true;
            }
        }
    }
    if assets.get(kind).is_some_and(|u| download(u, to)) {
        return true;
    }
    [
        format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{app}/{kind}"),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app}/{kind}"),
    ]
    .iter()
    .any(|u| download(u, to))
}

fn simplify(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Jeu hors Steam : on cherche le même nom dans la boutique Steam pour emprunter ses images.
fn steam_lookup(name: &str) -> Option<u32> {
    let q: String = name.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let url = format!("https://store.steampowered.com/api/storesearch/?term={}&l=french&cc=FR", q.split_whitespace().collect::<Vec<_>>().join("+"));
    let t = crate::services::winrt::http_get(&url).ok()?;
    let j: serde_json::Value = serde_json::from_str(&t).ok()?;
    let want = simplify(name);
    j["items"].as_array()?.iter().find_map(|it| {
        let n = simplify(it["name"].as_str()?);
        (n == want || (want.len() > 5 && (n.starts_with(&want) || want.starts_with(&n)))).then(|| it["id"].as_u64())?.map(|v| v as u32)
    })
}

pub fn shots_path(app: &AppHandle, id: &str) -> PathBuf {
    dir(app).join("covers").join(format!("{}-shots.json", safe(id)))
}

/// Captures d'écran de la boutique Steam (adresses seulement : les images restent chez Steam).
fn fetch_shots(app: &AppHandle, g: &Game, steam: u32) -> bool {
    let to = shots_path(app, &g.id);
    if to.exists() {
        return true;
    }
    let Ok(t) = crate::services::winrt::http_get(&format!("https://store.steampowered.com/api/appdetails?appids={steam}&filters=screenshots")) else { return false };
    let Ok(j) = serde_json::from_str::<serde_json::Value>(&t) else { return false };
    let list: Vec<serde_json::Value> = j[steam.to_string()]["data"]["screenshots"]
        .as_array()
        .map(|a| {
            a.iter()
                .take(10)
                .filter_map(|s| Some(serde_json::json!({ "thumb": s["path_thumbnail"].as_str()?, "full": s["path_full"].as_str()? })))
                .collect()
        })
        .unwrap_or_default();
    std::fs::write(&to, serde_json::Value::Array(list).to_string()).is_ok()
}

pub fn about_path(app: &AppHandle, id: &str) -> PathBuf {
    dir(app).join("covers").join(format!("{}.txt", safe(id)))
}

/// Texte lisible : balises HTML retirées, entités courantes remplacées.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&quot;", "\"").replace("&amp;", "&").replace("&#39;", "'").replace("&apos;", "'").replace("&nbsp;", " ").trim().to_string()
}

/// Courte description du jeu : celle de la boutique Steam (en français), sinon Wikipédia.
fn fetch_about(app: &AppHandle, g: &Game, steam: Option<u32>) -> bool {
    let to = about_path(app, &g.id);
    if to.exists() {
        return true;
    }
    let text = steam
        .and_then(|id| {
            let t = crate::services::winrt::http_get(&format!("https://store.steampowered.com/api/appdetails?appids={id}&l=french&filters=basic")).ok()?;
            let j: serde_json::Value = serde_json::from_str(&t).ok()?;
            j[id.to_string()]["data"]["short_description"].as_str().map(plain)
        })
        .or_else(|| {
            // « VALORANT » → « Valorant » (Wikipédia distingue les majuscules après la première lettre).
            let name = if g.name.chars().any(|c| c.is_lowercase()) {
                g.name.clone()
            } else {
                let low = g.name.to_lowercase();
                let mut c = low.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            };
            [("fr", format!("{name} (jeu vidéo)"), "jeu"), ("fr", name.clone(), "jeu"), ("en", format!("{name} (video game)"), "game"), ("en", name.clone(), "game")]
                .into_iter()
                .find_map(|(lang, title, word)| {
                    let url = format!("https://{lang}.wikipedia.org/api/rest_v1/page/summary/{}", title.replace(' ', "_"));
                    let t = crate::services::winrt::http_get(&url).ok()?;
                    let j: serde_json::Value = serde_json::from_str(&t).ok()?;
                    let ok = j["description"].as_str().is_some_and(|d| d.to_lowercase().contains(word)) || j["extract"].as_str().is_some_and(|d| d.to_lowercase().contains(word));
                    (ok && j["type"] == "standard").then(|| j["extract"].as_str().map(plain)).flatten()
                })
        })
        .filter(|t| t.len() > 20);
    text.is_some_and(|t| std::fs::write(&to, t).is_ok())
}

/// Pas sur Steam (Valorant, League of Legends…) : l'image de l'article Wikipédia du jeu.
/// Un logo vectoriel devient le logo du jeu, une affiche devient sa jaquette.
fn wikipedia_art(app: &AppHandle, g: &Game) -> bool {
    for title in [format!("{} (video game)", g.name), g.name.clone()] {
        let url = format!("https://en.wikipedia.org/api/rest_v1/page/summary/{}", title.replace(' ', "_"));
        let Ok(t) = crate::services::winrt::http_get(&url) else { continue };
        let Ok(j) = serde_json::from_str::<serde_json::Value>(&t) else { continue };
        let about_game = j["description"].as_str().is_some_and(|d| d.to_lowercase().contains("game"));
        let Some(img) = j["originalimage"]["source"].as_str().filter(|_| about_game) else { continue };
        let to = if img.contains(".svg/") { logo_path(app, &g.id) } else { cover_path(app, &g.id) };
        return download(img, &to);
    }
    false
}

/// Récupère les images manquantes (jaquette, bannière, logo, vignette large).
/// Un jeu sans rien de trouvé n'est recherché à nouveau qu'au bout d'une semaine.
fn covers(app: &AppHandle) {
    let mut changed = 0;
    for g in games() {
        let (cover, hero, logo, wide, about) = (cover_path(app, &g.id), hero_path(app, &g.id), logo_path(app, &g.id), wide_path(app, &g.id), about_path(app, &g.id));
        let miss = dir(app).join("covers").join(format!("{}.none", safe(&g.id)));
        // Tout est là (le logo, et la jaquette ou la bannière ; plus la vignette large pour Steam).
        if logo.exists() && about.exists() && (cover.exists() || hero.exists()) && (g.steam_app.is_none() || (wide.exists() && shots_path(app, &g.id).exists())) {
            continue;
        }
        if miss.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default().as_secs() < 7 * 86400) {
            continue;
        }
        let before = [&cover, &hero, &logo, &wide, &about].iter().filter(|p| p.exists()).count();
        match g.steam_app.or_else(|| steam_lookup(&g.name)) {
            Some(id) => {
                let assets = steam_assets(id);
                steam_art(id, "library_600x900.jpg", &cover, &assets);
                steam_art(id, "library_hero.jpg", &hero, &assets);
                steam_art(id, "logo.png", &logo, &assets);
                steam_art(id, "header.jpg", &wide, &assets);
                fetch_about(app, &g, Some(id));
                fetch_shots(app, &g, id);
            }
            None => {
                wikipedia_art(app, &g);
                fetch_about(app, &g, None);
            }
        }
        let after = [&cover, &hero, &logo, &wide, &about].iter().filter(|p| p.exists()).count();
        if after == before {
            let _ = std::fs::write(&miss, b"");
        }
        if after > before {
            changed += 1;
            if changed % 6 == 0 {
                let _ = app.emit(CHANGED_EVENT, ());
            }
        }
    }
    if changed > 0 {
        let _ = app.emit(CHANGED_EVENT, ());
    }
}

// ---------------------------------------------------------------- Lancer

pub fn shell_open(target: &str, args: &str, cwd: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let (t, a, d) = (HSTRING::from(target), HSTRING::from(args), HSTRING::from(cwd));
        let r = unsafe {
            ShellExecuteW(
                None,
                &HSTRING::from("open"),
                &t,
                if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) },
                if cwd.is_empty() { PCWSTR::null() } else { PCWSTR(d.as_ptr()) },
                SW_SHOWNORMAL,
            )
        };
        if r.0 as isize > 32 {
            Ok(())
        } else {
            Err(format!("Impossible de lancer {target}"))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (target, args, cwd);
        Err("Windows uniquement".into())
    }
}

pub fn launch(app: &AppHandle, id: &str) -> Result<(), String> {
    let g = games().into_iter().find(|g| g.id == id).ok_or("Jeu introuvable")?;
    let cwd = if g.launch.to_lowercase().ends_with(".exe") {
        std::path::Path::new(&g.launch).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
    } else {
        String::new()
    };
    shell_open(&g.launch, &g.args, &cwd)?;
    crate::config::log(&format!("jeux : lancement de {}", g.name));
    tracker::expect(app, &g.id);
    Ok(())
}

// ---------------------------------------------------------------- Vue pour la page

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    pub id: String,
    pub name: String,
    pub store: String,
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
    /// Logo du titre (image transparente), vignette large (pour « Reprendre »).
    pub title_logo: Option<String>,
    pub wide: Option<String>,
    /// Courte description du jeu.
    pub about: Option<String>,
    /// Captures d'écran (miniature et grande image).
    pub shots: Vec<serde_json::Value>,
    pub icon_path: String,
    pub favorite: bool,
    pub hidden: bool,
    pub custom: bool,
    pub total: u64,
    pub last: i64,
    pub dir: String,
}

pub fn views(app: &AppHandle) -> Vec<GameView> {
    ensure_scanned(app);
    let lib = library(app);
    let st = stats(app);
    let some = |p: PathBuf| p.exists().then(|| p.to_string_lossy().to_string());
    games()
        .into_iter()
        .map(|g| {
            let s = st.games.get(&g.id).cloned().unwrap_or_default();
            GameView {
                cover: some(cover_path(app, &g.id)),
                hero: some(hero_path(app, &g.id)),
                title_logo: some(logo_path(app, &g.id)),
                wide: some(wide_path(app, &g.id)),
                about: std::fs::read_to_string(about_path(app, &g.id)).ok(),
                shots: std::fs::read_to_string(shots_path(app, &g.id)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
                logo: (!g.logo.is_empty()).then(|| g.logo.clone()),
                favorite: lib.favorites.contains(&g.id),
                hidden: lib.hidden.contains(&g.id),
                custom: g.store == "custom",
                total: s.total,
                last: s.last,
                dir: g.dir.clone(),
                icon_path: g.icon_path,
                id: g.id,
                name: g.name,
                store: g.store,
            }
        })
        .collect()
}

pub fn set_flag(app: &AppHandle, id: &str, favorite: Option<bool>, hidden: Option<bool>) {
    let mut l = library(app);
    let apply = |v: &mut Vec<String>, on: bool| {
        v.retain(|x| x != id);
        if on {
            v.push(id.to_string());
        }
    };
    if let Some(f) = favorite {
        apply(&mut l.favorites, f);
    }
    if let Some(h) = hidden {
        apply(&mut l.hidden, h);
    }
    save_library(app, &l);
    let _ = app.emit(CHANGED_EVENT, ());
}

/// Ajoute un jeu à la main (sélecteur de fichier Windows). Renvoie son nom.
pub fn add_custom(app: &AppHandle) -> Option<String> {
    let exe = crate::services::favorites::pick("Ajouter un jeu (fichier .exe)", Some(("Jeux", "*.exe;*.lnk;*.url")), false)?;
    let p = exe.to_string_lossy().to_string();
    let name = crate::services::windows::app_name(app, &p);
    let name = if name.trim().is_empty() {
        exe.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    } else {
        name
    };
    let parent = exe.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
    let g = Game {
        id: format!("custom:{}", safe(&p.to_lowercase())),
        name: name.clone(),
        store: "custom".into(),
        launch: p.clone(),
        dir: scan::norm_dir(&parent),
        icon_path: p,
        ..Default::default()
    };
    let mut l = library(app);
    l.custom.retain(|c| c.id != g.id);
    l.custom.push(g);
    save_library(app, &l);
    rescan(app);
    Some(name)
}

pub fn remove_custom(app: &AppHandle, id: &str) {
    let mut l = library(app);
    l.custom.retain(|c| c.id != id);
    save_library(app, &l);
    rescan(app);
}

pub fn rename(app: &AppHandle, id: &str, name: &str) {
    let mut l = library(app);
    if let Some(c) = l.custom.iter_mut().find(|c| c.id == id) {
        c.name = name.trim().to_string();
        save_library(app, &l);
        rescan(app);
    }
}
