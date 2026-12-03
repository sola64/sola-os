//! Indicateur de volume façon macOS : un petit panneau en haut à droite (sous la barre des menus),
//! à la place de celui de Windows.
//!
//! - Les touches de volume du clavier sont interceptées par un crochet clavier bas niveau : Sola OS
//!   règle le volume lui-même (16 crans comme sur Mac, Maj+Alt pour des quarts de cran), donc
//!   l'indicateur de Windows n'apparaît plus. Le crochet ne fait que poster une commande au service
//!   volume (Windows coupe les crochets trop lents).
//! - Tout changement de volume (clavier, molette sur l'Island, mélangeur…) affiche le panneau.
//! - Le panneau s'affiche SANS prendre le focus (aucune gêne en jeu), puis se cache après 1,6 s.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const ID: &str = "hud";

const WIN_W: f64 = 320.0;
const WIN_H: f64 = 96.0;
const STEP: f32 = 1.0 / 16.0;

static ENABLED: AtomicBool = AtomicBool::new(false);
static HOOKED: AtomicBool = AtomicBool::new(false);
/// Numéro du dernier affichage : le masquage différé ne cache que s'il n'y en a pas eu d'autre.
static GEN: AtomicU64 = AtomicU64::new(0);

pub fn default_options() -> Value {
    json!({ "interceptKeys": true })
}

fn label() -> String {
    super::window_label(ID)
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(&label()).is_none() {
        let win = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("hud/index.html".into()))
            .additional_browser_args(super::screens::BROWSER_ARGS)
            .title("Sola Indicateur")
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
        win.set_ignore_cursor_events(true)?;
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

fn intercept_keys() -> bool {
    let app = super::screens::app();
    crate::config::get(app)
        .modules
        .get(ID)
        .and_then(|m| m.options["interceptKeys"].as_bool())
        .unwrap_or(true)
}

/// Montre le panneau (appelé par le service volume à chaque changement), puis le cache.
pub fn flash(app: &AppHandle) {
    if !enabled() {
        return;
    }
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.run_on_main_thread(move || {
        let app = super::screens::app();
        let Some(win) = app.get_webview_window(&label()) else { return };
        place(app, &win);
        show_no_activate(&win, true);
    });
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1900));
        if GEN.load(Ordering::SeqCst) == gen {
            let _ = super::screens::app().run_on_main_thread(|| {
                if let Some(win) = super::screens::app().get_webview_window(&label()) {
                    show_no_activate(&win, false);
                }
            });
        }
    });
}

/// En haut à droite de l'écran principal, sous la barre des menus si elle est active.
fn place(app: &AppHandle, win: &tauri::WebviewWindow) {
    let Some(mon) = super::screens::monitors(app).into_iter().next() else { return };
    let sf = mon.scale_factor();
    let menubar = crate::config::get(app).modules.get("menubar").is_some_and(|m| m.enabled);
    let top = if menubar { 28.0 } else { 0.0 };
    let x = mon.position().x + mon.size().width as i32 - (WIN_W * sf).round() as i32;
    let y = mon.position().y + (top * sf).round() as i32;
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

fn show_no_activate(win: &tauri::WebviewWindow, on: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};
        if let Ok(h) = win.hwnd() {
            unsafe {
                let _ = ShowWindow(HWND(h.0 as _), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }
    #[cfg(not(windows))]
    let _ = if on { win.show() } else { win.hide() };
}

// ---------------------------------------------------------------- touches de volume

#[cfg(windows)]
mod keys {
    use super::{enabled, intercept_keys, STEP};
    use crate::services::volume::{self, Command};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU, VK_SHIFT, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
        WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    pub fn run() {
        unsafe {
            let Ok(_h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc_), None, 0) else {
                crate::config::log("indicateur de volume : crochet clavier refusé par Windows");
                return;
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        }
    }

    unsafe extern "system" fn proc_(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && enabled() {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let vk = k.vkCode as u16;
            let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
            let is_volume_key = vk == VK_VOLUME_UP.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_MUTE.0;
            if is_volume_key && !injected && intercept_keys() {
                let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let up = matches!(wp.0 as u32, WM_KEYUP | WM_SYSKEYUP);
                if down {
                    let fine = GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000 != 0
                        && GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000 != 0;
                    let step = if fine { STEP / 4.0 } else { STEP };
                    let app = crate::modules::screens::app();
                    let cmd = if vk == VK_VOLUME_MUTE.0 {
                        Command::ToggleMute
                    } else if vk == VK_VOLUME_UP.0 {
                        Command::Step(step)
                    } else {
                        Command::Step(-step)
                    };
                    volume::send(app, cmd);
                }
                if down || up {
                    return LRESULT(1); // avalée : Windows n'affiche pas son propre indicateur
                }
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
