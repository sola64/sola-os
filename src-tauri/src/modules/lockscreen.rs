//! Écran de verrouillage Sola (façon macOS) : grande horloge, date, fond d'écran, musique en cours.
//!
//! Ouvert par « Verrouiller l'écran » (menu Sola de la barre des menus, coin actif). Ce n'est qu'un
//! rideau : la vraie sécurité reste celle de Windows, Sola OS ne voit jamais aucun mot de passe.
//! - Glisser vers le haut (ou une touche) : le vrai verrouillage de Windows prend le relais (PIN,
//!   Windows Hello…), puis le rideau s'efface derrière lui.
//! - Toute tentative d'en sortir autrement (Alt+Tab, touche Windows, Ctrl+Alt+Suppr, Gestionnaire des
//!   tâches…) verrouille Windows aussitôt : on ne peut jamais utiliser le PC sans passer par Windows.
//! Win+L reste le verrouillage direct de Windows (Windows ne laisse aucune appli le remplacer).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub const SHOW_EVENT: &str = "lock://show";

static ACTIVE: AtomicBool = AtomicBool::new(false);
static GUARD: AtomicBool = AtomicBool::new(false);
static HWNDS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

fn label(i: usize) -> String {
    super::window_label(&format!("lock-{i}"))
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Le rideau Sola est-il voulu (réglage) ? Sinon « Verrouiller » = verrouillage direct de Windows.
pub fn wanted(app: &AppHandle) -> bool {
    crate::config::get(app).lock_screen
}

/// Affiche le rideau sur tous les écrans. Sur le thread de l'interface.
pub fn show(app: &AppHandle) {
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    let mons = super::screens::monitors(app);
    let mut hwnds = Vec::new();
    for (i, m) in mons.iter().enumerate() {
        let win = match app.get_webview_window(&label(i)) {
            Some(w) => w,
            None => match WebviewWindowBuilder::new(app, label(i), WebviewUrl::App("lock/index.html".into()))
                .additional_browser_args(super::screens::BROWSER_ARGS)
                .title("Sola Verrouillage")
                .decorations(false)
                .resizable(false)
                .maximizable(false)
                .minimizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .shadow(false)
                .visible(false)
                .build()
            {
                Ok(w) => {
                    // Alt+F4 ne ferme pas le rideau.
                    w.on_window_event(|e| {
                        if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                            api.prevent_close();
                        }
                    });
                    w
                }
                Err(e) => {
                    crate::config::log(&format!("verrouillage : fenêtre impossible ({e}), verrouillage de Windows"));
                    ACTIVE.store(false, Ordering::SeqCst);
                    let _ = crate::services::status::power("lock_windows");
                    return;
                }
            },
        };
        let _ = win.set_position(PhysicalPosition::new(m.position().x, m.position().y));
        let _ = win.set_size(PhysicalSize::new(m.size().width, m.size().height));
        let _ = app.emit_to(label(i).as_str(), SHOW_EVENT, i == 0);
        let _ = win.show();
        #[cfg(windows)]
        if let Ok(h) = win.hwnd() {
            hwnds.push(h.0 as isize);
        }
    }
    if let Some(w) = app.get_webview_window(&label(0)) {
        let _ = w.set_focus();
    }
    *HWNDS.lock().unwrap() = hwnds;
    crate::config::log("verrouillage : rideau Sola affiché");
    start_guard();
}

/// Glissé vers le haut : Windows verrouille pour de vrai, puis le rideau s'efface derrière.
pub fn unlock(app: &AppHandle) {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    // D'abord retirer le rideau, puis verrouiller : verrouiller pendant qu'une fenêtre plein écran
    // « toujours devant » est au premier plan retardait l'écran de Windows de 20 à 30 s (écran noir).
    // La page s'est déjà fondue au noir : le bureau n'apparaît qu'une fraction de seconde au plus.
    // Le rideau est détruit (pas seulement caché), puis on laisse un tiers de seconde à Windows
    // avant de verrouiller : tant qu'il croit voir une appli plein écran, son écran de verrouillage
    // n'apparaît qu'au bout de 15 à 30 s (écran noir « Code PIN »), alors que Win+L est instantané.
    crate::config::log(&format!("verrouillage : glissé (état Windows avec le rideau : {})", notification_state()));
    super::screens::on_main(app, destroy_all);
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(350));
        crate::config::log(&format!("verrouillage : rideau retiré (état Windows : {}), verrouillage", notification_state()));
        lock_windows();
    });
}

fn destroy_all(app: &AppHandle) {
    for (label, w) in app.webview_windows() {
        if label.starts_with(&super::window_label("lock-")) {
            let _ = w.destroy();
        }
    }
    HWNDS.lock().unwrap().clear();
}

/// Ce que Windows croit voir (plein écran, présentation…) : sert au diagnostic dans le journal.
fn notification_state() -> String {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Shell::SHQueryUserNotificationState;
        return match SHQueryUserNotificationState() {
            Ok(s) => match s.0 {
                1 => "rien".into(),
                2 => "occupé (plein écran)".into(),
                3 => "jeu plein écran".into(),
                4 => "présentation".into(),
                5 => "normal".into(),
                6 => "appli plein écran".into(),
                7 => "Ne pas déranger".into(),
                n => format!("{n}"),
            },
            Err(e) => format!("inconnu ({e})"),
        };
    }
    #[cfg(not(windows))]
    String::new()
}

fn lock_windows() {
    if let Err(e) = crate::services::status::power("lock_windows") {
        crate::config::log(&format!("verrouillage : Windows refuse ({e})"));
    }
}

/// Surveille le premier plan : si autre chose que le rideau passe devant, Windows verrouille aussitôt.
fn start_guard() {
    if GUARD.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // Laisser au rideau le temps de prendre le premier plan.
        std::thread::sleep(Duration::from_millis(900));
        let mut strikes = 0;
        while ACTIVE.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(120));
            let ours = {
                #[cfg(windows)]
                unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GA_ROOT};
                    let fg = GetForegroundWindow();
                    let root = GetAncestor(fg, GA_ROOT);
                    let list = HWNDS.lock().unwrap();
                    !fg.is_invalid() && (list.contains(&(fg.0 as isize)) || list.contains(&(root.0 as isize)))
                }
                #[cfg(not(windows))]
                true
            };
            strikes = if ours { 0 } else { strikes + 1 };
            if strikes >= 2 {
                crate::config::log("verrouillage : sortie du rideau détectée, verrouillage de Windows");
                let app = super::screens::app();
                unlock(app);
                break;
            }
        }
        GUARD.store(false, Ordering::SeqCst);
    });
}
