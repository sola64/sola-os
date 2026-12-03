//! Launchpad façon macOS : toutes les applis en grille, en plein écran, sur l'écran de la souris.
//! Ouvert par le bouton Démarrer du Dock (ou un coin actif). La fenêtre est créée à la première
//! ouverture puis gardée cachée (réouverture instantanée) ; elle se cache dès qu'elle perd le focus.

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub const SHOW_EVENT: &str = "launchpad://show";

fn label() -> String {
    super::window_label("launchpad")
}

fn ensure(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window(&label()) {
        return Some(w);
    }
    let win = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("launchpad/index.html".into()))
        .additional_browser_args(super::screens::BROWSER_ARGS)
        .title("Sola Launchpad")
        .inner_size(800.0, 600.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()
        .map_err(|e| crate::config::log(&format!("launchpad : fenêtre impossible ({e})")))
        .ok()?;
    let handle = app.clone();
    win.on_window_event(move |e| {
        if let tauri::WindowEvent::Focused(false) = e {
            hide(&handle);
        }
    });
    Some(win)
}

/// Ouvre (ou referme) le Launchpad. Sur le thread de l'interface.
pub fn toggle(app: &AppHandle) {
    let Some(win) = ensure(app) else { return };
    if win.is_visible().unwrap_or(false) {
        hide(app);
        return;
    }
    // Plein écran sur l'écran où se trouve la souris.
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
        let _ = win.set_size(PhysicalSize::new(m.size().width, m.size().height));
        let _ = win.set_position(PhysicalPosition::new(m.position().x, m.position().y));
    }
    let _ = win.show();
    let _ = win.set_focus();
    let _ = app.emit_to(label().as_str(), SHOW_EVENT, ());
}

pub fn hide(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(&label()) {
        let _ = win.hide();
    }
}
