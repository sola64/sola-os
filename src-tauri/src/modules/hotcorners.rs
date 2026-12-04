//! Coins actifs (comme sur Mac) : pousser la souris dans un coin de l'écran déclenche une action.
//!
//! Un thread léger lit la position de la souris toutes les 50 ms (un appel Win32, rien de plus).
//! Le coin se déclenche après un court arrêt (250 ms), puis se réarme quand la souris s'en éloigne.
//! Jamais pendant un clic maintenu (glisser-déposer) ni devant une appli en plein écran (jeux, vidéos).

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

use crate::config;

pub const ID: &str = "hotcorners";

static ENABLED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Actions par coin : [haut-gauche, haut-droite, bas-gauche, bas-droite]
static ACTIONS: Mutex<[String; 4]> = Mutex::new([String::new(), String::new(), String::new(), String::new()]);

pub fn default_options() -> Value {
    json!({ "tl": "mission", "tr": "notifications", "bl": "none", "br": "desktop" })
}

fn load(app: &AppHandle) {
    let o = config::get(app).modules.get(ID).map(|m| m.options.clone()).unwrap_or_else(default_options);
    let d = default_options();
    let get = |k: &str| o[k].as_str().or(d[k].as_str()).unwrap_or("none").to_string();
    *ACTIONS.lock().unwrap() = [get("tl"), get("tr"), get("bl"), get("br")];
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    load(app);
    ENABLED.store(true, Ordering::Relaxed);
    if !STARTED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(run);
    }
    Ok(())
}

pub fn close(_app: &AppHandle, _id: &str) {
    ENABLED.store(false, Ordering::Relaxed);
}

pub fn on_options(app: &AppHandle) {
    load(app);
}

/// Lance l'action d'un coin (aussi utilisé par le bouton « Essayer » des Réglages).
pub fn trigger(action: &str) {
    let app = super::screens::app();
    match action {
        // Mission Control de Sola (sinon la vue des tâches de Windows).
        "mission" => {
            if super::mission::enabled() {
                super::screens::on_main(app, super::mission::toggle);
            } else {
                press(&[0x5B, 0x09]);
            }
        }
        "desktop" => press(&[0x5B, b'D']),       // Win+D : afficher le bureau
        "notifications" => press(&[0x5B, b'N']), // Win+N : notifications et calendrier
        "quick" => press(&[0x5B, b'A']),         // Win+A : réglages rapides
        "start" => press(&[0x5B]),               // menu Démarrer
        "launcher" => {
            super::screens::on_main(app, super::launcher::toggle);
        }
        "launchpad" => {
            super::screens::on_main(app, super::launchpad::toggle);
        }
        "settings" => {
            super::screens::on_main(app, |a| {
                crate::settings::open(a);
            });
        }
        "lock" => {
            let _ = crate::services::status::power("lock");
        }
        "screen_off" => screen_off(),
        _ => {}
    }
}

fn run() {
    // Zone du coin (px) et éloignement pour réarmer.
    const HIT: i32 = 3;
    const REARM: i32 = 60;
    const DWELL: Duration = Duration::from_millis(250);
    let mut armed = true;
    let mut entered: Option<(usize, Instant)> = None;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        if !ENABLED.load(Ordering::Relaxed) {
            entered = None;
            armed = true;
            std::thread::sleep(Duration::from_millis(400));
            continue;
        }
        let Some((x, y, mon)) = cursor() else { continue };
        let (l, t, r, b) = mon;
        let corners = [(l, t), (r - 1, t), (l, b - 1), (r - 1, b - 1)];
        let near = |cx: i32, cy: i32, d: i32| (x - cx).abs() <= d && (y - cy).abs() <= d;
        let hit = corners.iter().position(|&(cx, cy)| near(cx, cy, HIT));
        if !armed {
            if !corners.iter().any(|&(cx, cy)| near(cx, cy, REARM)) {
                armed = true;
            }
            continue;
        }
        match (hit, entered) {
            (Some(i), Some((j, t0))) if i == j => {
                if t0.elapsed() >= DWELL {
                    entered = None;
                    armed = false;
                    if mouse_down() || fullscreen_app() {
                        continue;
                    }
                    let action = ACTIONS.lock().unwrap()[i].clone();
                    if action != "none" && !action.is_empty() {
                        trigger(&action);
                    }
                }
            }
            (Some(i), _) => entered = Some((i, Instant::now())),
            (None, _) => entered = None,
        }
    }
}

// ---------------------------------------------------------------- Win32

/// (x, y, rectangle de l'écran sous la souris : gauche, haut, droite, bas)
type CursorInfo = (i32, i32, (i32, i32, i32, i32));

#[cfg(windows)]
fn cursor() -> Option<CursorInfo> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        let hm = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hm, &mut mi).as_bool() {
            return None;
        }
        let r = mi.rcMonitor;
        Some((p.x, p.y, (r.left, r.top, r.right, r.bottom)))
    }
}
#[cfg(not(windows))]
fn cursor() -> Option<CursorInfo> {
    None
}

#[cfg(windows)]
fn mouse_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 || (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0 }
}
#[cfg(not(windows))]
fn mouse_down() -> bool {
    false
}

/// Une appli (jeu, vidéo) occupe-t-elle tout son écran ? Alors les coins se taisent.
#[cfg(windows)]
pub(crate) fn fullscreen_app() -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsZoomed};
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        // Nos fenêtres plein écran (Launchpad, Mission Control, économiseur) ne comptent pas ; une
        // fenêtre simplement agrandie non plus (elle couvre tout l'écran quand la barre ne réserve pas sa place).
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() || IsZoomed(fg).as_bool() {
            return false;
        }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(fg, &mut buf) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}
#[cfg(not(windows))]
pub(crate) fn fullscreen_app() -> bool {
    false
}

/// Jeu en plein écran EXCLUSIF (Direct3D, vieux jeux) : là, aucune fenêtre ne peut s'afficher
/// par-dessus. Les jeux en « plein écran fenêtré » (Roblox, la plupart des jeux récents) ne comptent pas.
#[cfg(windows)]
pub(crate) fn exclusive_fullscreen() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) }
}
#[cfg(not(windows))]
pub(crate) fn exclusive_fullscreen() -> bool {
    false
}

/// Appuie puis relâche une combinaison (codes de touches virtuelles).
fn press(keys: &[u8]) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
        for k in keys {
            keybd_event(*k, 0, Default::default(), 0);
        }
        for k in keys.iter().rev() {
            keybd_event(*k, 0, KEYEVENTF_KEYUP, 0);
        }
    }
    #[cfg(not(windows))]
    let _ = keys;
}

/// Éteint les écrans (ils se rallument au moindre mouvement).
fn screen_off() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, HWND_BROADCAST, SC_MONITORPOWER, WM_SYSCOMMAND};
        let _ = PostMessageW(Some(HWND_BROADCAST), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
    }
}
