//! Notifications Windows dans l'Island : Discord, WhatsApp, mails… arrivent dans la pilule.
//!
//! Lecture via l'API officielle de Windows (UserNotificationListener), avec l'accord de
//! l'utilisateur (Paramètres › Confidentialité › Notifications). Rien n'est stocké ni envoyé :
//! on lit seulement le nom de l'appli, son icône et les lignes de texte de chaque nouvelle notification.
//! Ne pas déranger (Centre de contrôle) les fait taire.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;

/// Centre de notifications (barre des menus) : les notifications que Windows garde en ce moment.
pub const CENTER_EVENT: &str = "sola://notif-center";

#[derive(Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CenterItem {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub body: String,
    /// Date de la notification (ms depuis 1970).
    pub at: i64,
    pub image: Option<String>,
    /// Id de l'appli (pour l'ouvrir d'un clic) ; vide si inconnu.
    pub app_id: String,
}

static CENTER: Mutex<Vec<CenterItem>> = Mutex::new(Vec::new());
/// Demandes venues du panneau : None = tout effacer, Some(id) = une seule.
static TO_REMOVE: Mutex<Vec<Option<u32>>> = Mutex::new(Vec::new());

pub fn center_list() -> Vec<CenterItem> {
    CENTER.lock().unwrap().clone()
}

pub fn center_remove(id: Option<u32>) {
    TO_REMOVE.lock().unwrap().push(id);
}

use crate::config;
use crate::modules::island;

fn enabled(app: &AppHandle) -> bool {
    config::get(app)
        .modules
        .get("island")
        .and_then(|m| m.options["windowsNotifications"].as_bool())
        .unwrap_or(true)
}

pub fn start(_app: &AppHandle) {
    #[cfg(windows)]
    std::thread::spawn(|| {
        super::winrt::com_init();
        run();
    });
}

#[cfg(windows)]
fn run() {
    use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
    use windows::UI::Notifications::NotificationKinds;

    let app = crate::modules::screens::app();
    let Ok(listener) = UserNotificationListener::Current() else {
        config::log("notifications : API indisponible sur ce PC");
        return;
    };
    let mut asked = false;
    let mut seen: HashSet<u32> = HashSet::new();
    let mut first = true;
    let mut icons: HashMap<String, Option<String>> = HashMap::new();

    loop {
        std::thread::sleep(Duration::from_millis(900));
        let island_on = enabled(app);
        if !island_on && !crate::modules::menubar::is_open(app) {
            first = true; // en réactivant : on ne rejoue pas les anciennes
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        let mut status = listener.GetAccessStatus().unwrap_or(UserNotificationListenerAccessStatus::Denied);
        if status == UserNotificationListenerAccessStatus::Unspecified && !asked {
            asked = true;
            status = listener.RequestAccessAsync().and_then(|op| op.join()).unwrap_or(status);
            config::log(&format!("notifications : accès {:?}", status));
        }
        if status != UserNotificationListenerAccessStatus::Allowed {
            std::thread::sleep(Duration::from_secs(10));
            continue;
        }
        // Effacements demandés depuis le Centre de notifications (retirées aussi de Windows).
        let removals: Vec<Option<u32>> = std::mem::take(&mut *TO_REMOVE.lock().unwrap());
        for r in removals {
            let _ = match r {
                Some(id) => listener.RemoveNotification(id),
                None => listener.ClearNotifications(),
            };
        }
        let Ok(list) = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op| op.join()) else { continue };
        let mut now: HashSet<u32> = HashSet::new();
        let mut center: Vec<CenterItem> = Vec::new();
        for n in list {
            let Ok(id) = n.Id() else { continue };
            now.insert(id);
            let Some((app_name, app_id, lines, logo)) = read(&n) else { continue };
            let image = icons
                .entry(app_id.clone())
                .or_insert_with(|| {
                    logo.and_then(|r| windows::core::Interface::cast(&r).ok())
                        .and_then(|r| super::music::read_thumbnail(&r))
                        // Pas de logo fourni : l'icône de l'appli installée (comme le Mac), jamais une cloche.
                        .or_else(|| app_icon_data(app, &app_id))
                })
                .clone();
            // 100 ns depuis 1601 → ms depuis 1970
            let at = n.CreationTime().map(|t| (t.UniversalTime - 116_444_736_000_000_000) / 10_000).unwrap_or(0);
            center.push(CenterItem {
                app_id: app_id.clone(),
                id,
                app: app_name.clone(),
                title: clip(lines.first().map(String::as_str).unwrap_or(&app_name), 90),
                body: clip(&lines.iter().skip(1).cloned().collect::<Vec<_>>().join(" — "), 220),
                at,
                image: image.clone(),
            });
            if seen.contains(&id) || first || !island_on {
                continue;
            }
            {
                if crate::services::status::focus_blocks(&app_name) {
                    continue;
                }
                // Bannières en haut à droite (comme sur Mac) au lieu de l'Island, si choisi.
                if crate::modules::banner::wanted(app) {
                    let (title, body) = match lines.as_slice() {
                        [] => (app_name.clone(), String::new()),
                        [one] => (one.clone(), String::new()),
                        [t, rest @ ..] => (t.clone(), rest.join(" — ")),
                    };
                    crate::modules::banner::push(
                        app,
                        crate::modules::banner::Banner {
                            id: format!("win-notif-{id}"),
                            app: app_name.clone(),
                            title: clip(&title, 90),
                            body: clip(&body, 220),
                            image,
                            target: (!app_id.is_empty()).then(|| format!("app:{app_id}")),
                        },
                    );
                    continue;
                }
                let (title, body) = match lines.as_slice() {
                    [] => (app_name.clone(), String::new()),
                    [one] => (app_name.clone(), one.clone()),
                    [t, rest @ ..] => (format!("{app_name} · {t}"), rest.join(" — ")),
                };
                island::push_activity(
                    app,
                    island::Activity {
                        started_at: None,
                        target: (!app_id.is_empty()).then(|| format!("app:{app_id}")),
                        id: format!("win-notif-{id}"),
                        kind: "notification".into(),
                        title: clip(&title, 80),
                        subtitle: clip(&body, 160),
                        hint: None,
                        icon: "bell".into(),
                        accent: None,
                        progress: None,
                        ends_at: None,
                        duration_ms: Some(6000),
                        image,
                    },
                );
            }
        }
        center.sort_by_key(|b| std::cmp::Reverse(b.at));
        let changed = {
            let mut cur = CENTER.lock().unwrap();
            let changed = *cur != center;
            *cur = center.clone();
            changed
        };
        if changed {
            crate::modules::screens::emit_to_module(app, &crate::modules::window_label("menubar"), CENTER_EVENT, center);
        }
        seen = now;
        first = false;
    }
}

/// (nom de l'appli, id de l'appli, lignes de texte, logo)
#[cfg(windows)]
fn read(
    n: &windows::UI::Notifications::UserNotification,
) -> Option<(String, String, Vec<String>, Option<windows::Storage::Streams::RandomAccessStreamReference>)> {
    use windows::Foundation::Size;
    use windows::UI::Notifications::KnownNotificationBindings;
    let info = n.AppInfo().ok()?;
    let display = info.DisplayInfo().ok()?;
    let name = display.DisplayName().map(|s| s.to_string()).unwrap_or_default();
    let app_id = info.AppUserModelId().map(|s| s.to_string()).unwrap_or_else(|_| name.clone());
    let binding = n.Notification().ok()?.Visual().ok()?.GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).ok()?;
    let lines: Vec<String> = binding
        .GetTextElements()
        .ok()?
        .into_iter()
        .filter_map(|t| t.Text().ok().map(|s| s.to_string().trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect();
    let logo = display.GetLogo(Size { Width: 64.0, Height: 64.0 }).ok();
    Some((if name.is_empty() { "Notification".into() } else { name }, app_id, lines, logo))
}

fn clip(s: &str, max: usize) -> String {
    let s = s.replace(['\r', '\n'], " ");
    if s.chars().count() <= max {
        s
    } else {
        s.chars().take(max - 1).collect::<String>() + "…"
    }
}

/// Icône d'une appli installée (dossier Applications de Windows), en image intégrée (data URL).
fn app_icon_data(app: &AppHandle, app_id: &str) -> Option<String> {
    use base64::Engine;
    let path = super::windows::app_icon(app, &format!("shell:AppsFolder\\{app_id}"))?;
    let bytes = std::fs::read(path).ok()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}
