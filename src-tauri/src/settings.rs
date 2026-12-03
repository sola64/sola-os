//! Fenêtre des réglages. Détruite à la fermeture (pas cachée) pour libérer la RAM.

use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

/// Page à afficher à l'ouverture (ex. « about » depuis le menu du logo de la barre).
static PENDING_PAGE: Mutex<Option<String>> = Mutex::new(None);

/// Ouvre les Réglages directement sur une page.
pub fn open_page(app: &AppHandle, page: String) {
    *PENDING_PAGE.lock().unwrap() = Some(page.clone());
    let _ = app.emit_to(LABEL, "settings://go", page);
    open_async(app);
}

/// Page demandée avant que la fenêtre ne soit prête (lue une fois par la page).
pub fn take_page() -> Option<String> {
    PENDING_PAGE.lock().unwrap().take()
}

use crate::themes;

pub const LABEL: &str = "settings";

pub fn open(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("settings/index.html".into()))
        .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
        .title("Sola OS — Réglages")
        .inner_size(960.0, 640.0)
        .min_inner_size(780.0, 520.0)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .center()
        .visible(true)
        .build();
    match built {
        Ok(win) => themes::apply_material(&win, &themes::active(app)),
        Err(e) => eprintln!("[sola] réglages : {e}"),
    }
}

/// Ouvre les réglages depuis n'importe quel thread (création sur le thread de l'interface).
pub fn open_async(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| open(crate::modules::screens::app()));
}
