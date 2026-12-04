//! Ranger les fenêtres façon macOS : laisser la souris sur le bouton « agrandir » d'une fenêtre
//! ouvre un petit menu (gauche, droite, haut, bas, remplir, centrer).
//!
//! Détection hors processus et sans rien injecter : toutes les 100 ms, on demande à la fenêtre
//! sous la souris ce qui se trouve sous le pointeur (WM_NCHITTEST, réponse attendue 50 ms max) ;
//! « HTMAXBUTTON » = bouton agrandir. Le menu s'affiche sans prendre le focus.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const ID: &str = "snap";

const WIN_W: f64 = 236.0;
const WIN_H: f64 = 150.0;

static ENABLED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Fenêtre visée par le menu.
static TARGET: AtomicIsize = AtomicIsize::new(0);

pub fn default_options() -> Value {
    json!({})
}

fn label() -> String {
    super::window_label(ID)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(&label()).is_none() {
        let win = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("snap/index.html".into()))
            .additional_browser_args(super::screens::BROWSER_ARGS)
            .title("Sola Rangement")
            .inner_size(WIN_W, WIN_H)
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
            .build()?;
        let _ = win;
    }
    ENABLED.store(true, Ordering::Relaxed);
    #[cfg(windows)]
    if !STARTED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(win::watch);
    }
    Ok(())
}

pub fn close(app: &AppHandle, _id: &str) {
    ENABLED.store(false, Ordering::Relaxed);
    SHOWN.store(false, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window(&label()) {
        let _ = w.destroy();
    }
}

pub fn on_options(_app: &AppHandle) {}

fn show_at(x: i32, y: i32) {
    let _ = super::screens::app().run_on_main_thread(move || {
        let app = super::screens::app();
        let Some(w) = app.get_webview_window(&label()) else { return };
        let sf = w.scale_factor().unwrap_or(1.0);
        let px = x - (WIN_W * sf / 2.0) as i32;
        let _ = w.set_position(PhysicalPosition::new(px, y));
        set_visible(&w, true);
    });
}

pub fn hide() {
    SHOWN.store(false, Ordering::Relaxed);
    let _ = super::screens::app().run_on_main_thread(|| {
        if let Some(w) = super::screens::app().get_webview_window(&label()) {
            set_visible(&w, false);
        }
    });
}

fn set_visible(w: &tauri::WebviewWindow, on: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};
        if let Ok(h) = w.hwnd() {
            unsafe {
                let _ = ShowWindow(HWND(h.0 as _), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }
    #[cfg(not(windows))]
    let _ = if on { w.show() } else { w.hide() };
}

/// Action choisie dans le menu (commande `snap_apply`).
pub fn apply(action: &str) {
    let h = TARGET.load(Ordering::Relaxed);
    hide();
    #[cfg(windows)]
    win::apply(h, action);
    #[cfg(not(windows))]
    let _ = (h, action);
}

#[cfg(windows)]
mod win {
    use super::{show_at, ENABLED, SHOWN, TARGET};
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetCursorPos, GetWindowRect, GetWindowThreadProcessId, IsZoomed, SendMessageTimeoutW, SetForegroundWindow,
        SetWindowPos, ShowWindow, WindowFromPoint, GA_ROOT, HTMAXBUTTON, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOZORDER,
        HTMINBUTTON, SW_MAXIMIZE, SW_RESTORE, WM_NCHITTEST,
    };

    fn menu_rect() -> Option<(i32, i32, i32, i32)> {
        let app = crate::modules::screens::app();
        let w = tauri::Manager::get_webview_window(app, &super::label())?;
        let p = w.outer_position().ok()?;
        let s = w.outer_size().ok()?;
        Some((p.x, p.y, p.x + s.width as i32, p.y + s.height as i32))
    }

    pub fn watch() {
        let own = std::process::id();
        let mut dwell = 0u32;
        let mut outside_since: Option<Instant> = None;
        let mut anchor = (0, 0);
        loop {
            std::thread::sleep(Duration::from_millis(100));
            if !ENABLED.load(Ordering::Relaxed) {
                continue;
            }
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_err() {
                continue;
            }
            if SHOWN.load(Ordering::Relaxed) {
                // Menu ouvert : il reste tant que la souris est dessus ou près du bouton.
                let in_menu = menu_rect().is_some_and(|(l, t, r, b)| pt.x >= l - 6 && pt.x <= r + 6 && pt.y >= t - 24 && pt.y <= b + 6);
                let near_button = (pt.x - anchor.0).abs() < 40 && (pt.y - anchor.1).abs() < 30;
                if in_menu || near_button {
                    outside_since = None;
                } else if outside_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(350) {
                    outside_since = None;
                    super::hide();
                }
                continue;
            }
            let root = unsafe { GetAncestor(WindowFromPoint(pt), GA_ROOT) };
            if root.0.is_null() {
                dwell = 0;
                continue;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(root, Some(&mut pid)) };
            if pid == own {
                dwell = 0;
                continue;
            }
            let lp = LPARAM(((pt.y as u16 as isize) << 16) | (pt.x as u16 as isize));
            let mut res = 0usize;
            let ok = unsafe { SendMessageTimeoutW(root, WM_NCHITTEST, WPARAM(0), lp, SMTO_ABORTIFHUNG, 50, Some(&mut res)) };
            // Souris sur le bouton réduire : instantané pour l'effet génie (la fenêtre est encore là).
            if ok.0 != 0 && res as u32 == HTMINBUTTON {
                crate::modules::genie::presnap(root.0 as isize);
            }
            if ok.0 != 0 && res as u32 == HTMAXBUTTON {
                dwell += 1;
                // ~0,5 s sur le bouton : on ouvre le menu juste dessous.
                if dwell == 5 {
                    TARGET.store(root.0 as isize, Ordering::Relaxed);
                    SHOWN.store(true, Ordering::Relaxed);
                    anchor = (pt.x, pt.y);
                    show_at(pt.x, pt.y + 18);
                }
            } else {
                dwell = 0;
            }
        }
    }

    pub fn apply(h: isize, action: &str) {
        if h == 0 {
            return;
        }
        let hwnd = HWND(h as _);
        unsafe {
            if action == "fill" {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                let _ = SetForegroundWindow(hwnd);
                return;
            }
            if IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
                return;
            }
            let w = mi.rcWork;
            let (ww, wh) = (w.right - w.left, w.bottom - w.top);
            let (x, y, cw, ch) = match action {
                "left" => (w.left, w.top, ww / 2, wh),
                "right" => (w.left + ww / 2, w.top, ww - ww / 2, wh),
                "top" => (w.left, w.top, ww, wh / 2),
                "bottom" => (w.left, w.top + wh / 2, ww, wh - wh / 2),
                "center" => {
                    let (cw, ch) = (ww * 7 / 10, wh * 8 / 10);
                    (w.left + (ww - cw) / 2, w.top + (wh - ch) / 2, cw, ch)
                }
                _ => return,
            };
            // Les fenêtres Windows ont des bords invisibles (ombres) : on les compense pour que
            // le bord visible tombe pile au bon endroit.
            let mut outer = RECT::default();
            let mut frame = RECT::default();
            let (mut dl, mut dt, mut dr, mut db) = (0, 0, 0, 0);
            if GetWindowRect(hwnd, &mut outer).is_ok()
                && DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut frame as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_ok()
            {
                dl = frame.left - outer.left;
                dt = frame.top - outer.top;
                dr = outer.right - frame.right;
                db = outer.bottom - frame.bottom;
            }
            let _ = SetWindowPos(hwnd, None, x - dl, y - dt, cw + dl + dr, ch + dt + db, SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}
