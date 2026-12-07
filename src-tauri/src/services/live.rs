//! Activités en direct dans l'Island : téléchargements des navigateurs et copies de fichiers.
//!
//! - Téléchargements : pendant un téléchargement, Chrome, Brave, Edge, Opera et Firefox écrivent un
//!   fichier temporaire dans Téléchargements (.crdownload, .part…). On suit sa taille et sa vitesse ;
//!   à la fin (fichier renommé), une petite bannière « Téléchargé ».
//! - Copies : la fenêtre de copie de l'Explorateur affiche « 42 % terminé » dans son titre.
//!
//! Un relevé toutes les 1,5 s, très léger (lecture d'un dossier, liste des fenêtres).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::modules::island::{self, Activity};

const TEMP_EXT: [&str; 6] = [".crdownload", ".part", ".partial", ".download", ".opdownload", ".tmp.download"];

fn activity(id: &str, title: String, subtitle: String, icon: &str, progress: Option<f64>, target: Option<String>) -> Activity {
    Activity {
        id: id.into(),
        kind: "live".into(),
        title,
        subtitle,
        hint: None,
        icon: icon.into(),
        accent: Some("#0a84ff".into()),
        progress,
        ends_at: None,
        duration_ms: Some(0),
        image: None,
        started_at: None,
        target,
    }
}

fn size(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} Go", b as f64 / (1u64 << 30) as f64).replace('.', ",")
    } else if b >= 1 << 20 {
        format!("{} Mo", b >> 20)
    } else {
        format!("{} Ko", (b >> 10).max(1))
    }
}

/// Nom lisible d'un téléchargement en cours (« Unconfirmed 1234.crdownload » → « Téléchargement »).
fn clean_name(file: &str) -> String {
    let mut n = file.to_string();
    for ext in TEMP_EXT {
        if let Some(s) = n.strip_suffix(ext) {
            n = s.to_string();
        }
    }
    if n.starts_with("Unconfirmed ") || n.starts_with(".com.google") || n.is_empty() {
        "Téléchargement".into()
    } else {
        n
    }
}

pub fn start(app: &AppHandle) {
    let dir = app.path().download_dir().ok();
    std::thread::spawn(move || {
        let mut last: HashMap<PathBuf, u64> = HashMap::new();
        let mut downloading = false;
        let mut copying = false;
        loop {
            std::thread::sleep(Duration::from_millis(1500));
            let app = crate::modules::screens::app();
            if !crate::config::get(app).modules.get("island").is_some_and(|m| m.enabled) || crate::services::watchdog::game() {
                continue;
            }

            // ---- téléchargements
            let mut now: HashMap<PathBuf, u64> = HashMap::new();
            if let Some(d) = &dir {
                if let Ok(rd) = std::fs::read_dir(d) {
                    for e in rd.flatten() {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        if TEMP_EXT.iter().any(|x| name.ends_with(x)) {
                            now.insert(e.path(), e.metadata().map(|m| m.len()).unwrap_or(0));
                        }
                    }
                }
            }
            if now.is_empty() {
                if downloading {
                    downloading = false;
                    island::end_activity(app, "live-dl");
                    // Fichiers terminés : ceux qui ont perdu leur extension temporaire.
                    let done: Vec<PathBuf> = last
                        .keys()
                        .filter_map(|p| {
                            let n = p.file_name()?.to_string_lossy().to_string();
                            let clean = clean_name(&n);
                            let f = p.with_file_name(&clean);
                            f.exists().then_some(f)
                        })
                        .collect();
                    if let Some(f) = done.first() {
                        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let mut a = activity("live-done", "Téléchargé".into(), name.clone(), "download", None, None);
                        a.kind = "device".into(); // petite bannière qui s'en va seule
                        a.duration_ms = Some(3500);
                        island::push_activity(app, a);
                        // Petit nuage le dit aussi.
                        let _ = app.emit("sola://download-done", name);
                    }
                }
            } else {
                downloading = true;
                let total: u64 = now.values().sum();
                let before: u64 = now.keys().map(|p| last.get(p).copied().unwrap_or(0)).sum();
                let speed = total.saturating_sub(before) as f64 / 1.5;
                let title = if now.len() == 1 {
                    clean_name(&now.keys().next().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
                } else {
                    format!("{} téléchargements", now.len())
                };
                let speed_txt = if speed >= 1_048_576.0 {
                    format!("{:.1} Mo/s", speed / 1_048_576.0).replace('.', ",")
                } else {
                    format!("{} Ko/s", (speed / 1024.0).round() as u64)
                };
                island::push_activity(app, activity("live-dl", title, format!("{} · {}", size(total), speed_txt), "download", None, None));
            }
            last = now;

            // ---- copies de fichiers (fenêtre de l'Explorateur)
            match copy_progress() {
                Some((pct, title)) => {
                    copying = true;
                    island::push_activity(app, activity("live-copy", "Copie de fichiers".into(), title, "file", Some(pct / 100.0), None));
                }
                None if copying => {
                    copying = false;
                    island::end_activity(app, "live-copy");
                }
                None => {}
            }
        }
    });
}

/// Pourcentage et titre de la fenêtre de copie de l'Explorateur, s'il y en a une.
#[cfg(windows)]
fn copy_progress() -> Option<(f64, String)> {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowTextW, IsWindowVisible};
    unsafe {
        let h = FindWindowW(w!("OperationStatusWindow"), None).ok()?;
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        let digits: String = title.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
        let pct: f64 = digits.parse().ok()?;
        Some((pct.min(100.0), title))
    }
}
#[cfg(not(windows))]
fn copy_progress() -> Option<(f64, String)> {
    None
}
