//! Minuteur et rappels (portage de NotchIsland : Reminder.cs, MainWindow.Reminders.cs).
//!
//! Tout vit côté Rust et est sauvegardé dans `timers.json` : un minuteur lancé survit à la
//! fermeture de l'Island, au changement de moteur, et même à un redémarrage de Sola OS.
//! Un thread vérifie chaque seconde : minuteur écoulé → alerte ; heure d'un rappel → alerte.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::config;
use crate::modules::island;
use crate::services::music::now_ms;

pub const EVENT: &str = "sola://timers";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Timer {
    /// ms depuis l'époque Unix.
    pub ends_at: f64,
    pub duration_ms: f64,
    #[serde(default)]
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    /// "HH:MM"
    pub time: String,
    pub label: String,
    /// 0 = lundi … 6 = dimanche. Vide = une seule fois (puis désactivé).
    #[serde(default)]
    pub days: Vec<u8>,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// "AAAA-MM-JJ HH:MM" du dernier déclenchement (évite les doublons dans la même minute).
    #[serde(default)]
    pub last_fired: String,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TimersData {
    pub timer: Option<Timer>,
    pub reminders: Vec<Reminder>,
}

#[derive(Default)]
pub struct TimersService {
    pub data: Mutex<TimersData>,
}

fn path(app: &AppHandle) -> PathBuf {
    config::config_dir(app).join("timers.json")
}

fn save(app: &AppHandle, data: &TimersData) {
    let p = path(app);
    let tmp = p.with_extension("json.tmp");
    let r = serde_json::to_string_pretty(data)
        .map_err(std::io::Error::other)
        .and_then(|j| std::fs::write(&tmp, j))
        .and_then(|_| std::fs::rename(&tmp, &p));
    if let Err(e) = r {
        config::log(&format!("ÉCHEC enregistrement minuteurs : {e}"));
    }
}

pub fn get(app: &AppHandle) -> TimersData {
    app.state::<TimersService>().data.lock().unwrap().clone()
}

/// Modifie, sauvegarde, et prévient les fenêtres.
pub fn update<R>(app: &AppHandle, f: impl FnOnce(&mut TimersData) -> R) -> R {
    let (r, snapshot) = {
        let svc = app.state::<TimersService>();
        let mut d = svc.data.lock().unwrap();
        let r = f(&mut d);
        save(app, &d);
        (r, d.clone())
    };
    let _ = app.emit(EVENT, &snapshot);
    r
}

pub fn start_timer(app: &AppHandle, duration_ms: f64, label: String) {
    update(app, |d| {
        d.timer = Some(Timer { ends_at: now_ms() + duration_ms, duration_ms, label });
    });
}

/// Ajoute du temps au minuteur en cours (ou en lance un).
pub fn add_time(app: &AppHandle, ms: f64) {
    update(app, |d| match d.timer.as_mut() {
        Some(t) => {
            t.ends_at += ms;
            t.duration_ms += ms;
        }
        None => d.timer = Some(Timer { ends_at: now_ms() + ms, duration_ms: ms, label: String::new() }),
    });
}

pub fn cancel_timer(app: &AppHandle) {
    update(app, |d| d.timer = None);
}

pub fn start(app: &AppHandle) {
    let data: TimersData = std::fs::read_to_string(path(app))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    *app.state::<TimersService>().data.lock().unwrap() = data;

    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(1000 - (now_ms() as u64 % 1000) + 5));
        tick(&app);
    });
}

fn alert(app: &AppHandle, id: String, title: String, subtitle: String, icon: &str) {
    island::push_activity(
        app,
        island::Activity {
            started_at: None,
            target: None,
            id,
            kind: "alert".into(),
            title,
            subtitle,
            hint: Some("Clique sur l'Island pour fermer".into()),
            icon: icon.into(),
            accent: None,
            progress: None,
            ends_at: None,
            duration_ms: Some(15_000),
            image: None,
        },
    );
}

fn tick(app: &AppHandle) {
    let now = now_ms();
    let (y, mo, d, dow, h, mi) = local_now();
    let stamp = format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}");
    let hhmm = format!("{h:02}:{mi:02}");

    // Minuteur écoulé.
    let ended = {
        let svc = app.state::<TimersService>();
        let d = svc.data.lock().unwrap();
        d.timer.as_ref().filter(|t| t.ends_at <= now).cloned()
    };
    if let Some(t) = ended {
        cancel_timer(app);
        let title = if t.label.is_empty() { "Minuteur terminé".to_string() } else { format!("{} : terminé", t.label) };
        alert(app, format!("timer-done-{}", now as u64), title, format!("Terminé à {hhmm}"), "timer");
    }

    // Rappels à l'heure pile.
    let due: Vec<Reminder> = {
        let svc = app.state::<TimersService>();
        let d = svc.data.lock().unwrap();
        d.reminders
            .iter()
            .filter(|r| r.enabled && r.time == hhmm && r.last_fired != stamp)
            .filter(|r| r.days.is_empty() || r.days.contains(&dow))
            .cloned()
            .collect()
    };
    if !due.is_empty() {
        update(app, |d| {
            for r in d.reminders.iter_mut().filter(|r| due.iter().any(|x| x.id == r.id)) {
                r.last_fired = stamp.clone();
                if r.days.is_empty() {
                    r.enabled = false; // rappel unique : fait
                }
            }
        });
        for r in due {
            let title = if r.label.is_empty() { "Rappel".to_string() } else { r.label.clone() };
            alert(app, format!("reminder-{}-{stamp}", r.id), title, format!("Rappel · {}", r.time), "bell");
        }
    }
}

/// (année, mois, jour, jour de semaine 0=lundi, heure, minute) en heure locale.
#[cfg(windows)]
fn local_now() -> (u16, u16, u16, u8, u16, u16) {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    // SYSTEMTIME : 0 = dimanche → on passe à 0 = lundi.
    let dow = ((t.wDayOfWeek + 6) % 7) as u8;
    (t.wYear, t.wMonth, t.wDay, dow, t.wHour, t.wMinute)
}

#[cfg(not(windows))]
fn local_now() -> (u16, u16, u16, u8, u16, u16) {
    (1970, 1, 1, 0, 0, 0)
}
