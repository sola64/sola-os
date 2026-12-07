//! Boutons façon Mac (rouge, jaune, vert) sur les fenêtres classiques.
//!
//! Une toute petite fenêtre de Sola se pose exactement sur les boutons réduire / agrandir / fermer de
//! la fenêtre active (position donnée par Windows : DWMWA_CAPTION_BUTTON_BOUNDS), avec la couleur de
//! sa barre de titre. Un clic envoie l'ordre à la fenêtre (WM_SYSCOMMAND) ; la petite fenêtre ne prend
//! jamais le focus. Elle s'écarte pendant qu'on déplace la fenêtre.
//!
//! Aussi sur les applis qui dessinent leurs boutons (navigateurs, Electron…) quand elles disent où ils
//! sont (WM_NCHITTEST) ; les autres gardent les leurs. Jamais en plein écran.

use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const ID: &str = "lights";
pub const SHOW_EVENT: &str = "lights://show";

static ENABLED: AtomicBool = AtomicBool::new(false);
static HOOKED: AtomicBool = AtomicBool::new(false);
/// Fenêtre qui porte les boutons en ce moment (0 = aucune).
static TARGET: AtomicIsize = AtomicIsize::new(0);
/// HWND de notre petite fenêtre (pour la placer depuis le fil des évènements, sans détour).
static OVERLAY: AtomicIsize = AtomicIsize::new(0);
static MOVING: AtomicBool = AtomicBool::new(false);

/// Dernier état envoyé à la page (elle le redemande en se chargeant : le premier envoi peut la précéder).
static LAST: std::sync::Mutex<Option<Show>> = std::sync::Mutex::new(None);

fn remember(s: Show) -> Show {
    *LAST.lock().unwrap() = Some(s.clone());
    s
}

pub fn last() -> Option<Show> {
    LAST.lock().unwrap().clone()
}

#[derive(Serialize, Clone)]
pub struct Show {
    bg: String,
    maximized: bool,
}

pub fn default_options() -> Value {
    json!({})
}

fn label() -> String {
    super::window_label(ID)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(&label()).is_none() {
        let win = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("lights/index.html".into()))
            .additional_browser_args(super::screens::BROWSER_ARGS)
            .title("Sola Boutons")
            .inner_size(140.0, 30.0)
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
        #[cfg(windows)]
        if let Ok(h) = win.hwnd() {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE};
            let h = HWND(h.0 as _);
            unsafe {
                // Un clic sur les boutons ne doit jamais voler le focus à la fenêtre de l'appli.
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize);
            }
            OVERLAY.store(h.0 as isize, Ordering::SeqCst);
        }
    }
    ENABLED.store(true, Ordering::SeqCst);
    #[cfg(windows)]
    if !HOOKED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(hook::run);
    }
    Ok(())
}

pub fn close(app: &AppHandle, _id: &str) {
    ENABLED.store(false, Ordering::SeqCst);
    TARGET.store(0, Ordering::SeqCst);
    OVERLAY.store(0, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window(&label()) {
        let _ = w.destroy();
    }
}

pub fn on_options(_app: &AppHandle) {}

/// Clic sur un bouton : "close", "min" ou "max".
pub fn action(kind: &str) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{IsZoomed, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, WM_SYSCOMMAND};
        let t = TARGET.load(Ordering::SeqCst);
        if t == 0 {
            return;
        }
        let h = HWND(t as _);
        if kind == "min" {
            crate::modules::genie::presnap(t);
        }
        let cmd = match kind {
            "close" => SC_CLOSE,
            "min" => SC_MINIMIZE,
            _ if IsZoomed(h).as_bool() => SC_RESTORE,
            _ => SC_MAXIMIZE,
        };
        let _ = PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
    }
    #[cfg(not(windows))]
    let _ = kind;
}

#[cfg(windows)]
mod hook {
    use super::*;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_CLOAKED};
    use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn own_process(h: HWND) -> bool {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        pid == std::process::id()
    }

    fn class_of(h: HWND) -> String {
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(h, &mut buf) }.max(0) as usize;
        String::from_utf16_lossy(&buf[..n])
    }

    /// Rectangle des boutons à l'écran (pixels réels), si la fenêtre s'y prête.
    fn buttons(h: HWND) -> Option<RECT> {
        unsafe {
            if h.0.is_null() || own_process(h) || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return None;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            if cloaked != 0 || crate::modules::hotcorners::fullscreen_app() {
                return None;
            }
            let style = GetWindowLongW(h, GWL_STYLE) as u32;
            if style & WS_SYSMENU.0 == 0 {
                return None;
            }
            let class = class_of(h);
            // Ces applis dessinent elles-mêmes leurs boutons (navigateurs, Electron…) : on les trouve
            // en demandant à la fenêtre ce qu'il y a sous chaque point (comme Windows pour les
            // dispositions d'ancrage). Celles qui ne répondent pas gardent leurs boutons.
            const OWN_BUTTONS: [&str; 5] = ["Chrome_WidgetWin", "MozillaWindowClass", "Tauri Window", "SunAwtFrame", "Qt5"];
            if OWN_BUTTONS.iter().any(|c| class.starts_with(c)) {
                return drawn_buttons(h);
            }
            if style & WS_CAPTION.0 != WS_CAPTION.0 {
                return None;
            }
            let mut b = RECT::default();
            DwmGetWindowAttribute(h, DWMWA_CAPTION_BUTTON_BOUNDS, &mut b as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).ok()?;
            let (bw, bh) = (b.right - b.left, b.bottom - b.top);
            // Trois boutons standards : environ 3 × 46 px sur 30 px (à 100 %).
            if bw < 90 || bh < 18 || bw > 600 {
                return None;
            }
            let mut w = RECT::default();
            GetWindowRect(h, &mut w).ok()?;
            Some(RECT { left: w.left + b.left, top: w.top + b.top, right: w.left + b.right, bottom: w.top + b.bottom })
        }
    }

    /// Boutons dessinés par l'appli : on part du coin en haut à droite de la fenêtre visible et on
    /// demande à l'appli (WM_NCHITTEST) où s'arrêtent « Fermer », puis « Réduire ».
    fn drawn_buttons(h: HWND) -> Option<RECT> {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS;
        const HTMINBUTTON: usize = 8;
        const HTMAXBUTTON: usize = 9;
        const HTCLOSE: usize = 20;
        let mut f = RECT::default();
        unsafe {
            DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut f as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).ok()?;
        }
        let hit = |x: i32, y: i32| -> usize {
            let lp = ((y as u16 as u32) << 16 | (x as u16 as u32)) as isize;
            let mut res = 0usize;
            let ok = unsafe { SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), LPARAM(lp), SMTO_ABORTIFHUNG, 40, Some(&mut res)) };
            if ok.0 == 0 {
                0
            } else {
                res
            }
        };
        let x = f.right - 6;
        let y0 = f.top + 4;
        if hit(x, y0) != HTCLOSE {
            return None;
        }
        // Bas des boutons.
        let mut bottom = y0;
        while bottom < f.top + 90 && hit(x, bottom + 1) == HTCLOSE {
            bottom += 1;
        }
        bottom += 1;
        // Bord gauche de « Réduire ».
        let ym = (f.top + bottom) / 2;
        let mut left = x;
        while left > f.right - 420 && matches!(hit(left - 2, ym), HTCLOSE | HTMAXBUTTON | HTMINBUTTON) {
            left -= 2;
        }
        let (w, hgt) = (f.right - left, bottom - f.top);
        if w < 90 || hgt < 18 {
            return None;
        }
        Some(RECT { left, top: f.top, right: f.right, bottom })
    }

    /// Couleur de la barre de titre : le pixel juste à gauche des boutons.
    fn caption_color(r: &RECT) -> String {
        let y = (r.top + r.bottom) / 2;
        crate::modules::glass::capture_rgba(r.left - 6, y, 1, 1)
            .filter(|p| p.len() >= 3)
            .map(|p| format!("rgb({},{},{})", p[0], p[1], p[2]))
            .unwrap_or_else(|| "transparent".into())
    }

    fn hide() {
        let o = OVERLAY.load(Ordering::SeqCst);
        if o != 0 {
            unsafe {
                let _ = ShowWindow(HWND(o as _), SW_HIDE);
            }
        }
    }

    /// Place les boutons sur la fenêtre active (ou les cache).
    fn place() {
        if !ENABLED.load(Ordering::SeqCst) || MOVING.load(Ordering::SeqCst) {
            return hide();
        }
        let o = OVERLAY.load(Ordering::SeqCst);
        if o == 0 {
            return;
        }
        let fg = unsafe { GetForegroundWindow() };
        if own_process(fg) {
            return; // clic sur la barre des menus, le Dock… : on ne bouge rien
        }
        let Some(r) = buttons(fg) else {
            TARGET.store(0, Ordering::SeqCst);
            return hide();
        };
        let first = TARGET.swap(fg.0 as isize, Ordering::SeqCst) != fg.0 as isize;
        let bg = caption_color(&r);
        if first {
            // La barre de titre prend sa couleur « active » un peu après le changement de fenêtre :
            // on reprend la couleur deux fois, quand elle est stable.
            let target = fg.0 as isize;
            std::thread::spawn(move || {
                for ms in [180, 600] {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                    if TARGET.load(Ordering::SeqCst) != target || MOVING.load(Ordering::SeqCst) {
                        return;
                    }
                    let h = HWND(target as _);
                    if let Some(r) = buttons(h) {
                        let maximized = unsafe { IsZoomed(h).as_bool() };
                        let _ = crate::modules::screens::app().emit_to(label().as_str(), SHOW_EVENT, remember(Show { bg: caption_color(&r), maximized }));
                    }
                }
            });
        }
        let maximized = unsafe { IsZoomed(fg).as_bool() };
        let app = crate::modules::screens::app();
        let _ = app.emit_to(label().as_str(), SHOW_EVENT, remember(Show { bg, maximized }));
        unsafe {
            let _ = SetWindowPos(
                HWND(o as _),
                Some(HWND_TOPMOST),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | if first { SET_WINDOW_POS_FLAGS(0) } else { SWP_ASYNCWINDOWPOS },
            );
        }
    }

    unsafe extern "system" fn cb(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
        if id_object != OBJID_WINDOW.0 {
            return;
        }
        match event {
            EVENT_SYSTEM_MOVESIZESTART => {
                MOVING.store(true, Ordering::SeqCst);
                hide();
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                MOVING.store(false, Ordering::SeqCst);
                place();
            }
            EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE => {
                // Seulement la fenêtre suivie (agrandie, restaurée, rangée, fermée…), pas pendant un
                // glisser : ces évènements arrivent aussi pour chaque bulle d'aide du système.
                if hwnd.0 as isize == TARGET.load(Ordering::SeqCst) && !MOVING.load(Ordering::SeqCst) {
                    place();
                }
            }
            EVENT_OBJECT_SHOW => {}
            _ => place(),
        }
    }

    pub fn run() {
        unsafe {
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            for (a, b) in [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            ] {
                let h = SetWinEventHook(a, b, None, Some(cb), 0, 0, flags);
                if h.is_invalid() {
                    crate::config::log("boutons façon Mac : écoute refusée par Windows");
                }
            }
            place();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
