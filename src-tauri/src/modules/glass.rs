//! Liquid Glass : capture de ce qu'il y a DERRIÈRE une fenêtre de Sola (Island, Dock…),
//! portage de BackdropCapture.cs de NotchIsland.
//!
//! La bibliothèque liquidglass (src/vendor/liquidglass) ne réfracte que le contenu de sa page : on lui
//! fournit donc une image du bureau situé sous la fenêtre.
//! - La fenêtre est exclue des captures (WDA_EXCLUDEFROMCAPTURE), sinon elle se capturerait
//!   elle-même. Effet secondaire : elle n'apparaît pas dans les captures d'écran / partages.
//! - Capture à résolution réduite (le flou masque la différence, c'est bien plus léger), et
//!   seulement de la zone utile (ex. la barre du Dock, pas toute la largeur de l'écran).
//! - Si l'image n'a pas changé depuis la dernière fois, on ne renvoie rien (pas de recalcul du verre).

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Zone à capturer, en px logiques relatifs à la fenêtre.
#[derive(Deserialize, Clone, Copy, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Active / coupe l'exclusion de capture de la fenêtre (sur le thread de l'interface).
pub fn set_excluded(app: &AppHandle, label: String, exclude: bool) {
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = super::screens::app().get_webview_window(&label) {
            apply_exclusion(&win, exclude);
        }
    });
}

fn apply_exclusion(win: &tauri::WebviewWindow, exclude: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};
        if let Ok(h) = win.hwnd() {
            unsafe {
                let _ = SetWindowDisplayAffinity(HWND(h.0 as _), if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (win, exclude);
}

/// Empreinte de la dernière image envoyée, par fenêtre.
static LAST_HASH: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// Capture la zone (ou toute la fenêtre), réduite par `scale`.
/// Format : [largeur u32 LE][hauteur u32 LE][RGBA…]. Vide = rien de nouveau.
pub fn frame(label: &str, scale: f64, force: bool, rect: Option<Rect>) -> Vec<u8> {
    #[cfg(windows)]
    {
        // Géométrie relevée sur le thread principal (jamais de fenêtre Tauri touchée ici).
        let Some(g) = super::screens::geom(label) else { return Vec::new() };
        let sf = g.scale;
        let (x, y, sw, sh) = match rect {
            Some(r) => (
                g.x + (r.x * sf).round() as i32,
                g.y + (r.y * sf).round() as i32,
                (r.w * sf).round().max(1.0) as i32,
                (r.h * sf).round().max(1.0) as i32,
            ),
            None => (g.x, g.y, g.w as i32, g.h as i32),
        };
        let scale = scale.clamp(0.1, 1.0);
        let (dw, dh) = (((sw as f64) * scale).round().max(1.0) as i32, ((sh as f64) * scale).round().max(1.0) as i32);
        let Some(rgba) = capture(x, y, sw, sh, dw, dh) else { return Vec::new() };

        // Empreinte rapide (un octet sur 7) : rien n'a bougé derrière → on n'envoie rien.
        let mut h: u64 = 1469598103934665603 ^ ((dw as u64) << 32 | dh as u64);
        for b in rgba.iter().step_by(7) {
            h = (h ^ *b as u64).wrapping_mul(1099511628211);
        }
        {
            let mut guard = LAST_HASH.lock().unwrap();
            let map = guard.get_or_insert_with(HashMap::new);
            let key = label.to_string();
            if !force && map.get(&key) == Some(&h) {
                return Vec::new();
            }
            map.insert(key, h);
        }
        let mut out = Vec::with_capacity(8 + rgba.len());
        out.extend_from_slice(&(dw as u32).to_le_bytes());
        out.extend_from_slice(&(dh as u32).to_le_bytes());
        out.extend_from_slice(&rgba);
        out
    }
    #[cfg(not(windows))]
    {
        let _ = (label, scale, force, rect);
        Vec::new()
    }
}

#[cfg(windows)]
fn capture(x: i32, y: i32, sw: i32, sh: i32, dw: i32, dh: i32) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SelectObject,
        SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, HGDIOBJ, SRCCOPY,
    };
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dw,
                biHeight: -dh, // de haut en bas
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            return None;
        };
        let old = SelectObject(dc, HGDIOBJ(dib.0));
        SetStretchBltMode(dc, HALFTONE);
        let ok = StretchBlt(dc, 0, 0, dw, dh, Some(screen), x, y, sw, sh, SRCCOPY).as_bool();
        let _ = GdiFlush();
        let mut out = None;
        if ok && !bits.is_null() {
            let src = std::slice::from_raw_parts(bits as *const u8, (dw * dh * 4) as usize);
            let mut rgba = vec![0u8; src.len()];
            for (s, d) in src.as_chunks::<4>().0.iter().zip(rgba.as_chunks_mut::<4>().0.iter_mut()) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = 255;
            }
            out = Some(rgba);
        }
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}

/// Capture d'une zone de l'écran réduite à `dw` × `dh` (RGBA), pour l'effet génie.
#[cfg(windows)]
pub(crate) fn capture_scaled(x: i32, y: i32, w: i32, h: i32, dw: i32, dh: i32) -> Option<Vec<u8>> {
    capture(x, y, w, h, dw, dh)
}

/// Capture d'une zone de l'écran en pixels réels (RGBA), pour les captures d'écran.
#[cfg(windows)]
pub(crate) fn capture_rgba(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    capture(x, y, w, h, w, h)
}
#[cfg(not(windows))]
pub(crate) fn capture_rgba(_: i32, _: i32, _: i32, _: i32) -> Option<Vec<u8>> {
    None
}
