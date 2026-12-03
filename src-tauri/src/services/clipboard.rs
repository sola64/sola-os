//! Historique du presse-papiers (texte, liens, images) — portage de NotchIsland.
//!
//! - Surveille le numéro de séquence du presse-papiers (appel Win32 très léger, 2,5×/s).
//! - Respecte la vie privée : ce que les gestionnaires de mots de passe marquent
//!   « ne pas surveiller » / « hors historique » n'est jamais enregistré.
//! - Images (captures Win+Maj+S…) : PNG + miniature dans le dossier de Sola, et texte extrait
//!   par l'OCR hors ligne de Windows (option).
//! - Les éléments épinglés sont conservés entre deux lancements (clips.json) ; le reste est en mémoire.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use super::winrt;
use crate::config;
use crate::services::music::now_ms;

pub const EVENT: &str = "sola://clipboard";
const MAX_ITEMS: usize = 60;
const MAX_IMAGES: usize = 20;
const MAX_TEXT: usize = 20_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String,
    /// "text" | "link" | "image"
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub thumb: Option<String>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub ocr: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    pub at: f64,
}

#[derive(Default)]
pub struct ClipboardService {
    pub items: Mutex<Vec<Clip>>,
    /// Numéro de séquence de notre propre écriture (à ne pas réenregistrer).
    ignore_seq: AtomicU32,
}

fn dir(app: &AppHandle) -> PathBuf {
    config::config_dir(app).join("clips")
}

fn option_bool(app: &AppHandle, key: &str, default: bool) -> bool {
    config::get(app).modules.get("island").and_then(|m| m.options[key].as_bool()).unwrap_or(default)
}

fn save_pinned(app: &AppHandle, items: &[Clip]) {
    let pinned: Vec<&Clip> = items.iter().filter(|c| c.pinned).collect();
    if let Ok(json) = serde_json::to_string_pretty(&pinned) {
        let p = config::config_dir(app).join("clips.json");
        let _ = std::fs::write(p, json);
    }
}

fn emit(app: &AppHandle) {
    let items = app.state::<ClipboardService>().items.lock().unwrap().clone();
    let _ = app.emit(EVENT, items);
}

/// Ajoute en tête ; un texte identique déjà présent remonte au lieu d'être dupliqué.
fn add(app: &AppHandle, clip: Clip) {
    {
        let svc = app.state::<ClipboardService>();
        let mut items = svc.items.lock().unwrap();
        if clip.kind != "image" {
            if let Some(pos) = items.iter().position(|c| c.kind != "image" && c.text == clip.text) {
                let mut existing = items.remove(pos);
                existing.at = clip.at;
                items.insert(0, existing);
                drop(items);
                emit(app);
                return;
            }
        }
        items.insert(0, clip);
        // Limites : on retire d'abord les plus anciens non épinglés.
        let mut images = 0;
        let mut kept = 0;
        let mut removed: Vec<Clip> = Vec::new();
        items.retain(|c| {
            if c.pinned {
                return true;
            }
            kept += 1;
            if c.kind == "image" {
                images += 1;
                if images > MAX_IMAGES {
                    removed.push(c.clone());
                    return false;
                }
            }
            if kept > MAX_ITEMS {
                removed.push(c.clone());
                return false;
            }
            true
        });
        for c in removed {
            remove_files(&c);
        }
    }
    emit(app);
}

fn remove_files(c: &Clip) {
    for p in [&c.image, &c.thumb].into_iter().flatten() {
        let _ = std::fs::remove_file(p);
    }
}

pub fn start(app: &AppHandle) {
    let d = dir(app);
    let _ = std::fs::create_dir_all(&d);
    let pinned: Vec<Clip> = std::fs::read_to_string(config::config_dir(app).join("clips.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    // Ménage : images d'une session précédente qui n'étaient pas épinglées.
    let keep: Vec<String> = pinned.iter().flat_map(|c| [c.image.clone(), c.thumb.clone()]).flatten().collect();
    if let Ok(entries) = std::fs::read_dir(&d) {
        for e in entries.flatten() {
            let p = e.path().to_string_lossy().to_string();
            if !keep.contains(&p) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    *app.state::<ClipboardService>().items.lock().unwrap() = pinned;

    let app = app.clone();
    std::thread::spawn(move || run(app));
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
pub(crate) mod win {
    use windows::core::w;
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
        OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};

    pub enum Content {
        Text(String),
        Image { width: u32, height: u32, rgba: Vec<u8> },
    }

    pub fn sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn open() -> bool {
        for _ in 0..8 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        false
    }

    /// Contenu marqué confidentiel par l'appli qui l'a copié (gestionnaires de mots de passe…).
    fn is_private() -> bool {
        unsafe {
            let exclude = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
            if IsClipboardFormatAvailable(exclude).is_ok() {
                return true;
            }
            let can = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
            if IsClipboardFormatAvailable(can).is_ok() {
                if let Ok(h) = GetClipboardData(can) {
                    let g = HGLOBAL(h.0);
                    let p = GlobalLock(g) as *const u32;
                    let allowed = !p.is_null() && *p != 0;
                    let _ = GlobalUnlock(g);
                    return !allowed;
                }
            }
            false
        }
    }

    pub fn read() -> Option<Content> {
        if !open() {
            return None;
        }
        let result = unsafe {
            if is_private() {
                None
            } else if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() {
                read_text()
            } else if IsClipboardFormatAvailable(CF_DIB.0 as u32).is_ok() {
                read_dib()
            } else {
                None
            }
        };
        unsafe {
            let _ = CloseClipboard();
        }
        result
    }

    unsafe fn read_text() -> Option<Content> {
        let h = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
        let g = HGLOBAL(h.0);
        let p = GlobalLock(g) as *const u16;
        if p.is_null() {
            return None;
        }
        let max = GlobalSize(g) / 2;
        let mut len = 0;
        while len < max && *p.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        let _ = GlobalUnlock(g);
        Some(Content::Text(s))
    }

    /// CF_DIB (24 ou 32 bits) → RGBA.
    unsafe fn read_dib() -> Option<Content> {
        let h = GetClipboardData(CF_DIB.0 as u32).ok()?;
        let g = HGLOBAL(h.0);
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return None;
        }
        let size = GlobalSize(g);
        let data = std::slice::from_raw_parts(p, size).to_vec();
        let _ = GlobalUnlock(g);

        let rd_u32 = |o: usize| Some(u32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?));
        let rd_i32 = |o: usize| Some(i32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?));
        let rd_u16 = |o: usize| Some(u16::from_le_bytes(data.get(o..o + 2)?.try_into().ok()?));
        let header: u32 = rd_u32(0)?;
        let width = rd_i32(4)?;
        let height = rd_i32(8)?;
        let bits = rd_u16(14)?;
        let compression: u32 = rd_u32(16)?;
        let colors_used: u32 = rd_u32(32)?;
        if width <= 0 || height == 0 || !(bits == 24 || bits == 32) || width > 16384 || height.abs() > 16384 {
            return None;
        }
        let mut offset = header as usize + colors_used as usize * 4;
        if compression == 3 && header == 40 {
            offset += 12; // masques BI_BITFIELDS
        }
        let (w, hgt) = (width as usize, height.unsigned_abs() as usize);
        let bpp = bits as usize / 8;
        let stride = (w * bpp + 3) & !3;
        if data.len() < offset + stride * hgt {
            return None;
        }
        let mut rgba = vec![0u8; w * hgt * 4];
        let mut any_alpha = false;
        for y in 0..hgt {
            let src_row = if height > 0 { hgt - 1 - y } else { y };
            let row = &data[offset + src_row * stride..];
            for x in 0..w {
                let s = &row[x * bpp..];
                let d = &mut rgba[(y * w + x) * 4..];
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = if bpp == 4 { s[3] } else { 255 };
                any_alpha |= bpp == 4 && s[3] != 0;
            }
        }
        if bpp == 4 && !any_alpha {
            for px in rgba.chunks_mut(4) {
                px[3] = 255; // alpha à 0 partout = image opaque mal marquée
            }
        }
        Some(Content::Image { width: w as u32, height: hgt as u32, rgba })
    }

    fn global_from(bytes: &[u8]) -> Option<HANDLE> {
        unsafe {
            let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
            let p = GlobalLock(g) as *mut u8;
            if p.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(g);
            Some(HANDLE(g.0))
        }
    }

    pub fn write_text(text: &str) -> bool {
        if !open() {
            return false;
        }
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let bytes: Vec<u8> = wide.iter().flat_map(|c| c.to_le_bytes()).collect();
        let ok = unsafe {
            let _ = EmptyClipboard();
            global_from(&bytes).is_some_and(|h| SetClipboardData(CF_UNICODETEXT.0 as u32, Some(h)).is_ok())
        };
        unsafe {
            let _ = CloseClipboard();
        }
        ok
    }

    /// RGBA → CF_DIB 32 bits (+ format « PNG » pour les applis qui gardent la transparence).
    pub fn write_image(width: u32, height: u32, rgba: &[u8], png: &[u8]) -> bool {
        let mut dib = Vec::with_capacity(40 + rgba.len());
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&(width as i32).to_le_bytes());
        dib.extend_from_slice(&(height as i32).to_le_bytes()); // positif = de bas en haut
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        dib.extend_from_slice(&(width * height * 4).to_le_bytes());
        dib.extend_from_slice(&[0u8; 16]);
        for y in (0..height as usize).rev() {
            for x in 0..width as usize {
                let s = &rgba[(y * width as usize + x) * 4..];
                dib.extend_from_slice(&[s[2], s[1], s[0], s[3]]);
            }
        }
        if !open() {
            return false;
        }
        let ok = unsafe {
            let _ = EmptyClipboard();
            let a = global_from(&dib).is_some_and(|h| SetClipboardData(CF_DIB.0 as u32, Some(h)).is_ok());
            let png_fmt = RegisterClipboardFormatW(w!("PNG"));
            if let Some(h) = global_from(png) {
                let _ = SetClipboardData(png_fmt, Some(h));
            }
            a
        };
        unsafe {
            let _ = CloseClipboard();
        }
        ok
    }
}

pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().ok()?;
        w.write_image_data(rgba).ok()?;
    }
    Some(out)
}

fn decode_png(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None; // nos PNG sont toujours RGBA 8 bits
    }
    buf.truncate(info.buffer_size());
    Some((info.width, info.height, buf))
}

/// Réduction par moyenne de blocs (miniature nette, sans dépendance).
fn downscale(width: u32, height: u32, rgba: &[u8], max_w: u32) -> (u32, u32, Vec<u8>) {
    if width <= max_w {
        return (width, height, rgba.to_vec());
    }
    let nw = max_w;
    let nh = ((height as f64 * nw as f64 / width as f64).round() as u32).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let (x0, x1) = (x * width / nw, ((x + 1) * width / nw).max(x * width / nw + 1));
            let (y0, y1) = (y * height / nh, ((y + 1) * height / nh).max(y * height / nh + 1));
            let mut acc = [0u32; 4];
            let mut n = 0;
            for sy in y0..y1.min(height) {
                for sx in x0..x1.min(width) {
                    let i = ((sy * width + sx) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += rgba[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * nw + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    (nw, nh, out)
}

#[cfg(windows)]
fn run(app: AppHandle) {
    let mut last = win::sequence();
    loop {
        std::thread::sleep(Duration::from_millis(400));
        let seq = win::sequence();
        if seq == last {
            continue;
        }
        last = seq;
        let svc = app.state::<ClipboardService>();
        if seq == svc.ignore_seq.load(Ordering::Relaxed) || !option_bool(&app, "clipboardHistory", true) {
            continue;
        }
        std::thread::sleep(Duration::from_millis(60)); // laisse l'appli finir d'écrire
        let Some(content) = win::read() else { continue };
        let id = format!("c{}", now_ms() as u64);
        match content {
            win::Content::Text(t) => {
                let text: String = t.chars().take(MAX_TEXT).collect();
                if text.trim().is_empty() {
                    continue;
                }
                let trimmed = text.trim();
                let is_link = (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
                    && !trimmed.contains(char::is_whitespace);
                add(&app, Clip {
                    id,
                    kind: if is_link { "link".into() } else { "text".into() },
                    text,
                    image: None,
                    thumb: None,
                    width: 0,
                    height: 0,
                    ocr: None,
                    pinned: false,
                    at: now_ms(),
                });
            }
            win::Content::Image { width, height, rgba } => {
                let Some(png) = encode_png(width, height, &rgba) else { continue };
                let d = dir(&app);
                let full = d.join(format!("{id}.png"));
                let thumb_path = d.join(format!("{id}-thumb.png"));
                if std::fs::write(&full, &png).is_err() {
                    continue;
                }
                let (tw, th, small) = downscale(width, height, &rgba, 320);
                if let Some(tp) = encode_png(tw, th, &small) {
                    let _ = std::fs::write(&thumb_path, tp);
                }
                add(&app, Clip {
                    id: id.clone(),
                    kind: "image".into(),
                    text: String::new(),
                    image: Some(full.to_string_lossy().to_string()),
                    thumb: Some(thumb_path.to_string_lossy().to_string()),
                    width,
                    height,
                    ocr: None,
                    pinned: false,
                    at: now_ms(),
                });
                // Texte de la capture (OCR hors ligne) : ajouté à l'élément dès qu'il est prêt.
                if option_bool(&app, "clipboardOcr", true) {
                    if let Some(text) = winrt::ocr(&png) {
                        if let Some(c) = svc.items.lock().unwrap().iter_mut().find(|c| c.id == id) {
                            c.ocr = Some(text);
                        }
                        emit(&app);
                    }
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn run(_: AppHandle) {}

// ---------------------------------------------------------------- actions

/// Remet un élément dans le presse-papiers (et le remonte en tête).
pub fn copy(app: &AppHandle, id: &str, ocr_text: bool) -> Result<(), String> {
    let clip = {
        let svc = app.state::<ClipboardService>();
        let mut items = svc.items.lock().unwrap();
        let pos = items.iter().position(|c| c.id == id).ok_or("élément introuvable")?;
        let mut c = items.remove(pos);
        c.at = now_ms();
        items.insert(0, c.clone());
        c
    };
    #[cfg(windows)]
    {
        let ok = if clip.kind == "image" && !ocr_text {
            let path = PathBuf::from(clip.image.clone().unwrap_or_default());
            let png = std::fs::read(&path).map_err(|e| e.to_string())?;
            let (w, h, rgba) = decode_png(&path).ok_or("image illisible")?;
            win::write_image(w, h, &rgba, &png)
        } else {
            let t = if ocr_text { clip.ocr.clone().unwrap_or_default() } else { clip.text.clone() };
            win::write_text(&t)
        };
        app.state::<ClipboardService>().ignore_seq.store(win::sequence(), Ordering::Relaxed);
        if !ok {
            return Err("presse-papiers occupé, réessaie".into());
        }
    }
    emit(app);
    Ok(())
}

pub fn set_pinned(app: &AppHandle, id: &str, pinned: bool) {
    {
        let svc = app.state::<ClipboardService>();
        let mut items = svc.items.lock().unwrap();
        if let Some(c) = items.iter_mut().find(|c| c.id == id) {
            c.pinned = pinned;
        }
        save_pinned(app, &items);
    }
    emit(app);
}

pub fn delete(app: &AppHandle, id: &str) {
    {
        let svc = app.state::<ClipboardService>();
        let mut items = svc.items.lock().unwrap();
        if let Some(pos) = items.iter().position(|c| c.id == id) {
            let c = items.remove(pos);
            remove_files(&c);
        }
        save_pinned(app, &items);
    }
    emit(app);
}

/// Vide l'historique (les éléments épinglés restent).
pub fn clear(app: &AppHandle) {
    {
        let svc = app.state::<ClipboardService>();
        let mut items = svc.items.lock().unwrap();
        items.retain(|c| {
            if !c.pinned {
                remove_files(c);
            }
            c.pinned
        });
    }
    emit(app);
}
