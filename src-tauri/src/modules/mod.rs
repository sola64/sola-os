//! Registre des modules. Chaque module = une fenêtre transparente sans bordure,
//! activable / désactivable à chaud depuis les réglages ou l'icône de notification.
//!
//! Ajouter un module :
//!   1. créer `src-tauri/src/modules/<id>.rs` avec `open()` + `default_options()` ;
//!   2. l'ajouter dans `registry()` ;
//!   3. créer la page `src/modules/<id>/index.html` et la déclarer dans `vite.config.ts`.

pub mod bar;
pub mod glass;
pub mod island;
pub mod launcher;
pub mod previews;
pub mod screens;
pub mod menubar;
pub mod hotcorners;
pub mod switcher;
pub mod hud;
pub mod launchpad;
pub mod about;
pub mod banner;
pub mod quicklook;
pub mod lockscreen;
pub mod stage;
pub mod snap;
pub mod mission;
pub mod screensaver;
pub mod lights;
pub mod widgets;
pub mod notch;
pub mod games;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::config;

pub const CONFIG_EVENT: &str = "sola://config";
pub const OPTIONS_EVENT: &str = "sola://module-options";

pub struct ModuleDef {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    /// `false` = annoncé dans la roadmap, pas encore codé.
    pub available: bool,
    /// `false` = module interne, pas affiché dans la grille ni le menu (ex. moteur NotchIsland).
    pub listed: bool,
    pub enabled_by_default: bool,
    pub default_options: fn() -> Value,
    pub open: fn(&AppHandle) -> tauri::Result<()>,
    /// Appelé à la désactivation. Par défaut : détruit la fenêtre `module-<id>`.
    pub close: fn(&AppHandle, &str),
    /// Appelé quand les options changent (repositionnement, etc.).
    pub on_options: fn(&AppHandle),
}

fn close_notch(app: &AppHandle, _: &str) {
    notch::disable(app);
}

fn noop(_: &AppHandle) {}

pub fn registry() -> Vec<ModuleDef> {
    vec![
        ModuleDef {
            id: "island",
            name: "Island",
            description: "Heure, musique, minuteurs et notifications en haut de l'écran.",
            icon: "island",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: island::default_options,
            open: island::open,
            close: island::close,
            on_options: island::on_options,
        },
        ModuleDef {
            id: notch::ID,
            name: "NotchIsland",
            description: "Affiche l'Island avec l'app NotchIsland.",
            icon: "notch",
            available: true,
            listed: false,
            enabled_by_default: false,
            default_options: notch::default_options,
            open: notch::enable,
            close: close_notch,
            on_options: noop,
        },
        ModuleDef {
            id: bar::ID,
            name: "Barre des tâches",
            description: "Remplace celle de Windows : tes applis, la musique, la météo et l'heure.",
            icon: "dock",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: bar::default_options,
            open: bar::open,
            close: bar::close,
            on_options: bar::on_options,
        },
        ModuleDef {
            id: launcher::ID,
            name: "Launcher",
            description: "Applis, fichiers et calculs avec Alt+Espace.",
            icon: "launcher",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: launcher::default_options,
            open: launcher::open,
            close: launcher::close,
            on_options: launcher::on_options,
        },
        ModuleDef {
            id: games::ID,
            name: "Sola Launcher",
            description: "Tous tes jeux au même endroit, avec temps de jeu, Boost et manette.",
            icon: "games",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: games::default_options,
            open: games::open,
            close: games::close,
            on_options: games::on_options,
        },
        ModuleDef {
            id: widgets::ID,
            name: "Widgets",
            description: "Horloge, météo, agenda et plus, sur le bureau.",
            icon: "widgets",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: widgets::default_options,
            open: widgets::open,
            close: widgets::close,
            on_options: widgets::on_options,
        },
        ModuleDef {
            id: menubar::ID,
            name: "Barre des menus",
            description: "Menus de l'appli, Centre de contrôle et notifications.",
            icon: "menubar",
            available: true,
            listed: true,
            enabled_by_default: false,
            default_options: menubar::default_options,
            open: menubar::open,
            close: menubar::close,
            on_options: menubar::on_options,
        },
        ModuleDef {
            id: hotcorners::ID,
            name: "Coins actifs",
            description: "Une action quand la souris touche un coin de l'écran.",
            icon: "corners",
            available: true,
            listed: true,
            enabled_by_default: false,
            default_options: hotcorners::default_options,
            open: hotcorners::open,
            close: hotcorners::close,
            on_options: hotcorners::on_options,
        },
        ModuleDef {
            id: switcher::ID,
            name: "Bascule d'applis",
            description: "Alt+Tab passe d'une appli à l'autre, comme Cmd+Tab.",
            icon: "switcher",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: switcher::default_options,
            open: switcher::open,
            close: switcher::close,
            on_options: switcher::on_options,
        },
        ModuleDef {
            id: hud::ID,
            name: "Indicateur de volume",
            description: "Remplace l'indicateur de volume de Windows.",
            icon: "hud",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: hud::default_options,
            open: hud::open,
            close: hud::close,
            on_options: hud::on_options,
        },
        ModuleDef {
            id: snap::ID,
            name: "Rangement des fenêtres",
            description: "Laisse la souris sur le bouton agrandir pour ranger la fenêtre.",
            icon: "snap",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: snap::default_options,
            open: snap::open,
            close: snap::close,
            on_options: snap::on_options,
        },
        ModuleDef {
            id: mission::ID,
            name: "Mission Control",
            description: "Win+Tab montre toutes les fenêtres côte à côte.",
            icon: "mission",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: mission::default_options,
            open: mission::open,
            close: mission::close,
            on_options: mission::on_options,
        },
        ModuleDef {
            id: screensaver::ID,
            name: "Économiseur d'écran",
            description: "L'heure en grand sur ton fond d'écran quand tu t'absentes.",
            icon: "screensaver",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: screensaver::default_options,
            open: screensaver::open,
            close: screensaver::close,
            on_options: screensaver::on_options,
        },
        ModuleDef {
            id: lights::ID,
            name: "Boutons façon Mac",
            description: "Rouge, jaune, vert sur les fenêtres (pas celles qui dessinent les leurs).",
            icon: "lights",
            available: true,
            listed: true,
            enabled_by_default: true,
            default_options: lights::default_options,
            open: lights::open,
            close: lights::close,
            on_options: lights::on_options,
        },
    ]
}

pub fn find(id: &str) -> Option<ModuleDef> {
    registry().into_iter().find(|m| m.id == id)
}

pub fn window_label(id: &str) -> String {
    format!("module-{id}")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub available: bool,
    pub listed: bool,
    pub enabled: bool,
    /// Activé mais masqué (l'Island quand NotchIsland la remplace).
    pub suppressed: bool,
    pub options: Value,
}

pub fn infos(app: &AppHandle) -> Vec<ModuleInfo> {
    let cfg = config::get(app);
    registry()
        .into_iter()
        .map(|m| {
            let mc = cfg.modules.get(m.id).cloned().unwrap_or_default();
            ModuleInfo {
                id: m.id,
                name: m.name,
                description: m.description,
                icon: m.icon,
                available: m.available,
                listed: m.listed,
                enabled: mc.enabled,
                suppressed: m.id == island::ID && island::is_suppressed(app),
                options: mc.options,
            }
        })
        .collect()
}

/// Ouvre la fenêtre de chaque module activé (au démarrage).
pub fn start_enabled(app: &AppHandle) {
    let cfg = config::get(app);
    // NotchIsland d'abord : s'il est actif, l'Island de Sola est masquée avant même d'apparaître.
    let mut defs = registry();
    defs.sort_by_key(|m| m.id != notch::ID);
    // Démarrage en deux temps : d'abord ce qui se voit (Island, barre des menus, Dock), puis le reste
    // (widgets, fenêtres cachées comme le lanceur ou le sélecteur) une fois l'écran déjà en place.
    const FIRST: [&str; 4] = [notch::ID, island::ID, "menubar", bar::ID];
    let t0 = std::time::Instant::now();
    let mut later = Vec::new();
    for m in defs {
        if !(m.available && cfg.modules.get(m.id).is_some_and(|c| c.enabled)) {
            continue;
        }
        if FIRST.contains(&m.id) {
            if let Err(e) = (m.open)(app) {
                crate::config::log(&format!("module {} : erreur à l'ouverture : {e}", m.id));
            }
        } else {
            later.push(m);
        }
    }
    crate::config::log(&format!("démarrage : modules visibles ouverts en {} ms", t0.elapsed().as_millis()));
    if later.is_empty() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let ids: Vec<&str> = later.iter().map(|m| m.id).collect();
        screens::on_main(&app, move |a| {
            for m in later {
                if let Err(e) = (m.open)(a) {
                    crate::config::log(&format!("module {} : erreur à l'ouverture : {e}", m.id));
                }
            }
            stage::sync(a); // album sur le bureau, lueur au rythme de la musique
        });
        crate::config::log(&format!("démarrage : modules secondaires ouverts ({})", ids.join(", ")));
    });
}

pub fn set_enabled(app: &AppHandle, id: &str, enabled: bool) -> Result<(), String> {
    let def = find(id).ok_or_else(|| format!("module inconnu : {id}"))?;
    if !def.available && enabled {
        return Err(format!("{} arrive dans une prochaine phase.", def.name));
    }
    config::update(app, |c| c.modules.entry(id.to_string()).or_default().enabled = enabled);

    // Fenêtres créées / fermées sur le thread de l'interface (voir screens::on_main).
    let (open, close) = (def.open, def.close);
    let skip = enabled && id == island::ID && island_uses_notch(app); // NotchIsland s'affiche : sync_engine s'en charge
    let id_owned = id.to_string();
    let result = screens::on_main(app, move |a| {
        if !enabled {
            close(a, &id_owned);
            Ok(())
        } else if skip {
            Ok(())
        } else {
            open(a).map_err(|e| e.to_string())
        }
    })
    .unwrap_or_else(|| Err("délai dépassé".into()));
    if result.is_err() {
        // Échec à l'activation : on ne laisse pas un module « activé » qui ne marche pas.
        config::update(app, |c| c.modules.entry(id.to_string()).or_default().enabled = false);
        if id == notch::ID {
            screens::on_main(app, island::show_if_enabled);
        }
    }
    if id == island::ID {
        sync_engine(app);
    }
    notify_config(app);
    result
}

fn island_uses_notch(app: &AppHandle) -> bool {
    config::get(app)
        .modules
        .get(island::ID)
        .is_some_and(|m| m.options["engine"].as_str() == Some("notchisland"))
}

/// Aligne le module interne NotchIsland sur l'Island : activé seulement si l'Island l'est
/// ET que son moteur est « notchisland ». Sinon, l'Island de Sola reprend la place.
fn sync_engine(app: &AppHandle) {
    let island_on = config::get(app).modules.get(island::ID).is_some_and(|m| m.enabled);
    let want_notch = island_on && island_uses_notch(app);
    if want_notch != notch::is_enabled(app) {
        if let Err(e) = set_enabled(app, notch::ID, want_notch) {
            eprintln!("[sola] moteur NotchIsland : {e}");
        }
    } else if island_on && !want_notch {
        screens::on_main(app, island::show_if_enabled);
    }
}

pub fn set_options(app: &AppHandle, id: &str, patch: Value) -> Result<Value, String> {
    let def = find(id).ok_or_else(|| format!("module inconnu : {id}"))?;
    let options = config::update(app, |c| {
        let m = c.modules.entry(id.to_string()).or_default();
        config::merge(&mut m.options, &patch);
        m.options.clone()
    });
    let _ = app.emit(OPTIONS_EVENT, json!({ "id": id, "options": options }));
    let on_opts = def.on_options;
    screens::on_main(app, on_opts);
    if id == island::ID && patch.get("engine").is_some() {
        sync_engine(app);
        notify_config(app);
    }
    Ok(options)
}

/// Prévient les réglages et l'icône de notification qu'un état a changé.
pub fn notify_config(app: &AppHandle) {
    crate::tray::refresh(app);
    let _ = app.emit(CONFIG_EVENT, ());
}
