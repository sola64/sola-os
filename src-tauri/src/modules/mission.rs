//! Mission Control façon macOS : toutes les fenêtres de l'écran, côte à côte, en aperçus EN DIRECT
//! (dessinés par Windows, voir previews.rs). Ouvert par Win+Tab (option) ou un coin actif.
//!
//! Win+Tab est intercepté par un crochet clavier bas niveau ; comme pour Alt+Tab (switcher.rs), une
//! touche neutre est injectée pour que relâcher Win n'ouvre pas le menu Démarrer.

use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub const ID: &str = "mission";
pub const SHOW_EVENT: &str = "mission://show";

static ENABLED: AtomicBool = AtomicBool::new(false);
static HOOKED: AtomicBool = AtomicBool::new(false);
/// Ajout ou suppression d'un bureau en cours : Windows change de bureau un instant, on ne referme pas.
pub static BUSY: AtomicBool = AtomicBool::new(false);
/// Écran de Mission Control (pixels réels : x, y, largeur, hauteur), pour les miniatures des bureaux.
pub static SCREEN: std::sync::Mutex<(i32, i32, i32, i32)> = std::sync::Mutex::new((0, 0, 1920, 1080));

pub fn default_options() -> Value {
    json!({ "winTab": true })
}

fn label() -> String {
    super::window_label(ID)
}

fn win_tab_wanted() -> bool {
    let app = super::screens::app();
    crate::config::get(app).modules.get(ID).and_then(|m| m.options["winTab"].as_bool()).unwrap_or(true)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(&label()).is_none() {
        let win = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("mission/index.html".into()))
            .additional_browser_args(super::screens::BROWSER_ARGS)
            .title("Sola Mission Control")
            .inner_size(800.0, 600.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .build()?;
        super::screens::on_all_desktops(&win);
        let handle = app.clone();
        win.on_window_event(move |e| {
            if let tauri::WindowEvent::Focused(false) = e {
                if BUSY.load(Ordering::SeqCst) {
                    return;
                }
                let _ = handle.emit_to(label().as_str(), "mission://blur", ());
            }
        });
    }
    ENABLED.store(true, Ordering::Relaxed);
    #[cfg(windows)]
    if !HOOKED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(keys::run);
    }
    Ok(())
}

pub fn close(app: &AppHandle, _id: &str) {
    ENABLED.store(false, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window(&label()) {
        let _ = w.destroy();
    }
}

pub fn on_options(_app: &AppHandle) {}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Fenêtre de l'écran visé, avec sa position réelle (px logiques, relatifs à Mission Control).
#[derive(Serialize, Clone)]
pub struct MissionWindow {
    pub hwnd: String,
    pub title: String,
    pub app: String,
    pub icon: Option<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Ouvre (ou referme) Mission Control sur l'écran de la souris. Thread de l'interface.
pub fn toggle(app: &AppHandle) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let Some(win) = app.get_webview_window(&label()) else { return };
    if win.is_visible().unwrap_or(false) {
        let _ = app.emit_to(label().as_str(), "mission://close", ());
        return;
    }
    let mons = super::screens::monitors(app);
    let cursor = win.cursor_position().ok();
    let Some(mon) = mons
        .iter()
        .find(|m| {
            cursor.is_some_and(|c| {
                let (p, s) = (m.position(), m.size());
                c.x >= p.x as f64 && c.x < (p.x + s.width as i32) as f64 && c.y >= p.y as f64 && c.y < (p.y + s.height as i32) as f64
            })
        })
        .or(mons.first())
        .cloned()
    else {
        return;
    };
    *SCREEN.lock().unwrap() = (mon.position().x, mon.position().y, mon.size().width as i32, mon.size().height as i32);
    let list = windows_on(app, &mon);
    let _ = win.set_size(PhysicalSize::new(mon.size().width, mon.size().height));
    let _ = win.set_position(PhysicalPosition::new(mon.position().x, mon.position().y));
    let _ = app.emit_to(label().as_str(), SHOW_EVENT, list);
    let _ = win.show();
    let _ = win.set_focus();
}

pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(&label()) {
        super::previews::set_in(app, label(), Vec::new());
        let _ = w.hide();
    }
}

fn windows_on(app: &AppHandle, mon: &tauri::Monitor) -> Vec<MissionWindow> {
    let sf = mon.scale_factor();
    let (mx, my) = (mon.position().x, mon.position().y);
    let (mw, mh) = (mon.size().width as i32, mon.size().height as i32);
    let mut out = Vec::new();
    for w in crate::services::windows::enumerate() {
        if w.minimized {
            continue;
        }
        let Some((l, t, r, b)) = frame_rect(&w.hwnd) else { continue };
        // Fenêtre (surtout) sur cet écran ?
        let (cx, cy) = ((l + r) / 2, (t + b) / 2);
        if cx < mx || cx >= mx + mw || cy < my || cy >= my + mh || r - l < 40 || b - t < 40 {
            continue;
        }
        let name = crate::services::windows::app_name(app, &w.exe);
        out.push(MissionWindow {
            hwnd: w.hwnd.clone(),
            title: w.title.clone(),
            app: if name.is_empty() { w.title.clone() } else { name },
            icon: crate::services::windows::app_icon(app, &w.exe),
            x: (l - mx) as f64 / sf,
            y: (t - my) as f64 / sf,
            w: (r - l) as f64 / sf,
            h: (b - t) as f64 / sf,
        });
    }
    out
}

/// Rectangle visible d'une fenêtre (sans les bords invisibles), en pixels réels.
fn frame_rect(hwnd: &str) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
        let h = HWND(hwnd.parse::<isize>().ok()? as _);
        let mut r = RECT::default();
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).ok()?;
        Some((r.left, r.top, r.right, r.bottom))
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        None
    }
}

#[cfg(windows)]
mod keys {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, GetAsyncKeyState, KEYEVENTF_KEYUP, VK_LWIN, VK_RWIN, VK_TAB};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
        WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    /// Tab avalé : son relâchement doit l'être aussi.
    static SWALLOWED: AtomicBool = AtomicBool::new(false);

    pub fn run() {
        unsafe {
            let Ok(_h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc_), None, 0) else {
                crate::config::log("mission control : crochet clavier refusé par Windows");
                return;
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        }
    }

    unsafe extern "system" fn proc_(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && super::ENABLED.load(Ordering::Relaxed) {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let up = matches!(wp.0 as u32, WM_KEYUP | WM_SYSKEYUP);
            if k.vkCode as u16 == VK_TAB.0 && !injected {
                if up && SWALLOWED.swap(false, Ordering::Relaxed) {
                    return LRESULT(1);
                }
                let win = GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000 != 0 || GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000 != 0;
                if down && win && super::win_tab_wanted() {
                    SWALLOWED.store(true, Ordering::Relaxed);
                    // Touche neutre : relâcher Win n'ouvrira pas le menu Démarrer.
                    keybd_event(0xE8, 0, Default::default(), 0);
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    let app = crate::modules::screens::app();
                    let _ = app.run_on_main_thread(|| super::toggle(crate::modules::screens::app()));
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
