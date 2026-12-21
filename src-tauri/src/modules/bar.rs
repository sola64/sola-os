//! Barre des tâches Sola : remplace celle de Windows (applis au centre, musique, météo, icônes cachées,
//! volume et heure à droite). C'est un programme à part, `sola-bar.exe` (dossier `bar/`, d'après Lucent
//! Obsidian, licence MIT), que Sola OS lance, surveille et ferme :
//!
//! - lancée quand le module est activé, fermée avec « --quit » (elle rend alors la barre de Windows) ;
//! - si elle plante, elle est relancée (3 fois par 10 min au plus) ; son propre « gardien » rend de
//!   toute façon la barre de Windows ;
//! - si l'utilisateur la quitte lui-même (Ctrl+Alt+Maj+R ou ses réglages), le module se désactive ;
//! - Sola lui transmet sa couleur, son mode clair / sombre et la ville de la météo (`sola.json`).

use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::config;

pub const ID: &str = "bar";
const EXE: &str = "sola-bar.exe";
/// Verrou tenu par la barre tant qu'elle tourne (voir `bar/crates/lucent-core/src/win32/guardian.rs`).
#[cfg(windows)]
const MUTEX: &str = r"Local\SolaBarSingleInstance";

static WANTED: AtomicBool = AtomicBool::new(false);
static WATCHING: AtomicBool = AtomicBool::new(false);
static CHILD: Mutex<Option<Child>> = Mutex::new(None);

pub fn default_options() -> Value {
    json!({})
}

/// À côté de Sola OS une fois installé ; en développement, tauri la copie au même endroit.
fn exe() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join(EXE);
    p.exists().then_some(p)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if exe().is_none() {
        return Err(tauri::Error::Io(std::io::Error::other(format!("{EXE} introuvable"))));
    }
    WANTED.store(true, Ordering::SeqCst);
    share(app);
    if !running() {
        launch();
    }
    watch(app.clone());
    Ok(())
}

pub fn close(_: &AppHandle, _: &str) {
    stop();
}

pub fn on_options(_: &AppHandle) {}

/// Ferme la barre (elle rend celle de Windows) et attend qu'elle ait fini.
pub fn stop() {
    WANTED.store(false, Ordering::SeqCst);
    if !running() {
        return;
    }
    if let Some(e) = exe() {
        let _ = command(&e).arg("--quit").status();
    }
    if let Some(mut c) = CHILD.lock().unwrap().take() {
        let _ = c.try_wait();
    }
}

/// Réglages de la barre (sa propre fenêtre).
pub fn settings() -> Result<(), String> {
    let e = exe().ok_or("La barre n'est pas installée.")?;
    if !running() {
        return Err("Active d'abord la barre.".into());
    }
    command(&e).arg("--open-settings").spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn command(exe: &std::path::Path) -> std::process::Command {
    let mut c = std::process::Command::new(exe);
    // Pour que « Jeux », dans la barre, ouvre le Sola Launcher.
    if let Ok(me) = std::env::current_exe() {
        c.env("SOLA_OS_EXE", me);
    }
    c
}

fn launch() {
    let Some(e) = exe() else { return };
    match command(&e).spawn() {
        Ok(c) => {
            config::log("barre : lancée");
            *CHILD.lock().unwrap() = Some(c);
        }
        Err(e) => config::log(&format!("barre : lancement impossible ({e})")),
    }
}

fn running() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &windows::core::HSTRING::from(MUTEX)) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    false
}

/// Surveille la barre (relance, arrêt voulu) et lui transmet les changements de Sola OS.
fn watch(app: AppHandle) {
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let mut crashes: Vec<Instant> = Vec::new();
        let mut gone = 0u8;
        while WANTED.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(2));
            if !WANTED.load(Ordering::SeqCst) {
                break;
            }
            share(&app);
            if running() {
                gone = 0;
                continue;
            }
            // Elle se relance parfois elle-même (carte graphique perdue) : on lui laisse quelques secondes.
            gone += 1;
            if gone < 3 {
                continue;
            }
            gone = 0;
            let code = CHILD.lock().unwrap().as_mut().and_then(|c| c.try_wait().ok().flatten()).and_then(|s| s.code());
            crashes.retain(|t| t.elapsed() < Duration::from_secs(600));
            if code == Some(0) || crashes.len() >= 3 {
                config::log(if code == Some(0) { "barre : fermée par l'utilisateur, module désactivé" } else { "barre : trop d'arrêts, module désactivé" });
                WANTED.store(false, Ordering::SeqCst);
                config::update(&app, |c| c.modules.entry(ID.into()).or_default().enabled = false);
                super::notify_config(&app);
                break;
            }
            crashes.push(Instant::now());
            config::log(&format!("barre : arrêtée ({code:?}), relancée"));
            launch();
        }
        WATCHING.store(false, Ordering::SeqCst);
        // Réactivée pendant que ce fil s'arrêtait.
        if WANTED.load(Ordering::SeqCst) {
            watch(app);
        }
    });
}

// ---------------------------------------------------------------- ce que la barre reprend de Sola OS

/// Couleur, clair / sombre et ville. Écrit seulement si quelque chose a changé, puis la barre relit.
fn share(app: &AppHandle) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let theme = crate::themes::active(app);
    let place = config::get(app)
        .modules
        .get(super::island::ID)
        .and_then(|m| m.options["weatherLocation"].as_str().map(str::to_string))
        .unwrap_or_default();
    let text = shared(&theme["colors"], &place).to_string();
    let mut last = LAST.lock().unwrap();
    if *last == text {
        return;
    }
    let Ok(dir) = app.path().data_dir().map(|d| d.join("sola-bar")) else { return };
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::write(dir.join("sola.json"), &text).is_ok() {
        *last = text;
        poke();
    }
}

fn shared(colors: &Value, place: &str) -> Value {
    let mut v = json!({});
    if let Some((r, g, b)) = colors["accent"].as_str().and_then(rgb) {
        v["accent"] = json!(format!("#{r:02x}{g:02x}{b:02x}"));
    }
    // Texte foncé = thème clair.
    if let Some((r, g, b)) = colors["text"].as_str().and_then(rgb) {
        v["light"] = json!(r as u32 * 299 + g as u32 * 587 + b as u32 * 114 < 128_000);
    }
    let p: Vec<&str> = place.splitn(3, ';').collect();
    if let [lat, lon, city] = p[..] {
        if let (Ok(lat), Ok(lon)) = (lat.parse::<f64>(), lon.parse::<f64>()) {
            v["weather"] = json!({ "lat": lat, "lon": lon, "city": city.split(',').next().unwrap_or(city).trim() });
        }
    }
    v
}

/// « #rgb », « #rrggbb » ou « rgb(a)(r, g, b…) ».
fn rgb(s: &str) -> Option<(u8, u8, u8)> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#').filter(|h| h.is_ascii()) {
        let one = |i: usize, n: usize| u8::from_str_radix(h.get(i..i + n)?, 16).ok();
        return match h.len() {
            3 => Some((one(0, 1)? * 17, one(1, 1)? * 17, one(2, 1)? * 17)),
            6 | 8 => Some((one(0, 2)?, one(2, 2)?, one(4, 2)?)),
            _ => None,
        };
    }
    let inner = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.trim_end_matches(')');
    let mut n = inner.split([',', ' ', '/']).filter(|x| !x.is_empty()).map(|x| x.parse::<f64>().ok().map(|v| v.clamp(0.0, 255.0) as u8));
    Some((n.next()??, n.next()??, n.next()??))
}

/// Dit à la barre de relire `sola.json`.
fn poke() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP};
        if let Ok(h) = FindWindowW(windows::core::w!("SolaBarSentinel"), None) {
            let _ = PostMessageW(Some(h), WM_APP + 0x50, WPARAM(1), LPARAM(0));
        }
    }
}

// ---------------------------------------------------------------- l'ancien Dock

/// Le Dock a été remplacé par la barre : son réglage « activé » passe à la barre. Avant les valeurs par défaut.
pub fn migrate(cfg: &mut config::Config) {
    let Some(dock) = cfg.modules.remove("dock") else { return };
    if !cfg.modules.contains_key(ID) {
        cfg.modules.insert(ID.into(), config::ModuleConfig { enabled: dock.enabled, options: json!({}) });
    }
    // Sola s'était arrêté net pendant que l'ancien Dock cachait la barre de Windows : on la rend.
    if dock.options["_taskbarHidden"].as_bool() == Some(true) {
        give_back(dock.options["_taskbarWasAutoHide"].as_bool() == Some(true));
    }
}

fn give_back(auto_hide: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::LPARAM;
        use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, ShowWindow, SW_SHOWNA};
        use windows::core::w;
        if let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), None) {
            let _ = ShowWindow(tray, SW_SHOWNA);
            let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: tray, ..Default::default() };
            d.lParam = LPARAM(if auto_hide { ABS_AUTOHIDE as isize } else { 0 });
            SHAppBarMessage(ABM_SETSTATE, &mut d);
        }
        let mut prev = None;
        while let Ok(h) = FindWindowExW(None, prev, w!("Shell_SecondaryTrayWnd"), None) {
            let _ = ShowWindow(h, SW_SHOWNA);
            prev = Some(h);
        }
        config::log("ancien Dock : barre de Windows rendue");
    }
    #[cfg(not(windows))]
    let _ = auto_hide;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ce_que_la_barre_recoit() {
        let v = shared(&json!({ "accent": "#ff9f43", "text": "#f5f3ef" }), "45.75;4.85;Lyon, France");
        assert_eq!(v, json!({ "accent": "#ff9f43", "light": false, "weather": { "lat": 45.75, "lon": 4.85, "city": "Lyon" } }));
        let v = shared(&json!({ "accent": "rgb(0, 122, 255)", "text": "rgba(20, 20, 22, 0.9)" }), "");
        assert_eq!(v, json!({ "accent": "#007aff", "light": true }));
        assert_eq!(rgb("#fff"), Some((255, 255, 255)));
        assert_eq!(rgb("rouge"), None);
        assert_eq!(rgb("#é1"), None);
    }

    #[test]
    fn le_reglage_du_dock_passe_a_la_barre() {
        for on in [true, false] {
            let mut c = config::Config::default();
            c.modules.insert("dock".into(), config::ModuleConfig { enabled: on, options: json!({ "iconSize": 40 }) });
            migrate(&mut c);
            assert_eq!(c.modules[ID].enabled, on);
            assert!(!c.modules.contains_key("dock"));
        }
        let mut neuf = config::Config::default();
        migrate(&mut neuf);
        assert!(!neuf.modules.contains_key(ID), "installation neuve : la valeur par défaut décide");
    }
}
