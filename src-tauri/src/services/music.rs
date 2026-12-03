//! Service musique : ce qui joue dans n'importe quelle appli (Spotify, navigateur, VLC…)
//! via les « System Media Transport Controls » de Windows (comme NotchIsland / le volet de volume).
//!
//! Un thread interroge la session active chaque seconde (et tout de suite après une commande).
//! Il émet `sola://music` (état, sans l'image) quand quelque chose change, et `sola://music-art`
//! (pochette en data URL) seulement quand la pochette change.

use base64::Engine;
use serde::Serialize;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::config;

pub const EVENT: &str = "sola://music";
pub const ART_EVENT: &str = "sola://music-art";

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MusicState {
    pub has_session: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub app_id: String,
    pub app_name: String,
    /// Secondes, au moment `updated_at`.
    pub position: f64,
    /// Secondes (0 = inconnue, ex. certains navigateurs).
    pub duration: f64,
    /// ms depuis l'époque Unix : le front extrapole la position quand ça joue.
    pub updated_at: f64,
    pub art_version: u32,
    pub can_seek: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlayerInfo {
    pub app_id: String,
    pub name: String,
}

pub enum Command {
    Toggle,
    Next,
    Prev,
    Seek(f64),
    Refresh,
}

#[derive(Default)]
pub struct MusicService {
    tx: Mutex<Option<Sender<Command>>>,
    pub state: Mutex<MusicState>,
    pub art: Mutex<Option<String>>,
    pub players: Mutex<Vec<PlayerInfo>>,
}

pub fn send(app: &AppHandle, cmd: Command) {
    if let Some(tx) = app.state::<MusicService>().tx.lock().unwrap().as_ref() {
        let _ = tx.send(cmd);
    }
}

/// Nom lisible d'une appli à partir de son identifiant SMTC.
pub fn friendly_name(app_id: &str) -> String {
    let l = app_id.to_lowercase();
    let known = [
        ("spotify", "Spotify"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("308046b0af4a39cb", "Firefox"),
        ("opera", "Opera"),
        ("brave", "Brave"),
        ("vlc", "VLC"),
        ("deezer", "Deezer"),
        ("applemusic", "Apple Music"),
        ("zunemusic", "Lecteur multimédia"),
        ("discord", "Discord"),
        ("tidal", "TIDAL"),
    ];
    for (k, v) in known {
        if l.contains(k) {
            return v.to_string();
        }
    }
    let base = app_id.rsplit(['\\', '!']).next().unwrap_or(app_id);
    base.trim_end_matches(".exe").trim_end_matches(".EXE").to_string()
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    *app.state::<MusicService>().tx.lock().unwrap() = Some(tx);
    let app = app.clone();
    std::thread::spawn(move || run(app, rx));
}

#[cfg(windows)]
fn run(app: AppHandle, rx: Receiver<Command>) {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    // 100 ns depuis 1601 → ms depuis 1970.
    const EPOCH_DIFF: i64 = 116_444_736_000_000_000;

    let mut manager: Option<Manager> = None;
    let mut last_art_key = String::new();

    let pick = |m: &Manager| -> Option<Session> {
        let preferred = config::get(&app)
            .modules
            .get("island")
            .and_then(|c| c.options["player"].as_str().map(str::to_string))
            .unwrap_or_default();
        if !preferred.is_empty() {
            if let Ok(list) = m.GetSessions() {
                for s in list {
                    if s.SourceAppUserModelId().map(|id| id.to_string()).unwrap_or_default() == preferred {
                        return Some(s);
                    }
                }
            }
        }
        m.GetCurrentSession().ok().or_else(|| m.GetSessions().ok().and_then(|l| l.GetAt(0).ok()))
    };

    loop {
        // Commande reçue → on agit puis on rafraîchit tout de suite ; sinon, une fois par seconde.
        let cmd = match rx.recv_timeout(Duration::from_millis(1000)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };

        if manager.is_none() {
            manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
        }
        let Some(m) = manager.as_ref() else { continue };
        let session = pick(m);

        if let (Some(s), Some(cmd)) = (session.as_ref(), cmd) {
            let r = match cmd {
                Command::Toggle => s.TryTogglePlayPauseAsync().and_then(|o| o.join()),
                Command::Next => s.TrySkipNextAsync().and_then(|o| o.join()),
                Command::Prev => s.TrySkipPreviousAsync().and_then(|o| o.join()),
                Command::Seek(sec) => s
                    .TryChangePlaybackPositionAsync((sec * 10_000_000.0) as i64)
                    .and_then(|o| o.join()),
                Command::Refresh => Ok(true),
            };
            if r.is_ok() {
                std::thread::sleep(Duration::from_millis(120)); // laisse le lecteur réagir
            }
        }

        // Liste des lecteurs (pour le choix dans les réglages).
        let players: Vec<PlayerInfo> = m
            .GetSessions()
            .map(|l| {
                l.into_iter()
                    .filter_map(|s| s.SourceAppUserModelId().ok().map(|h| h.to_string()))
                    .map(|id| PlayerInfo { name: friendly_name(&id), app_id: id })
                    .collect()
            })
            .unwrap_or_default();
        *app.state::<MusicService>().players.lock().unwrap() = players;

        let mut st = MusicState::default();
        if let Some(s) = session.as_ref() {
            st.has_session = true;
            st.app_id = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            st.app_name = friendly_name(&st.app_id);
            if let Ok(info) = s.GetPlaybackInfo() {
                st.playing = info.PlaybackStatus().ok() == Some(Status::Playing);
                st.can_seek = info
                    .Controls()
                    .and_then(|c| c.IsPlaybackPositionEnabled())
                    .unwrap_or(false);
            }
            if let Ok(t) = s.GetTimelineProperties() {
                let pos = t.Position().map(|d| d.Duration).unwrap_or(0) as f64 / 1e7;
                let end = t.EndTime().map(|d| d.Duration).unwrap_or(0) as f64 / 1e7;
                let upd = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
                st.position = pos.max(0.0);
                st.duration = end.max(0.0);
                st.updated_at = if upd > EPOCH_DIFF { ((upd - EPOCH_DIFF) / 10_000) as f64 } else { 0.0 };
            }
            if let Ok(props) = s.TryGetMediaPropertiesAsync().and_then(|o| o.join()) {
                st.title = props.Title().map(|h| h.to_string()).unwrap_or_default();
                st.artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();

                // Pochette : relue seulement quand le morceau change.
                let key = format!("{}|{}|{}", st.app_id, st.title, st.artist);
                if key != last_art_key {
                    last_art_key = key;
                    let art = props.Thumbnail().ok().and_then(|r| read_thumbnail(&r));
                    let svc = app.state::<MusicService>();
                    *svc.art.lock().unwrap() = art.clone();
                    let version = svc.state.lock().unwrap().art_version.wrapping_add(1);
                    st.art_version = version;
                    let _ = app.emit(ART_EVENT, serde_json::json!({ "version": version, "dataUrl": art }));
                }
            }
        } else {
            last_art_key.clear();
        }

        let svc = app.state::<MusicService>();
        if st.art_version == 0 {
            st.art_version = svc.state.lock().unwrap().art_version;
        }
        let changed = {
            let mut cur = svc.state.lock().unwrap();
            // La position avance toute seule : on ne réémet que si l'état « utile » change,
            // ou si la position a sauté (seek, morceau suivant).
            let expected = if cur.playing && cur.updated_at > 0.0 {
                cur.position + (now_ms() - cur.updated_at) / 1000.0
            } else {
                cur.position
            };
            let jumped = (st.position + if st.playing && st.updated_at > 0.0 {
                (now_ms() - st.updated_at) / 1000.0
            } else {
                0.0
            } - expected)
                .abs()
                > 2.0;
            let differs = cur.has_session != st.has_session
                || cur.playing != st.playing
                || cur.title != st.title
                || cur.artist != st.artist
                || cur.app_id != st.app_id
                || cur.duration != st.duration
                || cur.art_version != st.art_version
                || cur.can_seek != st.can_seek
                || jumped;
            *cur = st.clone();
            differs
        };
        if changed {
            let _ = app.emit(EVENT, &st);
        }
    }
}

#[cfg(windows)]
pub(crate) fn read_thumbnail(r: &windows::Storage::Streams::IRandomAccessStreamReference) -> Option<String> {
    use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
    let stream = r.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let buffer = Buffer::Create(size).ok()?;
    let filled = stream.ReadAsync(&buffer, size, InputStreamOptions::None).ok()?.join().ok()?;
    let len = filled.Length().ok()? as usize;
    let reader = DataReader::FromBuffer(&filled).ok()?;
    let mut bytes = vec![0u8; len];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { "image/png" } else { "image/jpeg" };
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}

#[cfg(not(windows))]
fn run(_: AppHandle, _: Receiver<Command>) {}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}
