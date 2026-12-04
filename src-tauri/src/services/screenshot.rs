//! Captures d'écran façon macOS.
//!
//! - Alt+Maj+4 : l'écran se fige, on trace un rectangle (Échap pour annuler).
//! - Alt+Maj+3 : tout l'écran où se trouve la souris.
//!
//! La capture est enregistrée dans Images › Captures d'écran et copiée dans le presse-papiers ;
//! une vignette apparaît quelques secondes en bas à droite (clic = ouvrir, glisser = déposer dans
//! une appli). Rien n'est envoyé nulle part.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub const ZONE_KEY: &str = "Alt+Shift+4";
pub const FULL_KEY: &str = "Alt+Shift+3";

/// Écran figé pendant la sélection : position et taille (pixels réels), image RGBA.
struct Frozen {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}
static FROZEN: Mutex<Option<Frozen>> = Mutex::new(None);
/// Capture de zone en cours (fichier de l'écran figé, horodatage) : la page la demande à son
/// chargement, car à la toute première capture elle n'est pas encore prête quand on la prévient.
static PENDING: Mutex<Option<(String, i64)>> = Mutex::new(None);

pub fn pending() -> Option<(String, i64)> {
    PENDING.lock().unwrap().clone()
}
/// Rectangle (pixels réels) de l'écran de la dernière capture : pour placer la vignette.
static MON: Mutex<(i32, i32, i32, i32)> = Mutex::new((0, 0, 0, 0));

/// Dernière vignette : la page la demande à son chargement (première capture : elle n'était pas prête).
static LAST_THUMB: Mutex<Option<Thumb>> = Mutex::new(None);

pub fn thumb_pending() -> Option<Thumb> {
    LAST_THUMB.lock().unwrap().take()
}

#[derive(Serialize, Clone)]
pub struct Thumb {
    path: String,
    image: String,
}

fn overlay_label() -> String {
    crate::modules::window_label("shot")
}
fn thumb_label() -> String {
    crate::modules::window_label("shotthumb")
}

/// Enregistre les deux raccourcis (appelé au démarrage).
pub fn start(app: &AppHandle) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    for k in [ZONE_KEY, FULL_KEY] {
        if let Err(e) = app.global_shortcut().register(k) {
            crate::config::log(&format!("captures : raccourci « {k} » refusé ({e})"));
        }
    }
}

/// Le raccourci appuyé est-il une capture ? (Sinon, c'est celui du Lanceur.)
pub fn handle_shortcut(app: &AppHandle, shortcut: &tauri_plugin_global_shortcut::Shortcut) -> bool {
    use std::str::FromStr;
    use tauri_plugin_global_shortcut::Shortcut;
    let is = |k: &str| Shortcut::from_str(k).is_ok_and(|s| &s == shortcut);
    if is(ZONE_KEY) || is(FULL_KEY) {
        // Alt+Maj+4 / Alt+Maj+3 : la touche du chiffre est prise par le raccourci, Windows ne voit que
        // « Alt relâché seul » et active la barre de menus de l'appli de devant. Une touche neutre l'évite.
        #[cfg(windows)]
        unsafe {
            use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
            keybd_event(0xE8, 0, Default::default(), 0);
            keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
        }
    }
    if is(ZONE_KEY) {
        zone(app);
        true
    } else if is(FULL_KEY) {
        full(app);
        true
    } else {
        false
    }
}

/// Écran sous la souris : (x, y, largeur, hauteur) en pixels réels.
fn monitor_under_cursor(app: &AppHandle) -> Option<tauri::Monitor> {
    let mons = crate::modules::screens::monitors(app);
    let c = app.cursor_position().ok();
    mons.iter()
        .find(|m| {
            c.is_some_and(|c| {
                let (p, s) = (m.position(), m.size());
                c.x >= p.x as f64 && c.x < (p.x + s.width as i32) as f64 && c.y >= p.y as f64 && c.y < (p.y + s.height as i32) as f64
            })
        })
        .or(mons.first())
        .cloned()
}

fn grab(m: &tauri::Monitor) -> Option<Frozen> {
    let (x, y) = (m.position().x, m.position().y);
    let (w, h) = (m.size().width as i32, m.size().height as i32);
    *MON.lock().unwrap() = (x, y, w, h);
    let rgba = crate::modules::glass::capture_rgba(x, y, w, h)?;
    Some(Frozen { w: w as u32, h: h as u32, rgba })
}

fn shots_dir(app: &AppHandle) -> PathBuf {
    let base = app.path().picture_dir().unwrap_or_else(|_| std::env::temp_dir());
    let dir = base.join("Captures d'écran");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// BMP 32 bits (instantané à écrire, contrairement au PNG) pour afficher l'écran figé.
pub(crate) fn write_bmp(path: &PathBuf, w: u32, h: u32, rgba: &[u8]) -> bool {
    let mut out = Vec::with_capacity(54 + rgba.len());
    let size = 54 + rgba.len() as u32;
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes()); // de haut en bas
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for p in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&[p[2], p[1], p[0], 255]);
    }
    std::fs::write(path, out).is_ok()
}

fn zone(app: &AppHandle) {
    let Some(m) = monitor_under_cursor(app) else { return };
    let Some(f) = grab(&m) else { return };
    let dir = crate::config::config_dir(app).join("shots");
    let _ = std::fs::create_dir_all(&dir);
    let frozen = dir.join("ecran.bmp");
    if !write_bmp(&frozen, f.w, f.h, &f.rgba) {
        return;
    }
    *FROZEN.lock().unwrap() = Some(f);
    let win = match app.get_webview_window(&overlay_label()) {
        Some(w) => w,
        None => match WebviewWindowBuilder::new(app, overlay_label(), WebviewUrl::App("shot/index.html".into()))
            .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
            .title("Sola Capture")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                crate::config::log(&format!("captures : fenêtre impossible ({e})"));
                return;
            }
        },
    };
    let _ = win.set_size(PhysicalSize::new(m.size().width, m.size().height));
    let _ = win.set_position(PhysicalPosition::new(m.position().x, m.position().y));
    let stamp = chrono::Local::now().timestamp_millis();
    *PENDING.lock().unwrap() = Some((frozen.to_string_lossy().to_string(), stamp));
    let _ = app.emit_to(overlay_label().as_str(), "shot://start", (frozen.to_string_lossy().to_string(), stamp));
    let _ = win.show();
    let _ = win.set_focus();
}

fn full(app: &AppHandle) {
    let Some(m) = monitor_under_cursor(app) else { return };
    let Some(f) = grab(&m) else { return };
    save_and_show(app, f.w, f.h, f.rgba);
}

/// Fin de la sélection (rectangle en pixels réels de l'écran figé).
pub fn finish(app: &AppHandle, x: u32, y: u32, w: u32, h: u32) {
    *PENDING.lock().unwrap() = None;
    cancel(app);
    let Some(f) = FROZEN.lock().unwrap().take() else { return };
    let (x, y) = (x.min(f.w.saturating_sub(1)), y.min(f.h.saturating_sub(1)));
    let (w, h) = (w.min(f.w - x), h.min(f.h - y));
    if w < 4 || h < 4 {
        return;
    }
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let start = ((row * f.w + x) * 4) as usize;
        out.extend_from_slice(&f.rgba[start..start + (w * 4) as usize]);
    }
    let app = app.clone();
    std::thread::spawn(move || save_and_show(&app, w, h, out));
}

pub fn cancel(app: &AppHandle) {
    *PENDING.lock().unwrap() = None;
    if let Some(w) = app.get_webview_window(&overlay_label()) {
        let _ = w.hide();
    }
}

fn save_and_show(app: &AppHandle, w: u32, h: u32, rgba: Vec<u8>) {
    let Some(png) = crate::services::clipboard::encode_png(w, h, &rgba) else { return };
    let name = chrono::Local::now().format("Capture d'écran %Y-%m-%d à %H.%M.%S.png").to_string();
    let path = shots_dir(app).join(name);
    if std::fs::write(&path, &png).is_err() {
        crate::config::log("captures : enregistrement impossible");
        return;
    }
    #[cfg(windows)]
    let _ = crate::services::clipboard::win::write_image(w, h, &rgba, &png);
    crate::config::log(&format!("captures : {} enregistrée", path.display()));
    show_thumb(app, path, &png);
}

fn show_thumb(app: &AppHandle, path: PathBuf, png: &[u8]) {
    use base64::Engine;
    let image = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png));
    let payload = Thumb { path: path.to_string_lossy().to_string(), image };
    *LAST_THUMB.lock().unwrap() = Some(payload.clone());
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let app = &app2;
        let win = match app.get_webview_window(&thumb_label()) {
            Some(w) => w,
            None => match WebviewWindowBuilder::new(app, thumb_label(), WebviewUrl::App("shot/thumb.html".into()))
                .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
                .title("Sola Capture (aperçu)")
                .inner_size(240.0, 170.0)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .focused(false)
                .visible(false)
                .build()
            {
                Ok(w) => w,
                Err(_) => return,
            },
        };
        let (mx, my, mw, mh) = *MON.lock().unwrap();
        let sf = win.scale_factor().unwrap_or(1.0);
        let (tw, th) = ((240.0 * sf) as i32, (170.0 * sf) as i32);
        let _ = win.set_position(PhysicalPosition::new(mx + mw - tw - (16.0 * sf) as i32, my + mh - th - (110.0 * sf) as i32));
        let _ = app.emit_to(thumb_label().as_str(), "shot://thumb", payload);
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
            if let Ok(h) = win.hwnd() {
                unsafe {
                    let _ = ShowWindow(HWND(h.0 as _), SW_SHOWNOACTIVATE);
                }
            }
        }
    });
}

pub fn hide_thumb(app: &AppHandle) {
    *LAST_THUMB.lock().unwrap() = None;
    if let Some(w) = app.get_webview_window(&thumb_label()) {
        let _ = w.hide();
    }
}
