//! Statut Discord (« Rich Presence ») par le canal local de l'appli Discord : le jeu en cours,
//! le temps écoulé et sa jaquette. Rien ne passe par Internet depuis Sola OS.
//!
//! Discord exige un « identifiant d'application » (gratuit, créé une fois sur
//! discord.com/developers) : c'est son nom qui s'affiche en gras (« Joue à Sola OS »).

use std::io::{Read, Write};
use std::sync::Mutex;

use serde_json::json;

static PIPE: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn frame(op: u32, body: &serde_json::Value) -> Vec<u8> {
    let s = body.to_string();
    let mut v = Vec::with_capacity(8 + s.len());
    v.extend_from_slice(&op.to_le_bytes());
    v.extend_from_slice(&(s.len() as u32).to_le_bytes());
    v.extend_from_slice(s.as_bytes());
    v
}

fn read_frame(f: &mut std::fs::File) -> Option<serde_json::Value> {
    let mut head = [0u8; 8];
    f.read_exact(&mut head).ok()?;
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > 1 << 20 {
        return None;
    }
    let mut body = vec![0u8; len];
    f.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn connect(client_id: &str) -> Option<std::fs::File> {
    for i in 0..10 {
        let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")) else { continue };
        if f.write_all(&frame(0, &json!({ "v": 1, "client_id": client_id }))).is_err() {
            continue;
        }
        let ready = read_frame(&mut f);
        if ready.as_ref().is_some_and(|r| r["evt"] == "READY") {
            return Some(f);
        }
        crate::config::log(&format!("discord : connexion refusée ({})", ready.map(|r| r["data"]["message"].to_string()).unwrap_or_default()));
        return None;
    }
    None
}

/// Le jeu `g` vient de commencer.
pub fn playing(opts: &serde_json::Value, g: &super::Game) {
    let client_id = opts["discordAppId"].as_str().unwrap_or_default().trim().to_string();
    if client_id.is_empty() || !client_id.chars().all(|c| c.is_ascii_digit()) {
        return;
    }
    let g = g.clone();
    std::thread::spawn(move || {
        let mut pipe = PIPE.lock().unwrap();
        if pipe.is_none() {
            *pipe = connect(&client_id);
        }
        let Some(f) = pipe.as_mut() else { return };
        let mut activity = json!({
            "details": g.name,
            "state": "Sur Sola OS",
            "timestamps": { "start": super::now() },
        });
        if let Some(id) = g.steam_app {
            activity["assets"] = json!({
                "large_image": format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg"),
                "large_text": g.name,
            });
        }
        let msg = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": format!("sola-{}", super::now()),
        });
        if f.write_all(&frame(1, &msg)).is_err() || read_frame(f).is_none() {
            *pipe = None;
            return;
        }
        crate::config::log(&format!("discord : statut « {} »", g.name));
    });
}

/// Fin de partie : on ferme le canal, Discord efface le statut tout seul.
pub fn clear() {
    std::thread::spawn(|| {
        let mut pipe = PIPE.lock().unwrap();
        if let Some(mut f) = pipe.take() {
            let msg = json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id() }, "nonce": format!("sola-{}", super::now()) });
            let _ = f.write_all(&frame(1, &msg));
            let _ = read_frame(&mut f);
        }
    });
}
