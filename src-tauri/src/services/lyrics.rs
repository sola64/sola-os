//! Paroles depuis LRCLIB (lrclib.net) — portage de LyricsService.cs.
//! Base libre et gratuite, sans compte ni clé. Seuls l'artiste, le titre et la durée sont envoyés.
//! Le front reçoit le texte LRC brut (« [01:23.45] ligne ») et le synchronise lui-même.

use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

use super::winrt::http_get;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    pub synced: String,
    pub plain: String,
    pub instrumental: bool,
}

static CACHE: Mutex<Option<HashMap<String, Option<Lyrics>>>> = Mutex::new(None);

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// « Titre (feat. X) - Remastered 2011 » → « Titre ».
fn clean_title(t: &str) -> String {
    let mut s = t.to_string();
    for sep in [" - ", " (", " [", " feat.", " ft."] {
        if let Some(i) = s.to_lowercase().find(sep) {
            if i > 0 {
                s.truncate(i);
            }
        }
    }
    s.trim().to_string()
}

/// « Artiste, Autre & Encore » → « Artiste ».
fn clean_artist(a: &str) -> String {
    a.split([',', '&', ';']).next().unwrap_or(a).split(" feat").next().unwrap_or(a).trim().to_string()
}

fn from_json(v: &Value) -> Option<Lyrics> {
    let synced = v["syncedLyrics"].as_str().unwrap_or("").to_string();
    let plain = v["plainLyrics"].as_str().unwrap_or("").to_string();
    let instrumental = v["instrumental"].as_bool().unwrap_or(false);
    if !instrumental && synced.trim().is_empty() && plain.trim().is_empty() {
        return None;
    }
    let instrumental = instrumental && synced.trim().is_empty();
    Some(Lyrics { synced, plain, instrumental })
}

fn get(artist: &str, title: &str, duration: f64) -> Option<Lyrics> {
    let mut url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}",
        encode(artist),
        encode(title)
    );
    if duration > 1.0 {
        url += &format!("&duration={}", duration.round() as i64);
    }
    // 404 = pas trouvé (le client HTTP de Windows le signale comme une erreur).
    let text = http_get(&url).ok()?;
    from_json(&serde_json::from_str(&text).ok()?)
}

fn search(artist: &str, title: &str, duration: f64) -> Result<Option<Lyrics>, String> {
    let q = format!("{} {}", clean_artist(artist), clean_title(title)).trim().to_string();
    if q.is_empty() {
        return Ok(None);
    }
    let text = http_get(&format!("https://lrclib.net/api/search?q={}", encode(&q)))?;
    let items: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
    let has_synced = |e: &&Value| e["syncedLyrics"].as_str().is_some_and(|s| !s.trim().is_empty());
    let dur_ok = |e: &&Value| duration < 1.0 || e["duration"].as_f64().is_some_and(|d| (d - duration).abs() <= 3.0);
    let best = items
        .iter()
        .find(|e| has_synced(e) && dur_ok(e))
        .or_else(|| items.iter().find(has_synced))
        .or_else(|| items.first());
    Ok(best.and_then(from_json))
}

pub fn find(artist: &str, title: &str, duration: f64) -> Result<Option<Lyrics>, String> {
    let key = format!("{artist}\n{title}").to_lowercase();
    if let Some(hit) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(&key).cloned()) {
        return Ok(hit);
    }
    let candidates = [
        (artist.to_string(), title.to_string()),
        (clean_artist(artist), clean_title(title)),
    ];
    let mut result = None;
    for (a, t) in candidates.iter() {
        if let Some(l) = get(a, t, duration) {
            result = Some(l);
            break;
        }
    }
    if result.is_none() {
        result = search(artist, title, duration)?; // erreur réseau : pas de mise en cache
    }
    CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, result.clone());
    Ok(result)
}
