//! Mises à jour automatiques (plugin officiel tauri-plugin-updater).
//!
//! Les versions sont publiées sur GitHub (Releases) avec un fichier latest.json signé : Sola OS
//! vérifie la signature avec la clé publique (tauri.conf.json) avant d'installer quoi que ce soit.
//! Tant que l'adresse du dépôt n'est pas renseignée (« A-CONFIGURER »), rien n'est contacté.
//! Vérification : au démarrage (après 1 min), puis toutes les 12 h, et depuis Réglages › Général.

use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// Version disponible (affichée dans la barre des menus jusqu'à l'installation).
static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);
pub const AVAILABLE_EVENT: &str = "sola://update-available";

pub fn available() -> Option<String> {
    AVAILABLE.lock().unwrap().clone()
}
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize, Clone)]
pub struct UpdateInfo {
    pub configured: bool,
    pub current: String,
    pub available: Option<String>,
    pub notes: Option<String>,
}

fn configured(app: &AppHandle) -> bool {
    let conf = app.config();
    conf.plugins
        .0
        .get("updater")
        .and_then(|u| u.get("endpoints"))
        .and_then(|e| e.as_array())
        .is_some_and(|a| a.iter().any(|v| v.as_str().is_some_and(|s| !s.contains("A-CONFIGURER"))))
}

pub async fn check(app: &AppHandle) -> Result<UpdateInfo, String> {
    let current = app.package_info().version.to_string();
    if !configured(app) {
        return Ok(UpdateInfo { configured: false, current, available: None, notes: None });
    }
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    Ok(UpdateInfo {
        configured: true,
        current,
        available: update.as_ref().map(|u| u.version.clone()),
        notes: update.and_then(|u| u.body),
    })
}

/// Télécharge, vérifie la signature et installe (l'installateur relance Sola OS).
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let Some(update) = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())? else {
        return Err("Sola OS est déjà à jour".into());
    };
    crate::config::log(&format!("mise à jour : installation de la version {}", update.version));
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart();
}

/// Vérification de fond : une activité dans l'Island si une nouvelle version existe.
pub fn start() {
    tauri::async_runtime::spawn(async {
        tokio_sleep(Duration::from_secs(60)).await;
        loop {
            let app = crate::modules::screens::app();
            match check(app).await {
                Ok(UpdateInfo { available: Some(v), .. }) => {
                    let first = AVAILABLE.lock().unwrap().replace(v.clone()).as_deref() != Some(v.as_str());
                    let _ = app.emit(AVAILABLE_EVENT, v.clone());
                    if !first {
                        tokio_sleep(Duration::from_secs(6 * 3600)).await;
                        continue;
                    }
                    let menubar = crate::modules::menubar::is_open(app);
                    crate::modules::island::push_activity(
                        app,
                        crate::modules::island::Activity {
                            started_at: None,
                            target: None,
                            id: "update".into(),
                            kind: "notification".into(),
                            title: format!("Sola OS {v} est disponible"),
                            subtitle: if menubar {
                                "Clique sur « Mettre à jour » en haut à droite".into()
                            } else {
                                "Réglages › Général › Mettre à jour".into()
                            },
                            hint: None,
                            icon: "download".into(),
                            accent: None,
                            progress: None,
                            ends_at: None,
                            duration_ms: Some(8000),
                            image: None,
                        },
                    );
                }
                Ok(_) => {}
                Err(e) => crate::config::log(&format!("mise à jour : vérification impossible ({e})")),
            }
            tokio_sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

async fn tokio_sleep(d: Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(d)).await;
}
