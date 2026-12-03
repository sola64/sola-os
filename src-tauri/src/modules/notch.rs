//! Module « NotchIsland » : Sola OS pilote l'app WPF NotchIsland (sans modifier son code).
//!
//! - Activé : lance NotchIsland s'il ne tourne pas, et masque l'Island de Sola (pas de doublon).
//! - Désactivé : demande à NotchIsland de quitter (événement nommé "NotchIsland.Quit"),
//!   ne force qu'en dernier recours, puis réaffiche l'Island.
//!
//! Contrat de NotchIsland (App.xaml.cs) :
//!   mutex  "NotchIsland.SingleInstance"  → présent = en cours d'exécution
//!   event  "NotchIsland.Quit"            → quitte proprement (rend la barre des tâches Windows)
//!   event  "NotchIsland.OpenSettings"    → ouvre ses réglages
//!   démarrage autonome : HKCU\Software\Microsoft\Windows\CurrentVersion\Run, valeur "NotchIsland"

use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use crate::config;

pub const ID: &str = "notchisland";
pub const STATUS_EVENT: &str = "sola://notch-status";

const MUTEX: &str = "NotchIsland.SingleInstance";
const EV_QUIT: &str = "NotchIsland.Quit";
const EV_SETTINGS: &str = "NotchIsland.OpenSettings";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "NotchIsland";

/// Temps laissé à NotchIsland pour démarrer avant de le considérer comme planté.
const START_GRACE: Duration = Duration::from_secs(8);

/// Dernier lancement fait par Sola OS (pour distinguer « démarre encore » de « a planté »).
static LAST_LAUNCH: Mutex<Option<Instant>> = Mutex::new(None);

fn starting() -> bool {
    LAST_LAUNCH.lock().unwrap().is_some_and(|t| t.elapsed() < START_GRACE)
}

pub fn default_options() -> Value {
    json!({ "exePath": "" }) // vide = emplacement d'installation par défaut
}

pub fn exe_path(app: &AppHandle) -> PathBuf {
    let custom = config::get(app)
        .modules
        .get(ID)
        .and_then(|m| m.options["exePath"].as_str().map(str::to_string))
        .unwrap_or_default();
    if !custom.trim().is_empty() {
        return PathBuf::from(custom.trim());
    }
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    PathBuf::from(local).join(r"Programs\NotchIsland\NotchIsland.exe")
}

pub fn is_enabled(app: &AppHandle) -> bool {
    config::get(app).modules.get(ID).is_some_and(|m| m.enabled)
}

// ---------- Win32 ----------

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn is_running() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenMutexW;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let name = wide(MUTEX);
    unsafe {
        let h = OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        if h.is_null() {
            false
        } else {
            CloseHandle(h);
            true
        }
    }
}

#[cfg(windows)]
fn signal(event: &str) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent};
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    let name = wide(event);
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if h.is_null() {
            return false;
        }
        let ok = SetEvent(h) != 0;
        CloseHandle(h);
        ok
    }
}

#[cfg(not(windows))]
pub fn is_running() -> bool {
    false
}
#[cfg(not(windows))]
fn signal(_: &str) -> bool {
    false
}

fn hidden_command(program: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

// ---------- cycle de vie ----------

pub fn launch(app: &AppHandle) -> Result<(), String> {
    if is_running() {
        return Ok(());
    }
    let exe = exe_path(app);
    if !exe.exists() {
        return Err(format!("NotchIsland introuvable : {}", exe.display()));
    }
    *LAST_LAUNCH.lock().unwrap() = Some(Instant::now());
    std::process::Command::new(&exe)
        .current_dir(exe.parent().unwrap_or(&exe))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Impossible de lancer NotchIsland : {e}"))
}

/// Quitte NotchIsland proprement ; force après 5 s seulement s'il ne répond pas.
/// Retourne `true` s'il a fallu forcer.
pub fn quit() -> bool {
    if !is_running() {
        return false;
    }
    signal(EV_QUIT);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if !is_running() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = hidden_command("taskkill").args(["/IM", "NotchIsland.exe", "/F"]).status();
    true
}

/// `open` du registre de modules : lance NotchIsland et masque l'Island de Sola.
pub fn enable(app: &AppHandle) -> tauri::Result<()> {
    super::island::hide(app);
    if let Err(e) = launch(app) {
        eprintln!("[sola] {e}");
        let _ = app.emit(STATUS_EVENT, status(app));
        return Err(io_error(e));
    }
    Ok(())
}

/// `close` du registre de modules : quitte NotchIsland et réaffiche l'Island.
pub fn disable(app: &AppHandle) {
    let forced = quit();
    if forced {
        eprintln!("[sola] NotchIsland ne répondait pas : arrêt forcé");
    }
    super::island::show_if_enabled(app);
}

fn io_error(msg: String) -> tauri::Error {
    tauri::Error::Io(std::io::Error::new(std::io::ErrorKind::NotFound, msg))
}

pub fn open_settings(app: &AppHandle) -> Result<(), String> {
    if signal(EV_SETTINGS) {
        return Ok(());
    }
    // Pas lancé : un lancement simple suffit (il s'ouvrira normalement).
    launch(app)
}

// ---------- démarrage autonome de NotchIsland ----------

#[cfg(windows)]
pub fn own_autostart() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_NAME))
        .is_ok()
}

/// Active / coupe le démarrage automatique propre à NotchIsland (même valeur que son propre réglage).
#[cfg(windows)]
pub fn set_own_autostart(app: &AppHandle, enabled: bool) -> Result<bool, String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(RUN_KEY)
        .map_err(|e| e.to_string())?;
    if enabled {
        let exe = exe_path(app);
        key.set_value(RUN_NAME, &format!("\"{}\"", exe.display()))
            .map_err(|e| e.to_string())?;
    } else {
        match key.delete_value(RUN_NAME) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(own_autostart())
}

#[cfg(not(windows))]
pub fn own_autostart() -> bool {
    false
}
#[cfg(not(windows))]
pub fn set_own_autostart(_: &AppHandle, _: bool) -> Result<bool, String> {
    Err("Windows uniquement".into())
}

// ---------- état ----------

#[derive(Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NotchStatus {
    pub installed: bool,
    pub running: bool,
    pub own_autostart: bool,
    pub exe_path: String,
    /// Module activé mais NotchIsland ne tourne pas (planté ou fermé de l'extérieur).
    pub stopped: bool,
}

pub fn status(app: &AppHandle) -> NotchStatus {
    let exe = exe_path(app);
    let running = is_running();
    NotchStatus {
        installed: exe.exists(),
        running,
        own_autostart: own_autostart(),
        exe_path: exe.display().to_string(),
        stopped: is_enabled(app) && !running && !starting(),
    }
}

/// Surveille l'état de NotchIsland (lancé / quitté depuis son propre menu, etc.).
/// S'il est quitté alors que le module est actif, l'Island de Sola reprend sa place.
pub fn spawn_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last: Option<NotchStatus> = None;
        loop {
            std::thread::sleep(Duration::from_millis(2000));
            let s = status(&app);
            // NotchIsland tourne → l'Island de Sola s'efface ; il ne tourne pas (planté, fermé,
            // ou mort au démarrage) → elle reprend sa place : jamais d'écran vide.
            if is_enabled(&app) {
                let suppressed = super::island::is_suppressed(&app);
                if s.running && !suppressed {
                    super::screens::on_main(&app, super::island::hide);
                } else if s.stopped && suppressed {
                    super::screens::on_main(&app, super::island::show_if_enabled);
                }
            }
            if last.as_ref() != Some(&s) {
                let _ = app.emit(STATUS_EVENT, &s);
                last = Some(s);
            }
        }
    });
}
