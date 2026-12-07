//! Module Dock — façon macOS (portage de TaskbarWindow.Dock.cs de NotchIsland).
//!
//! - Fenêtre transparente sur toute la largeur du bas de l'écran (place pour le grossissement des
//!   icônes et les bulles de nom). Elle laisse passer les clics partout sauf sur la barre : un thread
//!   compare la souris à la zone envoyée par le front (comme l'Island).
//! - Masquage auto (option) : la barre glisse hors de l'écran ; on la rappelle en touchant le bas.
//! - S'efface devant une app en plein écran.
//! - Option : masquer la barre des tâches Windows (son état d'origine est noté et rendu à la
//!   fermeture, même après un plantage : vérifié au démarrage suivant).
//! - Option : réserver la place (comme sur Mac) : les fenêtres agrandies s'arrêtent au-dessus du Dock.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use super::island::HitRect;
use crate::config;

pub const ID: &str = "dock";
pub const HOVER_EVENT: &str = "dock://hover";
pub const FULLSCREEN_EVENT: &str = "dock://fullscreen";
pub const DRAG_EVENT: &str = "dock://drag";

/// Hauteur de la fenêtre (px logiques) : icône grossie au maximum + bulle de nom + marge.
const WIN_H: f64 = 340.0; // + place pour les aperçus de fenêtres au-dessus des icônes

/// État par fenêtre (un Dock par écran), indexé par nom de fenêtre.
#[derive(Default)]
pub struct DockState {
    rects: Mutex<HashMap<String, HitRect>>,
    hovered: Mutex<HashSet<String>>,
    fullscreen: Mutex<HashSet<String>>,
    /// Dock rentré : une fenêtre agrandie passe dessous et Windows n'a pas laissé la place en bas.
    covered: Mutex<HashSet<String>>,
    tracker_started: AtomicBool,
    /// Fenêtres déclarées comme « barre d'application » (place réservée).
    appbars: Mutex<HashSet<String>>,
}

pub fn default_options() -> Value {
    json!({
        "iconSize": 40,              // taille des icônes au repos (px) — celle du Mac en 1080p
        "magnify": 60,               // grossissement au survol (%)
        "autohide": false,           // masquage automatique
        "smartHide": true,           // rentre seulement quand une fenêtre agrandie passe dessous
        "showMinimized": true,       // fenêtres réduites en miniature, à droite du Dock
        "reserveSpace": true,        // les fenêtres agrandies s'arrêtent au-dessus du Dock
        "hideWindowsTaskbar": true,  // le Dock REMPLACE la barre des tâches Windows
        "showRunning": true,         // applis ouvertes non épinglées
        "bottomMargin": 6,           // distance au bord de l'écran (px)
        "position": "bottom",        // bord de l'écran : bottom, left ou right
        "bgOpacity": 45,             // opacité du fond (%)
        "glass": true,               // Liquid Glass
        "captureVisible": false,     // visible en capture / stream (le verre est alors coupé)
        "glassBlur": 0.45,
        "glassRefraction": 0.6,
        "allScreens": true,          // un Dock sur chaque écran
        "stacks": ["downloads"],     // piles (dossiers) à côté de la corbeille : downloads, documents, desktop ou un chemin
        "_taskbarHidden": false,     // interne : la barre Windows a été masquée par Sola
        "_taskbarWasAutoHide": false  // interne : son réglage d'origine
        // "_v" (version des réglages) n'est PAS ici : il vient de migrate(), sinon la fusion avec
        // les valeurs par défaut ferait croire qu'une ancienne config est déjà à jour.
    })
}

/// Mise à niveau des réglages d'une version précédente du Dock (sans écraser un choix personnel).
pub fn migrate(cfg: &mut crate::config::Config) {
    let Some(m) = cfg.modules.get_mut(ID) else { return };
    let o = &mut m.options;
    if o.get("_v").and_then(|v| v.as_u64()).unwrap_or(1) < 3 {
        // v1/v2 : icônes trop grosses (52 px) et barre Windows gardée → v3 : 40 px, la remplace.
        if o["iconSize"].as_f64() == Some(52.0) {
            o["iconSize"] = json!(40);
        }
        if o["magnify"].as_f64() == Some(70.0) {
            o["magnify"] = json!(60);
        }
        o["hideWindowsTaskbar"] = json!(true);
    }
    o["_v"] = json!(3);
}

fn base() -> String {
    super::window_label(ID)
}

fn opt(app: &AppHandle) -> Value {
    config::get(app).modules.get(ID).map(|m| m.options.clone()).unwrap_or_else(default_options)
}

fn opt_bool(o: &Value, k: &str, d: bool) -> bool {
    o[k].as_bool().unwrap_or(d)
}

/// Écran d'une fenêtre du Dock (d'après son nom).
fn monitor_of(app: &AppHandle, label: &str) -> Option<tauri::Monitor> {
    let i = super::screens::index_of(&base(), label)?;
    super::screens::monitors(app).into_iter().nth(i)
}

/// Ouvre un Dock par écran (ou seulement sur l'écran principal), ferme ceux en trop.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    apply_taskbar(app);
    let mons = super::screens::monitors(app);
    let count = if opt_bool(&opt(app), "allScreens", true) { mons.len().max(1) } else { 1 };
    crate::config::log(&format!("dock : {} écran(s) vu(s), {} fenêtre(s) voulue(s)", mons.len(), count));
    for (i, mon) in mons.iter().enumerate().take(count) {
        let label = super::screens::label_for(&base(), i);
        match app.get_webview_window(&label) {
            Some(win) => {
                place(app, &win, mon);
                win.show()?;
            }
            None => {
                if let Err(e) = create(app, &label, mon) {
                    crate::config::log(&format!("dock : fenêtre {label} impossible : {e}"));
                }
            }
        }
    }
    for win in super::screens::windows(app, &base()) {
        if super::screens::index_of(&base(), win.label()).is_some_and(|i| i >= count) {
            release_reserve(app, &win);
            forget(app, win.label());
            let _ = win.destroy();
        }
    }
    start_tracker(app);
    Ok(())
}

fn create(app: &AppHandle, label: &str, mon: &tauri::Monitor) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::App("modules/dock/index.html".into()))
        .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
        .title("Sola Dock")
        .inner_size(800.0, WIN_H)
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
    super::screens::on_all_desktops(&win);
    position(app, &win, mon);
    // Déposer un .exe / raccourci sur le Dock = l'épingler (comme sur Mac).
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
                    crate::services::favorites::add(&handle, paths);
                }
                _ => {}
            }
        }
    });
    win.set_ignore_cursor_events(true)?;
    forget(app, label);
    win.show()?;
    place(app, &win, mon);
    Ok(())
}

/// Position + place réservée. Windows repousse la fenêtre hors de la bande qu'on vient de
/// réserver : on la remet donc en bas après la réservation.
fn place(app: &AppHandle, win: &WebviewWindow, mon: &tauri::Monitor) {
    position(app, win, mon);
    apply_reserve(app, win, mon);
    position(app, win, mon);
}

fn forget(app: &AppHandle, label: &str) {
    let st = app.state::<DockState>();
    st.rects.lock().unwrap().remove(label);
    st.hovered.lock().unwrap().remove(label);
    st.fullscreen.lock().unwrap().remove(label);
}

pub fn close(app: &AppHandle, _id: &str) {
    for win in super::screens::windows(app, &base()) {
        release_reserve(app, &win);
        forget(app, win.label());
        let _ = win.destroy();
    }
    restore_taskbar(app);
}

/// À la fermeture de Sola OS : on rend la barre Windows et la place réservée.
pub fn cleanup(app: &AppHandle) {
    for win in super::screens::windows(app, &base()) {
        release_reserve(app, &win);
    }
    restore_taskbar(app);
}

/// Au démarrage : si Sola s'est arrêté net alors qu'il cachait la barre Windows, on la rend
/// (sauf si le Dock va de toute façon la recacher).
pub fn recover(app: &AppHandle) {
    let cfg = config::get(app);
    let dock_on = cfg.modules.get(ID).is_some_and(|m| m.enabled);
    let o = opt(app);
    if opt_bool(&o, "_taskbarHidden", false) && !(dock_on && opt_bool(&o, "hideWindowsTaskbar", false)) {
        restore_taskbar(app);
    }
}

pub fn on_options(app: &AppHandle) {
    let dock_on = config::get(app).modules.get(ID).is_some_and(|m| m.enabled);
    if dock_on {
        let _ = open(app); // replace tout, ajoute / retire les copies (option « tous les écrans »)
    } else {
        apply_taskbar(app);
    }
}

pub fn set_hit_rect(app: &AppHandle, label: &str, rect: HitRect) {
    app.state::<DockState>().rects.lock().unwrap().insert(label.to_string(), rect);
}

/// Bas de la zone utilisable : bas de l'écran si la barre Windows est cachée (ou en masquage auto),
/// sinon juste au-dessus de la barre Windows de CET écran.
fn bottom_of(app: &AppHandle, mon: &tauri::Monitor) -> i32 {
    let screen_bottom = mon.position().y + mon.size().height as i32;
    if opt_bool(&opt(app), "hideWindowsTaskbar", false) {
        return screen_bottom;
    }
    taskbar_top(mon).unwrap_or(screen_bottom)
}

/// Bord de l'écran choisi pour le Dock.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Bottom,
    Left,
    Right,
}

fn side(app: &AppHandle) -> Side {
    match opt(app)["position"].as_str() {
        Some("left") => Side::Left,
        Some("right") => Side::Right,
        _ => Side::Bottom,
    }
}

/// Position voulue (coin haut-gauche, taille) en pixels physiques. Sur un côté, la fenêtre est une
/// bande verticale de toute la hauteur de l'écran (le Dock y est dessiné tourné, voir dock.ts).
fn target(app: &AppHandle, mon: &tauri::Monitor) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let h = (WIN_H * mon.scale_factor()).round() as i32;
    let (x0, y0) = (mon.position().x, mon.position().y);
    let (mw, mh) = (mon.size().width as i32, mon.size().height as i32);
    match side(app) {
        Side::Left => (PhysicalPosition::new(x0, y0), PhysicalSize::new(h as u32, mh as u32)),
        Side::Right => (PhysicalPosition::new(x0 + mw - h, y0), PhysicalSize::new(h as u32, mh as u32)),
        Side::Bottom => {
            let bottom = bottom_of(app, mon);
            (PhysicalPosition::new(x0, bottom - h), PhysicalSize::new(mon.size().width, h as u32))
        }
    }
}

fn position(app: &AppHandle, win: &WebviewWindow, mon: &tauri::Monitor) {
    let (pos, size) = target(app, mon);
    let _ = win.set_size(size);
    let _ = win.set_position(pos);
}

/// Le Dock a-t-il été déplacé (par Windows, un changement de résolution…) ? On le remet en place.
fn keep_in_place(app: &AppHandle, win: &WebviewWindow) {
    let Some(mon) = monitor_of(app, win.label()) else { return };
    let (pos, size) = target(app, &mon);
    let (Ok(cur), Ok(cur_size)) = (win.outer_position(), win.outer_size()) else { return };
    if (cur.y - pos.y).abs() > 1 || (cur.x - pos.x).abs() > 1 || cur_size.width != size.width || cur_size.height != size.height {
        let _ = win.set_size(size);
        let _ = win.set_position(pos);
    }
}

fn start_tracker(app: &AppHandle) {
    let st = app.state::<DockState>();
    if st.tracker_started.swap(true, Ordering::SeqCst) {
        return;
    }
    super::screens::heartbeat(app, Duration::from_millis(25), tick);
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
    let st = app.state::<DockState>();

    // Écrans branchés / débranchés / changement de résolution (toutes les 2 s).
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
            super::stage::sync(app); // écrans changés : album et lueur suivent
            return;
        }
        // Si Windows a réaffiché sa barre (redémarrage de l'Explorateur…), on la recache.
        if opt_bool(&opt(app), "_taskbarHidden", false) {
            keep_taskbar_hidden();
        }
    }
    // Menu Démarrer (touche Windows) ou recherche ouverts : le Dock sort (même en masquage
    // automatique), comme la barre des tâches qu'il remplace ; il se recache à la fermeture.
    if tick.is_multiple_of(4) {
        let open_now = start_menu_open();
        if START_OPEN.swap(open_now, Ordering::Relaxed) != open_now {
            for win in &wins {
                let label = win.label().to_string();
                if st.fullscreen.lock().unwrap().contains(&label) {
                    continue;
                }
                // Fermeture : on ne cache pas un Dock que la souris survole.
                if !open_now && st.hovered.lock().unwrap().contains(&label) {
                    continue;
                }
                let _ = app.emit_to(label.as_str(), HOVER_EVENT, open_now);
            }
        }
    }

    for win in &wins {
        let label = win.label().to_string();
        super::screens::remember(win);
        if tick.is_multiple_of(20) {
            let full = super::island::fullscreen_on(win);
            let was = st.fullscreen.lock().unwrap().contains(&label);
            if full != was {
                if full {
                    st.fullscreen.lock().unwrap().insert(label.clone());
                    if st.hovered.lock().unwrap().remove(&label) {
                        let _ = app.emit_to(label.as_str(), HOVER_EVENT, false);
                    }
                } else {
                    st.fullscreen.lock().unwrap().remove(&label);
                }
                let _ = win.set_ignore_cursor_events(true);
                let _ = app.emit_to(label.as_str(), FULLSCREEN_EVENT, full);
                // Jeu ou vidéo en plein écran : la fenêtre du Dock est cachée pour de bon (sinon son
                // verre, qui ne peut plus capturer le jeu, reste affiché en blanc par-dessus).
                set_shown(win, !full);
            }
        }
        if tick.is_multiple_of(40) {
            keep_in_place(app, win);
        }
        // Masquage intelligent (toutes les ~125 ms) : Dock rentré quand une fenêtre agrandie passe
        // dessous et que Windows n'a pas laissé la place ; il ressort quand la souris touche le bas.
        if tick.is_multiple_of(5) {
            let o = opt(app);
            if !opt_bool(&o, "autohide", false) && opt_bool(&o, "smartHide", true) {
                if let Some(mon) = monitor_of(app, &label) {
                    let icon = o["iconSize"].as_f64().unwrap_or(52.0);
                    let margin = o["bottomMargin"].as_f64().unwrap_or(6.0);
                    let h = ((icon + 10.0 + margin + 4.0) * mon.scale_factor()).round() as i32;
                    let hov = st.hovered.lock().unwrap().contains(&label);
                    let cover = !hov && smart_covered(&mon, side(app), h);
                    let was = st.covered.lock().unwrap().contains(&label);
                    if cover != was {
                        if cover {
                            st.covered.lock().unwrap().insert(label.clone());
                        } else {
                            st.covered.lock().unwrap().remove(&label);
                        }
                        let _ = app.emit_to(label.as_str(), "dock://covered", cover);
                    }
                }
            } else if st.covered.lock().unwrap().remove(&label) {
                let _ = app.emit_to(label.as_str(), "dock://covered", false);
            }
        }
        if st.fullscreen.lock().unwrap().contains(&label) {
            continue;
        }

        let (Ok(cursor), Ok(pos), Ok(scale)) = (win.cursor_position(), win.outer_position(), win.scale_factor()) else {
            continue;
        };
        let Some(r) = st.rects.lock().unwrap().get(&label).copied() else { continue };
        let lx = (cursor.x - pos.x as f64) / scale;
        let ly = (cursor.y - pos.y as f64) / scale;
        let inside = r.w > 0.0 && lx >= r.x && lx <= r.x + r.w && ly >= r.y && ly <= r.y + r.h;
        let was = st.hovered.lock().unwrap().contains(&label);
        if inside != was {
            if inside {
                st.hovered.lock().unwrap().insert(label.clone());
            } else {
                st.hovered.lock().unwrap().remove(&label);
            }
            let _ = win.set_ignore_cursor_events(!inside);
            let _ = app.emit_to(label.as_str(), HOVER_EVENT, inside);
        }
    }
}

// ---------------------------------------------------------------- barre Windows + place réservée

#[cfg(windows)]
mod shell {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::UI::Shell::{
        SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE,
        ABS_AUTOHIDE, APPBARDATA,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowRect, IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOWNA,
    };

    pub fn trays() -> Vec<HWND> {
        let mut v = Vec::new();
        unsafe {
            // La vraie barre des tâches (Sola OS a aussi une fenêtre de ce nom pour les icônes cachées).
            if let Some(main) = crate::services::systray::real_tray() {
                v.push(HWND(main as _));
            }
            let mut after: Option<HWND> = None;
            while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) {
                if h.0.is_null() {
                    break;
                }
                v.push(h);
                after = Some(h);
            }
        }
        v
    }

    fn data(hwnd: HWND) -> APPBARDATA {
        APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() }
    }

    pub fn autohide() -> bool {
        let Some(&main) = trays().first() else { return false };
        let mut d = data(main);
        unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 & ABS_AUTOHIDE != 0 }
    }

    pub fn set_autohide(on: bool) {
        let Some(&main) = trays().first() else { return };
        let mut d = data(main);
        d.lParam = LPARAM(if on { ABS_AUTOHIDE as isize } else { 0 });
        unsafe {
            SHAppBarMessage(ABM_SETSTATE, &mut d);
        }
    }

    pub fn show_trays(show: bool) {
        for h in trays() {
            unsafe {
                if show || IsWindowVisible(h).as_bool() {
                    let _ = ShowWindow(h, if show { SW_SHOWNA } else { SW_HIDE });
                }
            }
        }
    }

    /// Rectangles des barres Windows visibles (écran principal + écrans secondaires).
    pub fn taskbar_rects() -> Vec<RECT> {
        trays()
            .into_iter()
            .filter_map(|h| unsafe {
                if !IsWindowVisible(h).as_bool() {
                    return None;
                }
                let mut r = RECT::default();
                GetWindowRect(h, &mut r).ok()?;
                Some(r)
            })
            .collect()
    }

    /// Réserve une bande de `thick` px contre un bord (`edge` : 0 bas, 1 gauche, 2 droite) de `full`.
    pub fn reserve(hwnd: HWND, first: bool, edge: u8, full: RECT, thick: i32) {
        let mut d = data(hwnd);
        unsafe {
            if first {
                SHAppBarMessage(ABM_NEW, &mut d);
            }
            let want = match edge {
                1 => RECT { right: full.left + thick, ..full },
                2 => RECT { left: full.right - thick, ..full },
                _ => RECT { top: full.bottom - thick, ..full },
            };
            d.uEdge = match edge {
                1 => ABE_LEFT,
                2 => ABE_RIGHT,
                _ => ABE_BOTTOM,
            };
            d.rc = want;
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            if d.rc.right <= d.rc.left || d.rc.bottom <= d.rc.top {
                d.rc = want; // réponse vide de l'Explorateur : on garde la bande voulue
            }
            match edge {
                1 => d.rc.right = d.rc.left + thick,
                2 => d.rc.left = d.rc.right - thick,
                _ => d.rc.top = d.rc.bottom - thick,
            }
            SHAppBarMessage(ABM_SETPOS, &mut d);
        }
    }

    pub fn release(hwnd: HWND) {
        let mut d = data(hwnd);
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut d);
        }
    }
}

fn taskbar_top(mon: &tauri::Monitor) -> Option<i32> {
    #[cfg(windows)]
    {
        if shell::autohide() {
            return None;
        }
        let (x0, y0) = (mon.position().x, mon.position().y);
        let (w, h) = (mon.size().width as i32, mon.size().height as i32);
        let screen_bottom = y0 + h;
        // La barre posée en bas de CET écran.
        shell::taskbar_rects()
            .into_iter()
            .find(|r| r.left >= x0 - 2 && r.right <= x0 + w + 2 && r.bottom >= screen_bottom - 2 && r.top > y0 + h / 2)
            .map(|r| r.top)
    }
    #[cfg(not(windows))]
    {
        let _ = mon;
        None
    }
}

fn set_internal(app: &AppHandle, patch: Value) {
    config::update(app, |c| {
        let m = c.modules.entry(ID.to_string()).or_default();
        config::merge(&mut m.options, &patch);
    });
}

/// Applique l'option « masquer la barre Windows » (seulement si le Dock est activé).
fn apply_taskbar(app: &AppHandle) {
    let o = opt(app);
    let dock_on = config::get(app).modules.get(ID).is_some_and(|m| m.enabled);
    if dock_on && opt_bool(&o, "hideWindowsTaskbar", false) {
        hide_taskbar(app);
    } else {
        restore_taskbar(app);
    }
}

fn hide_taskbar(app: &AppHandle) {
    #[cfg(windows)]
    {
        if !opt_bool(&opt(app), "_taskbarHidden", false) {
            set_internal(app, json!({ "_taskbarHidden": true, "_taskbarWasAutoHide": shell::autohide() }));
        }
        shell::set_autohide(true);
        shell::show_trays(false);
    }
    #[cfg(not(windows))]
    let _ = app;
}

fn keep_taskbar_hidden() {
    #[cfg(windows)]
    shell::show_trays(false);
}

fn restore_taskbar(app: &AppHandle) {
    #[cfg(windows)]
    {
        let o = opt(app);
        if !opt_bool(&o, "_taskbarHidden", false) {
            return;
        }
        shell::show_trays(true);
        shell::set_autohide(opt_bool(&o, "_taskbarWasAutoHide", false));
        set_internal(app, json!({ "_taskbarHidden": false }));
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// Réserve le bas de l'écran pour le Dock (sauf en masquage auto).
fn apply_reserve(app: &AppHandle, win: &WebviewWindow, mon: &tauri::Monitor) {
    let o = opt(app);
    let want = opt_bool(&o, "reserveSpace", true) && !opt_bool(&o, "autohide", false);
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        let st = app.state::<DockState>();
        let Ok(h) = win.hwnd() else { return };
        let hwnd = HWND(h.0 as _);
        let label = win.label().to_string();
        if !want {
            if st.appbars.lock().unwrap().remove(&label) {
                shell::release(hwnd);
            }
            return;
        }
        let scale = mon.scale_factor();
        let icon = o["iconSize"].as_f64().unwrap_or(52.0);
        let margin = o["bottomMargin"].as_f64().unwrap_or(6.0);
        // Barre = icône + 2 × marge intérieure (5 px) + point des applis ouvertes ; + marge au bas.
        let height = ((icon + 10.0 + margin + 4.0) * scale).round() as i32;
        let first = st.appbars.lock().unwrap().insert(label);
        let left = mon.position().x;
        let right = left + mon.size().width as i32;
        let top = mon.position().y;
        let (edge, bottom) = match side(app) {
            Side::Left => (1, top + mon.size().height as i32),
            Side::Right => (2, top + mon.size().height as i32),
            Side::Bottom => (0, bottom_of(app, mon)),
        };
        let full = windows::Win32::Foundation::RECT { left, right, top, bottom };
        shell::reserve(hwnd, first, edge, full, height);
    }
    #[cfg(not(windows))]
    let _ = (win, want, mon);
}

fn release_reserve(app: &AppHandle, win: &WebviewWindow) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        if app.state::<DockState>().appbars.lock().unwrap().remove(win.label()) {
            if let Ok(h) = win.hwnd() {
                shell::release(HWND(h.0 as _));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (app, win);
}

/// Montre / cache une fenêtre du Dock sans voler le focus (le jeu garde le clavier).
fn set_shown(win: &WebviewWindow, on: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};
        if let Ok(h) = win.hwnd() {
            unsafe {
                let _ = ShowWindow(HWND(h.0 as _), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }
    #[cfg(not(windows))]
    let _ = if on { win.show() } else { win.hide() };
}

/// Menu Démarrer ou recherche Windows au premier plan ?
static START_OPEN: AtomicBool = AtomicBool::new(false);

fn start_menu_open() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let Some(exe) = crate::services::windows::exe_of_pid(pid) else { return false };
        let exe = exe.to_lowercase();
        ["startmenuexperiencehost", "searchhost", "searchapp", "shellexperiencehost"].iter().any(|n| exe.contains(n))
    }
    #[cfg(not(windows))]
    false
}

/// Vrai si le Dock doit rentrer sur cet écran (voir tick) : place du bas non réservée par Windows et
/// fenêtre agrandie au premier plan qui descend jusque sous le Dock.
fn smart_covered(mon: &tauri::Monitor, side: Side, dock_px: i32) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{POINT, RECT};
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetWindowRect, IsZoomed};
        let (mx, my) = (mon.position().x, mon.position().y);
        let bottom = my + mon.size().height as i32;
        let right = mx + mon.size().width as i32;
        let hmon = MonitorFromPoint(POINT { x: mx + 1, y: my + 1 }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        let w = &mi.rcWork;
        let reserved = match side {
            Side::Bottom => w.bottom <= bottom - dock_px,
            Side::Left => w.left >= mx + dock_px,
            Side::Right => w.right <= right - dock_px,
        };
        if reserved {
            return false; // la place est réservée : le Dock reste
        }
        let mut c = POINT::default();
        if GetCursorPos(&mut c).is_ok() && c.x >= mx && c.x < right && c.y >= my && c.y < bottom {
            let at_edge = match side {
                Side::Bottom => c.y >= bottom - 2,
                Side::Left => c.x <= mx + 1,
                Side::Right => c.x >= right - 2,
            };
            if at_edge {
                return false; // souris contre le bord : il ressort
            }
        }
        if GetAsyncKeyState(0x01) as u16 & 0x8000 != 0 {
            return false;
        }
        let fg = GetForegroundWindow();
        if fg.is_invalid() || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != hmon || !IsZoomed(fg).as_bool() {
            return false;
        }
        let mut r = RECT::default();
        GetWindowRect(fg, &mut r).is_ok()
            && match side {
                Side::Bottom => r.bottom > bottom - dock_px + 2,
                Side::Left => r.left < mx + dock_px - 2,
                Side::Right => r.right > right - dock_px + 2,
            }
    }
    #[cfg(not(windows))]
    {
        let _ = (mon, side, dock_px);
        false
    }
}
