//! Auto-réparation et mode jeu.
//!
//! Auto-réparation : chaque fenêtre de Sola OS signale « je suis vivante » toutes les 4 s
//! (`page_alive`). Toutes les 5 s, on vérifie :
//! - une fenêtre VISIBLE muette depuis 25 s (page figée) : rechargée (au plus une fois toutes les
//!   2 min par fenêtre, pour ne jamais boucler) ;
//! - le thread principal de Sola OS bloqué depuis 30 s : Sola OS se relance tout seul.
//! Après une veille (l'horloge a sauté), les compteurs repartent de zéro : pas de fausse alerte.
//!
//! Mode jeu : un jeu ou une vidéo en plein écran au premier plan → Sola OS ralentit ses boucles
//! internes, suspend ses relevés de fond et prévient les pages (l'Island met ses animations en pause).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use tauri::{Emitter, Manager};


pub const GAME_EVENT: &str = "sola://game";

static ALIVE: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static RELOADED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static GAME: AtomicBool = AtomicBool::new(false);
static FULLSCREEN: AtomicBool = AtomicBool::new(false);
/// Fin du dernier mode jeu : les pages, ralenties par Windows pendant le jeu, ont le temps de repartir.
static GAME_END: Mutex<Option<Instant>> = Mutex::new(None);
const AFTER_GAME: Duration = Duration::from_secs(90);

const PAGE_SILENT: Duration = Duration::from_secs(25);
const MAIN_STUCK: Duration = Duration::from_secs(30);
const RELOAD_EVERY: Duration = Duration::from_secs(120);
/// Fenêtres toujours affichées qu'on surveille (les autres ne s'affichent qu'un instant).
const WATCHED: [&str; 4] = ["module-island", "module-menubar", "module-dock", "module-widgets"];

/// Un jeu (ou une vidéo) en plein écran est au premier plan.
pub fn game() -> bool {
    GAME.load(Ordering::Relaxed)
}

/// Appelé par chaque page toutes les 4 s.
pub fn alive(label: &str) {
    ALIVE.lock().unwrap().get_or_insert_with(HashMap::new).insert(label.to_string(), Instant::now());
}

fn reset_alive() {
    if let Some(m) = ALIVE.lock().unwrap().as_mut() {
        let now = Instant::now();
        for v in m.values_mut() {
            *v = now;
        }
    }
}

pub fn start() {
    std::thread::spawn(|| {
        // Laisser le temps au démarrage (création des fenêtres, chargement des pages).
        std::thread::sleep(Duration::from_secs(40));
        let mut last = SystemTime::now();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let now = SystemTime::now();
            let gap = now.duration_since(last).unwrap_or_default();
            last = now;
            if gap > Duration::from_secs(20) {
                reset_alive(); // sortie de veille
                continue;
            }
            update_game();
            // Pendant un jeu en plein écran (et juste après), Windows ralentit les fenêtres cachées :
            // une page muette n'est pas figée. Sans cette pause, Sola OS se relançait à tort après un jeu.
            let after_game = GAME_END.lock().unwrap().is_some_and(|t| t.elapsed() < AFTER_GAME);
            if FULLSCREEN.load(Ordering::Relaxed) || after_game {
                reset_alive();
                continue;
            }
            check();
        }
    });
}

fn update_game() {
    let app = crate::modules::screens::app();
    let wanted = crate::config::get(app).game_mode;
    let fs = crate::modules::hotcorners::exclusive_fullscreen() || crate::modules::hotcorners::fullscreen_app();
    // Plein écran (mode jeu activé ou non) : pause de la surveillance des pages, et 90 s après.
    if FULLSCREEN.swap(fs, Ordering::Relaxed) != fs {
        if !fs {
            *GAME_END.lock().unwrap() = Some(Instant::now());
        }
        reset_alive();
    }
    let on = wanted && fs;
    if GAME.swap(on, Ordering::Relaxed) != on {
        crate::config::log(if on { "mode jeu : activé (plein écran)" } else { "mode jeu : terminé" });
        let _ = app.emit(GAME_EVENT, on);
    }
}

fn check() {
    let app = crate::modules::screens::app();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let posted = app
        .run_on_main_thread(move || {
            let _ = tx.send(());
            reload_silent_pages();
        })
        .is_ok();
    if !posted {
        return;
    }
    if rx.recv_timeout(MAIN_STUCK).is_err() {
        restart_once("Sola OS ne répond plus depuis 30 s");
    }
}

/// Sur le thread principal : recharge les fenêtres visibles dont la page ne donne plus signe de vie.
fn reload_silent_pages() {
    let app = crate::modules::screens::app();
    let alive = ALIVE.lock().unwrap().clone().unwrap_or_default();
    for (label, w) in app.webview_windows() {
        if !WATCHED.iter().any(|p| label.starts_with(p)) {
            continue;
        }
        // « Afficher le bureau » (Win+D) peut réduire la barre, le Dock ou l'Island : ils reviennent.
        if w.is_minimized().unwrap_or(false) {
            #[cfg(windows)]
            if let Ok(h) = w.hwnd() {
                use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
                unsafe {
                    let _ = ShowWindow(windows::Win32::Foundation::HWND(h.0 as _), SW_SHOWNOACTIVATE);
                }
                crate::config::log(&format!("{label} réduite par Windows : remise à l'écran"));
            }
            continue;
        }
        if !w.is_visible().unwrap_or(false) {
            continue;
        }
        // Jamais vue vivante (page encore en chargement au démarrage) : on attend qu'elle le soit.
        let Some(seen) = alive.get(&label) else { continue };
        if seen.elapsed() < PAGE_SILENT {
            continue;
        }
        let mut rel = RELOADED.lock().unwrap();
        let rel = rel.get_or_insert_with(HashMap::new);
        if let Some(t) = rel.get(&label) {
            if t.elapsed() < RELOAD_EVERY {
                // Déjà rechargée et toujours muette : le processus des pages est figé (une page ne
                // peut plus rien exécuter). Seul un redémarrage complet répare.
                if t.elapsed() >= PAGE_SILENT {
                    restart_once(&format!("{label} toujours figée après rechargement"));
                }
                continue;
            }
        }
        rel.insert(label.clone(), Instant::now());
        crate::config::log(&format!("auto-réparation : {label} ne répondait plus, rechargée"));
        let _ = w.reload();
        ALIVE.lock().unwrap().get_or_insert_with(HashMap::new).insert(label.clone(), Instant::now());
    }
}

/// Redémarre au plus une fois toutes les 10 min (marque dans le dossier de Sola) : jamais de boucle.
fn restart_once(why: &str) {
    let app = crate::modules::screens::app();
    let mark = crate::config::config_dir(app).join("watchdog-restart");
    let recent = std::fs::metadata(&mark)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|d| d < Duration::from_secs(600));
    if recent {
        crate::config::log(&format!("auto-réparation : {why} (redémarrage récent, on n'insiste pas)"));
        return;
    }
    let _ = std::fs::write(&mark, b"");
    crate::config::log(&format!("auto-réparation : {why}, redémarrage de Sola OS"));
    restart();
}

/// Relance Sola OS : un petit relais attend 2 s (que celui-ci soit fermé) puis le redémarre.
fn restart() {
    let Ok(exe) = std::env::current_exe() else { return };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("cmd");
        // Ligne de commande telle quelle (chemin entre guillemets, avec espaces possibles).
        cmd.raw_arg(format!("/C ping -n 3 127.0.0.1 >NUL & start \"\" \"{}\"", exe.display()));
        cmd.creation_flags(0x0800_0000); // sans fenêtre
        if cmd.spawn().is_ok() {
            std::process::exit(0);
        }
    }
    #[cfg(not(windows))]
    let _ = exe;
}
