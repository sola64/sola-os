//! « Scène » de la musique : l'album sur le bureau et la lueur au rythme du son (Beat Glow), chacun
//! sur l'écran choisi (Réglages › Écrans). Plus les réglages des horloges et du lecteur de l'écran de
//! verrouillage, lus par les pages.
//!
//! - Album : une fenêtre par écran choisi, tout en bas (derrière les fenêtres, comme les widgets),
//!   qui laisse passer les clics. Elle n'affiche rien tant qu'aucune musique ne joue.
//! - Lueur : une fenêtre par écran choisi, au-dessus de tout mais transparente aux clics, exclue des
//!   captures d'écran. La page la cache elle-même quand rien ne joue ou pendant un jeu en plein écran
//!   (une fenêtre posée sur un jeu peut lui coûter des images par seconde).

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

const ALBUM: &str = "album";
const GLOW: &str = "glow";

fn label(kind: &str, i: usize) -> String {
    super::window_label(&format!("{kind}-{i}"))
}

/// Écrans voulus pour un réglage ("off", "main", "all", "island" ou un numéro).
fn wanted(app: &AppHandle, choice: &str, count: usize) -> Vec<usize> {
    match choice {
        "off" | "" => vec![],
        "all" => (0..count).collect(),
        "island" => {
            let all = crate::config::get(app).modules.get("island").is_some_and(|m| m.enabled && m.options["allScreens"].as_bool().unwrap_or(false));
            if all { (0..count).collect() } else { vec![0] }
        }
        "main" => vec![0],
        n => n.parse::<usize>().ok().filter(|&i| i < count).map(|i| vec![i]).unwrap_or_else(|| vec![0]),
    }
}

/// Ouvre / ferme les fenêtres selon les réglages. Sur le thread de l'interface.
pub fn sync(app: &AppHandle) {
    let cfg = crate::config::get(app);
    let mons = super::screens::monitors(app);
    let n = mons.len().max(1);
    for (kind, choice) in [(ALBUM, cfg.album_desktop.as_str()), (GLOW, cfg.beat_glow.as_str())] {
        let want = wanted(app, choice, n);
        // Fermer celles qui ne sont plus voulues.
        for (l, w) in app.webview_windows() {
            let prefix = super::window_label(&format!("{kind}-"));
            if let Some(i) = l.strip_prefix(&prefix).and_then(|s| s.parse::<usize>().ok()) {
                if !want.contains(&i) {
                    let _ = w.destroy();
                }
            }
        }
        for i in want {
            let Some(m) = mons.get(i) else { continue };
            let l = label(kind, i);
            let win = match app.get_webview_window(&l) {
                Some(w) => w,
                None => {
                    let page = if kind == ALBUM { "album/index.html" } else { "glow/index.html" };
                    let b = WebviewWindowBuilder::new(app, l.clone(), WebviewUrl::App(page.into()))
                        .additional_browser_args(super::screens::BROWSER_ARGS)
                        .title(if kind == ALBUM { "Sola Album" } else { "Sola Lueur" })
                        .decorations(false)
                        .transparent(true)
                        .shadow(false)
                        .resizable(false)
                        .maximizable(false)
                        .minimizable(false)
                        .skip_taskbar(true)
                        .focused(false)
                        .visible(false);
                    let b = if kind == ALBUM { b.always_on_bottom(true) } else { b.always_on_top(true) };
                    let Ok(w) = b.build() else { continue };
                    let _ = w.set_ignore_cursor_events(true);
                    #[cfg(windows)]
                    if let Ok(h) = w.hwnd() {
                        use windows::Win32::Foundation::HWND;
                        use windows::Win32::UI::WindowsAndMessaging::{
                            GetWindowLongPtrW, SetWindowDisplayAffinity, SetWindowLongPtrW, GWL_EXSTYLE, WDA_EXCLUDEFROMCAPTURE, WS_EX_NOACTIVATE,
                            WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
                        };
                        unsafe {
                            let h = HWND(h.0 as _);
                            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) as isize);
                            if kind == GLOW {
                                let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
                            }
                        }
                    }
                    w
                }
            };
            let _ = win.set_position(PhysicalPosition::new(m.position().x, m.position().y));
            let _ = win.set_size(PhysicalSize::new(m.size().width, m.size().height));
            if kind == ALBUM {
                // Comme les widgets : affichée puis renvoyée tout en bas, derrière toutes les fenêtres.
                let _ = win.show();
                #[cfg(windows)]
                if let Ok(h) = win.hwnd() {
                    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
                    unsafe {
                        let _ = SetWindowPos(windows::Win32::Foundation::HWND(h.0 as _), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    }
                }
            }
            // La lueur se montre elle-même quand une musique joue (glow_visible).
        }
    }
}

fn show_no_activate(win: &tauri::WebviewWindow) {
    #[cfg(windows)]
    if let Ok(h) = win.hwnd() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
        unsafe {
            let _ = ShowWindow(HWND(h.0 as _), SW_SHOWNOACTIVATE);
        }
        return;
    }
    let _ = win.show();
}

/// La page de la lueur demande à être montrée (musique en cours) ou cachée.
pub fn glow_visible(app: &AppHandle, label: &str, on: bool) {
    let Some(w) = app.get_webview_window(label) else { return };
    if on && !crate::services::watchdog::game() {
        show_no_activate(&w);
        #[cfg(windows)]
        if let Ok(h) = w.hwnd() {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
            unsafe {
                let _ = SetWindowPos(HWND(h.0 as _), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    } else {
        let _ = w.hide();
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub index: usize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub primary: bool,
}

/// Écrans branchés (le principal en premier), pour la page Écrans des Réglages.
pub fn displays(app: &AppHandle) -> Vec<Display> {
    let names = crate::services::pcinfo::display_names(app);
    super::screens::monitors(app)
        .iter()
        .enumerate()
        .map(|(i, m)| Display {
            index: i,
            name: names.get(i).cloned().unwrap_or_else(|| format!("Écran {}", i + 1)),
            x: m.position().x,
            y: m.position().y,
            width: m.size().width,
            height: m.size().height,
            scale: m.scale_factor(),
            primary: i == 0,
        })
        .collect()
}

/// Réglages lus par les pages (écran de verrouillage, widgets, album, lueur).
pub fn get(app: &AppHandle) -> Value {
    let c = crate::config::get(app);
    json!({
        "lockClock": c.lock_clock,
        "deskClock": c.desk_clock,
        "lockGlass": c.lock_glass,
        "lockOpacity": c.lock_player_opacity,
        "lockSize": c.lock_player_size,
        "albumDesktop": c.album_desktop,
        "beatGlow": c.beat_glow,
    })
}

pub const EVENT: &str = "sola://stage";

pub fn set(app: &AppHandle, patch: &Value) {
    const FACES: [&str; 8] = ["analog", "rounded", "classic", "light", "serif", "mono", "tall", "weekday"];
    crate::config::update(app, |c| {
        if let Some(v) = patch["lockClock"].as_str().filter(|v| FACES[1..].contains(v)) {
            c.lock_clock = v.into();
        }
        if let Some(v) = patch["deskClock"].as_str().filter(|v| FACES.contains(v)) {
            c.desk_clock = v.into();
        }
        if let Some(v) = patch["lockGlass"].as_str().filter(|v| ["liquid", "frosted", "dark"].contains(v)) {
            c.lock_glass = v.into();
        }
        if let Some(v) = patch["lockOpacity"].as_f64() {
            c.lock_player_opacity = v.clamp(0.0, 1.0);
        }
        if let Some(v) = patch["lockSize"].as_f64() {
            c.lock_player_size = v.clamp(0.6, 1.6);
        }
        if let Some(v) = patch["albumDesktop"].as_str() {
            c.album_desktop = v.into();
        }
        if let Some(v) = patch["beatGlow"].as_str() {
            c.beat_glow = v.into();
        }
    });
    use tauri::Emitter;
    let _ = app.emit(EVENT, get(app));
    if patch.get("albumDesktop").is_some() || patch.get("beatGlow").is_some() {
        super::screens::on_main(app, sync);
    }
}
