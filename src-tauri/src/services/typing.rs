//! Compteur de frappes pour Petit nuage (« Tu tapes vite ! »). Seul le NOMBRE de touches enfoncées
//! est compté : aucune touche n'est lue, gardée ou envoyée nulle part.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static COUNT: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

/// Nombre total de touches enfoncées depuis le démarrage de Sola.
pub fn count() -> u64 {
    COUNT.load(Ordering::Relaxed)
}

pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(windows)]
    std::thread::spawn(hook::run);
}

#[cfg(windows)]
mod hook {
    use super::COUNT;
    use std::sync::atomic::Ordering;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, GetMessageW, SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN};

    pub fn run() {
        unsafe {
            let Ok(_h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc_), None, 0) else {
                crate::config::log("Petit nuage : compteur de frappes refusé par Windows");
                return;
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        }
    }

    unsafe extern "system" fn proc_(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && wp.0 as u32 == WM_KEYDOWN {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            if k.flags.0 & LLKHF_INJECTED.0 == 0 {
                COUNT.fetch_add(1, Ordering::Relaxed);
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
