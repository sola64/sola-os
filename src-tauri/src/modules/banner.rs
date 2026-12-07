//! Bannières de notification en haut à droite, comme sur macOS (option de l'Island :
//! Réglages › Island › « Notifications de Windows » › Bannières). Elles s'empilent, partent seules
//! après quelques secondes (pas pendant le survol), un clic ouvre l'appli, un glissé vers la droite efface.
//! La fenêtre prend juste la taille des bannières (aucune zone invisible qui bloquerait les clics)
//! et ne prend jamais le focus.

use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub const PUSH_EVENT: &str = "banner://push";
pub const CLEAR_EVENT: &str = "banner://clear";
const WIDTH: f64 = 372.0;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Banner {
    pub id: String,
    pub app: String,
    pub title: String,
    pub body: String,
    pub image: Option<String>,
    pub target: Option<String>,
}

/// Bannières arrivées avant que la page soit prête (premier affichage) : elle les demande au chargement.
static PENDING: Mutex<Vec<Banner>> = Mutex::new(Vec::new());

fn label() -> String {
    super::window_label("banner")
}

static LAST_PUSH: AtomicU64 = AtomicU64::new(0);
static WATCH: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Filet de sécurité : une bannière dure quelques secondes. Si la fenêtre est encore affichée longtemps
/// après la dernière (page bloquée, survol jamais terminé…), elle ne doit pas rester posée, invisible,
/// sur les boutons des fenêtres en haut à droite : on la cache et on vide la page.
fn watchdog() {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3));
        if now_ms().saturating_sub(LAST_PUSH.load(Ordering::SeqCst)) < 20_000 {
            continue;
        }
        let app = super::screens::app();
        super::screens::on_main(app, |app| {
            let Some(win) = app.get_webview_window(&label()) else { return };
            if !win.is_visible().unwrap_or(false) || cursor_inside(&win) {
                return;
            }
            let _ = win.hide();
            let _ = app.emit_to(label().as_str(), CLEAR_EVENT, ());
        });
    }
}

fn cursor_inside(win: &tauri::WebviewWindow) -> bool {
    let (Ok(c), Ok(p), Ok(s)) = (win.cursor_position(), win.outer_position(), win.outer_size()) else { return false };
    c.x >= p.x as f64 && c.y >= p.y as f64 && c.x < (p.x + s.width as i32) as f64 && c.y < (p.y + s.height as i32) as f64
}

pub fn take_pending() -> Vec<Banner> {
    std::mem::take(&mut *PENDING.lock().unwrap())
}

/// Les bannières remplacent l'Island pour les notifications de Windows.
pub fn wanted(app: &AppHandle) -> bool {
    crate::config::get(app)
        .modules
        .get("island")
        .and_then(|m| m.options["notifStyle"].as_str().map(|s| s == "banner"))
        .unwrap_or(false)
}

pub fn push(app: &AppHandle, b: Banner) {
    LAST_PUSH.store(now_ms(), Ordering::SeqCst);
    if !WATCH.swap(true, Ordering::SeqCst) {
        std::thread::spawn(watchdog);
    }
    // Écran verrouillé (rideau Sola) : rien ne s'affiche par-dessus, comme sur Mac (confidentialité).
    if super::lockscreen::active() {
        return;
    }
    let created = app.get_webview_window(&label()).is_some();
    if !created {
        PENDING.lock().unwrap().push(b.clone());
    }
    super::screens::on_main(app, move |app| {
        if app.get_webview_window(&label()).is_none() {
            let Ok(win) = WebviewWindowBuilder::new(app, label(), WebviewUrl::App("banner/index.html".into()))
                .additional_browser_args(super::screens::BROWSER_ARGS)
                .title("Sola Notifications")
                .inner_size(WIDTH, 100.0)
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
                .build()
            else {
                return;
            };
            #[cfg(windows)]
            if let Ok(h) = win.hwnd() {
                use windows::Win32::Foundation::HWND;
                use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};
                unsafe {
                    let h = HWND(h.0 as _);
                    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                    SetWindowLongPtrW(h, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize);
                }
            }
        }
        if created {
            let _ = app.emit_to(label().as_str(), PUSH_EVENT, b);
        }
    });
}

/// La page donne la hauteur de sa pile (px CSS) : 0 = plus rien, la fenêtre se cache.
pub fn layout(app: &AppHandle, height: f64) {
    let Some(win) = app.get_webview_window(&label()) else { return };
    if height <= 0.0 {
        let _ = win.hide();
        return;
    }
    let mons = super::screens::monitors(app);
    let Some(m) = mons.iter().find(|m| m.position().x == 0 && m.position().y == 0).or(mons.first()) else { return };
    let sf = m.scale_factor();
    // Sous la barre des menus de Sola (si elle est là), contre le bord droit.
    let top = if super::menubar::is_open(app) { 30.0 } else { 4.0 };
    let (w, h) = ((WIDTH * sf).round() as u32, (height * sf).round() as u32);
    let _ = win.set_size(PhysicalSize::new(w, h));
    let x = m.position().x + m.size().width as i32 - w as i32;
    let _ = win.set_position(PhysicalPosition::new(x, m.position().y + (top * sf).round() as i32));
    if !win.is_visible().unwrap_or(false) {
        #[cfg(windows)]
        if let Ok(hw) = win.hwnd() {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE};
            unsafe {
                let _ = ShowWindow(HWND(hw.0 as _), SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(HWND(hw.0 as _), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            return;
        }
        let _ = win.show();
    }
}
