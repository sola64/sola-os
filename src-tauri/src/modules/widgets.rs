//! Module Widgets (façon macOS Sonoma) : des widgets posés sur le bureau, DERRIÈRE les fenêtres.
//!
//! Une fenêtre transparente couvre la zone utile de l'écran principal, toujours tout en bas
//! (always_on_bottom). Elle laisse passer les clics vers le bureau, sauf sur les widgets
//! (zones envoyées par le front). En mode édition, elle capte tout (déplacer, redimensionner…).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

use super::island::HitRect;

pub const ID: &str = "widgets";

#[derive(Default)]
pub struct WidgetsState {
    rects: Mutex<HashMap<String, Vec<HitRect>>>,
    edit: AtomicBool,
    hovered: AtomicBool,
    tracker_started: AtomicBool,
}

pub fn default_options() -> Value {
    // Disposition (px logiques depuis le coin haut-gauche de la zone utile) ; tailles s / m / l.
    json!({
        "layout": [
            { "id": "w1", "type": "clock", "x": 40, "y": 80, "size": "s" },
            { "id": "w2", "type": "weather", "x": 40, "y": 270, "size": "m" },
            { "id": "w3", "type": "calendar", "x": 230, "y": 80, "size": "s" },
            { "id": "w4", "type": "system", "x": 40, "y": 460, "size": "s" }
        ]
    })
}

fn label() -> String {
    super::window_label(ID)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(&label()) {
        place(app, &w);
        return Ok(());
    }
    let win = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("modules/widgets/index.html".into()))
        .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
        .title("Sola Widgets")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_bottom(true) // derrière toutes les fenêtres, comme sur Mac
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()?;
    place(app, &win);
    win.set_ignore_cursor_events(true)?;
    super::screens::on_all_desktops(&win);
    win.show()?;
    crate::services::system::set_wanted(true);
    start_tracker(app);
    Ok(())
}

pub fn close(app: &AppHandle, _id: &str) {
    crate::services::system::set_wanted(false);
    if let Some(w) = app.get_webview_window(&label()) {
        let _ = w.destroy();
    }
}

/// Couvre la zone utile (sans la barre des tâches) de l'écran principal.
fn place(app: &AppHandle, win: &tauri::WebviewWindow) {
    let Some(mon) = super::screens::monitors(app).into_iter().next() else { return };
    let area = mon.work_area();
    let _ = win.set_size(PhysicalSize::new(area.size.width, area.size.height));
    let _ = win.set_position(PhysicalPosition::new(area.position.x, area.position.y));
}

pub fn on_options(_app: &AppHandle) {}

pub fn set_rects(app: &AppHandle, label: &str, rects: Vec<HitRect>) {
    app.state::<WidgetsState>().rects.lock().unwrap().insert(label.to_string(), rects);
}

/// Mode édition : la fenêtre capte tous les clics (et passe au premier plan pour le clavier).
pub fn set_edit(app: &AppHandle, on: bool) {
    let st = app.state::<WidgetsState>();
    st.edit.store(on, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window(&label()) {
        let _ = w.set_ignore_cursor_events(!on);
        st.hovered.store(on, Ordering::Relaxed);
        if on {
            let _ = w.set_focus();
        }
    }
}

fn start_tracker(app: &AppHandle) {
    if app.state::<WidgetsState>().tracker_started.swap(true, Ordering::SeqCst) {
        return;
    }
    super::screens::heartbeat(app, Duration::from_millis(40), tick);
}

/// Sur le thread de l'interface : la souris est-elle sur un widget ? (sinon les clics vont au bureau)
fn tick(app: &AppHandle, n: u32) {
    let Some(win) = app.get_webview_window(&label()) else { return };
    let st = app.state::<WidgetsState>();
    if n.is_multiple_of(50) {
        place(app, &win); // résolution / barre des tâches qui change
    }
    if st.edit.load(Ordering::Relaxed) {
        return;
    }
    let (Ok(cursor), Ok(pos), Ok(scale)) = (win.cursor_position(), win.outer_position(), win.scale_factor()) else { return };
    let (lx, ly) = ((cursor.x - pos.x as f64) / scale, (cursor.y - pos.y as f64) / scale);
    let inside = st
        .rects
        .lock()
        .unwrap()
        .get(win.label())
        .is_some_and(|rs| rs.iter().any(|r| lx >= r.x && lx <= r.x + r.w && ly >= r.y && ly <= r.y + r.h));
    if inside != st.hovered.load(Ordering::Relaxed) {
        st.hovered.store(inside, Ordering::Relaxed);
        let _ = win.set_ignore_cursor_events(!inside);
    }
}
