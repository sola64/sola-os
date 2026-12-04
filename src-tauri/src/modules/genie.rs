//! Effet « génie » à la réduction d'une fenêtre, comme sur Mac.
//!
//! Windows ne sait plus dessiner une fenêtre une fois réduite : au tout début de la réduction (elle est
//! encore affichée), on prend un instantané de sa zone à l'écran, en taille réduite (BMP, instantané à
//! écrire). Le Dock indique où se trouve l'icône de l'appli ; une fenêtre transparente, plein écran et
//! traversée par la souris, joue l'animation de l'instantané vers l'icône, puis se cache.

use serde::Serialize;
use std::sync::atomic::{AtomicU32, Ordering};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub const PLAY_EVENT: &str = "genie://play";

/// Instantané d'une fenêtre qui se réduit : fichier + rectangle à l'écran (pixels réels).
#[derive(Serialize, Clone, Debug)]
pub struct Shot {
    pub path: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Serialize, Clone)]
struct Play {
    src: String,
    from: [f64; 4],
    to: [f64; 4],
}

static N: AtomicU32 = AtomicU32::new(0);
const MAX_W: i32 = 960;

fn label() -> String {
    super::window_label("genie")
}

/// Instantané pris JUSTE AVANT une réduction : quand Windows annonce la réduction, la fenêtre a déjà
/// quitté l'écran (position -32000), il n'y a plus rien à capturer. On le prend donc quand la souris
/// arrive sur le bouton réduire, au clic sur le bouton jaune, ou au clic sur l'icône du Dock.
static PENDING: std::sync::Mutex<Option<(isize, Shot, std::time::Instant)>> = std::sync::Mutex::new(None);

/// Prépare l'instantané de la fenêtre `hwnd` (au plus une fois toutes les 2 s par fenêtre).
#[cfg(windows)]
pub fn presnap(hwnd: isize) {
    {
        let p = PENDING.lock().unwrap();
        if p.as_ref().is_some_and(|(h, _, at)| *h == hwnd && at.elapsed() < std::time::Duration::from_secs(2)) {
            return;
        }
    }
    if let Some(s) = snapshot(windows::Win32::Foundation::HWND(hwnd as _)) {
        *PENDING.lock().unwrap() = Some((hwnd, s, std::time::Instant::now()));
    }
}
#[cfg(not(windows))]
pub fn presnap(_: isize) {}

/// Instantané préparé pour cette fenêtre (s'il date de moins de 8 s).
pub fn take(hwnd: isize) -> Option<Shot> {
    let mut p = PENDING.lock().unwrap();
    match p.take() {
        Some((h, s, at)) if h == hwnd && at.elapsed() < std::time::Duration::from_secs(8) => Some(s),
        other => {
            *p = other;
            None
        }
    }
}

/// Instantané d'une fenêtre encore affichée. `None` si l'effet est inutile : Dock désactivé,
/// animations réduites, fenêtre minuscule ou déjà hors de l'écran…
#[cfg(windows)]
fn snapshot(hwnd: windows::Win32::Foundation::HWND) -> Option<Shot> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    let app = super::screens::app();
    let cfg = crate::config::get(app);
    if cfg.motion == "reduced" || !cfg.modules.get("dock").is_some_and(|m| m.enabled) {
        return None;
    }
    // Rectangle visible (sans l'ombre invisible des fenêtres de Windows 11).
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32) }.ok()?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 80 || h < 60 || r.left <= -30000 {
        return None;
    }
    let dw = w.min(MAX_W);
    let dh = (h as i64 * dw as i64 / w as i64) as i32;
    let rgba = super::glass::capture_scaled(r.left, r.top, w, h, dw, dh)?;
    let dir = crate::config::config_dir(app).join("shots");
    let _ = std::fs::create_dir_all(&dir);
    // Deux fichiers en alternance : un nouveau nom évite l'image en cache, sans en accumuler.
    let n = N.fetch_add(1, Ordering::Relaxed) % 2;
    let path = dir.join(format!("genie-{n}.bmp"));
    if !crate::services::screenshot::write_bmp(&path, dw as u32, dh as u32, &rgba) {
        return None;
    }
    Some(Shot { path: path.to_string_lossy().into_owned(), x: r.left, y: r.top, w, h })
}

/// Joue l'effet : `icon` = rectangle de l'icône dans la fenêtre du Dock `dock_label` (px logiques).
pub fn play(app: &AppHandle, shot: Shot, dock_label: String, icon: [f64; 4]) {
    let _ = app.run_on_main_thread(move || {
        let app = super::screens::app();
        let Some(dock) = app.get_webview_window(&dock_label) else { return };
        let (Ok(dp), Ok(ds)) = (dock.outer_position(), dock.scale_factor()) else { return };
        // Écran de la fenêtre réduite.
        let (cx, cy) = (shot.x + shot.w / 2, shot.y + shot.h / 2);
        let mons = super::screens::monitors(app);
        let Some(m) = mons
            .iter()
            .find(|m| {
                let (p, s) = (m.position(), m.size());
                cx >= p.x && cx < p.x + s.width as i32 && cy >= p.y && cy < p.y + s.height as i32
            })
            .or(mons.first())
        else {
            return;
        };
        let (mx, my, sf) = (m.position().x as f64, m.position().y as f64, m.scale_factor());
        let Some(win) = ensure(app) else { return };
        let _ = win.set_size(PhysicalSize::new(m.size().width, m.size().height));
        let _ = win.set_position(PhysicalPosition::new(m.position().x, m.position().y));
        // Tout en px logiques, relatifs à l'écran de l'animation.
        let from = [(shot.x as f64 - mx) / sf, (shot.y as f64 - my) / sf, shot.w as f64 / sf, shot.h as f64 / sf];
        let ix = dp.x as f64 + icon[0] * ds;
        let iy = dp.y as f64 + icon[1] * ds;
        let to = [(ix - mx) / sf, (iy - my) / sf, icon[2] * ds / sf, icon[3] * ds / sf];
        let src = shot.path.clone();
        let _ = app.emit_to(label().as_str(), PLAY_EVENT, Play { src, from, to });
        show_no_activate(&win, true);
    });
}

/// Fin de l'animation (appelé par la page).
pub fn done(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| {
        if let Some(w) = super::screens::app().get_webview_window(&label()) {
            show_no_activate(&w, false);
        }
    });
}

fn ensure(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window(&label()) {
        return Some(w);
    }
    let w = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("genie/index.html".into()))
        .additional_browser_args(super::screens::BROWSER_ARGS)
        .title("Sola Génie")
        .inner_size(800.0, 600.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()
        .map_err(|e| crate::config::log(&format!("génie : fenêtre impossible ({e})")))
        .ok()?;
    let _ = w.set_ignore_cursor_events(true);
    Some(w)
}

/// Crée la fenêtre d'avance (cachée) : la première réduction est alors aussi fluide que les suivantes.
pub fn prepare(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| {
        let _ = ensure(super::screens::app());
    });
}

fn show_no_activate(win: &tauri::WebviewWindow, on: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
        };
        if let Ok(h) = win.hwnd() {
            let h = HWND(h.0 as _);
            unsafe {
                let _ = ShowWindow(h, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
                if on {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
    #[cfg(not(windows))]
    let _ = if on { win.show() } else { win.hide() };
}
