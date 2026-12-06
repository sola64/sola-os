//! Sortie de veille. Pendant la veille, Windows fige les pages (WebView2) au milieu de ce qu'elles
//! faisaient : l'Island pouvait rester ouverte en grand, coupée sous la barre des menus, et les écrans
//! sont « rebranchés » au réveil (positions, mise à l'échelle).
//!
//! Un fil note l'heure toutes les 5 s : si l'horloge a sauté de plus de 30 s, le PC sortait de veille.
//! On laisse 4 s aux écrans pour revenir, puis on recharge toutes les fenêtres de Sola (Island, barre
//! des menus, Dock, bascule Alt+Tab…) et on replace l'Island, le Dock et la barre des menus.

use std::time::{Duration, SystemTime};

pub fn start() {
    std::thread::spawn(|| {
        let mut last = SystemTime::now();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let now = SystemTime::now();
            let gap = now.duration_since(last).unwrap_or_default();
            last = now;
            if gap > Duration::from_secs(30) {
                crate::config::log(&format!("sortie de veille ({} s) : remise en place", gap.as_secs()));
                std::thread::sleep(Duration::from_secs(4));
                let _ = crate::modules::screens::app().run_on_main_thread(refresh);
                last = SystemTime::now();
            }
        }
    });
}

fn refresh() {
    use tauri::Manager;
    let app = crate::modules::screens::app();
    let cfg = crate::config::get(app);
    let on = |id: &str| cfg.modules.get(id).is_some_and(|m| m.enabled);
    // Rideau de verrouillage Sola resté affiché pendant la veille : Windows verrouille (si ce n'est
    // pas déjà fait) et le rideau s'efface ; sinon il faudrait déverrouiller deux fois au réveil.
    if crate::modules::lockscreen::active() {
        crate::modules::lockscreen::unlock(app);
    }
    let lock_prefix = crate::modules::window_label("lock-");
    for (label, w) in app.webview_windows() {
        // Toutes les fenêtres de Sola : une page restée figée bloque sinon ses clics (barre des menus)
        // ou ses raccourcis (Alt+Tab avalé sans que la bascule n'apparaisse).
        if label.starts_with("module-") && !label.starts_with(&crate::modules::window_label("screensaver")) && !label.starts_with(&lock_prefix) {
            let _ = w.eval("location.reload()");
        }
    }
    if on("island") && !crate::modules::island::is_suppressed(app) {
        crate::modules::island::on_options(app);
    }
    if on("dock") {
        crate::modules::dock::on_options(app);
    }
    if on("menubar") {
        crate::modules::menubar::on_options(app);
    }
    crate::modules::stage::sync(app);
}
