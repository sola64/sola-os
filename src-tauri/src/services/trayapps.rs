//! Applis en arrière-plan dans la barre des menus (comme les icônes à droite de la barre du Mac).
//!
//! Windows ne permet pas de lire les icônes de la zone de notification d'une autre appli. Mais il
//! garde la liste des applis qui y ont déjà mis une icône (HKCU\Control Panel\NotifyIconSettings,
//! avec le chemin de l'exe) : on garde celles qui tournent en ce moment. Clic = ramener l'appli ;
//! son menu clic droit à elle n'est pas accessible (seulement Ouvrir / Forcer à quitter).

use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrayApp {
    pub name: String,
    pub path: String,
    pub icon: Option<String>,
}

#[cfg(windows)]
fn running_paths() -> HashSet<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut out = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                let mut buf = [0u16; 520];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                    out.insert(String::from_utf16_lossy(&buf[..len as usize]).to_lowercase());
                }
                let _ = CloseHandle(h);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

#[cfg(windows)]
pub fn list() -> Vec<TrayApp> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let app = crate::modules::screens::app();
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Control Panel\NotifyIconSettings") else { return Vec::new() };
    let running = running_paths();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for k in root.enum_keys().flatten() {
        let Ok(key) = root.open_subkey(&k) else { continue };
        let Ok(path) = key.get_value::<String, _>("ExecutablePath") else { continue };
        let low = path.to_lowercase();
        // Chemins « {GUID}\… » (dossiers système) : applis de Windows, ignorées.
        if low.starts_with('{') || low.ends_with("sola-os.exe") || low.ends_with("explorer.exe") || !running.contains(&low) || !seen.insert(low) {
            continue;
        }
        let icon = super::windows::app_icon(app, &path);
        out.push(TrayApp { name: super::windows::app_name(app, &path), path, icon });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}
#[cfg(not(windows))]
pub fn list() -> Vec<TrayApp> {
    Vec::new()
}

/// Ramène l'appli devant ; si elle n'a pas de fenêtre (cachée dans la zone de notification), on la
/// relance : la plupart des applis (Discord, Steam…) rouvrent alors leur fenêtre.
pub fn open(path: &str) {
    use tauri::Manager;
    let app = crate::modules::screens::app();
    let low = path.to_lowercase();
    let list = app.state::<super::windows::WindowsService>().list.lock().unwrap().clone();
    if let Some(w) = list.iter().find(|w| w.exe.to_lowercase() == low) {
        super::windows::activate(&w.hwnd);
        return;
    }
    let _ = std::process::Command::new(path).spawn();
}

/// Forcer à quitter (comme sur Mac) : arrête tous les processus de cet exe.
pub fn quit(path: &str) {
    let Some(file) = std::path::Path::new(path).file_name().map(|f| f.to_string_lossy().to_string()) else { return };
    let mut cmd = std::process::Command::new("taskkill");
    cmd.args(["/IM", &file, "/T", "/F"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // pas de fenêtre de console
    }
    let _ = cmd.status();
}
