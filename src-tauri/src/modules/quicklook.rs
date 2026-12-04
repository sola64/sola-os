//! Fenêtre de l'Aperçu rapide (voir services/quicklook.rs). Créée à la première utilisation,
//! puis cachée et réutilisée. Centrée sur l'écran de la souris.

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::services::quicklook::Preview;

pub const SHOW_EVENT: &str = "quicklook://show";
const W: f64 = 780.0;
const H: f64 = 580.0;

fn label() -> String {
    super::window_label("quicklook")
}

pub fn open(app: &AppHandle, preview: Preview) {
    let win = match app.get_webview_window(&label()) {
        Some(w) => w,
        None => match WebviewWindowBuilder::new(app, label(), WebviewUrl::App("quicklook/index.html".into()))
            .additional_browser_args(super::screens::BROWSER_ARGS)
            .title("Aperçu rapide")
            .inner_size(W, H)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .maximizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .build()
        {
            Ok(w) => {
                let handle = app.clone();
                w.on_window_event(move |e| {
                    if let tauri::WindowEvent::Focused(false) = e {
                        hide(&handle);
                    }
                });
                w
            }
            Err(e) => {
                crate::config::log(&format!("aperçu rapide : fenêtre impossible ({e})"));
                return;
            }
        },
    };
    let mons = super::screens::monitors(app);
    let cursor = win.cursor_position().ok();
    let mon = mons
        .iter()
        .find(|m| {
            cursor.is_some_and(|c| {
                let (p, s) = (m.position(), m.size());
                c.x >= p.x as f64 && c.x < (p.x + s.width as i32) as f64 && c.y >= p.y as f64 && c.y < (p.y + s.height as i32) as f64
            })
        })
        .or(mons.first());
    if let Some(m) = mon {
        let sf = m.scale_factor();
        let x = m.position().x as f64 + (m.size().width as f64 - W * sf) / 2.0;
        let y = m.position().y as f64 + (m.size().height as f64 - H * sf) / 2.0;
        let _ = win.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    }
    let _ = app.emit_to(label().as_str(), SHOW_EVENT, preview);
    let _ = win.show();
    let _ = win.set_focus();
}

pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(&label()) {
        let _ = w.hide();
    }
}
