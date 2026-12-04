//! Module Launcher (façon Spotlight) : un raccourci global (Alt+Espace par défaut) ouvre une
//! barre de recherche au centre de l'écran où se trouve la souris.
//! La fenêtre est créée à l'avance (cachée) pour s'ouvrir instantanément, et se cache dès qu'elle
//! perd le focus. Recherche : voir services/search_index.rs + src/launcher/.

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::config;

pub const ID: &str = "launcher";
pub const SHOW_EVENT: &str = "launcher://show";

const WIN_W: f64 = 720.0;
const WIN_H: f64 = 540.0;

pub fn default_options() -> Value {
    json!({
        "hotkey": "Alt+Space",   // raccourci global
        "webSearch": "google",   // google | bing | duckduckgo
        "indexFiles": true       // chercher aussi dans tes fichiers
    })
}

fn label() -> String {
    super::window_label(ID)
}

fn hotkey(app: &AppHandle) -> String {
    config::get(app)
        .modules
        .get(ID)
        .and_then(|m| m.options["hotkey"].as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Alt+Space".into())
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(&label()).is_none() {
        WebviewWindowBuilder::new(app, label(), WebviewUrl::App("launcher/index.html".into()))
        .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
            .title("Sola Launcher")
            .inner_size(WIN_W, WIN_H)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .build()?;
    }
    register_hotkey(app);
    Ok(())
}

/// Raccourci actuellement enregistré par le Lanceur (les captures d'écran ont les leurs).
static CURRENT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn close(app: &AppHandle, _id: &str) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    if let Some(k) = CURRENT.lock().unwrap().take() {
        let _ = app.global_shortcut().unregister(k.as_str());
    }
    if let Some(w) = app.get_webview_window(&label()) {
        let _ = w.destroy();
    }
}

pub fn on_options(app: &AppHandle) {
    if config::get(app).modules.get(ID).is_some_and(|m| m.enabled) {
        register_hotkey(app);
    }
}

fn register_hotkey(app: &AppHandle) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let gs = app.global_shortcut();
    if let Some(old) = CURRENT.lock().unwrap().take() {
        let _ = gs.unregister(old.as_str());
    }
    let key = hotkey(app);
    match gs.register(key.as_str()) {
        Ok(()) => *CURRENT.lock().unwrap() = Some(key),
        Err(e) => config::log(&format!("launcher : raccourci « {key} » refusé ({e})")),
    }
}

/// Appelé par le raccourci global (thread de l'interface).
pub fn toggle(app: &AppHandle) {
    let Some(win) = app.get_webview_window(&label()) else { return };
    if win.is_visible().unwrap_or(false) {
        let _ = win.hide();
        return;
    }
    // Raccourci avec Alt (Alt+Espace) : Windows ne voit que « Alt appuyé puis relâché seul » (Espace est
    // pris par le raccourci) et active la barre de menus de la fenêtre au premier plan, ce qui retire
    // aussitôt le focus au Launcher (il se refermait). Une touche neutre « utilise » Alt, comme pour Alt+Tab.
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, GetAsyncKeyState, KEYEVENTF_KEYUP, VK_MENU};
        if GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000 != 0 {
            keybd_event(0xE8, 0, Default::default(), 0);
            keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
        }
    }
    // Sur l'écran où se trouve la souris, centré, au premier tiers de la hauteur (comme Spotlight).
    if let Ok(cursor) = win.cursor_position() {
        let mons = super::screens::monitors(app);
        let mon = mons
            .iter()
            .find(|m| {
                let (p, s) = (m.position(), m.size());
                cursor.x >= p.x as f64 && cursor.x < (p.x + s.width as i32) as f64 && cursor.y >= p.y as f64 && cursor.y < (p.y + s.height as i32) as f64
            })
            .or(mons.first());
        if let Some(m) = mon {
            let sf = m.scale_factor();
            let x = m.position().x as f64 + (m.size().width as f64 - WIN_W * sf) / 2.0;
            let y = m.position().y as f64 + m.size().height as f64 * 0.18;
            let _ = win.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
        }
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
