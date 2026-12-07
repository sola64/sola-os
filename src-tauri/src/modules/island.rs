//! Module Island : une pilule en haut de l'écran.
//!
//! La fenêtre est plus grande que la pilule (pour laisser la place à l'expansion
//! sans redimensionner la fenêtre, ce qui saccaderait). Elle laisse donc passer les clics
//! partout (`ignore_cursor_events`) ; un petit thread Rust compare la position de la souris
//! à la zone de la pilule envoyée par le front, et réactive les clics + prévient le front
//! quand on la survole. Coût : une lecture de curseur toutes les 25 ms.
//!
//! Le même thread détecte une app en plein écran (jeu, vidéo) toutes les 0,5 s : l'Island
//! s'efface alors, et revient quand on en sort.
//!
//! Les « activités » (alerte, volume, notification, minuteur, musique…) sont poussées par
//! le reste de Sola OS via `push_activity` ; le front choisit laquelle afficher selon sa priorité.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::config;

pub const ID: &str = "island";
pub const HOVER_EVENT: &str = "island://hover";
pub const FULLSCREEN_EVENT: &str = "island://fullscreen";
pub const ACTIVITY_EVENT: &str = "island://activity";
pub const ACTIVITY_END_EVENT: &str = "island://activity-end";
pub const DRAG_EVENT: &str = "island://drag";

/// Taille de la fenêtre (px logiques) = taille max de l'Island agrandie + marge pour l'ombre.
/// Doit correspondre à `WIN_W` dans island.ts.
const WIN_W: f64 = 560.0;
const WIN_H: f64 = 350.0;

const TICK: Duration = Duration::from_millis(25);
/// Vérification du plein écran tous les 20 tics (0,5 s).
const FULLSCREEN_EVERY: u32 = 20;

#[derive(Clone, Copy, Default, Deserialize, Debug)]
pub struct HitRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Une activité affichée par l'Island. `kind` fixe la priorité :
/// alert > volume > notification > timer > music (> horloge, toujours là).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    /// Même id = mise à jour de l'activité existante (ex. le volume qui change).
    pub id: String,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    /// Indication affichée seulement en direct (pas dans l'historique).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Nom d'icône (voir ICONS dans island.ts).
    #[serde(default)]
    pub icon: String,
    /// Couleur CSS ; sinon la couleur d'accent du thème.
    #[serde(default)]
    pub accent: Option<String>,
    /// 0..1 : jauge (volume, progression).
    #[serde(default)]
    pub progress: Option<f64>,
    /// Échéance (ms depuis l'époque Unix) : compte à rebours (minuteur).
    #[serde(default)]
    pub ends_at: Option<f64>,
    /// Durée d'affichage ; sinon celle par défaut de son type. 0 = jusqu'à la fin explicite.
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// Image (data URL) à la place de l'icône : pochette d'album…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Début (ms depuis l'époque Unix) : durée écoulée affichée (appel en cours).
    #[serde(default)]
    pub started_at: Option<f64>,
    /// Ce qu'un clic ouvre : « app:<id d'appli> » ou « exe:<nom.exe> ».
    #[serde(default)]
    pub target: Option<String>,
}

/// État par fenêtre (une Island par écran), indexé par nom de fenêtre.
#[derive(Default)]
pub struct IslandState {
    rects: Mutex<HashMap<String, HitRect>>,
    hovered: Mutex<HashSet<String>>,
    fullscreen: Mutex<HashSet<String>>,
    tracker_started: AtomicBool,
    /// Masquée parce que NotchIsland occupe déjà la place.
    suppressed: AtomicBool,
    /// Onglet Favoris ouvert : un fichier déposé devient un favori (sinon : étagère).
    pub drop_to_favorites: AtomicBool,
}

pub fn default_options() -> Value {
    json!({
        "offsetY": 8,              // distance au bord haut (px)
        "attachToMenubar": true,   // barre des menus active : l'Island devient une encoche collée en haut
        "offsetX": 0,              // décalage horizontal depuis le centre (px)
        "expandOnHover": true,
        "hoverDelay": 60,          // ms avant d'agrandir
        "showSeconds": false,      // secondes dans la pilule compacte
        "format24h": true,
        "compactWidth": 128,       // largeur de la pilule au repos (px)
        "hideInFullscreen": true,  // s'efface devant un jeu / une vidéo en plein écran
        "engine": "sola",          // "sola" ou "notchisland" (l'app WPF prend la place)
        "player": "",              // lecteur multimédia préféré (id SMTC) ; vide = automatique
        "weatherCity": "",         // ville saisie
        "weatherLocation": "",     // "lat;lon;Nom" (trouvé par Open-Meteo)
        "calendarUrl": "",         // lien iCal secret (Google Agenda / Outlook)
        "clipboardHistory": true,
        "clipboardOcr": true,
        "downloadsToShelf": true,
        "windowsNotifications": true, // notifications Windows (Discord, mails…) dans la pilule
        "notifStyle": "island",       // "island" (dans la pilule) ou "banner" (en haut à droite, comme sur Mac)
        "privacyAlerts": true,     // notification quand une appli utilise caméra / micro
        "bluetoothBattery": true,
        "dualsenseFullMode": true, // autorise le mode « complet » de la manette (comme Steam)
        "visualizer": true,        // vrai spectre audio (capture loopback, rien n'est enregistré)
        "lyrics": true,            // paroles synchronisées (LRCLIB)
        "glass": true,             // Liquid Glass (bibliothèque liquidglass + capture de l'arrière-plan)
        "captureVisible": false,   // visible en capture / stream (le verre est alors coupé)
        "glassBlur": 0.25,         // flou du verre 0..1
        "glassRefraction": 0.7,    // déformation des bords 0..1
        "bgOpacity": 60,           // opacité du fond de l'Island en % (avec le verre : intensité du voile)
        "allScreens": true         // une Island sur chaque écran
    })
}

fn base() -> String {
    super::window_label(ID)
}

fn option_bool(app: &AppHandle, key: &str, default: bool) -> bool {
    config::get(app)
        .modules
        .get(ID)
        .and_then(|m| m.options[key].as_bool())
        .unwrap_or(default)
}

/// Ouvre une Island par écran (ou seulement sur l'écran principal), ferme celles en trop.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if is_suppressed(app) {
        return Ok(());
    }
    let mons = super::screens::monitors(app);
    let count = if option_bool(app, "allScreens", true) { mons.len().max(1) } else { 1 };
    crate::config::log(&format!("island : {} écran(s) vu(s), {} fenêtre(s) voulue(s)", mons.len(), count));
    for (i, mon) in mons.iter().enumerate().take(count) {
        let label = super::screens::label_for(&base(), i);
        match app.get_webview_window(&label) {
            Some(win) => {
                position(app, &win, mon);
                win.show()?;
            }
            None => {
                if let Err(e) = create(app, &label, mon) {
                    crate::config::log(&format!("island : fenêtre {label} impossible : {e}"));
                }
            }
        }
    }
    for win in super::screens::windows(app, &base()) {
        if super::screens::index_of(&base(), win.label()).is_some_and(|i| i >= count) {
            forget(app, win.label());
            let _ = win.destroy();
        }
    }
    start_tracker(app);
    Ok(())
}

fn create(app: &AppHandle, label: &str, mon: &tauri::Monitor) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::App("modules/island/index.html".into()))
        .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
        .title("Sola Island")
        .inner_size(WIN_W, WIN_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()?;
    crate::modules::screens::on_all_desktops(&win);

    position(app, &win, mon);
    let handle = app.clone();
    let me = label.to_string();
    win.on_window_event(move |e| {
        use tauri::{DragDropEvent, WindowEvent};
        if let WindowEvent::DragDrop(d) = e {
            match d {
                DragDropEvent::Enter { .. } | DragDropEvent::Over { .. } => {
                    let _ = handle.emit_to(me.as_str(), DRAG_EVENT, true);
                }
                DragDropEvent::Leave => {
                    let _ = handle.emit_to(me.as_str(), DRAG_EVENT, false);
                }
                DragDropEvent::Drop { paths, .. } => {
                    let _ = handle.emit_to(me.as_str(), DRAG_EVENT, false);
                    if handle.state::<IslandState>().drop_to_favorites.load(Ordering::Relaxed) {
                        let n = crate::services::favorites::add(&handle, paths);
                        push_activity(
                            &handle,
                            Activity {
                                started_at: None,
                                target: None,
                                id: format!("fav-{}", crate::services::music::now_ms() as u64),
                                kind: "notification".into(),
                                title: if n == 0 { "Déjà dans les favoris".into() } else if n == 1 { "Ajouté aux favoris".into() } else { format!("{n} favoris ajoutés") },
                                subtitle: paths.first().and_then(|p| p.file_stem()).map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
                                hint: None,
                                icon: "star".into(),
                                accent: None,
                                progress: None,
                                ends_at: None,
                                duration_ms: Some(2500),
                                image: None,
                            },
                        );
                        return;
                    }
                    let n = crate::services::shelf::add(&handle, paths, "drop");
                    if n > 0 {
                        push_activity(
                            &handle,
                            Activity {
                                started_at: None,
                                target: None,
                                id: format!("shelf-{}", crate::services::music::now_ms() as u64),
                                kind: "notification".into(),
                                title: if n == 1 { "Ajouté à l'étagère".into() } else { format!("{n} éléments sur l'étagère") },
                                subtitle: paths.first().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
                                hint: None,
                                icon: "shelf".into(),
                                accent: None,
                                progress: None,
                                ends_at: None,
                                duration_ms: Some(2500),
                                image: None,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    });
    win.set_ignore_cursor_events(true)?;
    forget(app, label);
    win.show()?;
    Ok(())
}

/// Oublie l'état d'une fenêtre (survol, plein écran, zone).
fn forget(app: &AppHandle, label: &str) {
    let st = app.state::<IslandState>();
    st.rects.lock().unwrap().remove(label);
    st.hovered.lock().unwrap().remove(label);
    st.fullscreen.lock().unwrap().remove(label);
}

/// Centre la fenêtre en haut de son écran (+ décalage X des options).
fn position(app: &AppHandle, win: &WebviewWindow, mon: &tauri::Monitor) {
    let scale = mon.scale_factor();
    let offset_x = config::get(app)
        .modules
        .get(ID)
        .and_then(|m| m.options["offsetX"].as_f64())
        .unwrap_or(0.0);
    let x = mon.position().x as f64 + (mon.size().width as f64 - WIN_W * scale) / 2.0 + offset_x * scale;
    let y = mon.position().y as f64;
    let _ = win.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
}

/// Remet les Islands tout en haut de leur écran. Quand la barre des menus réserve sa place,
/// Windows décale les fenêtres qui la chevauchent : l'Island, collée à la barre comme une encoche,
/// doit rester à y = 0.
pub fn reposition(app: &AppHandle) {
    let mons = super::screens::monitors(app);
    for win in super::screens::windows(app, &base()) {
        if let Some(mon) = super::screens::index_of(&base(), win.label()).and_then(|i| mons.get(i)) {
            if win.outer_position().is_ok_and(|p| p.y != mon.position().y) {
                position(app, &win, mon);
            }
        }
    }
}

pub fn is_suppressed(app: &AppHandle) -> bool {
    app.state::<IslandState>().suppressed.load(Ordering::SeqCst)
}

/// Ferme toutes les Islands (désactivation du module).
pub fn close(app: &AppHandle, _id: &str) {
    for win in super::screens::windows(app, &base()) {
        forget(app, win.label());
        let _ = win.destroy();
    }
}

/// Masque l'Island (fenêtres détruites → RAM libérée), sans toucher à son réglage « activée ».
pub fn hide(app: &AppHandle) {
    app.state::<IslandState>().suppressed.store(true, Ordering::SeqCst);
    close(app, ID);
}

/// Lève le masquage et réaffiche l'Island si elle est activée.
pub fn show_if_enabled(app: &AppHandle) {
    app.state::<IslandState>().suppressed.store(false, Ordering::SeqCst);
    let enabled = config::get(app).modules.get(ID).is_some_and(|m| m.enabled);
    if enabled {
        if let Err(e) = open(app) {
            eprintln!("[sola] island : {e}");
        }
    }
}

pub fn on_options(app: &AppHandle) {
    let enabled = config::get(app).modules.get(ID).is_some_and(|m| m.enabled);
    if enabled && !is_suppressed(app) {
        let _ = open(app); // repositionne, et ajoute / retire les copies (option « tous les écrans »)
    }
}

pub fn set_hit_rect(app: &AppHandle, label: &str, rect: HitRect) {
    app.state::<IslandState>().rects.lock().unwrap().insert(label.to_string(), rect);
}

/// Affiche (ou met à jour) une activité dans toutes les Islands. Sans effet si elles sont fermées.
/// (Appelé depuis des threads de fond : envoi filtré par nom, sans copier les fenêtres.)
pub fn push_activity(app: &AppHandle, activity: Activity) {
    // Mode Concentration : seules les applis autorisées passent.
    if activity.kind == "notification" && crate::services::status::focus_blocks(activity.title.split(" · ").next().unwrap_or("")) {
        return;
    }
    super::screens::emit_to_module(app, &base(), ACTIVITY_EVENT, activity);
}

/// Retire une activité (fin du minuteur, musique en pause…).
pub fn end_activity(app: &AppHandle, id: &str) {
    super::screens::emit_to_module(app, &base(), ACTIVITY_END_EVENT, id.to_string());
}

fn start_tracker(app: &AppHandle) {
    let state = app.state::<IslandState>();
    if state.tracker_started.swap(true, Ordering::SeqCst) {
        return;
    }
    super::screens::heartbeat(app, TICK, tick);
}

thread_local! {
    static SCREENS: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Un « tic » de surveillance, sur le thread de l'interface (voir screens::heartbeat).
fn tick(app: &AppHandle, tick: u32) {
    let wins = super::screens::windows(app, &base());
    if wins.is_empty() {
        return;
    }
    let state = app.state::<IslandState>();

    // ---- écrans branchés / débranchés / changement de résolution (toutes les 2 s) ----
    if tick.is_multiple_of(80) {
        let now = super::screens::signature(app);
        let changed = SCREENS.with(|s| {
            let mut s = s.borrow_mut();
            let c = !s.is_empty() && *s != now;
            *s = now;
            c
        });
        if changed {
            let _ = open(app);
            return;
        }
    }

    for win in &wins {
        let label = win.label().to_string();
        super::screens::remember(win);
        // ---- plein écran (sur l'écran de CETTE Island) ----
        if tick.is_multiple_of(FULLSCREEN_EVERY) {
            let full = option_bool(app, "hideInFullscreen", true) && fullscreen_on(win);
            let was = state.fullscreen.lock().unwrap().contains(&label);
            if full != was {
                if full {
                    state.fullscreen.lock().unwrap().insert(label.clone());
                    if state.hovered.lock().unwrap().remove(&label) {
                        let _ = app.emit_to(label.as_str(), HOVER_EVENT, false);
                    }
                } else {
                    state.fullscreen.lock().unwrap().remove(&label);
                }
                let _ = win.set_ignore_cursor_events(true);
                let _ = app.emit_to(label.as_str(), FULLSCREEN_EVENT, full);
            }
        }
        if state.fullscreen.lock().unwrap().contains(&label) {
            continue; // effacée : pas de survol
        }

        // ---- survol ----
        let (Ok(cursor), Ok(pos), Ok(scale)) = (win.cursor_position(), win.outer_position(), win.scale_factor()) else {
            continue;
        };
        let Some(r) = state.rects.lock().unwrap().get(&label).copied() else { continue };
        let lx = (cursor.x - pos.x as f64) / scale;
        let ly = (cursor.y - pos.y as f64) / scale;
        let inside = r.w > 0.0 && lx >= r.x && lx <= r.x + r.w && ly >= r.y && ly <= r.y + r.h;
        let was = state.hovered.lock().unwrap().contains(&label);
        if inside != was {
            if inside {
                state.hovered.lock().unwrap().insert(label.clone());
            } else {
                state.hovered.lock().unwrap().remove(&label);
            }
            let _ = win.set_ignore_cursor_events(!inside);
            let _ = app.emit_to(label.as_str(), HOVER_EVENT, inside);
        }
    }
}

/// Une app couvre-t-elle tout l'écran de l'Island ?
/// Même règle que NotchIsland : fenêtre au premier plan qui couvre tout le moniteur,
/// hors bureau / barre des tâches / nos fenêtres, et pas simplement « agrandie »
/// (une fenêtre agrandie garde sa barre de titre : l'Island reste).
#[cfg(windows)]
pub(crate) fn fullscreen_on(win: &WebviewWindow) -> bool {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetDesktopWindow, GetShellWindow, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE, GW_HWNDNEXT, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    let Ok(Some(mon)) = win.current_monitor() else {
        return false;
    };
    let (mx, my) = (mon.position().x, mon.position().y);
    let (mr, mb) = (mx + mon.size().width as i32, my + mon.size().height as i32);
    unsafe {
        let shell = GetShellWindow();
        let desktop = GetDesktopWindow();
        // Fenêtre « vraie » (pas un calque transparent d'Overwolf, Discord, Razer…, ni le bureau).
        let real = |h: HWND| -> bool {
            if h.is_null() || h == shell || h == desktop || IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            if pid == std::process::id() {
                return false;
            }
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if ex & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) != 0 {
                return false;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut _, 4);
            if cloaked != 0 {
                return false;
            }
            let mut buf = [0u16; 64];
            let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32);
            let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            !matches!(
                class.as_str(),
                "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
            )
        };
        // La fenêtre la plus haute SUR CET ÉCRAN (même si on travaille sur un autre écran) :
        // une vidéo en plein écran ici doit cacher la barre ici, comme sur Mac.
        let mut h = GetTopWindow(std::ptr::null_mut());
        let mut guard = 0;
        while !h.is_null() && guard < 400 {
            guard += 1;
            if real(h) {
                let mut r: RECT = std::mem::zeroed();
                if GetWindowRect(h, &mut r) != 0 {
                    let hmon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                    let mut info: MONITORINFO = std::mem::zeroed();
                    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(hmon, &mut info) != 0 && info.rcMonitor.left == mx && info.rcMonitor.top == my {
                        let covers = IsZoomed(h) == 0 && r.left <= mx && r.top <= my && r.right >= mr && r.bottom >= mb;
                        if covers {
                            return true;
                        }
                        // Petite fenêtre « toujours au premier plan » (vidéo en incrustation, bulle…) : on
                        // regarde en dessous. Une fenêtre normale qui ne couvre pas l'écran : pas de plein écran.
                        let topmost = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
                        if !topmost {
                            return false;
                        }
                    }
                }
            }
            h = GetWindow(h, GW_HWNDNEXT);
        }
        false
    }
}

#[cfg(not(windows))]
pub(crate) fn fullscreen_on(_: &WebviewWindow) -> bool {
    false
}
