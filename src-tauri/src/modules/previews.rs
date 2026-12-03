//! Aperçus de fenêtres du Dock (portage de WindowPreview.cs) : miniatures EN DIRECT dessinées par
//! Windows lui-même (DWM), comme celles de la barre des tâches. Le front indique où placer chaque
//! miniature (« cases » en px logiques dans la fenêtre du Dock) ; Windows les peint par-dessus.
//! Aucun coût pour Sola : pas de capture, pas de copie d'image.

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};

/// Case d'un aperçu : fenêtre source + rectangle (px logiques, relatifs à la fenêtre du Dock).
#[derive(Deserialize, Clone, Debug)]
pub struct Slot {
    pub hwnd: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Miniatures enregistrées : (fenêtre qui affiche, fenêtre source) → identifiant DWM.
/// Plusieurs fenêtres peuvent en afficher (Dock, Mission Control).
static THUMBS: Mutex<Option<HashMap<(isize, isize), isize>>> = Mutex::new(None);

pub fn set(app: &AppHandle, label: String, slots: Vec<Slot>) {
    set_in(app, label, slots);
}

/// Même chose pour n'importe quelle fenêtre de Sola (ex. Mission Control).
pub fn set_in(app: &AppHandle, label: String, slots: Vec<Slot>) {
    // Thread de l'interface : DWM + accès à la fenêtre sans risque.
    let _ = app.run_on_main_thread(move || {
        if let Some(dock) = super::screens::app().get_webview_window(&label) {
            apply(&dock, &slots);
        }
    });
}

#[cfg(windows)]
fn apply(dock: &WebviewWindow, slots: &[Slot]) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{
        DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
        DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
    };
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;

    let Ok(dest) = dock.hwnd() else { return };
    let dest = HWND(dest.0 as _);
    let d = dest.0 as isize;
    let scale = dock.scale_factor().unwrap_or(1.0);
    let mut guard = THUMBS.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);

    let wanted: Vec<(isize, &Slot)> = slots.iter().filter_map(|s| s.hwnd.parse::<isize>().ok().map(|h| (h, s))).collect();

    // Retire les miniatures qui ne sont plus demandées.
    map.retain(|(dst, src), thumb| {
        let keep = *dst != d || wanted.iter().any(|(h, _)| h == src);
        if !keep {
            unsafe {
                let _ = DwmUnregisterThumbnail(*thumb);
            }
        }
        keep
    });

    for (src, slot) in wanted {
        let src_hwnd = HWND(src as _);
        // Fenêtre réduite : Windows n'a rien à montrer (le front affiche son icône à la place).
        if unsafe { IsIconic(src_hwnd).as_bool() } {
            if let Some(t) = map.remove(&(d, src)) {
                unsafe {
                    let _ = DwmUnregisterThumbnail(t);
                }
            }
            continue;
        }
        let thumb = match map.get(&(d, src)) {
            Some(&t) => t,
            None => match unsafe { DwmRegisterThumbnail(dest, src_hwnd) } {
                Ok(t) => {
                    map.insert((d, src), t);
                    t
                }
                Err(_) => continue,
            },
        };
        // Rectangle de la case en pixels physiques, puis ajusté aux proportions de la fenêtre.
        let (bx, by, bw, bh) = (slot.x * scale, slot.y * scale, slot.w * scale, slot.h * scale);
        let (mut w, mut h) = (bw, bh);
        if let Ok(size) = unsafe { DwmQueryThumbnailSourceSize(thumb) } {
            if size.cx > 0 && size.cy > 0 {
                let r = (bw / size.cx as f64).min(bh / size.cy as f64).min(1.0);
                w = size.cx as f64 * r;
                h = size.cy as f64 * r;
            }
        }
        let left = bx + (bw - w) / 2.0;
        let top = by + (bh - h) / 2.0;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: left.round() as i32,
                top: top.round() as i32,
                right: (left + w).round() as i32,
                bottom: (top + h).round() as i32,
            },
            opacity: 255,
            fVisible: true.into(),
            fSourceClientAreaOnly: false.into(),
            ..Default::default()
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(thumb, &props);
        }
    }
}

#[cfg(not(windows))]
fn apply(_: &WebviewWindow, _: &[Slot]) {}
