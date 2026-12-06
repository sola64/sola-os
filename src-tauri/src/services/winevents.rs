//! Réduction / restauration des fenêtres (toutes applis) : le Dock joue l'effet « génie » vers
//! l'icône de l'appli, et un petit saut quand elle revient. Écoute via SetWinEventHook (hors processus,
//! aucun code injecté dans les autres applis).

use serde::Serialize;

pub const EVENT: &str = "sola://minimize";

#[derive(Serialize, Clone)]
struct Change {
    exe: String,
    minimized: bool,
    /// Instantané pour l'effet génie (réduction seulement).
    shot: Option<crate::modules::genie::Shot>,
    /// Fenêtre concernée, et miniature gardée pour le Dock (fenêtres réduites, à droite du Dock).
    hwnd: String,
    thumb: Option<String>,
}

/// Copie l'instantané de la fenêtre réduite (les fichiers du génie sont réutilisés en alternance).
fn keep_thumb(hwnd: isize, shot: &crate::modules::genie::Shot) -> Option<String> {
    let app = crate::modules::screens::app();
    let dir = crate::config::config_dir(app).join("shots");
    let dst = dir.join(format!("min-{hwnd:x}.bmp"));
    std::fs::copy(&shot.path, &dst).ok()?;
    Some(dst.to_string_lossy().into_owned())
}

pub fn start() {
    #[cfg(windows)]
    std::thread::spawn(win::run);
    crate::modules::genie::prepare(crate::modules::screens::app());
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, GetWindowThreadProcessId, TranslateMessage, EVENT_SYSTEM_MINIMIZEEND,
        EVENT_SYSTEM_MINIMIZESTART, MSG, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    };

    unsafe extern "system" fn cb(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
        if id_object != OBJID_WINDOW.0 || hwnd.0.is_null() {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Some(exe) = crate::services::windows::exe_of_pid(pid) else { return };
        let app = crate::modules::screens::app();
        let minimized = event == EVENT_SYSTEM_MINIMIZESTART;
        // Instantané préparé juste avant (survol du bouton réduire, bouton jaune, Dock) : voir genie.rs.
        let shot = if minimized { crate::modules::genie::take(hwnd.0 as isize) } else { None };
        let thumb = shot.as_ref().and_then(|s| super::keep_thumb(hwnd.0 as isize, s));
        crate::modules::screens::emit_to_module(
            app,
            &crate::modules::window_label("dock"),
            super::EVENT,
            super::Change { exe, minimized, shot, hwnd: (hwnd.0 as isize).to_string(), thumb },
        );
    }

    pub fn run() {
        unsafe {
            let hook = SetWinEventHook(
                EVENT_SYSTEM_MINIMIZESTART,
                EVENT_SYSTEM_MINIMIZEEND,
                None,
                Some(cb),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if hook.is_invalid() {
                crate::config::log("réduction des fenêtres : écoute refusée par Windows");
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
