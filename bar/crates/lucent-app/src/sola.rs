//! What Sola OS shares with its bar: the accent colour, a light or dark look, and the weather city. Sola OS writes
//! `%APPDATA%\\sola-bar\\sola.json` before it starts the bar, and again when one of them changes.
//!
//! Only a value that changed *in Sola OS* since the last read is taken: what the user picked in the bar's own settings
//! stays until then.

use lucent_core::storage::db::{self, Db};
use lucent_core::storage::settings::Settings;
use serde_json::Value;

const FILE: &str = "sola.json";
/// The last content applied (`kv`).
const SEEN: &str = "sola_seen";

/// Reads the file into `s`. True when something changed.
pub fn sync(db: &Db, s: &mut Settings) -> bool {
    let Ok(text) = std::fs::read_to_string(db::data_dir().join(FILE)) else { return false };
    let Ok(new) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else { return false };
    let seen = db.kv_get(SEEN).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
    let changed = apply(&new, &seen, s);
    if new != seen {
        let _ = db.kv_set(SEEN, &new.to_string());
    }
    changed
}

/// « Games » opens the Sola Launcher. False when the bar was not started by Sola OS.
pub fn open_games() -> bool {
    let Some(exe) = std::env::var_os("SOLA_OS_EXE") else { return false };
    std::process::Command::new(exe).arg("--games").spawn().is_ok()
}

/// The values of `new` that differ from `seen`, put into `s`. Pure.
fn apply(new: &Value, seen: &Value, s: &mut Settings) -> bool {
    let fresh = |k: &str| new.get(k).filter(|v| Some(*v) != seen.get(k));
    let mut changed = false;
    if let Some(hex) = fresh("accent").and_then(Value::as_str).filter(|h| h.len() == 7 && h.starts_with('#') && h[1..].bytes().all(|b| b.is_ascii_hexdigit())) {
        s.accent = hex.into();
        s.accent_windows = false;
        changed = true;
    }
    if let Some(light) = fresh("light").and_then(Value::as_bool) {
        s.theme = if light { "frost" } else { "liquid-glass" }.into();
        s.auto_theme = "off".into();
        changed = true;
    }
    if let Some(w) = fresh("weather") {
        if let (Some(lat), Some(lon), Some(city)) = (w["lat"].as_f64(), w["lon"].as_f64(), w["city"].as_str()) {
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
                (s.providers.weather_latitude, s.providers.weather_longitude) = (lat, lon);
                s.providers.weather_city = city.into();
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_what_sola_changed_is_taken() {
        let first = json!({ "accent": "#ff9f43", "light": false, "weather": { "lat": 45.75, "lon": 4.85, "city": "Lyon" } });
        let mut s = Settings::default();
        assert!(apply(&first, &Value::Null, &mut s));
        assert_eq!((s.accent.as_str(), s.providers.weather_city.as_str()), ("#ff9f43", "Lyon"));
        // The user's own theme stays while Sola's does not move, and follows once it does.
        s.theme = "teal".into();
        assert!(!apply(&first, &first, &mut s));
        let mut next = first.clone();
        next["accent"] = json!("#0a84ff");
        assert!(apply(&next, &first, &mut s));
        assert_eq!((s.accent.as_str(), s.theme.as_str()), ("#0a84ff", "teal"));
        next["light"] = json!(true);
        assert!(apply(&next, &first, &mut s));
        assert_eq!(s.theme, "frost");
    }

    #[test]
    fn nonsense_is_ignored() {
        let mut s = Settings::default();
        assert!(!apply(&json!({ "accent": "red", "light": 1, "weather": { "lat": 900, "lon": 0, "city": "x" } }), &Value::Null, &mut s));
        assert!(!apply(&json!([]), &Value::Null, &mut s));
        assert_eq!(s.accent, Settings::default().accent);
    }
}
