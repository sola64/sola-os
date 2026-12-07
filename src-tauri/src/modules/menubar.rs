//! Barre des menus façon macOS, en haut de chaque écran.
//!
//! - Fenêtre transparente sur toute la largeur (place sous la barre pour les menus déroulants et
//!   le Centre de contrôle). Elle laisse passer les clics partout sauf sur les zones envoyées par
//!   le front (la barre + le menu ouvert).
//! - Place réservée en haut (comme le Dock en bas) : les fenêtres agrandies commencent sous la barre.
//! - Suit l'appli au premier plan (son nom en gras, à gauche) ; s'efface devant le plein écran.
//! - L'Island reste toujours au-dessus de la barre (comme l'encoche sur Mac).

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use super::island::HitRect;
use crate::config;

pub const ID: &str = "menubar";
pub const ACTIVE_EVENT: &str = "menubar://active";

/// Hauteur de la barre (px logiques). La fenêtre n'a que cette hauteur au repos ; le front
/// l'agrandit le temps qu'un menu ou le Centre de contrôle est ouvert (moins de mémoire graphique).
pub const BAR_H: f64 = 28.0;

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
pub struct ActiveApp {
    pub name: String,
    pub exe: String,
    pub hwnd: String,
}

#[derive(Default)]
pub struct MenubarState {
    rects: Mutex<HashMap<String, Vec<HitRect>>>,
    hovered: Mutex<HashSet<String>>,
    fullscreen: Mutex<HashSet<String>>,
    /// Barre repliée vers le haut : une fenêtre agrandie passe dessous et Windows n'a pas laissé la place.
    covered: Mutex<HashSet<String>>,
    appbars: Mutex<HashSet<String>>,
    /// Hauteur voulue par fenêtre (px logiques) : BAR_H, ou plus pendant qu'un menu est ouvert.
    heights: Mutex<HashMap<String, f64>>,
    active: Mutex<ActiveApp>,
    tracker_started: AtomicBool,
}

pub fn default_options() -> Value {
    json!({
        "allScreens": true,
        "reserveSpace": true,
        "opacity": 0.55,
        "showDate": true,
        "showSeconds": false,
        "showBatteryPercent": true,
        "showWeather": true,
        "mascot": true,
        "showNextEvent": true,
        "showTrayApps": true
    })
}

fn base() -> String {
    super::window_label(ID)
}

fn opt(app: &AppHandle) -> Value {
    config::get(app).modules.get(ID).map(|m| m.options.clone()).unwrap_or_else(default_options)
}

fn monitor_of(app: &AppHandle, label: &str) -> Option<tauri::Monitor> {
    let i = super::screens::index_of(&base(), label)?;
    super::screens::monitors(app).into_iter().nth(i)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    crate::services::systray::sync(app);
    crate::services::status::set_wanted(true);
    let mons = super::screens::monitors(app);
    let count = if opt(app)["allScreens"].as_bool().unwrap_or(true) { mons.len().max(1) } else { 1 };
    config::log(&format!("barre des menus : {} écran(s) vu(s), {count} fenêtre(s) voulue(s)", mons.len()));
    for (i, mon) in mons.iter().enumerate().take(count) {
        let label = super::screens::label_for(&base(), i);
        match app.get_webview_window(&label) {
            Some(win) => {
                place(app, &win, mon);
                win.show()?;
            }
            None => {
                if let Err(e) = create(app, &label, mon) {
                    config::log(&format!("barre des menus : fenêtre {label} impossible : {e}"));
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
    raise_island(app);
    start_tracker(app);
    Ok(())
}

fn create(app: &AppHandle, label: &str, mon: &tauri::Monitor) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::App("modules/menubar/index.html".into()))
        .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
        .title("Sola Barre des menus")
        .inner_size(800.0, BAR_H)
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
    // Cliquer sur la barre la passe au premier plan : on remet l'Island par-dessus.
    let handle = app.clone();
    win.on_window_event(move |e| {
        if let tauri::WindowEvent::Focused(true) = e {
            raise_island(&handle);
        }
    });
    win.set_ignore_cursor_events(true)?;
    forget(app, label);
    super::screens::on_all_desktops(&win);
    win.show()?;
    place(app, &win, mon);
    raise_island(app);
    Ok(())
}

/// Position en haut de l'écran + place réservée (Windows décale la fenêtre après la réservation :
/// on la remet donc en haut ensuite).
fn place(app: &AppHandle, win: &WebviewWindow, mon: &tauri::Monitor) {
    position(app, win, mon);
    apply_reserve(app, win, mon);
    position(app, win, mon);
    super::island::reposition(app);
}

fn position(app: &AppHandle, win: &WebviewWindow, mon: &tauri::Monitor) {
    let scale = mon.scale_factor();
    let h = app.state::<MenubarState>().heights.lock().unwrap().get(win.label()).copied().unwrap_or(BAR_H);
    let _ = win.set_size(PhysicalSize::new(mon.size().width, (h * scale).round() as u32));
    let _ = win.set_position(PhysicalPosition::new(mon.position().x, mon.position().y));
    super::screens::remember(win);
}

fn forget(app: &AppHandle, label: &str) {
    let st = app.state::<MenubarState>();
    st.rects.lock().unwrap().remove(label);
    st.hovered.lock().unwrap().remove(label);
    st.fullscreen.lock().unwrap().remove(label);
    st.covered.lock().unwrap().remove(label);
    st.heights.lock().unwrap().remove(label);
}

pub fn close(app: &AppHandle, _id: &str) {
    crate::services::systray::sync(app);
    crate::services::status::set_wanted(false);
    for win in super::screens::windows(app, &base()) {
        release_reserve(app, &win);
        forget(app, win.label());
        let _ = win.destroy();
    }
}

/// À la fermeture de Sola OS : on rend la place réservée.
pub fn cleanup(app: &AppHandle) {
    for win in super::screens::windows(app, &base()) {
        release_reserve(app, &win);
    }
}

pub fn on_options(app: &AppHandle) {
    let _ = open(app);
    crate::services::systray::sync(app);
    for win in super::screens::windows(app, &base()) {
        if let Some(mon) = monitor_of(app, win.label()) {
            place(app, &win, &mon);
        }
    }
}

/// Le front agrandit la fenêtre le temps d'un menu, puis la ramène à la hauteur de la barre.
/// La barre des menus est-elle ouverte (au moins une fenêtre) ?
pub fn is_open(app: &AppHandle) -> bool {
    !super::screens::windows(app, &base()).is_empty()
}

pub fn set_height(app: &AppHandle, label: &str, height: f64) {
    let h = height.clamp(BAR_H, 2400.0);
    app.state::<MenubarState>().heights.lock().unwrap().insert(label.to_string(), h);
    if let (Some(win), Some(mon)) = (app.get_webview_window(label), monitor_of(app, label)) {
        position(app, &win, &mon);
    }
}

pub fn set_rects(app: &AppHandle, label: &str, rects: Vec<HitRect>) {
    app.state::<MenubarState>().rects.lock().unwrap().insert(label.to_string(), rects);
}

pub fn active(app: &AppHandle) -> ActiveApp {
    app.state::<MenubarState>().active.lock().unwrap().clone()
}

/// L'Island (toujours au premier plan, elle aussi) repasse au-dessus de la barre.
fn raise_island(app: &AppHandle) {
    // Écran verrouillé : rien ne passe au-dessus du rideau (confidentialité).
    if super::lockscreen::active() {
        return;
    }
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
        for win in super::screens::windows(app, &super::window_label("island")) {
            if let Ok(h) = win.hwnd() {
                unsafe {
                    let _ = SetWindowPos(HWND(h.0 as _), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

fn start_tracker(app: &AppHandle) {
    if app.state::<MenubarState>().tracker_started.swap(true, Ordering::SeqCst) {
        return;
    }
    super::screens::heartbeat(app, Duration::from_millis(40), tick);
}

/// Sur le thread de l'interface : survol des zones, plein écran, appli au premier plan.
fn tick(app: &AppHandle, n: u32) {
    let wins = super::screens::windows(app, &base());
    if wins.is_empty() {
        return;
    }
    let st = app.state::<MenubarState>();
    for win in &wins {
        let label = win.label().to_string();
        // Plein écran (toutes les ~200 ms) : la barre s'efface.
        if n.is_multiple_of(5) {
            let fs = super::island::fullscreen_on(win);
            let was = st.fullscreen.lock().unwrap().contains(&label);
            if fs != was {
                if fs {
                    st.fullscreen.lock().unwrap().insert(label.clone());
                    let _ = win.hide();
                } else {
                    st.fullscreen.lock().unwrap().remove(&label);
                    let _ = win.show();
                    raise_island(app);
                }
            }
        }
        // Masquage intelligent (toutes les ~120 ms) : si Windows n'a pas laissé la place en haut et
        // qu'une fenêtre agrandie passe sous la barre, la barre glisse vers le haut (la fenêtre n'est
        // jamais coupée) ; elle revient quand la souris touche le haut de l'écran, comme sur Mac.
        if n.is_multiple_of(3) {
            if let Some(mon) = monitor_of(app, &label) {
                let menu_open = st.heights.lock().unwrap().get(&label).is_some_and(|h| *h > BAR_H + 1.0);
                let was = st.covered.lock().unwrap().contains(&label);
                let cover = !menu_open && smart::covered(&mon, (BAR_H * mon.scale_factor()).round() as i32, was);
                if cover != was {
                    if cover {
                        st.covered.lock().unwrap().insert(label.clone());
                    } else {
                        st.covered.lock().unwrap().remove(&label);
                    }
                    use tauri::Emitter;
                    let _ = app.emit_to(label.as_str(), "menubar://covered", cover);
                }
            }
        }
        if n.is_multiple_of(75) {
            if let Some(mon) = monitor_of(app, &label) {
                keep_in_place(app, win, &mon);
            }
            super::island::reposition(app);
        }
        let (Ok(cursor), Ok(pos), Ok(scale)) = (win.cursor_position(), win.outer_position(), win.scale_factor()) else { continue };
        let (lx, ly) = ((cursor.x - pos.x as f64) / scale, (cursor.y - pos.y as f64) / scale);
        // Barre repliée : elle ne capte plus aucun clic (ils vont à la fenêtre dessous).
        let folded = st.covered.lock().unwrap().contains(&label);
        let inside = !folded
            && st
                .rects
                .lock()
                .unwrap()
                .get(&label)
                .is_some_and(|rs| rs.iter().any(|r| lx >= r.x && lx <= r.x + r.w && ly >= r.y && ly <= r.y + r.h));
        let was = st.hovered.lock().unwrap().contains(&label);
        if inside != was {
            if inside {
                st.hovered.lock().unwrap().insert(label.clone());
            } else {
                st.hovered.lock().unwrap().remove(&label);
            }
            let _ = win.set_ignore_cursor_events(!inside);
        }
    }
    if n.is_multiple_of(4) {
        track_foreground(app);
    }
}

/// Windows a pu déplacer la barre (changement de résolution, barre des tâches…) : on la remet.
fn keep_in_place(app: &AppHandle, win: &WebviewWindow, mon: &tauri::Monitor) {
    let Ok(p) = win.outer_position() else { return };
    let Ok(s) = win.outer_size() else { return };
    if p.x != mon.position().x || p.y != mon.position().y || s.width != mon.size().width {
        place(app, win, mon);
    }
}

fn track_foreground(app: &AppHandle) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId};
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)) };
        if pid == std::process::id() {
            return; // nos fenêtres : on garde l'appli d'avant (comme sur Mac)
        }
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(fg, &mut buf) } as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        let next = if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            ActiveApp { name: "Bureau".into(), exe: String::new(), hwnd: String::new() }
        } else {
            let exe = crate::services::windows::exe_of_window(fg.0 as isize, pid).unwrap_or_default();
            let name = if exe.is_empty() { "Application".into() } else { crate::services::windows::app_name(app, &exe) };
            ActiveApp { name, exe, hwnd: (fg.0 as isize).to_string() }
        };
        let st = app.state::<MenubarState>();
        let mut cur = st.active.lock().unwrap();
        if *cur != next {
            *cur = next.clone();
            drop(cur);
            // Les widgets du bureau s'effacent quand on travaille dans une appli (comme macOS Sonoma).
            let desk = next.exe.is_empty();
            super::screens::emit_to_module(app, &super::window_label("widgets"), "widgets://desktop", desk);
            super::screens::emit_to_module(app, &base(), ACTIVE_EVENT, next);
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

// ---------------------------------------------------------------- place réservée (barre d'application)

fn apply_reserve(app: &AppHandle, win: &WebviewWindow, mon: &tauri::Monitor) {
    let want = opt(app)["reserveSpace"].as_bool().unwrap_or(true);
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_SETPOS, APPBARDATA};
        let st = app.state::<MenubarState>();
        let label = win.label().to_string();
        let Ok(h) = win.hwnd() else { return };
        let hwnd = HWND(h.0 as _);
        if !want {
            workarea::forget(&label);
            if st.appbars.lock().unwrap().remove(&label) {
                release(hwnd);
            }
            return;
        }
        let height = (BAR_H * mon.scale_factor()).round() as i32;
        let first = st.appbars.lock().unwrap().insert(label.clone());
        let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
        let (left, top) = (mon.position().x, mon.position().y);
        unsafe {
            let new = if first { SHAppBarMessage(ABM_NEW, &mut d) } else { 1 };
            d.uEdge = ABE_TOP;
            d.rc = RECT { left, right: left + mon.size().width as i32, top, bottom: top + height };
            let q = SHAppBarMessage(ABM_QUERYPOS, &mut d);
            d.rc.bottom = d.rc.top + height;
            let s = SHAppBarMessage(ABM_SETPOS, &mut d);
            // Certaines versions de Windows acceptent la demande sans l'appliquer (zone utilisable
            // inchangée : les fenêtres agrandies passent sous la barre). Sola OS veille donc lui-même.
            workarea::want(&label, (left, top, left + mon.size().width as i32, top + mon.size().height as i32), height);
            let _ = (new, q, s);
        }
    }
    #[cfg(not(windows))]
    let _ = (win, want, mon);
}

#[cfg(windows)]
fn release(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_REMOVE, APPBARDATA};
    let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut d);
    }
}

fn release_reserve(app: &AppHandle, win: &WebviewWindow) {
    #[cfg(windows)]
    workarea::forget(win.label());
    #[cfg(windows)]
    {
        if app.state::<MenubarState>().appbars.lock().unwrap().remove(win.label()) {
            if let Ok(h) = win.hwnd() {
                release(windows::Win32::Foundation::HWND(h.0 as _));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (app, win);
}

/// Actions du menu de l'appli active : masquer, fermer la fenêtre, quitter, afficher le fichier.
pub fn app_action(app: &AppHandle, action: &str) -> Result<(), String> {
    let a = active(app);
    match action {
        "hide" => crate::services::windows::minimize(&a.hwnd),
        "close" => crate::services::windows::close(&a.hwnd),
        "quit" => {
            if a.exe.is_empty() {
                return Err("pas d'appli à quitter".into());
            }
            for w in crate::services::windows::enumerate() {
                if w.exe.eq_ignore_ascii_case(&a.exe) {
                    crate::services::windows::close(&w.hwnd);
                }
            }
        }
        "reveal" => {
            if !a.exe.is_empty() {
                std::process::Command::new("explorer").arg(format!("/select,{}", a.exe)).spawn().map_err(|e| e.to_string())?;
            }
        }
        _ => return Err(format!("action inconnue : {action}")),
    }
    Ok(())
}

/// Place de la barre des menus tenue par Sola OS lui-même : si Windows n'a pas réduit la zone
/// utilisable de l'écran (bug de certaines versions), on la réduit (sans prévenir l'Explorateur, qui
/// sinon la remet aussitôt à l'écran entier) et on recale les fenêtres déjà agrandies.
#[cfg(windows)]
mod workarea {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, SetWindowPos, SystemParametersInfoW, SPIF_SENDWININICHANGE,
        SPI_SETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    /// Par fenêtre de barre : (écran left, top, right, bottom), hauteur en pixels.
    static WANT: Mutex<Option<HashMap<String, ((i32, i32, i32, i32), i32)>>> = Mutex::new(None);
    static STARTED: AtomicBool = AtomicBool::new(false);
    /// Corrections récentes : au-delà de 2 par tranche de 10 minutes, on laisse Windows faire.
    static FIXES: Mutex<Vec<std::time::Instant>> = Mutex::new(Vec::new());
    /// Pause après une bagarre avec Windows (jamais définitive : au démarrage, le Dock qui cache la
    /// barre des tâches fait recalculer la zone plusieurs fois, ce qui faisait abandonner pour de bon).
    static PAUSED_UNTIL: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    static MOVED: Mutex<Option<std::collections::HashMap<isize, std::time::Instant>>> = Mutex::new(None);

    fn allowed() -> bool {
        if PAUSED_UNTIL.lock().unwrap().is_some_and(|t| std::time::Instant::now() < t) {
            return false;
        }
        let mut f = FIXES.lock().unwrap();
        f.retain(|t| t.elapsed() < std::time::Duration::from_secs(60));
        // Plus de 10 corrections en une minute (les deux écrans comptent) : Windows reprend la place
        // en boucle ; on le laisse 5 minutes, puis on réessaie.
        if f.len() >= 10 {
            f.clear();
            *PAUSED_UNTIL.lock().unwrap() = Some(std::time::Instant::now() + std::time::Duration::from_secs(300));
            crate::config::log("barre des menus : Windows reprend sans cesse la place en haut de l'écran, nouvel essai dans 5 min");
            return false;
        }
        f.push(std::time::Instant::now());
        true
    }

    pub fn want(label: &str, mon: (i32, i32, i32, i32), height: i32) {
        WANT.lock().unwrap().get_or_insert_with(HashMap::new).insert(label.to_string(), (mon, height));
        check();
        if !STARTED.swap(true, Ordering::SeqCst) {
            // L'Explorateur recalcule parfois la zone (barre des tâches, écrans…) : on revérifie.
            std::thread::spawn(|| loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                check();
            });
        }
    }

    /// Rend la place : l'Explorateur recalcule la zone utilisable à sa façon.
    pub fn forget(label: &str) {
        let Some(((l, t, r, b), _)) = WANT.lock().unwrap().as_mut().and_then(|m| m.remove(label)) else { return };
        unsafe {
            let mon = MonitorFromPoint(POINT { x: l + 1, y: t + 1 }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                let mut rc = mi.rcWork;
                if rc.top > t {
                    rc.top = t;
                }
                let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut rc as *mut RECT as *mut _), SPIF_SENDWININICHANGE);
            }
        }
        let _ = (r, b);
    }

    fn check() {
        let list: Vec<((i32, i32, i32, i32), i32)> = WANT.lock().unwrap().as_ref().map(|m| m.values().copied().collect()).unwrap_or_default();
        for ((l, t, _r, _b), h) in list {
            unsafe {
                let mon = MonitorFromPoint(POINT { x: l + 1, y: t + 1 }, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if !GetMonitorInfoW(mon, &mut mi).as_bool() || mi.rcMonitor.top != t {
                    continue;
                }
                if mi.rcWork.top >= t + h {
                    // Place bien réservée : une fenêtre agrandie pendant que Windows l'avait reprise
                    // reste sous la barre (haut de la fenêtre caché) ; on la recale.
                    relayout(mon, mi.rcWork);
                    continue;
                }
                // Windows reprend la place juste après (il ne veut pas de la réservation) : on ne
                // se bat jamais avec lui, sinon les fenêtres agrandies montent et descendent sans fin.
                if !allowed() {
                    continue;
                }
                let old = mi.rcWork;
                let mut rc = old;
                rc.top = t + h;
                if SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut rc as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() {
                    crate::config::log(&format!("barre des menus : zone utilisable réduite par Sola OS ({},{} → {},{})", rc.left, rc.top, rc.right, rc.bottom));
                    relayout(mon, rc);
                }
            }
        }
    }

    struct Ctx {
        mon: windows::Win32::Graphics::Gdi::HMONITOR,
        work: RECT,
    }

    /// Fenêtres déjà agrandies sur cet écran : recalées dans la nouvelle zone (bordures comprises).
    unsafe fn relayout(mon: windows::Win32::Graphics::Gdi::HMONITOR, work: RECT) {
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> windows::core::BOOL {
            let c = &*(lp.0 as *const Ctx);
            if IsWindowVisible(h).as_bool() && IsZoomed(h).as_bool() && !IsIconic(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == c.mon {
                let mut r = RECT::default();
                // Une fenêtre est recalée au plus toutes les 20 s (une appli en administrateur refuse d'être
                // déplacée : on ne réessaie pas en boucle).
                let first_time = {
                    let mut m = MOVED.lock().unwrap();
                    let m = m.get_or_insert_with(std::collections::HashMap::new);
                    let ok = m.get(&(h.0 as isize)).is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(20));
                    if ok {
                        m.insert(h.0 as isize, std::time::Instant::now());
                    }
                    ok
                };
                if first_time && GetWindowRect(h, &mut r).is_ok() && r.top < c.work.top - 1 {
                    // Bordure invisible des fenêtres agrandies (≈ 8 px) : gardée telle quelle.
                    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                    let _ = GetMonitorInfoW(c.mon, &mut mi);
                    let f = (mi.rcMonitor.left - r.left).max(0);
                    let _ = SetWindowPos(
                        h,
                        None,
                        c.work.left - f,
                        c.work.top - f,
                        c.work.right - c.work.left + 2 * f,
                        c.work.bottom - c.work.top + 2 * f,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            true.into()
        }
        let ctx = Ctx { mon, work };
        let _ = EnumWindows(Some(each), LPARAM(&ctx as *const Ctx as isize));
    }
}

/// Masquage intelligent de la barre (voir tick).
mod smart {
    /// Vrai si la barre doit se replier sur cet écran.
    pub fn covered(mon: &tauri::Monitor, bar_px: i32, was_covered: bool) -> bool {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::Foundation::{POINT, RECT};
            use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
            use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
            use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetWindowRect, IsZoomed};
            let (mx, my) = (mon.position().x, mon.position().y);
            let hmon = MonitorFromPoint(POINT { x: mx + 1, y: my + 1 }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
                return false;
            }
            // Windows a bien laissé la place : rien à faire, la barre reste.
            if mi.rcWork.top >= my + bar_px {
                return false;
            }
            // Souris tout en haut de l'écran, ou sur la barre : elle revient (et reste tant qu'on y est).
            let mut c = POINT::default();
            if GetCursorPos(&mut c).is_ok() && c.x >= mx && c.x < mx + mon.size().width as i32 {
                // Bord haut touché : elle revient ; déjà revenue : elle reste tant que la souris est dessus.
                if c.y <= my + 1 || (!was_covered && c.y < my + bar_px + 4) {
                    return false;
                }
            }
            // Clic gauche enfoncé (on déplace une fenêtre) : on ne bouge pas.
            if GetAsyncKeyState(0x01) as u16 & 0x8000 != 0 {
                return false;
            }
            let fg = GetForegroundWindow();
            if fg.is_invalid() || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != hmon || !IsZoomed(fg).as_bool() {
                return false;
            }
            let mut r = RECT::default();
            GetWindowRect(fg, &mut r).is_ok() && r.top < my + bar_px - 2
        }
        #[cfg(not(windows))]
        {
            let _ = (mon, bar_px, was_covered);
            false
        }
    }
}
