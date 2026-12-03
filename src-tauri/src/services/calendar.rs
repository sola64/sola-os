//! Agenda iCal (.ics) — portage de CalendarService.cs.
//! Lien « adresse secrète au format iCal » de Google Agenda, ou calendrier Outlook publié.
//! Gère les répétitions courantes (DAILY, WEEKLY + BYDAY, MONTHLY, YEARLY ; INTERVAL, COUNT,
//! UNTIL), les exceptions (EXDATE) et les occurrences modifiées (RECURRENCE-ID).
//! Fuseaux : « Z » (UTC) et TZID IANA (ex. Europe/Paris) convertis en heure locale ; un fuseau
//! inconnu (noms Windows d'Outlook) est supposé local, comme dans NotchIsland.
//! Rafraîchi toutes les 10 min ; alerte dans l'Island 5 min avant chaque événement.

use chrono::{DateTime, Datelike, Duration as CDuration, Local, Months, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use super::winrt::http_get;
use crate::config;
use crate::modules::island;

pub const EVENT: &str = "sola://calendar";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub title: String,
    /// ms depuis l'époque Unix
    pub start: f64,
    pub end: f64,
    pub all_day: bool,
    pub location: String,
}

#[derive(Default)]
pub struct CalendarService {
    tx: Mutex<Option<Sender<()>>>,
    pub events: Mutex<Vec<Event>>,
}

#[derive(Default, Clone)]
struct Raw {
    uid: String,
    summary: String,
    location: String,
    rrule: String,
    start: Option<DateTime<Local>>,
    end: Option<DateTime<Local>>,
    all_day: bool,
    recurrence_id: Option<DateTime<Local>>,
    exdates: Vec<DateTime<Local>>,
}

fn unescape(s: &str) -> String {
    s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

fn local_from_naive(n: NaiveDateTime) -> DateTime<Local> {
    Local.from_local_datetime(&n).earliest().unwrap_or_else(|| Local.from_utc_datetime(&n))
}

/// Date iCal → heure locale. Renvoie aussi « journée entière ».
fn parse_date(value: &str, tzid: Option<&str>) -> Option<(DateTime<Local>, bool)> {
    let v = value.trim();
    if v.len() == 8 {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some((local_from_naive(d.and_hms_opt(0, 0, 0)?), true));
    }
    let utc = v.ends_with('Z');
    let n = NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    if utc {
        return Some((Utc.from_utc_datetime(&n).with_timezone(&Local), false));
    }
    if let Some(tz) = tzid.and_then(|t| t.trim_matches('"').parse::<chrono_tz::Tz>().ok()) {
        if let Some(dt) = tz.from_local_datetime(&n).earliest() {
            return Some((dt.with_timezone(&Local), false));
        }
    }
    Some((local_from_naive(n), false))
}

fn parse(ics: &str) -> Vec<Raw> {
    // « Déplier » : une ligne qui commence par un espace continue la précédente.
    let mut lines: Vec<String> = Vec::new();
    for line in ics.replace("\r\n", "\n").split('\n') {
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&line[1..]);
        } else {
            lines.push(line.to_string());
        }
    }
    let mut out = Vec::new();
    let mut cur: Option<Raw> = None;
    for line in &lines {
        match line.as_str() {
            "BEGIN:VEVENT" => {
                cur = Some(Raw::default());
                continue;
            }
            "END:VEVENT" => {
                if let Some(e) = cur.take().filter(|e| e.start.is_some()) {
                    out.push(e);
                }
                continue;
            }
            _ => {}
        }
        let Some(e) = cur.as_mut() else { continue };
        let Some((head, value)) = line.split_once(':') else { continue };
        let mut params = head.split(';');
        let name = params.next().unwrap_or("").to_uppercase();
        let tzid = params
            .filter_map(|p| p.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("TZID"))
            .map(|(_, v)| v);
        match name.as_str() {
            "UID" => e.uid = value.to_string(),
            "SUMMARY" => e.summary = unescape(value),
            "LOCATION" => e.location = unescape(value),
            "RRULE" => e.rrule = value.to_string(),
            "DTSTART" => {
                if let Some((d, all)) = parse_date(value, tzid) {
                    e.start = Some(d);
                    e.all_day = all;
                }
            }
            "DTEND" => e.end = parse_date(value, tzid).map(|x| x.0),
            "RECURRENCE-ID" => e.recurrence_id = parse_date(value, tzid).map(|x| x.0),
            "EXDATE" => {
                for v in value.split(',') {
                    if let Some((d, _)) = parse_date(v, tzid) {
                        e.exdates.push(d);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn weekday_index(code: &str) -> Option<u32> {
    // Les 2 derniers caractères (« 1MO » → « MO ») ; découpe par caractère, jamais au milieu d'un accent.
    let up: Vec<char> = code.to_uppercase().chars().collect();
    let c: String = up[up.len().saturating_sub(2)..].iter().collect();
    let c = c.as_str();
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|d| *d == c).map(|i| i as u32)
}

/// Dates de début des occurrences jusqu'à `limit`.
fn occurrences(e: &Raw, limit: DateTime<Local>) -> Vec<DateTime<Local>> {
    // Événement sans date de début (fichier .ics abîmé) : ignoré plutôt que de planter.
    let Some(start) = e.start else { return Vec::new() };
    if e.rrule.is_empty() {
        return vec![start];
    }
    let rule: HashMap<String, String> = e
        .rrule
        .split(';')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_uppercase(), v.to_string()))
        .collect();
    let freq = rule.get("FREQ").map(String::as_str).unwrap_or("");
    let interval: i64 = rule.get("INTERVAL").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let count: usize = rule.get("COUNT").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    let until = rule.get("UNTIL").and_then(|v| parse_date(v, None)).map(|(d, all)| {
        if all { d + CDuration::days(1) - CDuration::seconds(1) } else { d }
    });
    let mut days: Vec<u32> = rule
        .get("BYDAY")
        .map(|v| v.split(',').filter_map(weekday_index).collect())
        .unwrap_or_default();
    days.sort();

    let mut out = Vec::new();
    let stop = |d: &DateTime<Local>, n: usize| d > &limit || until.is_some_and(|u| d > &u) || n >= count;

    for n in 0..2000i64 {
        if freq == "WEEKLY" && !days.is_empty() {
            let monday = start - CDuration::days(start.weekday().num_days_from_monday() as i64);
            let week = monday + CDuration::weeks(interval * n);
            for &d in &days {
                let date = week + CDuration::days(d as i64);
                if date < start {
                    continue;
                }
                if stop(&date, out.len()) {
                    return out;
                }
                out.push(date);
            }
            continue;
        }
        let next = match freq {
            "DAILY" => Some(start + CDuration::days(interval * n)),
            "WEEKLY" => Some(start + CDuration::weeks(interval * n)),
            "MONTHLY" => start.checked_add_months(Months::new((interval * n) as u32)),
            "YEARLY" => start.checked_add_months(Months::new((interval * n * 12) as u32)),
            _ => (n == 0).then_some(start),
        };
        let Some(next) = next else { return out };
        if stop(&next, out.len()) {
            return out;
        }
        out.push(next);
    }
    out
}

pub fn upcoming(ics: &str, days_ahead: i64) -> Vec<Event> {
    let raw = parse(ics);
    let from = Local::now();
    let to = from + CDuration::days(days_ahead);
    let overridden: HashSet<(String, i64)> = raw
        .iter()
        .filter_map(|e| e.recurrence_id.map(|r| (e.uid.clone(), r.timestamp())))
        .collect();
    let mut out = Vec::new();
    for e in &raw {
        let len = match (e.end, e.start) {
            (Some(end), Some(s)) => end - s,
            _ if e.all_day => CDuration::days(1),
            _ => CDuration::hours(1),
        };
        for s in occurrences(e, to) {
            if e.recurrence_id.is_none() && overridden.contains(&(e.uid.clone(), s.timestamp())) {
                continue;
            }
            if e.exdates.iter().any(|x| x.timestamp() == s.timestamp()) {
                continue;
            }
            let end = s + len;
            if end <= from || s >= to {
                continue;
            }
            out.push(Event {
                title: if e.summary.is_empty() { "(Sans titre)".into() } else { e.summary.clone() },
                start: s.timestamp_millis() as f64,
                end: end.timestamp_millis() as f64,
                all_day: e.all_day,
                location: e.location.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

pub fn refresh(app: &AppHandle) {
    if let Some(tx) = app.state::<CalendarService>().tx.lock().unwrap().as_ref() {
        let _ = tx.send(());
    }
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel::<()>();
    *app.state::<CalendarService>().tx.lock().unwrap() = Some(tx);

    // Téléchargement : toutes les 10 min (ou à la demande).
    let a = app.clone();
    std::thread::spawn(move || {
        let mut wait = Duration::from_secs(4);
        loop {
            match rx.recv_timeout(wait) {
                Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            wait = Duration::from_secs(10 * 60);
            let mut url = config::get(&a)
                .modules
                .get("island")
                .and_then(|m| m.options["calendarUrl"].as_str().map(|s| s.trim().to_string()))
                .unwrap_or_default();
            let events = if url.is_empty() {
                Vec::new()
            } else {
                if let Some(rest) = url.strip_prefix("webcal://") {
                    url = format!("https://{rest}");
                }
                match http_get(&url) {
                    Ok(ics) => upcoming(&ics, 7),
                    Err(e) => {
                        config::log(&format!("agenda : {e}"));
                        wait = Duration::from_secs(120);
                        a.state::<CalendarService>().events.lock().unwrap().clone()
                    }
                }
            };
            *a.state::<CalendarService>().events.lock().unwrap() = events.clone();
            let _ = a.emit(EVENT, events);
        }
    });

    // Alerte 5 min avant chaque événement (pas pour les journées entières).
    let a = app.clone();
    std::thread::spawn(move || {
        let mut alerted: HashSet<String> = HashSet::new();
        loop {
            std::thread::sleep(Duration::from_secs(15));
            let now = Local::now().timestamp_millis() as f64;
            let events = a.state::<CalendarService>().events.lock().unwrap().clone();
            for e in events.iter().filter(|e| !e.all_day) {
                let key = format!("{}|{}", e.title, e.start);
                let lead = e.start - now;
                if lead > 0.0 && lead <= 5.0 * 60_000.0 && alerted.insert(key.clone()) {
                    let mins = (lead / 60_000.0).ceil() as i64;
                    let when = Local.timestamp_millis_opt(e.start as i64).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default();
                    island::push_activity(
                        &a,
                        island::Activity {
                            started_at: None,
                            target: None,
                            id: format!("cal-{key}"),
                            kind: "alert".into(),
                            title: e.title.clone(),
                            subtitle: if e.location.is_empty() {
                                format!("Dans {mins} min · {when}")
                            } else {
                                format!("Dans {mins} min · {when} · {}", e.location)
                            },
                            hint: Some(format!("Dans {mins} min · clique pour fermer")),
                            icon: "calendar".into(),
                            accent: None,
                            progress: None,
                            ends_at: None,
                            duration_ms: Some(20_000),
                            image: None,
                        },
                    );
                }
            }
            if alerted.len() > 500 {
                alerted.clear();
            }
        }
    });
}
