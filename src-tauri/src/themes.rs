//! Thèmes : un fichier JSON par thème dans %LOCALAPPDATA%\os.sola.desktop\themes\.
//! Les thèmes livrés sont copiés au premier lancement ; l'utilisateur peut les modifier
//! ou en ajouter. Le fichier du thème actif est surveillé : toute sauvegarde est appliquée à chaud.

use serde_json::Value;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::config;

pub const EVENT: &str = "sola://theme";
pub const DEFAULT_THEME: &str = "sola-nuit";

const BUNDLED: &[(&str, &str)] = &[
    ("sola-nuit", include_str!("../../themes/sola-nuit.json")),
    ("aurore", include_str!("../../themes/aurore.json")),
    ("graphite", include_str!("../../themes/graphite.json")),
    ("braise", include_str!("../../themes/braise.json")),
    ("clair", include_str!("../../themes/clair.json")),
];

pub fn themes_dir(app: &AppHandle) -> PathBuf {
    config::config_dir(app).join("themes")
}

/// Copie les thèmes livrés, et les met à jour quand une nouvelle version de Sola OS les change.
/// Sans risque pour les modifs : personnaliser un thème livré crée toujours une copie « -perso ».
pub fn install_bundled(app: &AppHandle) {
    let dir = themes_dir(app);
    let _ = std::fs::create_dir_all(&dir);
    for (id, json) in BUNDLED {
        let path = dir.join(format!("{id}.json"));
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*json) {
            let _ = std::fs::write(path, json);
        }
    }
}

fn read_theme(path: &PathBuf) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut v: Value = serde_json::from_str(&text).ok()?;
    if !v.is_object() {
        return None;
    }
    if v.get("id").and_then(Value::as_str).is_none() {
        let stem = path.file_stem()?.to_string_lossy().to_string();
        v["id"] = Value::String(stem);
    }
    Some(v)
}

fn bundled(id: &str) -> Value {
    let json = BUNDLED
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, j)| *j)
        .unwrap_or(BUNDLED[0].1);
    serde_json::from_str(json).expect("thème livré invalide")
}

/// Tous les thèmes disponibles (fichiers du dossier), triés par nom.
pub fn list(app: &AppHandle) -> Vec<Value> {
    let mut out: Vec<(PathBuf, Value)> = std::fs::read_dir(themes_dir(app))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")))
        .filter_map(|p| read_theme(&p).map(|v| (p, v)))
        .collect();
    out.sort_by_key(|(_, v)| v["name"].as_str().unwrap_or("").to_lowercase());
    if out.is_empty() {
        return BUNDLED.iter().map(|(id, _)| bundled(id)).collect();
    }
    out.into_iter().map(|(_, v)| v).collect()
}

fn find_path(app: &AppHandle, id: &str) -> Option<PathBuf> {
    let direct = themes_dir(app).join(format!("{id}.json"));
    if direct.exists() {
        return Some(direct);
    }
    std::fs::read_dir(themes_dir(app)).ok()?.flatten().map(|e| e.path()).find(|p| {
        read_theme(p).is_some_and(|v| v["id"].as_str() == Some(id))
    })
}

/// Charge un thème, complété par les valeurs du thème par défaut (champs manquants).
pub fn load(app: &AppHandle, id: &str) -> Value {
    let mut base = bundled(DEFAULT_THEME);
    let theme = find_path(app, id)
        .and_then(|p| read_theme(&p))
        .unwrap_or_else(|| bundled(id));
    config::merge(&mut base, &theme);
    base
}

pub fn active(app: &AppHandle) -> Value {
    let cfg = config::get(app);
    let mut theme = load(app, &cfg.theme);
    // Couleurs d'accent du Mac (variantes sombres d'Apple) : choisies dans Réglages › Apparence.
    const MAC: [(&str, (u8, u8, u8)); 8] = [
        ("blue", (10, 132, 255)),
        ("purple", (191, 90, 242)),
        ("pink", (255, 55, 95)),
        ("red", (255, 69, 58)),
        ("orange", (255, 159, 10)),
        ("yellow", (255, 214, 10)),
        ("green", (50, 215, 75)),
        ("graphite", (142, 142, 147)),
    ];
    if let Some((_, (r, g, b))) = MAC.iter().find(|(n, _)| *n == cfg.accent) {
        let (r, g, b) = (*r, *g, *b);
        theme["colors"]["accent"] = Value::String(format!("#{r:02x}{g:02x}{b:02x}"));
        let l = |c: u8| c as u16 + (255 - c as u16) * 2 / 5;
        theme["colors"]["accent2"] = Value::String(format!("#{:02x}{:02x}{:02x}", l(r), l(g), l(b)));
    }
    if cfg.accent == "wallpaper" {
        if let Some((r, g, b)) = crate::services::appearance::wallpaper_accent() {
            theme["colors"]["accent"] = Value::String(format!("#{r:02x}{g:02x}{b:02x}"));
            let l = |c: u8| c as u16 + (255 - c as u16) * 2 / 5;
            theme["colors"]["accent2"] = Value::String(format!("#{:02x}{:02x}{:02x}", l(r), l(g), l(b)));
        }
    }
    if cfg.accent == "windows" {
        if let Some((r, g, b)) = windows_accent() {
            theme["colors"]["accent"] = Value::String(format!("#{r:02x}{g:02x}{b:02x}"));
            // Variante plus claire (dégradés, deuxième couleur).
            let l = |c: u8| c as u16 + (255 - c as u16) * 2 / 5;
            theme["colors"]["accent2"] = Value::String(format!("#{:02x}{:02x}{:02x}", l(r), l(g), l(b)));
        }
    }
    // Le Dock redemande ses icônes quand cette valeur change : on y ajoute le thème s'il a ses icônes.
    let own_icons = theme["appIcons"].as_object().is_some_and(|m| !m.is_empty());
    theme["icons"] = Value::String(if own_icons { format!("{}:{}", cfg.icons, cfg.theme) } else { cfg.icons.clone() });
    // Réglage « Animations » (Réglages › Apparence) : appliqué par-dessus le thème.
    let speed = theme["animation"]["speed"].as_f64().unwrap_or(1.0);
    match cfg.motion.as_str() {
        "fast" => theme["animation"]["speed"] = serde_json::json!(speed * 1.6),
        "reduced" => theme["animation"]["reduced"] = Value::Bool(true),
        _ => {}
    }
    theme
}

/// Couleur d'accent choisie dans Paramètres Windows › Personnalisation › Couleurs.
pub fn windows_accent() -> Option<(u8, u8, u8)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
        let mut argb = 0u32;
        let mut opaque = windows::core::BOOL(0);
        DwmGetColorizationColor(&mut argb, &mut opaque).ok()?;
        Some(((argb >> 16) as u8, (argb >> 8) as u8, argb as u8))
    }
    #[cfg(not(windows))]
    None
}

/// Change la couleur d'accent quand on la change dans Windows (vérifié toutes les 3 s, un appel léger).
pub fn spawn_accent_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last = windows_accent();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let now = windows_accent();
            if now != last {
                last = now;
                if config::get(&app).accent == "windows" {
                    broadcast(&app);
                }
            }
        }
    });
}

/// Applique le matériau Windows (Mica / Acrylic) à une fenêtre selon le thème.
pub fn apply_material(win: &WebviewWindow, theme: &Value) {
    #[cfg(target_os = "windows")]
    {
        use window_vibrancy::{apply_acrylic, apply_mica, clear_acrylic, clear_mica};
        let _ = clear_acrylic(win);
        let _ = clear_mica(win);
        match theme["blur"]["material"].as_str().unwrap_or("acrylic") {
            "mica" => {
                let _ = apply_mica(win, Some(true));
            }
            "none" => {}
            _ => {
                let _ = apply_acrylic(win, Some((10, 10, 14, 120)));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (win, theme);
}

/// Envoie le thème actif à toutes les fenêtres (changement à chaud).
pub fn broadcast(app: &AppHandle) {
    forget_theme_icons();
    crate::services::appearance::poke(); // fond d'écran du thème
    let theme = active(app);
    // Fenêtre touchée sur le thread de l'interface uniquement (voir modules::screens::on_main).
    let t = theme.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = crate::modules::screens::app().get_webview_window(crate::settings::LABEL) {
            apply_material(&win, &t);
        }
    });
    let _ = app.emit(EVENT, theme);
}

/// Surveille le fichier du thème actif (et le dossier) pour l'édition à chaud.
pub fn spawn_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last: Option<(String, Option<SystemTime>)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(700));
            let id = config::get(&app).theme;
            let mtime = find_path(&app, &id)
                .and_then(|p| std::fs::metadata(p).ok())
                .and_then(|m| m.modified().ok());
            let current = (id, mtime);
            if let Some(prev) = &last {
                // Même thème mais fichier modifié → on recharge.
                if prev.0 == current.0 && prev.1 != current.1 {
                    broadcast(&app);
                }
            }
            last = Some(current);
        }
    });
}

// ---------- Éditeur de thèmes ----------

pub fn is_bundled(id: &str) -> bool {
    BUNDLED.iter().any(|(i, _)| *i == id)
}

/// Identifiant de fichier sûr, tiré du nom (« Mon thème » → « mon-theme »).
fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').chars().take(40).collect::<String>();
    if out.is_empty() { "theme".into() } else { out }
}

/// Enregistre un thème (nouveau ou modifié). Un thème livré n'est jamais écrasé :
/// on en fait une copie « -perso ». Renvoie l'identifiant final.
pub fn save(app: &AppHandle, mut theme: Value) -> Result<String, String> {
    if !theme.is_object() {
        return Err("thème invalide".into());
    }
    let name = theme["name"].as_str().unwrap_or("Mon thème").trim().to_string();
    let mut id = theme["id"].as_str().map(slug).unwrap_or_else(|| slug(&name));
    if is_bundled(&id) {
        id = format!("{id}-perso");
    }
    theme["id"] = Value::String(id.clone());
    theme["name"] = Value::String(if name.is_empty() { "Mon thème".into() } else { name });
    extract_assets(app, &id, &mut theme);
    forget_theme_icons();
    let dir = themes_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&theme).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{id}.json")), text).map_err(|e| format!("écriture impossible : {e}"))?;
    Ok(id)
}

// ---------- Fond d'écran et icônes d'un thème ----------
//
// Dans le JSON du thème : "wallpaper": { "dynamic": "dunes" } ou { "image": … },
// "appIcons": { "discord": …, "steam": … } (clé = nom de l'exe, en minuscules).
// À l'import, les images (data URL) sont rangées dans « <id>.assets » à côté du JSON, qui ne garde
// que « asset:<id>/<fichier> » (JSON léger, liste des thèmes rapide). À l'export, elles y sont remises.

fn assets_root(app: &AppHandle) -> PathBuf {
    themes_dir(app)
}

/// Fichier désigné par « asset:<id>/<fichier> ».
pub fn asset_path(app: &AppHandle, value: &str) -> Option<PathBuf> {
    let rest = value.strip_prefix("asset:")?;
    let (id, file) = rest.split_once('/')?;
    if id.contains("..") || file.contains("..") || id.contains(['\\', ':']) || file.contains(':') {
        return None;
    }
    Some(assets_root(app).join(format!("{id}.assets")).join(file))
}

fn write_data_url(app: &AppHandle, id: &str, name: &str, data: &str) -> Option<String> {
    use base64::Engine;
    let (head, b64) = data.split_once(',')?;
    let ext = if head.contains("png") { "png" } else if head.contains("webp") { "webp" } else { "jpg" };
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    let file = format!("{name}.{ext}");
    let dir = assets_root(app).join(format!("{id}.assets"));
    let path = dir.join(&file);
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(format!("asset:{id}/{file}"))
}

fn read_data_url(app: &AppHandle, value: &str) -> Option<String> {
    use base64::Engine;
    let path = asset_path(app, value)?;
    let bytes = std::fs::read(&path).ok()?;
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Clé d'icône : nom d'exe en minuscules, lettres et chiffres seulement (« Discord.exe » → « discord »).
pub fn icon_key(s: &str) -> String {
    let s = s.to_lowercase();
    let s = s.strip_suffix(".exe").or_else(|| s.strip_suffix(".png")).unwrap_or(&s);
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Range les images intégrées (data URL) du thème dans son dossier « .assets ».
fn extract_assets(app: &AppHandle, id: &str, theme: &mut Value) {
    if let Some(data) = theme["wallpaper"]["image"].as_str().filter(|d| d.starts_with("data:")).map(str::to_string) {
        match write_data_url(app, id, "wallpaper", &data) {
            Some(a) => theme["wallpaper"]["image"] = Value::String(a),
            None => theme["wallpaper"] = Value::Null,
        }
    }
    if let Some(map) = theme["appIcons"].as_object().cloned() {
        let mut out = serde_json::Map::new();
        for (k, v) in map {
            let key = icon_key(&k);
            let Some(s) = v.as_str() else { continue };
            if key.is_empty() {
                continue;
            }
            let val = if s.starts_with("data:") { write_data_url(app, id, &format!("icons/{key}"), s) } else { Some(s.to_string()) };
            if let Some(val) = val {
                out.insert(key, Value::String(val));
            }
        }
        theme["appIcons"] = Value::Object(out);
    }
}

/// Inverse de extract_assets : pour un fichier de thème autonome (export, partage).
fn embed_assets(app: &AppHandle, theme: &mut Value) {
    if let Some(a) = theme["wallpaper"]["image"].as_str().filter(|s| s.starts_with("asset:")).map(str::to_string) {
        if let Some(d) = read_data_url(app, &a) {
            theme["wallpaper"]["image"] = Value::String(d);
        }
    }
    if let Some(map) = theme["appIcons"].as_object_mut() {
        for v in map.values_mut() {
            if let Some(d) = v.as_str().filter(|s| s.starts_with("asset:")).and_then(|a| read_data_url(app, a)) {
                *v = Value::String(d);
            }
        }
    }
}

/// Icônes du thème actif (clé d'exe → fichier), relues seulement quand le thème change.
static THEME_ICONS: std::sync::Mutex<Option<(String, std::collections::HashMap<String, PathBuf>)>> = std::sync::Mutex::new(None);

pub fn theme_icon(app: &AppHandle, key: &str) -> Option<PathBuf> {
    let id = config::get(app).theme;
    let mut cache = THEME_ICONS.lock().unwrap();
    if cache.as_ref().is_none_or(|(i, _)| *i != id) {
        let theme = load(app, &id);
        let map = theme["appIcons"]
            .as_object()
            .map(|m| m.iter().filter_map(|(k, v)| Some((icon_key(k), asset_path(app, v.as_str()?)?))).collect())
            .unwrap_or_default();
        *cache = Some((id, map));
    }
    cache.as_ref()?.1.get(key).filter(|p| p.exists()).cloned()
}

fn forget_theme_icons() {
    *THEME_ICONS.lock().unwrap() = None;
}

pub fn delete(app: &AppHandle, id: &str) -> Result<(), String> {
    if is_bundled(id) {
        return Err("les thèmes livrés avec Sola OS ne peuvent pas être supprimés".into());
    }
    let path = find_path(app, id).ok_or("thème introuvable")?;
    std::fs::remove_file(path).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(assets_root(app).join(format!("{id}.assets")));
    if config::get(app).theme == id {
        config::update(app, |c| c.theme = DEFAULT_THEME.to_string());
    }
    broadcast(app);
    Ok(())
}

/// Aperçu en direct (éditeur) : envoie le thème à toutes les fenêtres sans l'enregistrer.
pub fn preview(app: &AppHandle, theme: &Value) {
    let mut base = bundled(DEFAULT_THEME);
    config::merge(&mut base, theme);
    let _ = app.emit(EVENT, base);
}

/// Exporte un thème dans le dossier Téléchargements et renvoie le chemin.
pub fn export(app: &AppHandle, id: &str) -> Result<String, String> {
    let mut theme = load(app, id);
    embed_assets(app, &mut theme);
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    let path = dir.join(format!("{id}.sola-theme.json"));
    let text = serde_json::to_string_pretty(&theme).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}
