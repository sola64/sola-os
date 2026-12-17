//! Recherche des jeux installés, lanceur par lanceur : Steam, Epic, Riot, Xbox (PC Game Pass),
//! Ubisoft Connect, GOG, EA app et Battle.net. Rien n'est envoyé nulle part : on lit seulement
//! les fichiers et le registre que ces lanceurs laissent sur le PC.

use std::path::{Path, PathBuf};

use super::Game;

/// Tous les jeux trouvés (sans doublons, triés par nom).
pub fn all() -> Vec<Game> {
    let mut out = Vec::new();
    for (store, f) in [
        ("steam", steam as fn() -> Vec<Game>),
        ("epic", epic),
        ("riot", riot),
        ("xbox", xbox),
        ("ubisoft", ubisoft),
        ("gog", gog),
        ("ea", ea_and_blizzard),
    ] {
        let t = std::time::Instant::now();
        let found = f();
        crate::config::log(&format!("jeux : {store} → {} trouvé(s) en {} ms", found.len(), t.elapsed().as_millis()));
        out.extend(found);
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|g| seen.insert(g.id.clone()));
    out.sort_by_key(|g| g.name.to_lowercase());
    out
}

/// Dossier normalisé (minuscules, « \ », barre finale) : sert à reconnaître les processus du jeu.
pub fn norm_dir(p: &str) -> String {
    let mut s = p.trim().replace('/', "\\").to_lowercase();
    if !s.is_empty() && !s.ends_with('\\') {
        s.push('\\');
    }
    s
}

// ---------------------------------------------------------------- Steam

/// Mini-lecteur du format texte de Steam (VDF / KeyValues).
#[derive(Debug, Clone)]
pub enum Vdf {
    S(String),
    M(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::M(v) => v.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::S(_) => None,
        }
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::S(s) => Some(s),
            Vdf::M(_) => None,
        }
    }
    pub fn path(&self, keys: &[&str]) -> Option<&Vdf> {
        keys.iter().try_fold(self, |v, k| v.get(k))
    }
    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::M(v) => v,
            Vdf::S(_) => &[],
        }
    }
}

pub fn vdf(text: &str) -> Vdf {
    let mut toks = Vec::new();
    let mut it = text.chars().peekable();
    while let Some(&c) = it.peek() {
        match c {
            '{' | '}' => {
                toks.push(c.to_string());
                it.next();
            }
            '"' => {
                it.next();
                let mut s = String::new();
                while let Some(c) = it.next() {
                    match c {
                        '\\' => match it.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(o) => s.push(o),
                            None => {}
                        },
                        '"' => break,
                        _ => s.push(c),
                    }
                }
                toks.push(format!("\"{s}"));
            }
            '/' => {
                // commentaire « // … »
                while let Some(c) = it.next() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {
                it.next();
            }
            _ => {
                let mut s = String::new();
                while let Some(&c) = it.peek() {
                    if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                        break;
                    }
                    s.push(c);
                    it.next();
                }
                toks.push(format!("\"{s}"));
            }
        }
    }
    fn block(toks: &[String], i: &mut usize) -> Vdf {
        let mut v = Vec::new();
        while *i < toks.len() {
            let t = &toks[*i];
            if t == "}" {
                *i += 1;
                break;
            }
            let key = t.trim_start_matches('"').to_string();
            *i += 1;
            let Some(next) = toks.get(*i) else { break };
            if next == "{" {
                *i += 1;
                v.push((key, block(toks, i)));
            } else if next == "}" {
                v.push((key, Vdf::S(String::new())));
            } else {
                v.push((key, Vdf::S(next.trim_start_matches('"').to_string())));
                *i += 1;
            }
        }
        Vdf::M(v)
    }
    let mut i = 0;
    block(&toks, &mut i)
}

pub fn steam_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        let hk = winreg::RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(k) = hk.open_subkey("Software\\Valve\\Steam") {
            if let Ok(p) = k.get_value::<String, _>("SteamPath") {
                let p = PathBuf::from(p.replace('/', "\\"));
                if p.exists() {
                    return Some(p);
                }
            }
        }
        let p = PathBuf::from(r"C:\Program Files (x86)\Steam");
        p.exists().then_some(p)
    }
    #[cfg(not(windows))]
    None
}

/// Outils Steam qui ne sont pas des jeux.
const STEAM_TOOLS: [u32; 6] = [228980, 431960, 1070560, 1391110, 1628350, 250820];

fn steam() -> Vec<Game> {
    let Some(root) = steam_root() else { return vec![] };
    let mut libs = vec![root.clone()];
    if let Ok(t) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        let v = vdf(&t);
        if let Some(lf) = v.get("libraryfolders") {
            for (_, lib) in lf.entries() {
                if let Some(p) = lib.str("path") {
                    let p = PathBuf::from(p);
                    if !libs.iter().any(|l| l.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
                        libs.push(p);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for lib in libs {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(e.path()) else { continue };
            let v = vdf(&t);
            let Some(st) = v.get("AppState") else { continue };
            let Some(id) = st.str("appid").and_then(|s| s.parse::<u32>().ok()) else { continue };
            if STEAM_TOOLS.contains(&id) {
                continue;
            }
            let title = st.str("name").unwrap_or_default().to_string();
            let dir = st.str("installdir").unwrap_or_default();
            if title.is_empty() || dir.is_empty() || title.to_lowercase().contains("redistributable") {
                continue;
            }
            let full = apps.join("common").join(dir);
            if !full.exists() {
                continue;
            }
            out.push(Game {
                id: format!("steam:{id}"),
                name: title,
                store: "steam".into(),
                launch: format!("steam://rungameid/{id}"),
                args: String::new(),
                dir: norm_dir(&full.to_string_lossy()),
                icon_path: String::new(),
                steam_app: Some(id),
                ..Default::default()
            });
        }
    }
    out
}

/// Temps de jeu déjà compté par Steam (minutes) et dernière partie, par jeu : on part de là.
pub fn steam_playtime() -> std::collections::HashMap<u32, (u64, i64)> {
    let mut out = std::collections::HashMap::new();
    let Some(root) = steam_root() else { return out };
    let Ok(rd) = std::fs::read_dir(root.join("userdata")) else { return out };
    for u in rd.flatten() {
        let Ok(t) = std::fs::read_to_string(u.path().join("config").join("localconfig.vdf")) else { continue };
        let v = vdf(&t);
        let Some(apps) = v.path(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]) else { continue };
        for (id, a) in apps.entries() {
            let Ok(id) = id.parse::<u32>() else { continue };
            let mins = a.str("Playtime").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let last = a.str("LastPlayed").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
            let e = out.entry(id).or_insert((0, 0));
            e.0 = e.0.max(mins);
            e.1 = e.1.max(last);
        }
    }
    out
}

// ---------------------------------------------------------------- Epic

fn epic() -> Vec<Game> {
    let dir = PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests");
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().extension().and_then(|x| x.to_str()) != Some("item") {
            continue;
        }
        let Ok(t) = std::fs::read_to_string(e.path()) else { continue };
        let Ok(j) = serde_json::from_str::<serde_json::Value>(&t) else { continue };
        let s = |k: &str| j[k].as_str().unwrap_or_default().to_string();
        let (name, loc, ns, item, app) = (s("DisplayName"), s("InstallLocation"), s("CatalogNamespace"), s("CatalogItemId"), s("AppName"));
        // Pas les extensions (DLC) ni les outils (Unreal Engine…).
        let cats = j["AppCategories"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>()).unwrap_or_default();
        if name.is_empty() || loc.is_empty() || (!cats.is_empty() && !cats.contains(&"games")) || j["MainGameAppName"].as_str().is_some_and(|m| m != app) {
            continue;
        }
        if !Path::new(&loc).exists() {
            continue;
        }
        let exe = s("LaunchExecutable");
        out.push(Game {
            id: format!("epic:{app}"),
            name,
            store: "epic".into(),
            launch: format!("com.epicgames.launcher://apps/{ns}%3A{item}%3A{app}?action=launch&silent=true"),
            dir: norm_dir(&loc),
            icon_path: if exe.is_empty() { String::new() } else { Path::new(&loc).join(exe).to_string_lossy().to_string() },
            ..Default::default()
        });
    }
    // Liste du lanceur Epic absente ou incomplète : chaque jeu garde une copie de son manifeste
    // dans « .egstore » (dossier du jeu), avec son nom technique et son exe.
    for root in epic_roots() {
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let game_dir = e.path();
            let Some(m) = std::fs::read_dir(game_dir.join(".egstore"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|f| f.path())
                .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("manifest"))
                .max_by_key(|p| p.metadata().map(|m| m.len()).unwrap_or(0))
            else {
                continue;
            };
            let Some((raw, exe)) = epic_manifest(&m) else { continue };
            // Nom de build → nom du jeu pour le lanceur (« FortniteReleaseBuilds » → « Fortnite », « SugarStaging » → « Sugar »).
            let app = ["ReleaseBuilds", "Staging", "Live"].iter().fold(raw, |a, s| a.strip_suffix(s).map(str::to_string).unwrap_or(a));
            if app.is_empty() || out.iter().any(|g| g.id == format!("epic:{app}")) {
                continue;
            }
            let exe_path = if exe.is_empty() { String::new() } else { game_dir.join(exe.replace('/', "\\")).to_string_lossy().to_string() };
            let folder = game_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            // Nom affiché : celui inscrit dans l'exe de lancement, sinon dans le plus gros exe du jeu
            // (« RocketLeague.exe » → « Rocket League »), sinon le nom du dossier, aéré.
            let good = |n: &String| {
                let l = n.to_lowercase();
                !l.trim().is_empty() && !l.ends_with(".exe") && !l.contains("launcher") && !l.contains("bootstrap") && !l.starts_with("play") && !l.contains("shipping")
            };
            let name_of = |p: &str| crate::services::windows::app_name(crate::modules::screens::app(), p);
            let name = Some(&exe_path)
                .filter(|p| !p.is_empty())
                .map(|p| name_of(p))
                .filter(good)
                .or_else(|| biggest_exe(&game_dir).map(|p| name_of(&p.to_string_lossy())).filter(good))
                .unwrap_or_else(|| spaced(&folder));
            out.push(Game {
                id: format!("epic:{app}"),
                name,
                store: "epic".into(),
                launch: format!("com.epicgames.launcher://apps/{app}?action=launch&silent=true"),
                dir: norm_dir(&game_dir.to_string_lossy()),
                icon_path: exe_path,
                ..Default::default()
            });
        }
    }
    out
}

/// Dossiers où l'installeur Epic range les jeux, sur chaque disque.
fn epic_roots() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for l in b'C'..=b'Z' {
        let d = format!("{}:\\", l as char);
        for sub in [r"Program Files\Epic Games", r"Program Files (x86)\Epic Games", "Epic Games", r"Games\Epic Games"] {
            let p = PathBuf::from(&d).join(sub);
            if p.is_dir() {
                v.push(p);
            }
        }
    }
    v
}

/// Manifeste binaire d'un jeu Epic → (nom technique, exe de lancement).
fn epic_manifest(path: &Path) -> Option<(String, String)> {
    let b = std::fs::read(path).ok()?;
    let u32_at = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    if u32_at(0)? != 0x44BE_C00C {
        return None;
    }
    let header = u32_at(4)? as usize;
    let stored = *b.get(36)?;
    let body = b.get(header..)?;
    let data = if stored & 1 == 1 { miniz_oxide::inflate::decompress_to_vec_zlib(body).ok()? } else { body.to_vec() };
    // Méta : taille (4), version (1), niveau (4), fichier (1), id (4), puis les chaînes.
    let mut p = 14usize;
    let mut fstring = || -> Option<String> {
        let len = i32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?);
        p += 4;
        let s = if len > 0 {
            let n = len as usize;
            let s = String::from_utf8_lossy(data.get(p..p + n - 1)?).to_string();
            p += n;
            s
        } else if len < 0 {
            let n = (-len) as usize;
            let raw = data.get(p..p + (n - 1) * 2)?;
            p += n * 2;
            String::from_utf16_lossy(&raw.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        } else {
            String::new()
        };
        Some(s)
    };
    let app = fstring()?;
    let _build = fstring()?;
    let exe = fstring()?;
    Some((app, exe))
}

// ---------------------------------------------------------------- Registre (désinstallation)

#[derive(Default, Clone)]
struct Uninstall {
    name: String,
    publisher: String,
    location: String,
    icon: String,
    uninstall: String,
}

fn uninstall_entries() -> Vec<Uninstall> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::*;
        let spots = [
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
            (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        ];
        for (hive, path) in spots {
            let Ok(k) = winreg::RegKey::predef(hive).open_subkey(path) else { continue };
            for sub in k.enum_keys().flatten() {
                let Ok(e) = k.open_subkey(&sub) else { continue };
                let g = |n: &str| e.get_value::<String, _>(n).unwrap_or_default();
                out.push(Uninstall {
                    name: g("DisplayName"),
                    publisher: g("Publisher"),
                    location: g("InstallLocation"),
                    icon: g("DisplayIcon"),
                    uninstall: g("UninstallString"),
                });
            }
        }
    }
    out
}

/// « "C:\x\y.exe",0 » → « C:\x\y.exe ».
fn clean_exe(s: &str) -> String {
    let s = s.trim();
    let s = s.split(',').next().unwrap_or(s);
    s.trim_matches('"').to_string()
}

fn arg_after<'a>(s: &'a str, flag: &str) -> Option<&'a str> {
    let i = s.find(flag)? + flag.len();
    let rest = &s[i..];
    Some(rest.split_whitespace().next().unwrap_or("").trim_matches('"'))
}

// ---------------------------------------------------------------- Riot

fn riot() -> Vec<Game> {
    let mut out = Vec::new();
    for u in uninstall_entries() {
        if !u.publisher.starts_with("Riot Games") || !u.uninstall.contains("--uninstall-product=") {
            continue;
        }
        let Some(product) = arg_after(&u.uninstall, "--uninstall-product=") else { continue };
        if product.eq_ignore_ascii_case("riot_client") || product.is_empty() {
            continue;
        }
        let patch = arg_after(&u.uninstall, "--uninstall-patchline=").filter(|p| !p.is_empty()).unwrap_or("live");
        let client = clean_exe(u.uninstall.split("--").next().unwrap_or_default());
        // Dossier du jeu : dans les réglages du produit (YAML), ligne « product_install_full_path ».
        let settings = format!(r"C:\ProgramData\Riot Games\Metadata\{product}.{patch}\{product}.{patch}.product_settings.yaml");
        let dir = std::fs::read_to_string(&settings)
            .ok()
            .and_then(|t| {
                t.lines()
                    .find_map(|l| l.trim().strip_prefix("product_install_full_path:").map(|v| v.trim().trim_matches('"').to_string()))
            })
            .unwrap_or_default();
        out.push(Game {
            id: format!("riot:{product}"),
            name: u.name.clone(),
            store: "riot".into(),
            launch: client,
            args: format!("--launch-product={product} --launch-patchline={patch}"),
            dir: norm_dir(&dir),
            icon_path: u.icon.replace('/', "\\"),
            ..Default::default()
        });
    }
    out
}

// ---------------------------------------------------------------- Xbox (PC Game Pass / Microsoft Store)

/// Partie « éditeur » du nom de famille d'un paquet Windows (ex. « 8wekyb3d8bbwe »).
fn publisher_hash(publisher: &str) -> String {
    use sha2::{Digest, Sha256};
    let utf16: Vec<u8> = publisher.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let h = Sha256::digest(&utf16);
    let mut bits: u128 = 0;
    for b in &h[..8] {
        bits = (bits << 8) | *b as u128;
    }
    bits <<= 1; // 64 bits → 65 = 13 caractères de 5 bits
    const A: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";
    (0..13).rev().map(|i| A[((bits >> (i * 5)) & 31) as usize] as char).collect()
}

/// Attribut d'une balise XML (les attributs peuvent être sur plusieurs lignes).
fn xml_attr(text: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{tag}");
    let mut from = 0;
    let el = loop {
        let i = from + text[from..].find(&open)?;
        let after = &text[i + open.len()..];
        if after.starts_with(|c: char| c.is_whitespace()) {
            break &after[..after.find('>')?];
        }
        from = i + open.len();
    };
    let key = format!("{attr}=\"");
    let mut from = 0;
    loop {
        let i = from + el[from..].find(&key)?;
        if el[..i].ends_with(|c: char| c.is_whitespace()) {
            let v = &el[i + key.len()..];
            return Some(v[..v.find('"')?].to_string());
        }
        from = i + key.len();
    }
}

fn xbox() -> Vec<Game> {
    let mut out = Vec::new();
    for letter in b'C'..=b'Z' {
        let root = PathBuf::from(format!("{}:\\XboxGames", letter as char));
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let content = e.path().join("Content");
            let Ok(cfg) = std::fs::read_to_string(content.join("MicrosoftGame.config")) else { continue };
            let (Some(name), Some(publisher)) = (xml_attr(&cfg, "Identity", "Name"), xml_attr(&cfg, "Identity", "Publisher")) else { continue };
            // Identifiant de l'appli : dans MicrosoftGame.config, sinon dans le manifeste du paquet.
            let manifest = std::fs::read_to_string(content.join("appxmanifest.xml")).unwrap_or_default();
            let Some(app_id) = xml_attr(&cfg, "Executable", "Id").or_else(|| xml_attr(&manifest, "Application", "Id")) else { continue };
            let exe = xml_attr(&cfg, "Executable", "Name").unwrap_or_default();
            let title = xml_attr(&cfg, "ShellVisuals", "DefaultDisplayName")
                .filter(|t| !t.starts_with("ms-resource"))
                .unwrap_or_else(|| e.file_name().to_string_lossy().to_string());
            let logo = xml_attr(&cfg, "ShellVisuals", "Square480x480Logo")
                .or_else(|| xml_attr(&cfg, "ShellVisuals", "Square150x150Logo"))
                .map(|l| content.join(l).to_string_lossy().to_string())
                .filter(|p| Path::new(p).exists())
                .unwrap_or_default();
            let pfn = format!("{name}_{}", publisher_hash(&publisher));
            out.push(Game {
                id: format!("xbox:{name}"),
                name: title,
                store: "xbox".into(),
                launch: format!("shell:AppsFolder\\{pfn}!{app_id}"),
                dir: norm_dir(&content.to_string_lossy()),
                icon_path: if exe.is_empty() { String::new() } else { content.join(exe).to_string_lossy().to_string() },
                logo,
                ..Default::default()
            });
        }
    }
    out
}

// ---------------------------------------------------------------- Ubisoft Connect

fn ubisoft() -> Vec<Game> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::*;
        let Ok(k) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs") else { return out };
        let names: std::collections::HashMap<String, String> = uninstall_entries()
            .into_iter()
            .filter(|u| !u.location.is_empty())
            .map(|u| (norm_dir(&u.location), u.name))
            .collect();
        for id in k.enum_keys().flatten() {
            let Ok(e) = k.open_subkey(&id) else { continue };
            let dir: String = e.get_value("InstallDir").unwrap_or_default();
            if dir.is_empty() || !Path::new(&dir).exists() {
                continue;
            }
            let nd = norm_dir(&dir);
            let name = names.get(&nd).cloned().unwrap_or_else(|| {
                Path::new(dir.trim_end_matches(['/', '\\'])).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(id.clone())
            });
            out.push(Game {
                id: format!("ubisoft:{id}"),
                name,
                store: "ubisoft".into(),
                launch: format!("uplay://launch/{id}/0"),
                dir: nd,
                ..Default::default()
            });
        }
    }
    out
}

// ---------------------------------------------------------------- GOG

fn gog() -> Vec<Game> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::*;
        let Ok(k) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\WOW6432Node\GOG.com\Games") else { return out };
        for id in k.enum_keys().flatten() {
            let Ok(e) = k.open_subkey(&id) else { continue };
            let g = |n: &str| e.get_value::<String, _>(n).unwrap_or_default();
            let (name, exe, path) = (g("gameName"), g("exe"), g("path"));
            if name.is_empty() || exe.is_empty() || !Path::new(&exe).exists() {
                continue;
            }
            out.push(Game {
                id: format!("gog:{id}"),
                name,
                store: "gog".into(),
                launch: exe.clone(),
                args: g("launchParam"),
                dir: norm_dir(&path),
                icon_path: exe,
                ..Default::default()
            });
        }
    }
    out
}

// ---------------------------------------------------------------- EA app et Battle.net

fn ea_and_blizzard() -> Vec<Game> {
    let mut out = Vec::new();
    for u in uninstall_entries() {
        let store = if u.publisher.starts_with("Electronic Arts") {
            "ea"
        } else if u.publisher.starts_with("Blizzard") {
            "battlenet"
        } else {
            continue;
        };
        let low = u.name.to_lowercase();
        if low.is_empty() || low == "ea app" || low.starts_with("battle.net") || low.contains("origin") {
            continue;
        }
        let exe = clean_exe(&u.icon);
        if !exe.to_lowercase().ends_with(".exe") || !Path::new(&exe).exists() {
            continue;
        }
        let dir = if u.location.is_empty() {
            Path::new(&exe).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
        } else {
            u.location.clone()
        };
        out.push(Game {
            id: format!("{store}:{}", low.replace(' ', "-")),
            name: u.name.clone(),
            store: store.into(),
            launch: exe.clone(),
            dir: norm_dir(&dir),
            icon_path: exe,
            ..Default::default()
        });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn hash_xbox() {
        // Paquet bien connu : Microsoft.WindowsCalculator_8wekyb3d8bbwe
        assert_eq!(
            super::publisher_hash("CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"),
            "8wekyb3d8bbwe"
        );
    }
    #[test]
    fn vdf_basic() {
        let v = super::vdf("\"a\" { \"b\" \"1\" \"c\" { \"d\" \"x\\\"y\" } }");
        assert_eq!(v.path(&["a", "b"]).is_some(), true);
        assert_eq!(v.path(&["a", "c"]).unwrap().str("d"), Some("x\"y"));
    }
}

#[cfg(test)]
mod epic_tests {
    /// Lit les vrais manifestes des jeux Epic installés (s'il y en a) et les affiche.
    #[test]
    fn manifests() {
        for root in super::epic_roots() {
            for e in std::fs::read_dir(&root).unwrap().flatten() {
                for m in std::fs::read_dir(e.path().join(".egstore")).into_iter().flatten().flatten() {
                    if m.path().extension().and_then(|x| x.to_str()) == Some("manifest") {
                        println!("{:?} → {:?}", m.path(), super::epic_manifest(&m.path()));
                    }
                }
            }
        }
    }
}

/// Le plus gros .exe du jeu (sur 3 niveaux de dossiers), hors outils (installeurs, rapports…).
fn biggest_exe(dir: &Path) -> Option<PathBuf> {
    fn walk(d: &Path, depth: u8, best: &mut Option<(u64, PathBuf)>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 3 {
                    walk(&p, depth + 1, best);
                }
                continue;
            }
            let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !n.ends_with(".exe") || ["crash", "unins", "setup", "redist", "launcher", "bootstrap", "report", "eac", "battleye", "helper"].iter().any(|w| n.contains(w)) {
                continue;
            }
            let len = e.metadata().map(|m| m.len()).unwrap_or(0);
            if best.as_ref().is_none_or(|(l, _)| len > *l) {
                *best = Some((len, p));
            }
        }
    }
    let mut best = None;
    walk(dir, 0, &mut best);
    best.map(|(_, p)| p)
}

/// « GTAVEnhanced » → « GTAV Enhanced », « rocketleague » reste tel quel (rien à couper).
fn spaced(s: &str) -> String {
    let mut out = String::new();
    let cs: Vec<char> = s.chars().collect();
    for (i, &c) in cs.iter().enumerate() {
        if i > 0 && c.is_uppercase() && cs[i - 1].is_lowercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}
