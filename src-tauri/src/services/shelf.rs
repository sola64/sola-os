//! Étagère (portage de NotchIsland) : on dépose des fichiers sur l'Island, on les retrouve
//! dans l'onglet Étagère, puis on les glisse vers n'importe quelle appli (glisser natif Windows).
//! Les téléchargements terminés y arrivent aussi tout seuls (option), avec une notification.
//!
//! L'étagère garde des chemins (pas de copie) ; elle est sauvegardée dans shelf.json.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager};

use crate::config;
use crate::modules::island;
use crate::services::music::now_ms;

pub const EVENT: &str = "sola://shelf";
const MAX_ITEMS: usize = 40;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShelfItem {
    pub id: String,
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size: u64,
    pub is_dir: bool,
    pub at: f64,
    /// "drop" (déposé) ou "download" (téléchargement).
    #[serde(default)]
    pub source: String,
}

#[derive(Default)]
pub struct ShelfService {
    pub items: Mutex<Vec<ShelfItem>>,
}

fn file(app: &AppHandle) -> PathBuf {
    config::config_dir(app).join("shelf.json")
}

fn save_and_emit(app: &AppHandle) {
    let items = app.state::<ShelfService>().items.lock().unwrap().clone();
    if let Ok(json) = serde_json::to_string_pretty(&items) {
        let _ = std::fs::write(file(app), json);
    }
    let _ = app.emit(EVENT, items);
}

fn item_for(path: &Path, source: &str) -> Option<ShelfItem> {
    let meta = std::fs::metadata(path).ok()?;
    let name = path.file_name()?.to_string_lossy().to_string();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    Some(ShelfItem {
        id: format!("s{}-{}", now_ms() as u64, name.len()),
        path: path.to_string_lossy().to_string(),
        name,
        ext,
        size: if meta.is_dir() { 0 } else { meta.len() },
        is_dir: meta.is_dir(),
        at: now_ms(),
        source: source.into(),
    })
}

/// Ajoute des fichiers (un fichier déjà présent remonte en tête).
pub fn add(app: &AppHandle, paths: &[PathBuf], source: &str) -> usize {
    let mut added = 0;
    {
        let svc = app.state::<ShelfService>();
        let mut items = svc.items.lock().unwrap();
        for p in paths {
            let Some(mut it) = item_for(p, source) else { continue };
            if let Some(pos) = items.iter().position(|x| x.path.eq_ignore_ascii_case(&it.path)) {
                it.id = items.remove(pos).id;
            }
            items.insert(0, it);
            added += 1;
        }
        items.truncate(MAX_ITEMS);
    }
    if added > 0 {
        save_and_emit(app);
    }
    added
}

pub fn remove(app: &AppHandle, id: &str) {
    app.state::<ShelfService>().items.lock().unwrap().retain(|x| x.id != id);
    save_and_emit(app);
}

pub fn clear(app: &AppHandle) {
    app.state::<ShelfService>().items.lock().unwrap().clear();
    save_and_emit(app);
}

pub fn path_of(app: &AppHandle, id: &str) -> Option<PathBuf> {
    app.state::<ShelfService>().items.lock().unwrap().iter().find(|x| x.id == id).map(|x| PathBuf::from(&x.path))
}

pub fn start(app: &AppHandle) {
    let mut items: Vec<ShelfItem> = std::fs::read_to_string(file(app))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    items.retain(|x| Path::new(&x.path).exists()); // fichiers supprimés entre-temps
    *app.state::<ShelfService>().items.lock().unwrap() = items;

    let app = app.clone();
    std::thread::spawn(move || watch_downloads(app));
}

// ---------------------------------------------------------------- téléchargements

#[cfg(windows)]
fn downloads_dir() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

#[cfg(not(windows))]
fn downloads_dir() -> Option<PathBuf> {
    None
}

/// Fichiers temporaires des navigateurs pendant un téléchargement.
fn is_partial(name: &str) -> bool {
    let l = name.to_lowercase();
    [".crdownload", ".part", ".partial", ".tmp", ".download", ".opdownload"].iter().any(|e| l.ends_with(e))
        || l.starts_with("~$")
        || l.starts_with('.')
}

/// Surveille le dossier Téléchargements toutes les 2 s. Un fichier est « terminé » quand il
/// existe sous son nom final et que sa taille n'a pas bougé entre deux passages.
fn watch_downloads(app: AppHandle) {
    let Some(dir) = downloads_dir() else { return };
    let started = SystemTime::now();
    let mut seen: HashMap<PathBuf, u64> = HashMap::new(); // chemin → taille au passage précédent
    let mut done: Vec<PathBuf> = Vec::new();

    // État initial : ce qui est déjà là ne compte pas.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            done.push(e.path());
        }
    }

    loop {
        std::thread::sleep(Duration::from_secs(2));
        let enabled = config::get(&app)
            .modules
            .get("island")
            .and_then(|m| m.options["downloadsToShelf"].as_bool())
            .unwrap_or(true);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            if done.contains(&path) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() || is_partial(&name) {
                continue;
            }
            let recent = meta.modified().or_else(|_| meta.created()).map(|t| t >= started).unwrap_or(false);
            if !recent {
                done.push(path);
                continue;
            }
            let size = meta.len();
            match seen.get(&path) {
                Some(&prev) if prev == size && size > 0 => {
                    seen.remove(&path);
                    done.push(path.clone());
                    if enabled {
                        add(&app, std::slice::from_ref(&path), "download");
                        island::push_activity(
                            &app,
                            island::Activity {
                                started_at: None,
                                target: None,
                                id: format!("dl-{}", now_ms() as u64),
                                kind: "notification".into(),
                                title: "Téléchargement terminé".into(),
                                subtitle: name.clone(),
                                hint: Some(format!("{name} · ajouté à l'étagère")),
                                icon: "download".into(),
                                accent: None,
                                progress: None,
                                ends_at: None,
                                duration_ms: None,
                                image: None,
                            },
                        );
                    }
                }
                _ => {
                    seen.insert(path, size);
                }
            }
        }
        if done.len() > 5000 {
            done.drain(..2500);
        }
    }
}
