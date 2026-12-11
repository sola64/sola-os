//! Sola OS — socle.
//!
//! - `config`   : configuration persistante (JSON)
//! - `themes`   : thèmes JSON + changement à chaud + matériaux Mica/Acrylic
//! - `modules`  : registre des modules (une fenêtre transparente chacun)
//! - `tray`     : icône de la zone de notification
//! - `settings` : fenêtre de réglages
//! - `commands` : API exposée au front

mod commands;
mod config;
mod karaoke;
mod modules;
mod services;
mod settings;
mod themes;
mod tray;

use std::sync::Mutex;
use tauri::{Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;

pub fn run() {
    let app = tauri::Builder::default()
        // Une seule instance : relancer Sola OS ouvre simplement les réglages.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // « --quit » (désinstallation) : fermeture propre, qui rend la barre des tâches.
            if args.iter().any(|a| a == "--quit") {
                app.exit(0);
                return;
            }
            // « --games » (raccourci « Sola Launcher ») : la bibliothèque de jeux ; « --games=stats » : un onglet.
            if let Some(a) = args.iter().find(|a| a.starts_with("--games")) {
                let page = a.strip_prefix("--games=").unwrap_or("").to_string();
                let app = app.clone();
                std::thread::spawn(move || commands::games_show_page(&app, &page));
                return;
            }
            settings::open_async(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed
                        && !services::screenshot::handle_shortcut(app, shortcut)
                    {
                        modules::launcher::toggle(app);
                    }
                })
                .build(),
        )
        .manage(modules::island::IslandState::default())
        .manage(modules::dock::DockState::default())
        .manage(modules::widgets::WidgetsState::default())
        .manage(modules::menubar::MenubarState::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::get_theme,
            commands::set_theme,
            commands::set_module_enabled,
            commands::get_module_options,
            commands::set_module_options,
            commands::set_autostart,
            commands::open_themes_folder,
            commands::reload_themes,
            commands::theme_save,
            commands::menubar_set_rects,
            commands::bug_report,
            commands::update_check,
            commands::notif_center_list,
            commands::launchpad_toggle,
            commands::about_open,
            commands::games_open,
            commands::games_list,
            commands::games_rescan,
            commands::games_launch,
            commands::games_set,
            commands::games_add,
            commands::games_remove,
            commands::games_rename,
            commands::games_stats,
            commands::games_icon,
            commands::games_folder,
            commands::iphone_get,
            commands::iphone_set,
            commands::iphone_attach,
            commands::iphone_disconnect,
            commands::banner_layout,
            commands::banner_pending,
            commands::quicklook_pending,
            commands::quicklook_hide,
            commands::quicklook_get,
            commands::quicklook_set,
            commands::lock_unlock,
            commands::stage_get,
            commands::keyboard_get,
            commands::dock_jumplist,
            commands::dock_jumplist_open,
            commands::keyboard_next,
            commands::taskbar_buttons,
            commands::stage_set,
            commands::displays_list,
            commands::glow_visible,
            commands::lock_screen_get,
            commands::lock_screen_set,
            commands::pc_info,
            commands::snap_apply,
            commands::open_settings_page,
            commands::settings_take_page,
            commands::screensaver_preview,
            commands::wifi_list,
            commands::wifi_connect,
            commands::wifi_disconnect,
            commands::bt_paired,
            commands::night_light_get,
            commands::night_light_set,
            commands::genie_play,
            commands::genie_done,
            commands::mission_slots,
            commands::switcher_preview,
            commands::switcher_close,
            commands::switcher_pick,
            commands::mission_hide,
            commands::mission_activate,
            commands::desktops_get,
            commands::desktops_switch,
            commands::desktops_edit,
            commands::shot_finish,
            commands::shot_cancel,
            commands::shot_open,
            commands::shot_drag,
            commands::shot_hide_thumb,
            commands::launchpad_hide,
            commands::accent_get,
            commands::accent_set,
            commands::motion_get,
            commands::motion_set,
            commands::icon_present,
            commands::icons_get,
            commands::icons_set,
            commands::net_details,
            commands::battery_details,
            commands::focus_set,
            commands::focus_allow_get,
            commands::focus_allow_set,
            commands::activity_open,
            commands::mic_mute_toggle,
            commands::tray_apps,
            commands::systray_list,
            commands::systray_click,
            commands::tray_open,
            commands::tray_quit,
            commands::lights_action,
            commands::lights_state,
            commands::shot_pending,
            commands::shot_thumb_pending,
            commands::page_alive,
            commands::game_mode_get,
            commands::game_mode_set,
            commands::game_active,
            commands::appmenu_list,
            commands::appmenu_sub,
            commands::appmenu_run,
            commands::appmenu_open,
            commands::notif_center_remove,
            commands::update_install,
            commands::update_available,
            commands::open_log,
            commands::menubar_set_height,
            commands::menubar_active,
            commands::menubar_app_action,
            commands::status_get,
            commands::radio_set,
            commands::dark_set,
            commands::dnd_set,
            commands::brightness_get,
            commands::brightness_set,
            commands::volume_set,
            commands::volume_get,
            commands::power_action,
            commands::hotcorner_try,
            commands::stack_list,
            commands::stack_icon,
            commands::theme_delete,
            commands::theme_preview,
            commands::theme_export,
            commands::open_settings,
            commands::quit_app,
            commands::island_set_hit_rect,
            commands::island_push_activity,
            commands::island_end_activity,
            commands::music_state,
            commands::music_art,
            commands::music_players,
            commands::music_control,
            commands::volume_step,
            commands::volume_toggle_mute,
            commands::timers_state,
            commands::timer_start,
            commands::timer_add,
            commands::timer_cancel,
            commands::reminder_save,
            commands::reminder_delete,
            commands::weather_state,
            commands::weather_set_city,
            commands::calendar_events,
            commands::calendar_set_url,
            commands::clipboard_list,
            commands::clipboard_copy,
            commands::clipboard_pin,
            commands::clipboard_delete,
            commands::clipboard_clear,
            commands::shelf_list,
            commands::shelf_add,
            commands::idle_seconds,
            commands::keys_typed,
            commands::shelf_remove,
            commands::shelf_clear,
            commands::shelf_open,
            commands::shelf_drag,
            commands::devices_state,
            commands::visualizer_set,
            commands::lyrics_find,
            commands::karaoke_toggle,
            commands::favorites_list,
            commands::favorites_pick,
            commands::favorites_remove,
            commands::favorites_move,
            commands::favorites_rename,
            commands::favorites_launch,
            commands::island_drop_to_favorites,
            commands::glass_exclude,
            commands::glass_frame,
            commands::debug_log,
            commands::dock_set_hit_rect,
            commands::win_list,
            commands::win_toggle,
            commands::win_activate,
            commands::win_close,
            commands::start_menu,
            commands::app_info,
            commands::favorites_add_path,
            commands::favorites_remove_path,
            commands::reveal_path,
            commands::shell_action,
            commands::trash_icon,
            commands::launcher_index,
            commands::launcher_launch,
            commands::launcher_open,
            commands::launcher_run,
            commands::launcher_hide,
            commands::launcher_icon,
            commands::widgets_set_rects,
            commands::widgets_edit,
            commands::wallpaper_path,
            commands::appearance_get,
            commands::appearance_set,
            commands::wallpaper_preview,
            commands::theme_pick_wallpaper,
            commands::theme_pick_icons,
            commands::dock_previews,
            commands::attention_list,
            commands::favorites_reorder,
            commands::notch_status,
            commands::notch_open_settings,
            commands::notch_set_own_autostart,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let t_setup = std::time::Instant::now();
            modules::screens::mark_main_thread(&handle);
            config::migrate_legacy(&handle);
            themes::install_bundled(&handle);
            let mut cfg = config::load(&handle);
            modules::dock::migrate(&mut cfg);
            config::save(&handle, &cfg);
            app.manage(config::ConfigState(Mutex::new(cfg)));

            // « --quit » alors que Sola OS ne tournait pas : on répare seulement la barre des tâches
            // (au cas où il l'aurait laissée cachée), puis on s'arrête.
            if std::env::args().any(|a| a == "--quit") {
                modules::dock::cleanup(&handle);
                config::log("désinstallation : barre des tâches rendue");
                std::process::exit(0);
            }
            let t_srv = std::time::Instant::now();
            // Dossier des captures (écran figé, effet génie) : lisible par les pages. La règle générale
            // de tauri.conf.json ne le laissait pas passer (fichiers refusés, écran noir à la capture).
            {
                let shots = config::config_dir(&handle).join("shots");
                let _ = std::fs::create_dir_all(&shots);
                let _ = handle.asset_protocol_scope().allow_directory(&shots, true);
            }
            services::init(&handle);
            config::log(&format!("démarrage : services prêts en {} ms", t_srv.elapsed().as_millis()));

            // Sola s'était arrêté net en cachant la barre Windows ? On la rend.
            modules::dock::recover(&handle);
            tray::create(&handle)?;
            modules::start_enabled(&handle);
            themes::spawn_watcher(handle.clone());
            themes::spawn_accent_watcher(handle.clone());
            modules::notch::spawn_watcher(handle.clone());

            // Version installée : si le lancement au démarrage est actif, on le repointe vers CET exe
            // (il pouvait viser l'ancienne version de développement, qui ne démarre pas seule).
            #[cfg(not(debug_assertions))]
            {
                use tauri_plugin_autostart::ManagerExt;
                let al = handle.autolaunch();
                if al.is_enabled().unwrap_or(false) {
                    let _ = al.disable();
                    let _ = al.enable();
                }
            }

            // Lancé par Windows au démarrage : on reste discret (pas de fenêtre de réglages).
            let from_autostart = std::env::args().any(|a| a == "--autostart");
            if !from_autostart {
                settings::open(&handle);
            }
            config::log(&format!("démarrage : prêt en {} ms", t_setup.elapsed().as_millis()));
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("impossible de démarrer Sola OS");

    app.run(|app, event| {
        // Fermeture : on rend la barre des tâches Windows et la place réservée par le Dock.
        if let RunEvent::Exit = event {
            services::games::boost::off(app); // plan d'alimentation d'origine remis
            modules::dock::cleanup(app);
            modules::menubar::cleanup(app);
            return;
        }
        // Fermer toutes les fenêtres ne quitte pas : Sola OS vit dans la zone de notification.
        if let RunEvent::ExitRequested { api, code: None, .. } = event {
            api.prevent_exit();
        }
    });
}
