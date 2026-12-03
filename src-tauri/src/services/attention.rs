//! « Badges » du Dock : une appli qui réclame ton attention (message Discord / Teams, téléchargement
//! fini…) fait clignoter son bouton dans la barre des tâches Windows (FlashWindowEx). On capte ce
//! même signal via les messages du shell (RegisterShellHookWindow) : le Dock affiche un badge et
//! fait rebondir l'icône, comme sur Mac. Le badge disparaît quand la fenêtre est activée.

use serde::Serialize;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager};

pub const EVENT: &str = "sola://attention";

#[derive(Default)]
pub struct AttentionService {
    pub flashing: Mutex<HashSet<String>>,
}

#[derive(Serialize, Clone)]
struct Change {
    hwnd: String,
    on: bool,
}

static APP: OnceLock<AppHandle> = OnceLock::new();

fn set(hwnd: isize, on: bool) {
    let Some(app) = APP.get() else { return };
    let key = hwnd.to_string();
    let changed = {
        let svc = app.state::<AttentionService>();
        let mut f = svc.flashing.lock().unwrap();
        if on { f.insert(key.clone()) } else { f.remove(&key) }
    };
    if changed {
        let _ = app.emit(EVENT, Change { hwnd: key, on });
    }
}

pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone());
    #[cfg(windows)]
    std::thread::spawn(win::run);
}

#[cfg(windows)]
mod win {
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, RegisterShellHookWindow,
        RegisterWindowMessageW, TranslateMessage, MSG, WINDOW_EX_STYLE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    static SHELLHOOK: AtomicU32 = AtomicU32::new(0);

    const HSHELL_WINDOWACTIVATED: usize = 4;
    const HSHELL_RUDEAPPACTIVATED: usize = 0x8004;
    const HSHELL_FLASH: usize = 0x8006;
    const HSHELL_WINDOWDESTROYED: usize = 2;

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg != 0 && msg == SHELLHOOK.load(Ordering::Relaxed) {
            let target = lp.0;
            match wp.0 {
                HSHELL_FLASH => super::set(target, true),
                HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED | HSHELL_WINDOWDESTROYED => super::set(target, false),
                _ => {}
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }

    pub fn run() {
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else { return };
            let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("SolaShellHook"), ..Default::default() };
            RegisterClassW(&class);
            // Fenêtre invisible (jamais affichée) : les messages du shell sont envoyés aux fenêtres de premier niveau.
            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0),
                w!("SolaShellHook"),
                w!("Sola shell hook"),
                WS_POPUP,
                0, 0, 0, 0,
                None,
                None,
                Some(module.into()),
                None,
            ) else {
                crate::config::log("badges : fenêtre de messages impossible");
                return;
            };
            SHELLHOOK.store(RegisterWindowMessageW(w!("SHELLHOOK")), Ordering::Relaxed);
            if !RegisterShellHookWindow(hwnd).as_bool() {
                crate::config::log("badges : abonnement aux messages du shell refusé");
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
