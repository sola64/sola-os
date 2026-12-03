//! Météo via Open-Meteo (gratuit, sans compte ni clé) — portage de WeatherService.cs.
//! Seuls le nom de la ville (une fois, pour trouver ses coordonnées) puis ses coordonnées
//! sont envoyés. Rafraîchie toutes les 15 minutes.

use serde::Serialize;
use serde_json::Value;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use super::winrt::http_get;
use crate::config;

pub const EVENT: &str = "sola://weather";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    pub date: String,
    pub max: f64,
    pub min: f64,
    pub code: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Weather {
    pub place: String,
    pub temperature: f64,
    pub code: i64,
    pub is_day: bool,
    pub days: Vec<Day>,
}

#[derive(Default)]
pub struct WeatherService {
    tx: Mutex<Option<Sender<()>>>,
    pub state: Mutex<Option<Weather>>,
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Trouve une ville → "lat;lon;Nom, Pays".
pub fn geocode(city: &str) -> Result<String, String> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=fr&format=json",
        encode(city.trim())
    );
    let v: Value = serde_json::from_str(&http_get(&url)?).map_err(|e| e.to_string())?;
    let r = v["results"].get(0).ok_or_else(|| format!("Ville introuvable : {city}"))?;
    let name = r["name"].as_str().unwrap_or(city);
    let country = r["country"].as_str().unwrap_or("");
    let label = if country.is_empty() { name.to_string() } else { format!("{name}, {country}") };
    Ok(format!("{};{};{}", r["latitude"].as_f64().unwrap_or(0.0), r["longitude"].as_f64().unwrap_or(0.0), label))
}

fn fetch(location: &str) -> Result<Weather, String> {
    let parts: Vec<&str> = location.splitn(3, ';').collect();
    if parts.len() < 3 {
        return Err("emplacement invalide".into());
    }
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}\
         &current=temperature_2m,weather_code,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=5",
        parts[0], parts[1]
    );
    let v: Value = serde_json::from_str(&http_get(&url)?).map_err(|e| e.to_string())?;
    let cur = &v["current"];
    let daily = &v["daily"];
    let days = daily["time"]
        .as_array()
        .map(|dates| {
            dates
                .iter()
                .enumerate()
                .map(|(i, d)| Day {
                    date: d.as_str().unwrap_or("").to_string(),
                    max: daily["temperature_2m_max"][i].as_f64().unwrap_or(0.0),
                    min: daily["temperature_2m_min"][i].as_f64().unwrap_or(0.0),
                    code: daily["weather_code"][i].as_i64().unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Weather {
        place: parts[2].to_string(),
        temperature: cur["temperature_2m"].as_f64().unwrap_or(0.0),
        code: cur["weather_code"].as_i64().unwrap_or(0),
        is_day: cur["is_day"].as_i64() == Some(1),
        days,
    })
}

pub fn refresh(app: &AppHandle) {
    if let Some(tx) = app.state::<WeatherService>().tx.lock().unwrap().as_ref() {
        let _ = tx.send(());
    }
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel::<()>();
    *app.state::<WeatherService>().tx.lock().unwrap() = Some(tx);
    let app = app.clone();
    std::thread::spawn(move || {
        let mut wait = Duration::from_secs(3);
        loop {
            match rx.recv_timeout(wait) {
                Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let location = config::get(&app)
                .modules
                .get("island")
                .and_then(|m| m.options["weatherLocation"].as_str().map(str::to_string))
                .unwrap_or_default();
            let result = if location.is_empty() { None } else { Some(fetch(&location)) };
            wait = Duration::from_secs(15 * 60);
            let weather = match result {
                Some(Ok(w)) => Some(w),
                Some(Err(e)) => {
                    config::log(&format!("météo : {e}"));
                    wait = Duration::from_secs(120); // réessai plus tôt
                    app.state::<WeatherService>().state.lock().unwrap().clone()
                }
                None => None,
            };
            *app.state::<WeatherService>().state.lock().unwrap() = weather.clone();
            let _ = app.emit(EVENT, weather);
        }
    });
}
