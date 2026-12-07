//! Multi-écrans : une fenêtre par écran pour l'Island et le Dock.
//! Écran principal en premier ; la fenêtre de l'écran n° i s'appelle « base » (i = 0) ou « base-i ».
//!
//! ATTENTION (plantage corrigé) : `app.available_monitors()` / `app.primary_monitor()` lisent une
//! structure de la boucle d'événements réservée au thread de l'interface. Appelées depuis un thread
//! de fond, elles corrompent son compteur de références → arrêt brutal (STATUS_ILLEGAL_INSTRUCTION).
//! Hors du thread principal, on passe donc par une FENÊTRE, dont Tauri relaie les demandes
//! au thread principal sans risque.

use std::sync::OnceLock;
use std::thread::ThreadId;
use std::time::Duration;
use tauri::{AppHandle, Manager, Monitor};

/// Arguments communs de WebView2 (TOUTES les fenêtres doivent avoir les mêmes, sinon la création échoue).
/// - les trois fonctions coupées sont celles que Tauri coupe par défaut ;
/// - --process-per-site : toutes les fenêtres de Sola (même site) partagent UN processus d'affichage
///   au lieu d'un par fenêtre (≈ 10) : beaucoup moins de mémoire. (--renderer-process-limit est
///   ignoré par WebView2.) Pour revenir en arrière : retirer ce drapeau.
/// - CalculateNativeWinOcclusion coupé + --disable-backgrounding-occluded-windows : WebView2 « gèle »
///   une fenêtre qu'il croit couverte (jeu en plein écran…) et se trompe parfois pour nos fenêtres
///   transparentes toujours au premier plan : l'Island restait figée sur un écran.
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --process-per-site --disable-backgrounding-occluded-windows --autoplay-policy=no-user-gesture-required";

static MAIN_THREAD: OnceLock<ThreadId> = OnceLock::new();
/// Handle de l'application, créé UNE fois sur le thread principal. Les threads de fond l'empruntent
/// (`&'static`) au lieu de le copier : copier / libérer un AppHandle hors du thread principal touche
/// un compteur de références non protégé de Tauri → corruption → plantage.
static APP: OnceLock<AppHandle> = OnceLock::new();

/// À appeler une fois depuis le thread principal (setup).
pub fn mark_main_thread(app: &AppHandle) {
    let _ = MAIN_THREAD.set(std::thread::current().id());
    let _ = APP.set(app.clone());
}

/// Handle global (sans copie). Disponible après le démarrage.
pub fn app() -> &'static AppHandle {
    APP.get().expect("Sola OS pas encore démarré")
}

fn on_main_thread() -> bool {
    MAIN_THREAD.get().is_some_and(|id| *id == std::thread::current().id())
}

fn ordered(primary: Option<Monitor>, mut all: Vec<Monitor>) -> Vec<Monitor> {
    all.sort_by_key(|m| (m.position().x, m.position().y));
    let mut out = Vec::new();
    if let Some(p) = primary {
        all.retain(|m| m.position() != p.position() || m.size() != p.size());
        out.push(p);
    }
    out.extend(all);
    out
}

/// Écrans, l'écran principal en premier (ordre stable : position x puis y pour les autres).
pub fn monitors(app: &AppHandle) -> Vec<Monitor> {
    if on_main_thread() {
        return ordered(app.primary_monitor().ok().flatten(), app.available_monitors().unwrap_or_default());
    }
    // Thread de fond : via une fenêtre (demande relayée au thread principal).
    if let Some(w) = app.webview_windows().into_values().next() {
        return ordered(w.primary_monitor().ok().flatten(), w.available_monitors().unwrap_or_default());
    }
    // Aucune fenêtre : on demande au thread principal et on attend sa réponse.
    let (tx, rx) = std::sync::mpsc::channel();
    if app
        .run_on_main_thread(move || {
            let a = self::app();
            let _ = tx.send(ordered(a.primary_monitor().ok().flatten(), a.available_monitors().unwrap_or_default()));
        })
        .is_ok()
    {
        if let Ok(m) = rx.recv_timeout(Duration::from_secs(3)) {
            return m;
        }
    }
    Vec::new()
}

/// Exécute `f` sur le thread de l'interface et renvoie son résultat (directement si on y est déjà).
/// À utiliser pour TOUTE création / fermeture / déplacement de fenêtres depuis un thread de fond
/// (commandes, tray, surveillances) : sinon la structure interne de Tauri est corrompue (plantage).
pub fn on_main<R: Send + 'static>(app: &AppHandle, f: impl FnOnce(&AppHandle) -> R + Send + 'static) -> Option<R> {
    if on_main_thread() {
        return Some(f(app));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f(self::app()));
    })
    .ok()?;
    rx.recv_timeout(Duration::from_secs(15)).ok()
}

/// Exécute `tick` sur le THREAD DE L'INTERFACE toutes les `every` ms.
/// Raison : obtenir / copier une fenêtre Tauri hors de ce thread copie une structure interne non
/// protégée (compteur de références) → corruption et plantage quand c'est fréquent. Les
/// surveillances (survol, plein écran…) tournent donc sur le thread principal ; ce thread-ci ne
/// fait que donner le rythme. Un seul tick en attente à la fois (pas d'accumulation).
pub fn heartbeat(_app: &AppHandle, every: Duration, tick: fn(&AppHandle, u32)) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    std::thread::spawn(move || {
        let busy = Arc::new(AtomicBool::new(false));
        let mut n: u32 = 0;
        loop {
            // Mode jeu : beaucoup moins de réveils (le plein écran reste détecté en moins d'une demi-seconde).
            let pause = if crate::services::watchdog::game() { every.max(Duration::from_millis(300)) } else { every };
            std::thread::sleep(pause);
            if busy.swap(true, Ordering::AcqRel) {
                continue; // le précédent n'est pas encore passé
            }
            n = n.wrapping_add(1);
            let (b, t) = (busy.clone(), n);
            // Aucun AppHandle copié ici : on emprunte le handle global, des deux côtés.
            if app().run_on_main_thread(move || {
                tick(app(), t);
                b.store(false, Ordering::Release);
            }).is_err() {
                busy.store(false, Ordering::Release);
            }
        }
    });
}

/// Position / taille / échelle des fenêtres de Sola, relevées sur le thread principal :
/// la capture du Liquid Glass (thread de fond) les lit ici au lieu de toucher aux fenêtres.
#[derive(Clone, Copy, Debug, Default)]
pub struct Geom {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub scale: f64,
}

static GEOMS: std::sync::Mutex<Option<std::collections::HashMap<String, Geom>>> = std::sync::Mutex::new(None);

pub fn remember(win: &tauri::WebviewWindow) {
    if let (Ok(p), Ok(s), Ok(sf)) = (win.outer_position(), win.outer_size(), win.scale_factor()) {
        GEOMS.lock().unwrap().get_or_insert_with(Default::default)
            .insert(win.label().to_string(), Geom { x: p.x, y: p.y, w: s.width, h: s.height, scale: sf });
    }
}

pub fn geom(label: &str) -> Option<Geom> {
    GEOMS.lock().unwrap().as_ref()?.get(label).copied()
}

/// Envoi d'un évènement à toutes les fenêtres d'un module, SANS copier les fenêtres.
pub fn emit_to_module<S: serde::Serialize + Clone>(app: &AppHandle, base: &str, event: &str, payload: S) {
    use tauri::{Emitter, EventTarget};
    let base = base.to_string();
    let _ = app.emit_filter(event, payload, move |t| match t {
        EventTarget::WebviewWindow { label } | EventTarget::Webview { label } | EventTarget::Window { label } => {
            index_of(&base, label).is_some()
        }
        _ => false,
    });
}

pub fn label_for(base: &str, index: usize) -> String {
    if index == 0 { base.to_string() } else { format!("{base}-{index}") }
}

/// Index d'écran d'une fenêtre d'après son nom (None si ce n'est pas une fenêtre de ce module).
pub fn index_of(base: &str, label: &str) -> Option<usize> {
    if label == base {
        return Some(0);
    }
    label.strip_prefix(base)?.strip_prefix('-')?.parse().ok()
}

/// Fenêtres existantes d'un module (toutes les copies, une par écran).
pub fn windows(app: &AppHandle, base: &str) -> Vec<tauri::WebviewWindow> {
    app.webview_windows()
        .into_iter()
        .filter(|(l, _)| index_of(base, l).is_some())
        .map(|(_, w)| w)
        .collect()
}

/// Une « empreinte » des écrans, pour détecter un branchement / débranchement.
pub fn signature(app: &AppHandle) -> String {
    monitors(app)
        .iter()
        .map(|m| format!("{},{},{}x{}@{}", m.position().x, m.position().y, m.size().width, m.size().height, m.scale_factor()))
        .collect::<Vec<_>>()
        .join(";")
}

/// La fenêtre reste visible sur tous les bureaux de Windows (Win+Ctrl+→) : en fenêtre « outil »,
/// Windows ne la rattache à aucun bureau. À appeler avant le premier affichage.
pub fn on_all_desktops(win: &tauri::WebviewWindow) {
    #[cfg(windows)]
    if let Ok(h) = win.hwnd() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW};
        unsafe {
            let h = HWND(h.0 as _);
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize));
        }
    }
}
