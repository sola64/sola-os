//! Mode Boost, pendant une partie seulement, puis tout est remis comme avant :
//! - plan d'alimentation « Performances élevées » (si le PC en a un) ;
//! - minuterie Windows précise (1 ms) ;
//! - priorité « supérieure à la normale » pour le jeu (option ; jamais pour les jeux protégés
//!   par un anti-triche noyau, auxquels on ne touche pas du tout).
//! Rien n'est injecté dans le jeu, aucun fichier du jeu n'est modifié : sans risque pour les anti-triches.

use std::sync::Mutex;

use serde::Serialize;
use tauri::AppHandle;

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct BoostState {
    pub active: bool,
    pub power_plan: bool,
    pub timer: bool,
    pub priority: bool,
    /// Le PC n'a pas de plan « Performances élevées » (fréquent sur les portables récents).
    pub no_high_plan: bool,
}

static STATE: Mutex<Option<(BoostState, Option<windows::core::GUID>)>> = Mutex::new(None);

pub fn state() -> BoostState {
    STATE.lock().unwrap().as_ref().map(|s| s.0.clone()).unwrap_or_default()
}

/// Jeux avec un anti-triche noyau : on ne touche pas à leur processus.
const PROTECTED: [&str; 8] = ["valorant", "league", "riot", "fortnite", "apex", "rainbow", "battlefield", "call of duty"];

/// Plan « Performances élevées » de Windows.
const HIGH: windows::core::GUID = windows::core::GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

pub fn on(app: &AppHandle, opts: &serde_json::Value) {
    let mut st = BoostState { active: true, ..Default::default() };
    let mut previous = None;
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
        let mut cur: *mut windows::core::GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut cur).is_ok() && !cur.is_null() {
            let g = *cur;
            windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(cur as _)));
            if g != HIGH {
                if PowerSetActiveScheme(None, Some(&HIGH)).is_ok() {
                    previous = Some(g);
                    // Noté sur le disque : si Sola OS s'arrête net en pleine partie, il le remet au prochain démarrage.
                    let _ = std::fs::write(restore_file(app), format!("{:032x}", g.to_u128()));
                    st.power_plan = true;
                } else {
                    st.no_high_plan = true;
                }
            } else {
                st.power_plan = true;
            }
        }
        if windows::Win32::Media::timeBeginPeriod(1) == 0 {
            st.timer = true;
        }
    }
    if opts["boostPriority"].as_bool().unwrap_or(false) {
        if let Some(id) = super::tracker::current() {
            if let Some(g) = super::games().into_iter().find(|g| g.id == id) {
                let low = g.name.to_lowercase();
                if !PROTECTED.iter().any(|p| low.contains(p)) && g.store != "riot" {
                    st.priority = raise_priority(&g.dir);
                }
            }
        }
    }
    crate::config::log(&format!(
        "jeux : Boost activé (plan perf. {}, minuterie {}, priorité {})",
        st.power_plan, st.timer, st.priority
    ));
    let _ = app;
    *STATE.lock().unwrap() = Some((st, previous));
}

pub fn off(app: &AppHandle) {
    let _ = std::fs::remove_file(restore_file(app));
    let Some((st, previous)) = STATE.lock().unwrap().take() else { return };
    #[cfg(windows)]
    unsafe {
        if let Some(g) = previous {
            let _ = windows::Win32::System::Power::PowerSetActiveScheme(None, Some(&g));
        }
        if st.timer {
            let _ = windows::Win32::Media::timeEndPeriod(1);
        }
    }
    let _ = st;
    crate::config::log("jeux : Boost terminé, réglages d'origine remis");
}

fn restore_file(app: &AppHandle) -> std::path::PathBuf {
    super::dir(app).join("boost-restore.txt")
}

/// Au démarrage : Sola OS s'était arrêté pendant un Boost ? On remet le plan d'alimentation d'avant.
pub fn recover(app: &AppHandle) {
    let Ok(t) = std::fs::read_to_string(restore_file(app)) else { return };
    let _ = std::fs::remove_file(restore_file(app));
    let Ok(v) = u128::from_str_radix(t.trim(), 16) else { return };
    #[cfg(windows)]
    unsafe {
        let g = windows::core::GUID::from_u128(v);
        let _ = windows::Win32::System::Power::PowerSetActiveScheme(None, Some(&g));
    }
    crate::config::log("jeux : plan d'alimentation d'avant le Boost remis");
}

/// Priorité « supérieure à la normale » pour les processus du jeu.
fn raise_priority(dir: &str) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
        use windows::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SET_INFORMATION,
        };
        let mut done = false;
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                let mut buf = [0u16; 520];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok()
                    && String::from_utf16_lossy(&buf[..len as usize]).to_lowercase().starts_with(dir)
                    {
                    // Droit de changer la priorité demandé seulement pour les processus du jeu.
                    if let Ok(w) = OpenProcess(PROCESS_SET_INFORMATION, false, e.th32ProcessID) {
                        done |= SetPriorityClass(w, ABOVE_NORMAL_PRIORITY_CLASS).is_ok();
                        let _ = CloseHandle(w);
                    }
                }
                let _ = CloseHandle(h);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        done
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        false
    }
}
