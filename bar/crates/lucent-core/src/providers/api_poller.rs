//! HTTPS providers: AI usage limits, revenue, mail/social counters, developer stats, weather and
//! calendar. Every provider returns a `ProviderResult` with status
//! `unconfigured | ok | error | simulated`, so widgets always have a clean state to render.
//!
//! Secrets are read through DPAPI only inside this process; nothing but the parsed metrics is
//! sent to the webviews.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Local, TimeZone, Utc};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use reqwest::{Client, RequestBuilder};
use serde::Serialize;
use serde_json::{Value, json};

use super::{ical_parser, prayer_times};
use crate::host::HostRef;
use crate::storage::secrets;
use crate::storage::settings::Settings;

pub const PROVIDERS: &[&str] = &["weather", "calendar", "prayer"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderResult {
    pub id: String,
    pub status: String,
    pub data: Option<Value>,
    pub error: Option<String>,
    pub fetched_at: i64,
}

impl ProviderResult {
    fn new(id: &str, status: &str, data: Option<Value>, error: Option<String>) -> Self {
        Self { id: id.into(), status: status.into(), data, error, fetched_at: Utc::now().timestamp_millis() }
    }
}

enum Outcome {
    Unconfigured(String),
    Data(Value),
}

type R<T> = Result<T, String>;

static CACHE: Lazy<Mutex<HashMap<String, ProviderResult>>> = Lazy::new(|| Mutex::new(HashMap::new()));
pub static CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("Lucent/", env!("CARGO_PKG_VERSION"), " (Windows)"))
        .build()
        .expect("build HTTP client")
});

pub fn snapshot() -> Vec<ProviderResult> {
    CACHE.lock().values().cloned().collect()
}

struct Ctx {
    app: HostRef,
    settings: Settings,
}

impl Ctx {
    fn secret(&self, name: &str) -> Option<String> {
        secrets::get(self.app.db(), name)
    }
    fn kv_get(&self, key: &str) -> Option<String> {
        self.app.db().kv_get(key)
    }
}

// ---------------------------------------------------------------------------------------------
// HTTP helpers
// ---------------------------------------------------------------------------------------------

async fn send_json(req: RequestBuilder) -> R<Value> {
    let resp = req.send().await.map_err(|e| format!("network error: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        let snippet: String = text.chars().take(160).collect();
        return Err(format!("HTTP {}: {}", status.as_u16(), snippet.trim()));
    }
    serde_json::from_str(&text).map_err(|e| format!("invalid JSON: {e}"))
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn path<'a>(v: &'a Value, p: &str) -> Option<&'a Value> {
    let mut cur = v;
    for seg in p.trim_start_matches('/').split(['.', '/']).filter(|s| !s.is_empty()) {
        cur = match cur {
            Value::Array(arr) => arr.get(seg.parse::<usize>().ok()?)?,
            Value::Object(map) => map.get(seg)?,
            _ => return None,
        };
    }
    Some(cur)
}

// ---------------------------------------------------------------------------------------------
// Weather (Open-Meteo, no key) & calendar
// ---------------------------------------------------------------------------------------------

async fn fetch_weather(ctx: &Ctx) -> R<Outcome> {
    let p = &ctx.settings.providers;
    let unit = if p.weather_fahrenheit { "fahrenheit" } else { "celsius" };
    let v = send_json(CLIENT.get("https://api.open-meteo.com/v1/forecast").query(&[
        ("latitude", p.weather_latitude.to_string()),
        ("longitude", p.weather_longitude.to_string()),
        ("hourly", "temperature_2m,weather_code,precipitation_probability".to_string()),
        ("current", "temperature_2m,weather_code,is_day".to_string()),
        ("daily", "weather_code,temperature_2m_max,temperature_2m_min".to_string()),
        ("temperature_unit", unit.to_string()),
        ("timezone", "auto".to_string()),
        ("forecast_days", "7".to_string()),
    ]))
    .await?;
    let times = path(&v, "hourly.time").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let temps = path(&v, "hourly.temperature_2m").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let codes = path(&v, "hourly.weather_code").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let precip = path(&v, "hourly.precipitation_probability").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let now_local = path(&v, "current.time").and_then(|t| t.as_str()).unwrap_or("").to_string();
    let now_hour = now_local.get(..13).unwrap_or("");
    let start = times.iter().position(|t| t.as_str().map(|s| s.get(..13).unwrap_or("") >= now_hour).unwrap_or(false)).unwrap_or(0);
    let hourly: Vec<Value> = (start..(start + 12).min(times.len()))
        .map(|i| {
            json!({
                "time": times[i],
                "temp": temps.get(i).and_then(num),
                "code": codes.get(i).and_then(num),
                "precip": precip.get(i).and_then(num),
            })
        })
        .collect();
    let daily_times = path(&v, "daily.time").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    let daily: Vec<Value> = daily_times
        .iter()
        .enumerate()
        .map(|(i, date)| {
            json!({
                "date": date,
                "code": path(&v, &format!("daily.weather_code.{i}")).and_then(num),
                "high": path(&v, &format!("daily.temperature_2m_max.{i}")).and_then(num),
                "low": path(&v, &format!("daily.temperature_2m_min.{i}")).and_then(num),
            })
        })
        .collect();
    Ok(Outcome::Data(json!({
        "city": p.weather_city,
        "unit": if p.weather_fahrenheit { "F" } else { "C" },
        "current": path(&v, "current.temperature_2m").and_then(num),
        "code": path(&v, "current.weather_code").and_then(num),
        "isDay": path(&v, "current.is_day").and_then(num).map(|d| d > 0.0).unwrap_or(true),
        "high": path(&v, "daily.temperature_2m_max.0").and_then(num),
        "low": path(&v, "daily.temperature_2m_min.0").and_then(num),
        "hourly": hourly,
        "daily": daily,
    })))
}

/// The language codes Open-Meteo geocoding answers in; anything else falls back to English, because the
/// geocoder matches the script of the language asked for — a Cyrillic name sent as `fr` comes back empty.
fn geo_language(language: &str) -> &'static str {
    match language {
        "de" => "de",
        "fr" => "fr",
        "es" => "es",
        "it" => "it",
        "pt" => "pt",
        "ru" => "ru",
        "tr" => "tr",
        "hi" => "hi",
        "ja" => "ja",
        "zh" => "zh",
        _ => "en",
    }
}

/// Open-Meteo geocoding (free, no key): city auto-complete for weather and prayer times.
pub async fn geocode(query: &str, language: &str) -> R<Vec<Value>> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let lang = geo_language(language);
    let v = send_json(CLIENT.get("https://geocoding-api.open-meteo.com/v1/search").query(&[
        ("name", q),
        ("count", "8"),
        ("language", lang),
        ("format", "json"),
    ]))
    .await?;
    Ok(v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(json!({
                "name": r["name"].as_str()?,
                "country": r["country"].as_str().unwrap_or(""),
                "admin": r["admin1"].as_str().unwrap_or(""),
                "latitude": r["latitude"].as_f64()?,
                "longitude": r["longitude"].as_f64()?,
            }))
        })
        .collect())
}

const LOCAL_EVENTS_KEY: &str = "calendar_local_events";

/// Events added from the calendar flyout's quick-add bar (kept in SQLite, merged into every feed).
pub fn local_events(db: &crate::storage::db::Db) -> Vec<Value> {
    db.kv_get(LOCAL_EVENTS_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_local_events(db: &crate::storage::db::Db, events: &[Value]) -> R<()> {
    let json = serde_json::to_string(events).map_err(|e| e.to_string())?;
    db.kv_set(LOCAL_EVENTS_KEY, &json).map_err(|e| e.to_string())
}

/// Quick-add from the calendar flyout: validates and stores a local event (refresh the `calendar` provider after).
pub fn add_local_event(db: &crate::storage::db::Db, title: &str, start: &str, end: &str) -> R<()> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err("invalid event title".into());
    }
    let parse = |s: &str| chrono::DateTime::parse_from_rfc3339(s).map_err(|_| format!("invalid date '{s}'"));
    let (from, to) = (parse(start)?, parse(end)?);
    if to <= from {
        return Err("the event must end after it starts".into());
    }
    let mut events = local_events(db);
    events.push(json!({
        "uid": format!("local-{}", chrono::Utc::now().timestamp_millis()),
        "title": title,
        "start": from.to_rfc3339(),
        "end": to.to_rfc3339(),
        "allDay": false,
        "location": null,
        "url": null,
        "calendar": "Lucent",
    }));
    // Past events are pruned so the list stays small.
    let cutoff = chrono::Utc::now() - chrono::Duration::days(30);
    events.retain(|e| e["end"].as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).is_some_and(|d| d > cutoff));
    save_local_events(db, &events)
}

pub fn delete_local_event(db: &crate::storage::db::Db, uid: &str) -> R<()> {
    let mut events = local_events(db);
    events.retain(|e| e["uid"].as_str() != Some(uid));
    save_local_events(db, &events)
}

async fn fetch_calendar(ctx: &Ctx) -> R<Outcome> {
    let local = local_events(ctx.app.db());
    let Some(urls) = ctx.secret("ics_urls") else {
        if !local.is_empty() {
            return Ok(Outcome::Data(json!({ "events": local })));
        }
        return Ok(Outcome::Unconfigured("Add a private ICS / iCal feed URL in Settings › Calendar".into()));
    };
    let events = ical_parser::fetch_all(&CLIENT, &urls).await?;
    let mut events = serde_json::to_value(events).map_err(|e| e.to_string())?;
    if let Some(list) = events.as_array_mut() {
        list.extend(local);
    }
    Ok(Outcome::Data(json!({ "events": events })))
}

async fn fetch_prayer(ctx: &Ctx) -> R<Outcome> {
    let db = ctx.app.db();
    match prayer_times::load(&CLIENT, db, &ctx.settings.prayer).await? {
        Some(data) => Ok(Outcome::Data(data)),
        None => Ok(Outcome::Unconfigured("Choose a Mawaqit mosque or a city".into())),
    }
}

// ---------------------------------------------------------------------------------------------
// Simulation (offline testing). Values drift with time so automations can be exercised.
// ---------------------------------------------------------------------------------------------

fn simulate(id: &str, settings: &Settings) -> Option<Value> {
    Some(match id {
        "weather" => {
            let now = Local::now();
            let hourly: Vec<Value> = (0..12).map(|i| {
                let t = now + ChronoDuration::hours(i);
                json!({ "time": t.format("%Y-%m-%dT%H:00").to_string(), "temp": 36.0 - (i as f64 * 0.3).round(), "code": if i < 4 { 1 } else { 3 }, "precip": i * 5 })
            }).collect();
            let daily: Vec<Value> = (0..7).map(|i| {
                let d = now + ChronoDuration::days(i);
                let code = [1, 2, 3, 61, 1, 0, 2][i as usize];
                json!({ "date": d.format("%Y-%m-%d").to_string(), "code": code, "high": 38 - i % 3, "low": 29 - i % 2 })
            }).collect();
            json!({ "city": settings.providers.weather_city, "unit": if settings.providers.weather_fahrenheit { "F" } else { "C" }, "current": 36, "code": 1, "isDay": true, "high": 38, "low": 29, "hourly": hourly, "daily": daily })
        }
        "calendar" => {
            // Anchor the meeting to the current 20-minute block so it is always 0-20 minutes away.
            let now = Utc::now();
            let block = now.timestamp() / 1200;
            let meeting = Utc.timestamp_opt((block + 1) * 1200 - 120, 0).single().unwrap_or(now);
            let meeting = if meeting <= now { meeting + ChronoDuration::minutes(20) } else { meeting };
            let renewal = now + ChronoDuration::hours(20);
            let lunch = now + ChronoDuration::hours(3);
            json!({ "events": [
                { "uid": format!("sim-design-{block}"), "title": "Design review", "start": meeting.to_rfc3339(), "end": (meeting + ChronoDuration::minutes(30)).to_rfc3339(), "allDay": false, "location": "Zoom", "url": "https://calendar.google.com", "calendar": "Work" },
                { "uid": "sim-lunch", "title": "Lunch with Sam", "start": lunch.to_rfc3339(), "end": (lunch + ChronoDuration::hours(1)).to_rfc3339(), "allDay": false, "location": Value::Null, "url": Value::Null, "calendar": "Personal" },
                { "uid": "sim-renewal", "title": "Figma subscription renewal", "start": renewal.to_rfc3339(), "end": (renewal + ChronoDuration::minutes(15)).to_rfc3339(), "allDay": false, "location": Value::Null, "url": "https://www.figma.com/settings", "calendar": "Billing", "recurring": true },
            ]})
        }
        "prayer" => prayer_times::simulate(&settings.prayer),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------------
// Dispatch & polling
// ---------------------------------------------------------------------------------------------

async fn fetch_one(ctx: &Ctx, id: &str) -> R<Outcome> {
    match id {
        "weather" => fetch_weather(ctx).await,
        "calendar" => fetch_calendar(ctx).await,
        "prayer" => fetch_prayer(ctx).await,
        other => Err(format!("unknown provider '{other}'")),
    }
}

const WEATHER_CACHE_KEY: &str = "weather_cache";

pub async fn refresh(app: &HostRef, id: &str) -> ProviderResult {
    let settings = app.settings();
    let result = if settings.simulation {
        match simulate(id, &settings) {
            Some(mut data) => {
                // Quick-added events show in simulation too.
                if let (true, Some(list)) = (id == "calendar", data["events"].as_array_mut()) {
                    list.extend(local_events(app.db()));
                }
                ProviderResult::new(id, "simulated", Some(data), None)
            }
            None => ProviderResult::new(id, "error", None, Some(format!("unknown provider '{id}'"))),
        }
    } else {
        let ctx = Ctx { app: app.clone(), settings };
        match fetch_one(&ctx, id).await {
            Ok(Outcome::Data(data)) => ProviderResult::new(id, "ok", Some(data), None),
            Ok(Outcome::Unconfigured(hint)) => ProviderResult::new(id, "unconfigured", None, Some(hint)),
            Err(err) => {
                // Keep showing the last good data alongside the error (weather: even after a
                // restart while offline, from SQLite).
                let previous = CACHE.lock().get(id).and_then(|p| p.data.clone()).or_else(|| {
                    (id == "weather").then(|| ctx.kv_get(WEATHER_CACHE_KEY)).flatten().and_then(|s| serde_json::from_str(&s).ok())
                });
                ProviderResult::new(id, "error", previous, Some(err))
            }
        }
    };
    if id == "weather" && result.status == "ok" {
        if let Some(data) = result.data.as_ref().and_then(|d| serde_json::to_string(d).ok()) {
            let _ = app.db().kv_set(WEATHER_CACHE_KEY, &data);
        }
    }
    CACHE.lock().insert(id.to_string(), result.clone());
    app.emit("provider:update", serde_json::to_value(&result).unwrap_or_default());
    result
}

/// Sequential on purpose: unconfigured providers return instantly, and serial requests keep
/// lucent a polite API citizen.
pub async fn refresh_all(app: &HostRef) {
    for id in PROVIDERS {
        refresh(app, id).await;
    }
}

/// The poll loop: every provider now, then each `pollMinutes` (weather every 30 min). Runs forever on the caller's
/// Tokio runtime (Tauri's async runtime, or the native app's own).
pub async fn run(app: HostRef) {
    {
        let mut minute: u64 = 0;
        refresh_all(&app).await;
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            minute += 1;
            let (poll, simulation) = {
                let s = app.settings();
                (s.providers.poll_minutes.max(1) as u64, s.simulation)
            };
            // Simulation refreshes every minute so drifting values exercise the automations.
            if simulation || minute % poll == 0 {
                refresh_all(&app).await;
            } else if minute % 30 == 0 {
                refresh(&app, "weather").await;
            }
        }
    }
}

#[cfg(test)]
mod geo_tests {
    use super::*;

    #[test]
    fn the_geocoder_gets_a_language_it_can_match_the_query_against() {
        // A Cyrillic name with `fr` returns nothing, so a Russian UI must send `ru`, not a fallback.
        assert_eq!(geo_language("ru"), "ru");
        assert_eq!(geo_language("en"), "en");
        assert_eq!(geo_language("uk"), "en");
        assert_eq!(geo_language(""), "en");
    }
}

