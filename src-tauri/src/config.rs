//! Configuration persistante : %LOCALAPPDATA%\os.sola.desktop\config.json
//!
//! Pourquoi « Local » et pas « Roaming » : lancé depuis une app empaquetée (ex. un terminal installé
//! depuis le Microsoft Store), Windows redirige en silence les écritures dans AppData\Roaming vers une copie
//! privée — la config semblait enregistrée mais ne l'était jamais. AppData\Local n'est pas
//! concerné (WebView2 y range déjà ses données).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

use crate::modules;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ModuleConfig {
    pub enabled: bool,
    pub options: Value,
}

impl Default for ModuleConfig {
    fn default() -> Self {
        Self { enabled: false, options: Value::Object(Default::default()) }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub theme: String,
    /// "windows" = couleur d'accent de Windows (comme macOS suit la couleur système) ; "theme" = celle du thème.
    pub accent: String,
    /// Animations : "normal", "fast" (plus rapides) ou "reduced" (presque aucune, PC peu puissants).
    pub motion: String,
    /// Icônes d'applis : "uniform" (carrés arrondis, comme sur Mac) ou "original".
    pub icons: String,
    /// Mode Concentration actif : "" (aucun), "dnd", "work", "game" ou "sleep".
    pub focus: String,
    /// Applis dont les notifications passent quand même, par mode (« work », « game »).
    pub focus_allow: BTreeMap<String, Vec<String>>,
    /// Mode jeu automatique : Sola OS se fait discret pendant un jeu ou une vidéo en plein écran.
    pub game_mode: bool,
    /// Fond d'écran : "" (le mien), "dunes" / "montagnes" / "vagues" (dynamiques) ou "theme".
    pub wallpaper: String,
    /// Fond d'écran de l'utilisateur avant le nôtre (« chemin|style »), remis quand on revient au sien.
    pub wallpaper_before: String,
    /// Le fond d'écran d'un thème (s'il en a un) s'applique avec lui.
    pub theme_wallpaper: bool,
    /// Thème jour / nuit automatique (lever et coucher du soleil).
    pub auto_theme: bool,
    pub day_theme: String,
    pub night_theme: String,
    /// Aperçu rapide : barre Espace sur un fichier de l'Explorateur.
    pub quick_look: bool,
    /// « Verrouiller l'écran » passe par l'écran de verrouillage Sola (façon Mac) avant celui de Windows.
    pub lock_screen: bool,
    /// Style de l'horloge de l'écran de verrouillage : rounded, classic, light, serif, mono, tall, weekday.
    pub lock_clock: String,
    /// Style du widget horloge du bureau : analog (aiguilles) ou l'un des styles ci-dessus.
    pub desk_clock: String,
    /// Lecteur de l'écran de verrouillage : verre (liquid, frosted, dark), opacité et taille (1 = normale).
    pub lock_glass: String,
    pub lock_player_opacity: f64,
    pub lock_player_size: f64,
    /// Album sur le bureau : "off", "main", "all" ou le numéro d'un écran ("0", "1"…).
    pub album_desktop: String,
    /// Lueur au rythme de la musique : "off", "island" (avec l'Island), "main", "all" ou un numéro d'écran.
    pub beat_glow: String,
    pub modules: BTreeMap<String, ModuleConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self { theme: "sola-nuit".into(), accent: "windows".into(), motion: "normal".into(), icons: "uniform".into(),
            focus: String::new(),
            focus_allow: BTreeMap::from([
                ("work".to_string(), ["Teams", "Outlook", "Slack", "Zoom", "Courrier", "Calendrier"].map(String::from).to_vec()),
                ("game".to_string(), vec!["Discord".to_string()]),
            ]),
            game_mode: true,
            wallpaper: String::new(),
            wallpaper_before: String::new(),
            theme_wallpaper: true,
            auto_theme: false,
            day_theme: "clair".into(),
            night_theme: "sola-nuit".into(),
            quick_look: true,
            lock_screen: true,
            lock_clock: "rounded".into(),
            desk_clock: "analog".into(),
            lock_glass: "liquid".into(),
            lock_player_opacity: 1.0,
            lock_player_size: 1.0,
            album_desktop: "off".into(),
            beat_glow: "off".into(),
            modules: BTreeMap::new() }
    }
}

pub struct ConfigState(pub Mutex<Config>);

pub fn config_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_local_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("SolaOS"))
}

/// Ancien emplacement (Roaming), repris une fois au premier lancement.
fn legacy_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok()
}

/// Copie l'ancienne config et les thèmes perso de Roaming vers Local (sans rien écraser).
pub fn migrate_legacy(app: &AppHandle) {
    let Some(old) = legacy_dir(app) else { return };
    let new = config_dir(app);
    if old == new || !old.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(new.join("themes"));
    let copy = |from: PathBuf, to: PathBuf| {
        if from.exists() && !to.exists() {
            match std::fs::copy(&from, &to) {
                Ok(_) => log(&format!("migré : {} -> {}", from.display(), to.display())),
                Err(e) => log(&format!("migration impossible {} : {e}", from.display())),
            }
        }
    };
    copy(old.join("config.json"), new.join("config.json"));
    if let Ok(entries) = std::fs::read_dir(old.join("themes")) {
        for e in entries.flatten() {
            copy(e.path(), new.join("themes").join(e.file_name()));
        }
    }
}

fn config_path(app: &AppHandle) -> PathBuf {
    config_dir(app).join("config.json")
}

/// Fusionne récursivement `over` dans `base` (les clés inconnues de `base` sont ajoutées).
pub fn merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            for (k, v) in o {
                merge(b.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (b, o) => *b = o.clone(),
    }
}

pub fn load(app: &AppHandle) -> Config {
    let path = config_path(app);
    let mut cfg: Config = match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
            log(&format!("config illisible ({e}) : valeurs par défaut"));
            Config::default()
        }),
        Err(e) => {
            log(&format!("config absente ou inaccessible {} : {e}", path.display()));
            Config::default()
        }
    };

    modules::bar::migrate(&mut cfg); // l'ancien Dock est devenu la barre des tâches

    // Ancienne config (module NotchIsland séparé) : sert à migrer vers le choix du moteur.
    let island_had_engine = cfg.modules.get("island").is_some_and(|m| m.options.get("engine").is_some());
    let notch_was_on = cfg.modules.get("notchisland").is_some_and(|m| m.enabled);

    // Chaque module connu reçoit ses options par défaut, surchargées par celles sauvegardées.
    for def in modules::registry() {
        let saved = cfg.modules.remove(def.id);
        let mut options = (def.default_options)();
        let enabled = match &saved {
            Some(m) => {
                merge(&mut options, &m.options);
                m.enabled && def.available
            }
            None => def.enabled_by_default,
        };
        cfg.modules.insert(def.id.to_string(), ModuleConfig { enabled, options });
    }

    // Une seule Island : le module NotchIsland n'est plus qu'un « moteur » de l'Island.
    if let Some(island) = cfg.modules.get_mut("island") {
        if !island_had_engine && notch_was_on {
            island.options["engine"] = Value::String("notchisland".into());
            island.enabled = true;
        }
    }
    let want_notch = cfg.modules.get("island").is_some_and(|m| {
        m.enabled && m.options["engine"].as_str() == Some("notchisland")
    });
    if let Some(notch) = cfg.modules.get_mut("notchisland") {
        notch.enabled = want_notch;
    }
    cfg
}

pub fn save(app: &AppHandle, cfg: &Config) {
    let path = config_path(app);
    let result = (|| -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(cfg).map_err(std::io::Error::other)?;
        // Écriture atomique : fichier temporaire puis renommage (jamais de config à moitié écrite).
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)
    })();
    match result {
        Ok(()) => log(&format!("config enregistrée : {}", path.display())),
        Err(e) => log(&format!("ÉCHEC enregistrement config {} : {e}", path.display())),
    }
}

/// Petit journal de diagnostic : %TEMP%sola-os.log
/// Journal de diagnostic (%TEMP%\sola-os.log). Au-delà de 1 Mo, il devient sola-os.old.log
/// (l'ancien est remplacé) : il ne grossit jamais indéfiniment.
pub fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("sola-os.log")
}

pub fn log(msg: &str) {
    use std::io::Write;
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    eprintln!("[sola] {msg}");
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner()); // une ligne à la fois (plus de lignes mêlées)
    let path = log_path();
    if std::fs::metadata(&path).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, std::env::temp_dir().join("sola-os.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "{now} {msg}");
    }
}

pub fn get(app: &AppHandle) -> Config {
    app.state::<ConfigState>().0.lock().unwrap().clone()
}

/// Modifie la config puis la sauvegarde sur disque.
pub fn update<R>(app: &AppHandle, f: impl FnOnce(&mut Config) -> R) -> R {
    let state = app.state::<ConfigState>();
    let mut cfg = state.0.lock().unwrap();
    let r = f(&mut cfg);
    save(app, &cfg);
    r
}
