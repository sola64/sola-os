//! Repère le jeu en cours (un processus lancé depuis le dossier d'un jeu connu), compte le temps
//! de jeu et allume / éteint le Boost et le statut Discord au début et à la fin de la partie.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};

static RUNNING: AtomicBool = AtomicBool::new(false);

struct Current {
    id: String,
    name: String,
    start: i64,
    /// Secondes déjà enregistrées pour cette partie (sauvegarde toutes les minutes).
    saved: u64,
    since: Instant,
}

static CURRENT: Mutex<Option<Current>> = Mutex::new(None);
/// Jeu qu'on vient de lancer depuis le Launcher : on regarde plus souvent pendant 2 min.
static EXPECT: Mutex<Option<Instant>> = Mutex::new(None);

pub fn current() -> Option<String> {
    CURRENT.lock().unwrap().as_ref().map(|c| c.id.clone())
}

/// Début de la partie en cours (secondes Unix).
pub fn started() -> Option<i64> {
    CURRENT.lock().unwrap().as_ref().map(|c| c.start)
}

pub fn expect(_app: &AppHandle, _id: &str) {
    *EXPECT.lock().unwrap() = Some(Instant::now());
}

/// Options du module (Boost, Discord…).
pub fn options(app: &AppHandle) -> serde_json::Value {
    crate::config::get(app).modules.get(crate::modules::games::ID).map(|m| m.options.clone()).unwrap_or_default()
}

pub fn start(app: &AppHandle) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    super::boost::recover(app);
    super::pad::start(app.clone());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        super::ensure_scanned(&app);
        let mut tick = 0u32;
        while RUNNING.load(Ordering::SeqCst) {
            let fast = EXPECT.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(120));
            std::thread::sleep(Duration::from_secs(if fast { 2 } else { 5 }));
            tick += 1;
            step(&app, tick);
        }
        stop_current(&app);
    });
}

pub fn stop(app: &AppHandle) {
    RUNNING.store(false, Ordering::SeqCst);
    super::pad::stop();
    stop_current(app);
}

fn step(app: &AppHandle, tick: u32) {
    let games = super::games();
    if games.is_empty() {
        return;
    }
    let procs = processes();
    let running_id = {
        let cur = CURRENT.lock().unwrap();
        cur.as_ref().map(|c| c.id.clone())
    };
    // Le jeu en cours tourne toujours ?
    let still = |id: &str| {
        games.iter().find(|g| g.id == id).is_some_and(|g| !g.dir.is_empty() && procs.iter().any(|p| p.starts_with(&g.dir) && game_exe(p)))
    };
    match running_id {
        Some(id) if still(&id) => {
            // Sauvegarde toutes les minutes (au cas où le PC s'éteint en pleine partie).
            if tick % 12 == 0 {
                flush(app, false);
            }
        }
        Some(_) => stop_current(app),
        None => {
            // Le dossier le plus précis gagne (un jeu dans le dossier d'un autre).
            let found = games
                .iter()
                .filter(|g| g.dir.len() > 4 && procs.iter().any(|p| p.starts_with(&g.dir) && game_exe(p)))
                .max_by_key(|g| g.dir.len());
            if let Some(g) = found {
                crate::config::log(&format!("jeux : partie de {} commencée", g.name));
                *CURRENT.lock().unwrap() = Some(Current { id: g.id.clone(), name: g.name.clone(), start: super::now(), saved: 0, since: Instant::now() });
                update_last(app, &g.id);
                let opts = options(app);
                if opts["boost"].as_bool().unwrap_or(true) {
                    super::boost::on(app, &opts);
                }
                if opts["discord"].as_bool().unwrap_or(false) {
                    super::discord::playing(&opts, g);
                }
                let _ = app.emit(super::RUNNING_EVENT, Some(g.id.clone()));
            }
        }
    }
}

/// Pas les outils qui traînent dans le dossier d'un jeu (rapport de plantage, installeur…).
fn game_exe(path: &str) -> bool {
    let exe = path.rsplit('\\').next().unwrap_or(path);
    !["crash", "unins", "setup", "redist", "install", "update", "report", "vc_", "dxsetup", "launcherpatcher"]
        .iter()
        .any(|w| exe.contains(w))
}

fn update_last(app: &AppHandle, id: &str) {
    let t = super::now();
    super::update_stats(app, |s| s.games.entry(id.to_string()).or_default().last = t);
}

/// Enregistre le temps joué depuis la dernière sauvegarde. `end` : la partie est finie.
fn flush(app: &AppHandle, end: bool) {
    let mut cur = CURRENT.lock().unwrap();
    let Some(c) = cur.as_mut() else { return };
    let total = c.since.elapsed().as_secs();
    let add = total.saturating_sub(c.saved);
    c.saved = total;
    let (id, start) = (c.id.clone(), c.start);
    drop(cur);
    super::update_stats(app, |s| {
        let g = s.games.entry(id.clone()).or_default();
        g.total += add;
        g.last = super::now();
        // Une seule ligne par partie dans l'historique, mise à jour au fil de l'eau.
        match s.sessions.iter_mut().rev().find(|x| x.game == id && x.start == start) {
            Some(x) => x.secs = total,
            None if total >= 30 || end => s.sessions.push(super::Session { game: id.clone(), start, secs: total }),
            None => {}
        }
        if end {
            // Les parties de moins de 30 s (lancement raté) ne comptent pas dans l'historique.
            s.sessions.retain(|x| !(x.game == id && x.start == start && x.secs < 30));
        }
    });
}

fn stop_current(app: &AppHandle) {
    if CURRENT.lock().unwrap().is_none() {
        return;
    }
    flush(app, true);
    if let Some(c) = CURRENT.lock().unwrap().take() {
        crate::config::log(&format!("jeux : partie de {} terminée ({} min)", c.name, c.since.elapsed().as_secs() / 60));
    }
    super::boost::off(app);
    super::discord::clear();
    let _ = app.emit(super::RUNNING_EVENT, None::<String>);
    let _ = app.emit(super::CHANGED_EVENT, ());
}

/// Chemins complets (minuscules) des processus en cours.
#[cfg(windows)]
fn processes() -> Vec<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            if e.th32ProcessID > 4 {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                    let mut buf = [0u16; 520];
                    let mut len = buf.len() as u32;
                    if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                        out.push(String::from_utf16_lossy(&buf[..len as usize]).to_lowercase());
                    }
                    let _ = CloseHandle(h);
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
fn processes() -> Vec<String> {
    vec![]
}
