//! Sola Launcher : la bibliothèque de jeux. Le module tourne en fond (temps de jeu, Boost,
//! Discord, raccourci manette) ; la fenêtre est créée à la première ouverture puis réutilisée.

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const ID: &str = "games";
pub const SHOW_EVENT: &str = "games://show";

pub fn default_options() -> Value {
    json!({
        "boost": true,
        "boostPriority": false,
        "discord": false,
        "discordAppId": "",
        "pad": true,
        "showHidden": false,
    })
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    crate::services::games::tracker::start(app);
    Ok(())
}

pub fn close(app: &AppHandle, _: &str) {
    crate::services::games::tracker::stop(app);
    if let Some(w) = app.get_webview_window(&super::window_label(ID)) {
        let _ = w.destroy();
    }
}

pub fn on_options(_: &AppHandle) {}

/// Ouvre (ou ramène devant) la fenêtre du Launcher. Sur le thread de l'interface.
pub fn show(app: &AppHandle) {
    let label = super::window_label(ID);
    let win = match app.get_webview_window(&label) {
        Some(w) => w,
        None => match WebviewWindowBuilder::new(app, &label, WebviewUrl::App("games/index.html".into()))
            .additional_browser_args(super::screens::BROWSER_ARGS)
            .title("Sola Launcher")
            .inner_size(1180.0, 740.0)
            .min_inner_size(820.0, 560.0)
            .decorations(false)
            .shadow(true)
            .resizable(true)
            .center()
            .visible(false)
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                crate::config::log(&format!("jeux : fenêtre impossible ({e})"));
                return;
            }
        },
    };
    let _ = app.emit_to(label.as_str(), SHOW_EVENT, ());
    if win.is_minimized().unwrap_or(false) {
        let _ = win.unminimize();
    }
    let _ = win.show();
    let _ = win.set_focus();
}
