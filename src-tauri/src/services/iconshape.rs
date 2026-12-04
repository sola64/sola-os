//! Icônes d'applis harmonisées, comme sur macOS depuis Big Sur : toutes en carré arrondi (« squircle »).
//!
//! - Icône carrée pleine (coins opaques) : découpée en carré arrondi.
//! - Icône déjà en forme de tuile (grande, coins transparents) : laissée telle quelle.
//! - Logo de forme libre : posé sur une tuile claire (ou sombre si le logo est presque blanc).
//!
//! Le résultat est mis en cache à côté de l'icône d'origine (« nom.u.png »). Réglage : Apparence.

use std::path::{Path, PathBuf};

/// Chemin de l'icône à afficher : la version harmonisée si le réglage est actif, sinon l'originale.
pub fn present(raw: &str) -> String {
    let app = crate::modules::screens::app();
    // Icône du thème actif (pack d'icônes) : elle remplace celle de l'appli.
    if let Some(p) = crate::services::windows::themed_icon(app, raw) {
        let p = p.to_string_lossy().into_owned();
        if crate::config::get(app).icons == "original" || !p.to_lowercase().ends_with(".png") {
            return p;
        }
        return shaped(Path::new(&p)).map(|s| s.to_string_lossy().into_owned()).unwrap_or(p);
    }
    if crate::config::get(app).icons == "original" {
        return raw.to_string();
    }
    shaped(Path::new(raw)).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| raw.to_string())
}

fn shaped(raw: &Path) -> Option<PathBuf> {
    let name = raw.file_stem()?.to_string_lossy();
    if name.ends_with(".u") {
        return Some(raw.to_path_buf());
    }
    let out = raw.with_file_name(format!("{name}.u.png"));
    if out.exists() {
        return Some(out);
    }
    let (w, h, rgba) = decode(raw)?;
    let (n, img) = shape(w, h, &rgba)?;
    let png = super::clipboard::encode_png(n, n, &img)?;
    std::fs::write(&out, png).ok()?;
    Some(out)
}

fn decode(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let file = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let px = (w * h) as usize;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..px * 4].to_vec(),
        png::ColorType::Rgb => buf[..px * 3].chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf[..px * 2].chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => buf[..px].iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    Some((w, h, rgba))
}

/// Masque « squircle » (superellipse d'exposant 5), avec anticrénelage. `x`, `y` en pixels.
fn squircle(n: f32, x: f32, y: f32) -> f32 {
    let r = n / 2.0;
    let (u, v) = (((x + 0.5) - r).abs() / r, ((y + 0.5) - r).abs() / r);
    let d = (u.powf(5.0) + v.powf(5.0)).powf(0.2);
    ((1.0 - d) * r + 0.5).clamp(0.0, 1.0)
}

/// Échantillon bilinéaire (RGBA non prémultiplié → prémultiplié pour un mélange propre).
fn sample(w: u32, h: u32, src: &[u8], x: f32, y: f32) -> [f32; 4] {
    if x < -0.5 || y < -0.5 || x > w as f32 - 0.5 || y > h as f32 - 0.5 {
        return [0.0; 4];
    }
    let (x, y) = ((x).clamp(0.0, w as f32 - 1.0), (y).clamp(0.0, h as f32 - 1.0));
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let px = |xx: u32, yy: u32| {
        let i = ((yy * w + xx) * 4) as usize;
        let a = src[i + 3] as f32 / 255.0;
        [src[i] as f32 * a, src[i + 1] as f32 * a, src[i + 2] as f32 * a, a]
    };
    let (p00, p10, p01, p11) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
    let mut o = [0.0; 4];
    for k in 0..4 {
        o[k] = (p00[k] * (1.0 - fx) + p10[k] * fx) * (1.0 - fy) + (p01[k] * (1.0 - fx) + p11[k] * fx) * fy;
    }
    o
}

pub(crate) fn shape(w: u32, h: u32, src: &[u8]) -> Option<(u32, Vec<u8>)> {
    if w < 16 || h < 16 || src.len() < (w * h * 4) as usize {
        return None;
    }
    let alpha = |x: u32, y: u32| src[((y.min(h - 1) * w + x.min(w - 1)) * 4 + 3) as usize];
    // Zone réellement dessinée (bornes des pixels visibles).
    let (mut minx, mut miny, mut maxx, mut maxy) = (w, h, 0, 0);
    let (mut opaque, mut lum, mut lum_n) = (0u32, 0f32, 0f32);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let a = src[i + 3];
            if a > 24 {
                minx = minx.min(x);
                miny = miny.min(y);
                maxx = maxx.max(x);
                maxy = maxy.max(y);
            }
            if a > 200 {
                opaque += 1;
                lum += (0.2126 * src[i] as f32 + 0.7152 * src[i + 1] as f32 + 0.0722 * src[i + 2] as f32) / 255.0;
                lum_n += 1.0;
            }
        }
    }
    if maxx <= minx || maxy <= miny {
        return None;
    }
    let (bw, bh) = ((maxx - minx + 1) as f32, (maxy - miny + 1) as f32);
    let box_side = bw.max(bh);
    let fill = opaque as f32 / (bw * bh);
    let k = (box_side * 0.06).max(1.0) as u32;
    let corners_opaque = [(minx + k, miny + k), (maxx - k, miny + k), (minx + k, maxy - k), (maxx - k, maxy - k)]
        .iter()
        .all(|&(x, y)| alpha(x, y) > 200);
    let squareish = (bw - bh).abs() / box_side < 0.08 && box_side >= w.min(h) as f32 * 0.8;

    let n = w.max(h);
    let nf = n as f32;
    let mut out = vec![0u8; (n * n * 4) as usize];
    let put = |out: &mut Vec<u8>, x: u32, y: u32, c: [f32; 4], m: f32| {
        let i = ((y * n + x) * 4) as usize;
        let a = (c[3] * m).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        // c est prémultiplié par c[3] : on revient en non prémultiplié pour le PNG.
        let un = |v: f32| ((v / c[3].max(1e-6)) * 1.0).clamp(0.0, 255.0) as u8;
        out[i] = un(c[0]);
        out[i + 1] = un(c[1]);
        out[i + 2] = un(c[2]);
        out[i + 3] = (a * 255.0).round() as u8;
    };

    if squareish && corners_opaque {
        // Carré plein : découpé en carré arrondi (on recadre sur la zone dessinée).
        for y in 0..n {
            for x in 0..n {
                let m = squircle(nf, x as f32, y as f32);
                if m <= 0.0 {
                    continue;
                }
                let sx = minx as f32 + (x as f32 + 0.5) / nf * bw - 0.5;
                let sy = miny as f32 + (y as f32 + 0.5) / nf * bh - 0.5;
                put(&mut out, x, y, sample(w, h, src, sx, sy), m);
            }
        }
        return Some((n, out));
    }
    if squareish && fill > 0.88 {
        return None; // déjà une tuile en carré arrondi : on garde l'originale (un rond, lui, va sur une tuile)
    }

    // Logo de forme libre : tuile claire (ou sombre pour un logo presque blanc), logo à 70 %.
    let light_logo = lum_n > 0.0 && lum / lum_n > 0.82;
    let (top, bottom): ([f32; 3], [f32; 3]) =
        if light_logo { ([72.0, 72.0, 76.0], [28.0, 28.0, 30.0]) } else { ([255.0, 255.0, 255.0], [232.0, 233.0, 238.0]) };
    let scale = box_side / (nf * 0.7);
    let (cx, cy) = (minx as f32 + bw / 2.0, miny as f32 + bh / 2.0);
    for y in 0..n {
        let t = y as f32 / nf;
        let bg = [top[0] + (bottom[0] - top[0]) * t, top[1] + (bottom[1] - top[1]) * t, top[2] + (bottom[2] - top[2]) * t];
        for x in 0..n {
            let m = squircle(nf, x as f32, y as f32);
            if m <= 0.0 {
                continue;
            }
            let sx = cx + (x as f32 + 0.5 - nf / 2.0) * scale - 0.5;
            let sy = cy + (y as f32 + 0.5 - nf / 2.0) * scale - 0.5;
            let s = sample(w, h, src, sx, sy);
            // Logo par-dessus la tuile (opérateur « over », prémultiplié).
            let c = [s[0] + bg[0] * (1.0 - s[3]), s[1] + bg[1] * (1.0 - s[3]), s[2] + bg[2] * (1.0 - s[3]), 1.0];
            put(&mut out, x, y, c, m);
        }
    }
    Some((n, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(n: u32, a: u8, inset: u32) -> Vec<u8> {
        let mut v = vec![0u8; (n * n * 4) as usize];
        for y in inset..n - inset {
            for x in inset..n - inset {
                let i = ((y * n + x) * 4) as usize;
                v[i..i + 4].copy_from_slice(&[200, 40, 40, a]);
            }
        }
        v
    }

    #[test]
    fn full_square_is_rounded() {
        let (n, out) = shape(64, 64, &solid(64, 255, 0)).unwrap();
        assert_eq!(n, 64);
        assert_eq!(out[3], 0); // coin transparent
        let c = ((32 * 64 + 32) * 4) as usize;
        assert_eq!(out[c..c + 4], [200, 40, 40, 255]); // centre intact
    }

    #[test]
    fn small_logo_gets_a_tile() {
        let (_, out) = shape(64, 64, &solid(64, 255, 22)).unwrap();
        let edge = ((32 * 64 + 4) * 4) as usize; // bord gauche, hors du logo : tuile claire
        assert!(out[edge] > 220 && out[edge + 3] == 255);
    }
}

