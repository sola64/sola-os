//! Favoris : applis et jeux lancés d'un clic depuis l'Island (portage de MainWindow.Launcher.cs).
//!
//! - Ajout : sélecteur de fichiers Windows (réglages) ou dépôt d'un .exe / .lnk / .url sur
//!   l'Island quand l'onglet Favoris est ouvert.
//! - Icône : extraite comme dans l'Explorateur (IShellItemImageFactory, 96 px, nette), mise en
//!   cache en PNG dans le dossier de Sola. Servira aussi au futur Dock.
//! - Lancement : ShellExecute (exe, raccourcis, liens steam://…).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

use crate::config;
use crate::services::music::now_ms;

pub const EVENT: &str = "sola://favorites";
const MAX: usize = 40;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// Exe visé (cible d'un raccourci .lnk, ou le chemin lui-même) : relie le favori à ses fenêtres
    /// ouvertes dans le Dock.
    #[serde(default)]
    pub target: Option<String>,
}

#[derive(Default)]
pub struct FavoritesService {
    pub items: Mutex<Vec<Favorite>>,
}

fn file(app: &AppHandle) -> PathBuf {
    config::config_dir(app).join("favorites.json")
}

fn icons_dir(app: &AppHandle) -> PathBuf {
    config::config_dir(app).join("icons")
}

fn save_and_emit(app: &AppHandle) {
    let items = app.state::<FavoritesService>().items.lock().unwrap().clone();
    if let Ok(json) = serde_json::to_string_pretty(&items) {
        let _ = std::fs::write(file(app), json);
    }
    let _ = app.emit(EVENT, items);
}

pub fn start(app: &AppHandle) {
    let _ = std::fs::create_dir_all(icons_dir(app));
    let mut items: Vec<Favorite> = std::fs::read_to_string(file(app))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    // Anciens favoris sans cible : on la calcule une fois.
    let mut changed = false;
    for f in items.iter_mut().filter(|f| f.target.is_none()) {
        f.target = resolve_target(Path::new(&f.path));
        changed |= f.target.is_some();
    }
    *app.state::<FavoritesService>().items.lock().unwrap() = items;
    if changed {
        save_and_emit(app);
    }
}

/// Exe visé : cible d'un .lnk, sinon le chemin lui-même s'il s'agit d'un .exe.
pub fn resolve_target(path: &Path) -> Option<String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "exe" => Some(path.to_string_lossy().to_string()),
        "lnk" => lnk_target(path).filter(|t| t.to_lowercase().ends_with(".exe")),
        _ => None,
    }
}

/// Ajoute un exe / raccourci précis (ex. « Épingler au Dock » depuis une appli ouverte).
pub fn add_path(app: &AppHandle, path: &str) -> usize {
    add(app, &[PathBuf::from(path)])
}

/// Retire le favori qui pointe sur cet exe (chemin ou cible).
pub fn remove_path(app: &AppHandle, exe: &str) {
    let id = app.state::<FavoritesService>().items.lock().unwrap().iter().find(|f| {
        f.path.eq_ignore_ascii_case(exe) || f.target.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(exe))
    }).map(|f| f.id.clone());
    if let Some(id) = id {
        remove(app, &id);
    }
}

/// « Steam.lnk » → « Steam ».
fn display_name(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| path.display().to_string())
}

pub fn add(app: &AppHandle, paths: &[PathBuf]) -> usize {
    let mut added = Vec::new();
    for p in paths {
        if !p.exists() {
            continue;
        }
        let path = p.to_string_lossy().to_string();
        let exists = app.state::<FavoritesService>().items.lock().unwrap().iter().any(|f| f.path.eq_ignore_ascii_case(&path));
        if exists {
            continue;
        }
        let id = format!("f{}{}", now_ms() as u64, added.len());
        let icon_path = icons_dir(app).join(format!("{id}.png"));
        let icon = extract_icon(p, 96)
            .and_then(|png| std::fs::write(&icon_path, png).ok())
            .map(|_| icon_path.to_string_lossy().to_string());
        let target = resolve_target(p);
        added.push(Favorite { id, name: display_name(p), path, icon, target });
    }
    let n = added.len();
    if n > 0 {
        {
            let svc = app.state::<FavoritesService>();
            let mut items = svc.items.lock().unwrap();
            items.extend(added);
            items.truncate(MAX);
        }
        save_and_emit(app);
    }
    n
}

pub fn remove(app: &AppHandle, id: &str) {
    {
        let svc = app.state::<FavoritesService>();
        let mut items = svc.items.lock().unwrap();
        if let Some(pos) = items.iter().position(|f| f.id == id) {
            let f = items.remove(pos);
            if let Some(i) = f.icon {
                let _ = std::fs::remove_file(i);
            }
        }
    }
    save_and_emit(app);
}

/// Nouvel ordre (glisser-déposer dans le Dock) : les ids donnés d'abord, dans cet ordre.
pub fn reorder(app: &AppHandle, ids: &[String]) {
    {
        let svc = app.state::<FavoritesService>();
        let mut items = svc.items.lock().unwrap();
        let mut ordered: Vec<Favorite> = ids.iter().filter_map(|id| items.iter().find(|f| &f.id == id).cloned()).collect();
        for f in items.iter() {
            if !ids.contains(&f.id) {
                ordered.push(f.clone());
            }
        }
        *items = ordered;
    }
    save_and_emit(app);
}

/// Déplace d'un cran (delta = -1 vers la gauche, +1 vers la droite).
pub fn move_by(app: &AppHandle, id: &str, delta: i32) {
    {
        let svc = app.state::<FavoritesService>();
        let mut items = svc.items.lock().unwrap();
        if let Some(pos) = items.iter().position(|f| f.id == id) {
            let to = (pos as i32 + delta).clamp(0, items.len() as i32 - 1) as usize;
            let f = items.remove(pos);
            items.insert(to, f);
        }
    }
    save_and_emit(app);
}

pub fn rename(app: &AppHandle, id: &str, name: &str) {
    if let Some(f) = app.state::<FavoritesService>().items.lock().unwrap().iter_mut().find(|f| f.id == id) {
        let n = name.trim();
        if !n.is_empty() {
            f.name = n.chars().take(40).collect();
        }
    }
    save_and_emit(app);
}

pub fn path_of(app: &AppHandle, id: &str) -> Option<String> {
    app.state::<FavoritesService>().items.lock().unwrap().iter().find(|f| f.id == id).map(|f| f.path.clone())
}

// ---------------------------------------------------------------- Windows

/// Lance avec le shell Windows (comme un double-clic).
#[cfg(windows)]
pub fn launch(path: &str) -> Result<(), String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let p = Path::new(path);
    let dir = p.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
    let (file, dir) = (HSTRING::from(path), HSTRING::from(dir));
    let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &file, PCWSTR::null(), &dir, SW_SHOWNORMAL) };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("Impossible de lancer {}", display_name(p)))
    }
}

#[cfg(not(windows))]
pub fn launch(_: &str) -> Result<(), String> {
    Err("Windows uniquement".into())
}

/// Icône d'un fichier en PNG (taille demandée), comme l'affiche l'Explorateur.
/// Exécutée dans un thread « STA » dédié (exigence COM du shell).
#[cfg(windows)]
pub fn extract_icon(path: &Path, size: i32) -> Option<Vec<u8>> {
    extract_image(path, size, true)
}

/// Comme extract_icon, mais une vraie vignette quand Windows en a une (photos, vidéos, PDF…).
#[cfg(windows)]
pub fn extract_thumbnail(path: &Path, size: i32) -> Option<Vec<u8>> {
    extract_image(path, size, false)
}

#[cfg(windows)]
fn extract_image(path: &Path, size: i32, icon_only: bool) -> Option<Vec<u8>> {
    let path = path.to_path_buf();
    std::thread::spawn(move || unsafe {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::SIZE;
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
            BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
        };
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY};

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Option<Vec<u8>> {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
            let hbm = factory.GetImage(SIZE { cx: size, cy: size }, if icon_only { SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK } else { SIIGBF_BIGGERSIZEOK }).ok()?;
            let mut bm = BITMAP::default();
            GetObjectW(HGDIOBJ(hbm.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
            let (w, h) = (bm.bmWidth, bm.bmHeight);
            if w <= 0 || h <= 0 {
                let _ = DeleteObject(HGDIOBJ(hbm.0));
                return None;
            }
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // de haut en bas
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            let dc = CreateCompatibleDC(None);
            let lines = GetDIBits(dc, hbm, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(HGDIOBJ(hbm.0));
            if lines == 0 {
                return None;
            }
            // BGRA prémultiplié → RGBA.
            let any_alpha = bgra.chunks(4).any(|p| p[3] != 0);
            let mut rgba = vec![0u8; bgra.len()];
            for (s, d) in bgra.chunks(4).zip(rgba.chunks_mut(4)) {
                let a = if any_alpha { s[3] } else { 255 };
                let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8 };
                d[0] = un(s[2]);
                d[1] = un(s[1]);
                d[2] = un(s[0]);
                d[3] = a;
            }
            super::clipboard::encode_png(w as u32, h as u32, &rgba)
        })();
        CoUninitialize();
        result
    })
    .join()
    .ok()
    .flatten()
}

#[cfg(not(windows))]
pub fn extract_icon(_: &Path, _: i32) -> Option<Vec<u8>> {
    None
}

/// Cible d'un raccourci .lnk (thread « STA » dédié, exigence COM du shell).
#[cfg(windows)]
fn lnk_target(path: &Path) -> Option<String> {
    let path = path.to_path_buf();
    std::thread::spawn(move || unsafe {
        use windows::core::{Interface, HSTRING};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let r = (|| -> windows::core::Result<String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?.Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
            let mut buf = [0u16; 1024];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Ok(String::from_utf16_lossy(&buf[..len]))
        })();
        CoUninitialize();
        r.ok().filter(|s| !s.is_empty())
    })
    .join()
    .ok()
    .flatten()
}

#[cfg(not(windows))]
fn lnk_target(_: &Path) -> Option<String> {
    None
}

/// Sélecteur Windows générique : un fichier (filtre « Nom|*.png;*.jpg ») ou un dossier. Vide si annulé.
#[cfg(windows)]
pub fn pick(title: &str, filter: Option<(&str, &str)>, folder: bool) -> Option<PathBuf> {
    let (title, filter) = (title.to_string(), filter.map(|(a, b)| (a.to_string(), b.to_string())));
    std::thread::spawn(move || unsafe {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
        use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
        use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let r = (|| -> windows::core::Result<PathBuf> {
            let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dlg.SetOptions(if folder { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST })?;
            let (n, s) = filter.map(|(a, b)| (HSTRING::from(a), HSTRING::from(b))).unzip();
            if let (Some(n), Some(s)) = (&n, &s) {
                dlg.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(s.as_ptr()) }])?;
            }
            dlg.SetTitle(&HSTRING::from(title.as_str()))?;
            dlg.Show(None)?;
            let p = dlg.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let out = PathBuf::from(p.to_string().unwrap_or_default());
            CoTaskMemFree(Some(p.0 as *const _));
            Ok(out)
        })();
        CoUninitialize();
        r.ok().filter(|p| !p.as_os_str().is_empty())
    })
    .join()
    .ok()
    .flatten()
}

#[cfg(not(windows))]
pub fn pick(_: &str, _: Option<(&str, &str)>, _: bool) -> Option<PathBuf> {
    None
}

/// Sélecteur de fichiers Windows (plusieurs fichiers possibles). Vide si annulé.
#[cfg(windows)]
pub fn pick_files() -> Vec<PathBuf> {
    std::thread::spawn(|| unsafe {
        use windows::core::{w, PCWSTR};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
        use windows::Win32::UI::Shell::{
            FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_NODEREFERENCELINKS, SIGDN_FILESYSPATH,
        };

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> windows::core::Result<Vec<PathBuf>> {
            let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dlg.SetOptions(FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_NODEREFERENCELINKS)?;
            let filters = [
                COMDLG_FILTERSPEC { pszName: w!("Applis et raccourcis"), pszSpec: w!("*.exe;*.lnk;*.url;*.appref-ms;*.bat") },
                COMDLG_FILTERSPEC { pszName: w!("Tous les fichiers"), pszSpec: w!("*.*") },
            ];
            dlg.SetFileTypes(&filters)?;
            dlg.SetTitle(w!("Ajouter aux favoris de Sola OS"))?;
            dlg.Show(None)?; // erreur = annulé
            let items = dlg.GetResults()?;
            let mut out = Vec::new();
            for i in 0..items.GetCount()? {
                let it = items.GetItemAt(i)?;
                let p = it.GetDisplayName(SIGDN_FILESYSPATH)?;
                if let Ok(s) = p.to_string() {
                    out.push(PathBuf::from(s));
                }
                CoTaskMemFree(Some(p.0 as *const _));
            }
            let _ = PCWSTR::null();
            Ok(out)
        })();
        CoUninitialize();
        result.unwrap_or_default()
    })
    .join()
    .unwrap_or_default()
}

#[cfg(not(windows))]
pub fn pick_files() -> Vec<PathBuf> {
    Vec::new()
}
