//! Fenêtre karaoké : paroles en plein écran (portage de KaraokeWindow.xaml).
//! Couvre l'écran principal, sans bordure ; Échap ou clic pour fermer. Détruite à la fermeture.

use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "module-karaoke";

pub fn toggle(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return w.destroy();
    }
    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("karaoke/index.html".into()))
        .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
        .title("Sola — Paroles")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()?;
    if let Ok(Some(mon)) = win.primary_monitor() {
        let _ = win.set_position(PhysicalPosition::new(mon.position().x, mon.position().y));
        let _ = win.set_size(PhysicalSize::new(mon.size().width, mon.size().height));
    }
    win.show()?;
    win.set_focus()
}
