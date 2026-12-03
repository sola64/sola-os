//! Icône dans la zone de notification.
//! Clic gauche : réglages. Clic droit : menu (modules, thème, quitter).

use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

use crate::{config, modules, settings, themes};

const TRAY_ID: &str = "sola-tray";

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let cfg = config::get(app);

    let open = MenuItem::with_id(app, "open", "Réglages de Sola OS…", true, None::<&str>)?;
    let header = MenuItem::with_id(app, "hdr-modules", "Modules", false, None::<&str>)?;

    let module_items: Vec<CheckMenuItem<Wry>> = modules::registry()
        .into_iter()
        .filter(|m| m.available && m.listed)
        .map(|m| {
            let on = cfg.modules.get(m.id).is_some_and(|c| c.enabled);
            CheckMenuItem::with_id(app, format!("module:{}", m.id), m.name, true, on, None::<&str>)
        })
        .collect::<tauri::Result<_>>()?;

    let theme_items: Vec<CheckMenuItem<Wry>> = themes::list(app)
        .into_iter()
        .map(|t| {
            let id = t["id"].as_str().unwrap_or_default().to_string();
            let name = t["name"].as_str().unwrap_or(&id).to_string();
            CheckMenuItem::with_id(app, format!("theme:{id}"), name, true, id == cfg.theme, None::<&str>)
        })
        .collect::<tauri::Result<_>>()?;
    let theme_refs: Vec<&dyn IsMenuItem<Wry>> = theme_items.iter().map(|i| i as &dyn IsMenuItem<Wry>).collect();
    let theme_menu = Submenu::with_items(app, "Thème", true, &theme_refs)?;

    let quit = MenuItem::with_id(app, "quit", "Quitter Sola OS", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let sep3 = PredefinedMenuItem::separator(app)?;

    let mut items: Vec<&dyn IsMenuItem<Wry>> = vec![&open, &sep1, &header];
    for m in &module_items {
        items.push(m);
    }
    items.push(&sep2);
    items.push(&theme_menu);
    items.push(&sep3);
    items.push(&quit);
    Menu::with_items(app, &items)
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Sola OS")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| handle_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                settings::open_async(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn handle_menu(_app: &AppHandle, id: &str) {
    // Handle global emprunté (jamais copié vers un autre thread : voir modules::screens::app).
    let app = crate::modules::screens::app();
    let id = id.to_string();
    // Hors du thread UI : créer une fenêtre depuis un handler peut bloquer sous Windows.
    std::thread::spawn(move || {
        if id == "open" {
            settings::open_async(app);
        } else if id == "quit" {
            app.exit(0);
        } else if let Some(m) = id.strip_prefix("module:") {
            let on = config::get(app).modules.get(m).is_some_and(|c| c.enabled);
            if let Err(e) = modules::set_enabled(app, m, !on) {
                eprintln!("[sola] {e}");
            }
        } else if let Some(t) = id.strip_prefix("theme:") {
            crate::commands::apply_theme(app, t);
        }
    });
}

/// Reconstruit le menu (cases cochées à jour).
pub fn refresh(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), build_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}
