//! Bascule entre applis façon Mac (Cmd+Tab) sur Alt+Tab.
//!
//! - Un crochet clavier bas niveau intercepte Alt+Tab (sauf devant un jeu / une vidéo en plein
//!   écran, où on laisse faire Windows). Le crochet ne fait QUE poster un message : tout le reste
//!   se passe dans un fil de travail (Windows coupe les crochets trop lents).
//! - Comme sur Mac, on bascule entre APPLIS (pas entre fenêtres), dans l'ordre d'utilisation.
//! - Un Alt+Tab rapide bascule sans rien afficher ; maintenu > 120 ms, la rangée d'icônes apparaît.
//! - Tab / Maj+Tab / flèches : suivante / précédente ; Échap : annuler ; relâcher Alt : valider.

use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const ID: &str = "switcher";
pub const EVENT: &str = "switcher://state";

const WIN_W: f64 = 1100.0;
const WIN_H: f64 = 600.0; // rangée d'icônes + aperçu de la fenêtre au-dessus

static ENABLED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static TX: Mutex<Option<Sender<Msg>>> = Mutex::new(None);

#[derive(Debug, Clone, Copy)]
enum Msg {
    Next,
    Prev,
    Commit,
    Cancel,
    /// Croix ✕ cliquée : fermer la fenêtre de l'appli n° i (comme l'Alt+Tab de Windows).
    CloseAt(usize),
    /// Clic sur une icône : basculer vers l'appli n° i.
    PickAt(usize),
}

/// Appelés par le front (souris) pendant qu'Alt+Tab est affiché.
pub fn close_at(i: usize) {
    send(Msg::CloseAt(i));
}
pub fn pick_at(i: usize) {
    send(Msg::PickAt(i));
}

#[derive(Serialize, Clone)]
pub struct SwitchApp {
    pub name: String,
    pub icon: Option<String>,
    pub hwnd: String,
    pub count: usize,
}

#[derive(Serialize, Clone)]
struct State {
    visible: bool,
    apps: Vec<SwitchApp>,
    index: usize,
}

pub fn default_options() -> Value {
    json!({})
}

fn label() -> String {
    super::window_label(ID)
}

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(&label()).is_none() {
        let win = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("switcher/index.html".into()))
            .additional_browser_args(super::screens::BROWSER_ARGS)
            .title("Sola Bascule")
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
        win.set_ignore_cursor_events(true)?;
    }
    ENABLED.store(true, Ordering::Relaxed);
    if !STARTED.swap(true, Ordering::SeqCst) {
        let (tx, rx) = channel::<Msg>();
        *TX.lock().unwrap() = Some(tx);
        std::thread::spawn(move || worker(rx));
        #[cfg(windows)]
        std::thread::spawn(hook::run);
    }
    Ok(())
}

pub fn close(app: &AppHandle, _id: &str) {
    ENABLED.store(false, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window(&label()) {
        let _ = w.destroy();
    }
}

pub fn on_options(_app: &AppHandle) {}

fn send(m: Msg) {
    if let Some(tx) = TX.lock().unwrap().as_ref() {
        let _ = tx.send(m);
    }
}

/// Applis ouvertes, de la plus récemment utilisée à la plus ancienne (ordre des fenêtres à l'écran).
fn list_apps() -> Vec<SwitchApp> {
    let app = super::screens::app();
    let mut out: Vec<(String, SwitchApp)> = Vec::new();
    for w in crate::services::windows::enumerate() {
        let key = w.exe.to_lowercase();
        if let Some((_, a)) = out.iter_mut().find(|(k, _)| *k == key) {
            a.count += 1;
            continue;
        }
        let name = crate::services::windows::app_name(app, &w.exe);
        let icon = crate::services::windows::app_icon(app, &w.exe);
        out.push((key, SwitchApp { name: if name.is_empty() { w.title.clone() } else { name }, icon, hwnd: w.hwnd.clone(), count: 1 }));
    }
    out.into_iter().map(|(_, a)| a).collect()
}

fn worker(rx: std::sync::mpsc::Receiver<Msg>) {
    let app = super::screens::app();
    let mut apps: Vec<SwitchApp> = Vec::new();
    let mut index = 0usize;
    let mut active = false;
    let mut visible = false;
    let emit = |apps: &Vec<SwitchApp>, index: usize, visible: bool| {
        let _ = app.emit_to(label().as_str(), EVENT, State { visible, apps: apps.clone(), index });
    };
    loop {
        // Maintenu assez longtemps : on montre la rangée d'icônes.
        let msg = if active && !visible {
            match rx.recv_timeout(Duration::from_millis(120)) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        };
        let Some(msg) = msg else {
            visible = true;
            emit(&apps, index, true);
            show(app, true);
            continue;
        };
        match msg {
            Msg::Next | Msg::Prev => {
                if !active {
                    apps = list_apps();
                    if apps.is_empty() {
                        continue;
                    }
                    active = true;
                    visible = false;
                    index = 0;
                }
                let n = apps.len();
                index = if matches!(msg, Msg::Next) { (index + 1) % n } else { (index + n - 1) % n };
                if visible {
                    emit(&apps, index, true);
                }
            }
            Msg::PickAt(i) => {
                if !active || i >= apps.len() {
                    continue;
                }
                index = i;
                active = false;
                visible = false;
                emit(&apps, index, false);
                show(app, false);
                crate::services::windows::activate(&apps[index].hwnd);
            }
            Msg::CloseAt(i) => {
                if !active {
                    continue;
                }
                let Some(a) = apps.get(i).cloned() else { continue };
                index = i;
                crate::services::windows::close(&a.hwnd);
                // On laisse l'appli se fermer (elle peut demander « Enregistrer ? »), puis on
                // remet la liste à jour en gardant la sélection au même endroit.
                std::thread::sleep(Duration::from_millis(350));
                apps = list_apps();
                if apps.is_empty() {
                    active = false;
                    visible = false;
                    emit(&apps, 0, false);
                    show(app, false);
                    continue;
                }
                index = index.min(apps.len() - 1);
                if visible {
                    emit(&apps, index, true);
                }
            }
            Msg::Commit | Msg::Cancel => {
                if !active {
                    continue;
                }
                active = false;
                if visible {
                    visible = false;
                    emit(&apps, index, false);
                    show(app, false);
                }
                if matches!(msg, Msg::Commit) {
                    if let Some(a) = apps.get(index) {
                        crate::services::windows::activate(&a.hwnd);
                    }
                }
            }
        }
    }
}

/// Montre (centrée sur l'écran de la souris) ou cache la fenêtre, sur le thread de l'interface.
fn show(app: &AppHandle, on: bool) {
    let _ = app.run_on_main_thread(move || {
        let app = super::screens::app();
        let Some(win) = app.get_webview_window(&label()) else { return };
        if !on {
            let _ = win.set_ignore_cursor_events(true);
            let _ = win.hide();
            return;
        }
        // Affichée : la souris peut cliquer une icône ou une croix ✕.
        let _ = win.set_ignore_cursor_events(false);
        if let (Ok(c), Ok(mons)) = (win.cursor_position(), win.available_monitors()) {
            let mon = mons.into_iter().find(|m| {
                let (p, s) = (m.position(), m.size());
                c.x >= p.x as f64 && c.x < (p.x + s.width as i32) as f64 && c.y >= p.y as f64 && c.y < (p.y + s.height as i32) as f64
            });
            if let Some(m) = mon {
                let sf = m.scale_factor();
                let (w, h) = ((WIN_W * sf) as i32, (WIN_H * sf) as i32);
                let x = m.position().x + (m.size().width as i32 - w) / 2;
                let y = m.position().y + (m.size().height as i32 - h) / 2;
                let _ = win.set_position(PhysicalPosition::new(x, y));
            }
        }
        let _ = win.show();
    });
}

// ---------------------------------------------------------------- crochet clavier

#[cfg(windows)]
mod hook {
    use super::{send, Msg, ENABLED};
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, GetAsyncKeyState, KEYEVENTF_KEYUP, VK_ESCAPE, VK_LEFT, VK_LMENU, VK_MENU, VK_RIGHT, VK_RMENU, VK_SHIFT, VK_TAB,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL,
        WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    /// Bascule en cours (Alt encore enfoncé).
    static SWITCHING: AtomicBool = AtomicBool::new(false);

    pub fn run() {
        unsafe {
            let Ok(_h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc_), None, 0) else {
                crate::config::log("bascule : crochet clavier refusé par Windows");
                return;
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        }
    }

    unsafe extern "system" fn proc_(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && ENABLED.load(Ordering::Relaxed) {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let up = matches!(wp.0 as u32, WM_KEYUP | WM_SYSKEYUP);
            let vk = k.vkCode as u16;
            let alt = k.flags.0 & LLKHF_ALTDOWN.0 != 0 || GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000 != 0;
            if !injected {
                if vk == VK_TAB.0 && down && alt {
                    if !SWITCHING.load(Ordering::Relaxed) {
                        // Seulement devant un jeu en plein écran EXCLUSIF (rien ne peut s'afficher
                        // par-dessus) : on laisse Windows gérer. Ailleurs, c'est toujours Sola.
                        if super::super::hotcorners::exclusive_fullscreen() {
                            return CallNextHookEx(None, code, wp, lp);
                        }
                        SWITCHING.store(true, Ordering::Relaxed);
                        // Touche « neutre » : sans elle, relâcher Alt ouvrirait le menu de l'appli active.
                        keybd_event(0xE8, 0, Default::default(), 0);
                        keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    }
                    let shift = GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000 != 0;
                    send(if shift { Msg::Prev } else { Msg::Next });
                    return LRESULT(1); // Windows ne voit pas cet Alt+Tab
                }
                if SWITCHING.load(Ordering::Relaxed) {
                    if down && (vk == VK_RIGHT.0) {
                        send(Msg::Next);
                        return LRESULT(1);
                    }
                    if down && (vk == VK_LEFT.0) {
                        send(Msg::Prev);
                        return LRESULT(1);
                    }
                    if down && vk == VK_ESCAPE.0 {
                        SWITCHING.store(false, Ordering::Relaxed);
                        send(Msg::Cancel);
                        return LRESULT(1);
                    }
                    if up && (vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0) {
                        SWITCHING.store(false, Ordering::Relaxed);
                        send(Msg::Commit);
                        // on laisse passer le relâchement d'Alt (sinon Alt resterait « enfoncé »)
                    }
                }
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
