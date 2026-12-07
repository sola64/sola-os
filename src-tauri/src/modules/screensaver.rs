//! Économiseur d'écran façon macOS : après quelques minutes sans toucher au PC, l'heure en grand sur
//! le fond d'écran flouté (et le morceau en cours). Le moindre mouvement de souris ou une touche le
//! ferme.
//!
//! - Jamais pendant un jeu ou une vidéo en plein écran, ni quand une vidéo joue dans un navigateur ou
//!   un lecteur (YouTube, Netflix, VLC…) : on la regarde sans toucher au clavier.
//! - Les fenêtres (une par écran) sont créées à l'affichage puis détruites : rien en mémoire le reste
//!   du temps. Un seul fil surveille l'inactivité, toutes les 2 s.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub const ID: &str = "screensaver";
pub const HIDE_EVENT: &str = "screensaver://hide";

static ENABLED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Instant (GetTickCount) de l'affichage : une saisie postérieure le ferme.
static SHOWN_AT: AtomicU32 = AtomicU32::new(0);

pub fn default_options() -> Value {
    json!({ "minutes": 5 })
}

fn label(i: usize) -> String {
    format!("{}-{i}", super::window_label(ID))
}

fn minutes(app: &AppHandle) -> u64 {
    crate::config::get(app)
        .modules
        .get(ID)
        .and_then(|m| m.options["minutes"].as_u64())
        .unwrap_or(5)
        .clamp(1, 120)
}

pub fn open(_app: &AppHandle) -> tauri::Result<()> {
    ENABLED.store(true, Ordering::Relaxed);
    if !RUNNING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(watch);
    }
    Ok(())
}

pub fn close(app: &AppHandle, _id: &str) {
    ENABLED.store(false, Ordering::Relaxed);
    hide(app);
}

pub fn on_options(_app: &AppHandle) {}

/// Secondes depuis la dernière action au clavier ou à la souris (Petit nuage s'endort).
pub fn idle_secs() -> u64 {
    let (last, now) = input_times();
    (now.wrapping_sub(last) / 1000) as u64
}

/// (instant de la dernière saisie, instant actuel), en ms depuis le démarrage de Windows.
#[cfg(windows)]
fn input_times() -> (u32, u32) {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        let now = GetTickCount();
        if GetLastInputInfo(&mut info).as_bool() {
            (info.dwTime, now)
        } else {
            (now, now)
        }
    }
}

#[cfg(not(windows))]
fn input_times() -> (u32, u32) {
    (0, 0)
}

fn watch() {
    let app = super::screens::app();
    let mut pads = PadWatch::default();
    loop {
        let shown = SHOWN.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(if shown { 150 } else { 2000 }));
        let (mut last, now) = input_times();
        // Une manette ne compte pas comme une saisie pour Windows : on la surveille nous-mêmes.
        if let Some(t) = pads.activity(now) {
            last = if now.wrapping_sub(t) < now.wrapping_sub(last) { t } else { last };
        }
        if shown {
            // Une saisie après l'affichage (avec un court délai pour le bouton « Aperçu ») le ferme.
            let at = SHOWN_AT.load(Ordering::SeqCst);
            if last.wrapping_sub(at) as i32 > 600 || !ENABLED.load(Ordering::Relaxed) && !PREVIEW.load(Ordering::Relaxed) {
                hide(app);
            }
            continue;
        }
        if !ENABLED.load(Ordering::Relaxed) {
            continue;
        }
        let idle = now.wrapping_sub(last) as u64;
        if idle >= minutes(app) * 60_000 && allowed(app) {
            show(app);
        }
    }
}

static PREVIEW: AtomicBool = AtomicBool::new(false);

/// Pas pendant un jeu, une vidéo en plein écran, ni une vidéo qui joue dans un navigateur ou un lecteur.
fn allowed(app: &AppHandle) -> bool {
    if super::hotcorners::fullscreen_app() || super::hotcorners::exclusive_fullscreen() {
        return false;
    }
    // Une appli demande à Windows de garder l'écran allumé (vidéo, jeu, présentation…) : comme
    // l'économiseur de Windows, on n'apparaît pas.
    if display_required() {
        return false;
    }
    let st = app.state::<crate::services::music::MusicService>().state.lock().unwrap().clone();
    if st.playing {
        let id = st.app_id.to_lowercase();
        const VIDEO: [&str; 14] = [
            "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "vlc", "mpc", "potplayer", "netflix", "primevideo", "disney",
            "zunevideo", "media.player",
        ];
        if VIDEO.iter().any(|v| id.contains(v)) {
            return false;
        }
    }
    true
}

/// Affiche l'économiseur sur chaque écran (sans voler le focus : la saisie suivante le ferme).
pub fn show(app: &AppHandle) {
    if SHOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    SHOWN_AT.store(input_times().1, Ordering::SeqCst);
    let _ = app.run_on_main_thread(|| {
        let app = super::screens::app();
        for (i, m) in super::screens::monitors(app).iter().enumerate() {
            let win = match app.get_webview_window(&label(i)) {
                Some(w) => w,
                None => match WebviewWindowBuilder::new(app, label(i), WebviewUrl::App("screensaver/index.html".into()))
                    .additional_browser_args(super::screens::BROWSER_ARGS)
                    .title("Sola Économiseur d'écran")
                    .inner_size(800.0, 600.0)
                    .decorations(false)
                    .transparent(true)
                    .shadow(false)
                    .resizable(false)
                    .maximizable(false)
                    .minimizable(false)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .focused(false)
                    .visible(false)
                    .build()
                {
                    Ok(w) => w,
                    Err(e) => {
                        crate::config::log(&format!("économiseur : fenêtre impossible ({e})"));
                        continue;
                    }
                },
            };
            let _ = win.set_size(PhysicalSize::new(m.size().width, m.size().height));
            let _ = win.set_position(PhysicalPosition::new(m.position().x, m.position().y));
            show_no_activate(&win);
        }
    });
}

/// Fondu de sortie côté page, puis destruction des fenêtres.
pub fn hide(app: &AppHandle) {
    if !SHOWN.swap(false, Ordering::SeqCst) {
        return;
    }
    PREVIEW.store(false, Ordering::Relaxed);
    let _ = app.emit(HIDE_EVENT, ());
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(320));
        let _ = super::screens::app().run_on_main_thread(|| {
            if SHOWN.load(Ordering::SeqCst) {
                return; // réaffiché entre-temps
            }
            let app = super::screens::app();
            for (label, w) in app.webview_windows() {
                if label.starts_with(&super::window_label(ID)) {
                    let _ = w.destroy();
                }
            }
        });
    });
}

/// Bouton « Aperçu » des Réglages (fonctionne même si l'économiseur est désactivé).
pub fn preview(app: &AppHandle) {
    PREVIEW.store(true, Ordering::Relaxed);
    if !RUNNING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(watch);
    }
    show(app);
}

fn show_no_activate(win: &tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
        };
        if let Ok(h) = win.hwnd() {
            let h = HWND(h.0 as _);
            unsafe {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                // Au-dessus de la barre des menus et du Dock (eux aussi « toujours au premier plan »).
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = win.show();
}

/// Une appli a-t-elle demandé que l'écran reste allumé (ES_DISPLAY_REQUIRED) ?
#[cfg(windows)]
fn display_required() -> bool {
    use windows::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState};
    let mut state: u32 = 0;
    let ok = unsafe {
        CallNtPowerInformation(SystemExecutionState, None, 0, Some(&mut state as *mut u32 as *mut core::ffi::c_void), 4)
    };
    ok.is_ok() && state & 0x2 != 0
}
#[cfg(not(windows))]
fn display_required() -> bool {
    false
}

/// Activité des manettes (XInput : manettes Xbox et celles que Steam présente comme telles).
#[derive(Default)]
struct PadWatch {
    packets: [u32; 4],
    last_active: Option<u32>,
}

impl PadWatch {
    /// Instant (GetTickCount) du dernier mouvement de manette vu, s'il y en a eu un.
    fn activity(&mut self, now: u32) -> Option<u32> {
        #[cfg(windows)]
        {
            use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
            for i in 0..4u32 {
                let mut st = XINPUT_STATE::default();
                if unsafe { XInputGetState(i, &mut st) } == 0 {
                    if st.dwPacketNumber != self.packets[i as usize] {
                        if self.packets[i as usize] != 0 {
                            self.last_active = Some(now);
                        }
                        self.packets[i as usize] = st.dwPacketNumber;
                    }
                }
            }
        }
        #[cfg(not(windows))]
        let _ = now;
        self.last_active
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore]
    fn live_display_required() {
        println!("ECRAN_REQUIS {}", super::display_required());
    }
}
