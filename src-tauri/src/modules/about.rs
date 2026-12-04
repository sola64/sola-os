//! Fenêtre « À propos de ce PC » (comme « À propos de ce Mac ») : ouverte depuis le menu Sola de la
//! barre des menus. Créée à la première ouverture, puis cachée et réutilisée.

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const SHOW_EVENT: &str = "about://show";
const W: f64 = 640.0;
const H: f64 = 440.0;

fn label() -> String {
    super::window_label("about")
}

/// Sur le thread de l'interface.
pub fn open(app: &AppHandle) {
    let win = match app.get_webview_window(&label()) {
        Some(w) => w,
        None => match WebviewWindowBuilder::new(app, label(), WebviewUrl::App("about/index.html".into()))
            .additional_browser_args(super::screens::BROWSER_ARGS)
            .title("À propos de ce PC")
            .inner_size(W, H)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .maximizable(false)
            .visible(false)
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                crate::config::log(&format!("à propos : fenêtre impossible ({e})"));
                return;
            }
        },
    };
    // Centrée (un peu au-dessus du milieu) sur l'écran de la souris.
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
        let y = m.position().y as f64 + (m.size().height as f64 - H * sf) * 0.38;
        let _ = win.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    }
    let _ = app.emit_to(label().as_str(), SHOW_EVENT, ());
    let _ = win.show();
    let _ = win.set_focus();
}
