//! Index du Launcher : applis (même liste que le menu Démarrer, applis du Store comprises) et
//! fichiers de tes dossiers personnels. Construit en arrière-plan au démarrage, rafraîchi toutes
//! les 10 minutes. La recherche floue elle-même se fait dans le front (instantané, rien à envoyer).

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub const EVENT: &str = "sola://search-index";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub name: String,
    /// Identifiant dans shell:AppsFolder (AUMID d'appli du Store, ou chemin).
    pub id: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

#[derive(Default)]
pub struct SearchIndex {
    pub apps: Mutex<Vec<AppEntry>>,
    pub files: Mutex<Vec<FileEntry>>,
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        let apps = list_apps();
        let index_files = crate::config::get(&app)
            .modules
            .get("launcher")
            .and_then(|m| m.options["indexFiles"].as_bool())
            .unwrap_or(true);
        let files = if index_files { list_files() } else { Vec::new() };
        {
            let idx = app.state::<SearchIndex>();
            *idx.apps.lock().unwrap() = apps;
            *idx.files.lock().unwrap() = files;
        }
        let _ = app.emit(EVENT, ());
        std::thread::sleep(Duration::from_secs(600));
    });
}

/// Éléments inutiles dans une recherche d'applis (désinstalleurs, documentation…).
fn is_noise(name: &str) -> bool {
    let l = name.to_lowercase();
    ["désinstaller", "uninstall", "lisez-moi", "readme", "license", "licence", "help", "aide en ligne", "release notes"]
        .iter()
        .any(|w| l.contains(w))
}

#[cfg(windows)]
fn list_apps() -> Vec<AppEntry> {
    use windows::core::w;
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY,
        SIGDN_PARENTRELATIVEPARSING,
    };
    // Thread dédié en mode « STA » (exigence du shell).
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut out = Vec::new();
        let r = (|| -> windows::core::Result<()> {
            let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut batch: [Option<IShellItem>; 32] = Default::default();
                let mut n = 0u32;
                if items.Next(&mut batch, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                for it in batch.iter().take(n as usize).flatten() {
                    let (Ok(name), Ok(id)) = (it.GetDisplayName(SIGDN_NORMALDISPLAY), it.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) else {
                        continue;
                    };
                    let (ns, is) = (name.to_string().unwrap_or_default(), id.to_string().unwrap_or_default());
                    CoTaskMemFree(Some(name.0 as *const _));
                    CoTaskMemFree(Some(id.0 as *const _));
                    if ns.is_empty() || is.is_empty() || is_noise(&ns) || is.to_lowercase().starts_with("http") {
                        continue;
                    }
                    out.push(AppEntry { name: ns, id: is });
                }
            }
            Ok(())
        })();
        if let Err(e) = r {
            crate::config::log(&format!("launcher : liste des applis impossible : {e}"));
        }
        CoUninitialize();
        out.sort_by_key(|a| a.name.to_lowercase());
        out.dedup_by(|a, b| a.name == b.name && a.id == b.id);
        out
    })
    .join()
    .unwrap_or_default()
}

#[cfg(not(windows))]
fn list_apps() -> Vec<AppEntry> {
    Vec::new()
}

/// Dossiers personnels indexés (profondeur limitée, sans dossiers cachés / techniques).
fn list_files() -> Vec<FileEntry> {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let roots = ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music", "OneDrive\\Bureau", "OneDrive\\Documents"];
    let mut out = Vec::new();
    for r in roots {
        let p = Path::new(&home).join(r);
        if p.is_dir() {
            walk(&p, 0, &mut out);
        }
        if out.len() > 30_000 {
            break;
        }
    }
    out
}

fn walk(dir: &PathBuf, depth: usize, out: &mut Vec<FileEntry>) {
    if depth > 4 || out.len() > 30_000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with('~') || name.eq_ignore_ascii_case("node_modules") || name.eq_ignore_ascii_case("target") || name == "desktop.ini" {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let path = e.path();
        out.push(FileEntry { name: name.clone(), path: path.to_string_lossy().to_string(), is_dir: ft.is_dir() });
        if ft.is_dir() {
            walk(&path, depth + 1, out);
        }
    }
}

/// Lance une appli de shell:AppsFolder.
pub fn launch_app(id: &str) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(format!("shell:AppsFolder\\{id}"))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Ouvre un fichier / dossier / lien / page de paramètres (ms-settings:) avec le shell.
pub fn open(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        if r.0 as isize > 32 { Ok(()) } else { Err(format!("Impossible d'ouvrir {target}")) }
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("Windows uniquement".into())
    }
}

/// « > commande » : lancée dans une nouvelle fenêtre PowerShell (qui reste ouverte).
pub fn run_command(cmd: &str) -> Result<(), String> {
    std::process::Command::new("cmd")
        .args(["/c", "start", "powershell", "-NoExit", "-Command", cmd])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
