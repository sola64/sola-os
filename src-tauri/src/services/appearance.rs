//! Apparence qui suit le soleil, comme sur macOS.
//!
//! - Fonds d'écran dynamiques (« Dunes », « Montagnes », « Vagues ») : dessinés par Sola OS selon la
//!   hauteur du soleil chez toi (aube, jour, coucher, nuit étoilée). Aucune image téléchargée.
//! - Thème automatique : un thème le jour, un autre la nuit (bascule au lever et au coucher du soleil).
//! - Couleur d'accent « Fond d'écran » : tirée de ton fond d'écran.
//! - Fond d'écran d'un thème (« wallpaper » dans le JSON du thème) : appliqué avec le thème.
//!
//! Le fond d'écran d'avant est mémorisé et remis quand on revient à « Le mien ».
//! Position du soleil : ville de la météo (Réglages › Island), sinon estimée d'après le fuseau horaire.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;

pub const STYLES: [(&str, &str); 3] = [("dunes", "Dunes"), ("montagnes", "Montagnes"), ("vagues", "Vagues")];

/// Réveil de la boucle : `true` = réglage du thème auto changé (on réapplique jour / nuit).
static WAKE: Mutex<Option<Sender<bool>>> = Mutex::new(None);
/// Couleur d'accent tirée du fond d'écran actuel (chemin du fond, couleur).
static WALL_ACCENT: Mutex<Option<(String, (u8, u8, u8))>> = Mutex::new(None);

/// Réveille la boucle (réglage changé) : le fond et le thème sont mis à jour tout de suite.
pub fn poke() {
    wake(false);
}

fn wake(theme: bool) {
    if let Some(tx) = WAKE.lock().unwrap().as_ref() {
        let _ = tx.send(theme);
    }
}

pub fn wallpaper_accent() -> Option<(u8, u8, u8)> {
    WALL_ACCENT.lock().unwrap().as_ref().map(|(_, c)| *c)
}

// ---------------------------------------------------------------- soleil

/// (latitude, longitude) : ville de la météo, sinon estimation par le fuseau horaire.
fn location(app: &AppHandle) -> (f64, f64) {
    let loc = crate::config::get(app)
        .modules
        .get("island")
        .and_then(|m| m.options["weatherLocation"].as_str().map(str::to_string))
        .unwrap_or_default();
    let p: Vec<&str> = loc.splitn(3, ';').collect();
    if p.len() >= 2 {
        if let (Ok(lat), Ok(lon)) = (p[0].parse::<f64>(), p[1].parse::<f64>()) {
            return (lat, lon);
        }
    }
    let offset = chrono::Local::now().offset().local_minus_utc() as f64 / 3600.0;
    (46.0, offset * 15.0)
}

/// Hauteur du soleil (degrés) et « après midi solaire » (soir), formules NOAA simplifiées.
pub fn sun_at(lat: f64, lon: f64, t: chrono::DateTime<chrono::Utc>) -> (f64, bool) {
    use chrono::{Datelike, Timelike};
    let day = t.ordinal() as f64;
    let hour = t.hour() as f64 + t.minute() as f64 / 60.0 + t.second() as f64 / 3600.0;
    let g = 2.0 * std::f64::consts::PI / 365.0 * (day - 1.0 + (hour - 12.0) / 24.0);
    let eqt = 229.18 * (0.000075 + 0.001868 * g.cos() - 0.032077 * g.sin() - 0.014615 * (2.0 * g).cos() - 0.040849 * (2.0 * g).sin());
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos() + 0.000907 * (2.0 * g).sin()
        - 0.002697 * (3.0 * g).cos()
        + 0.00148 * (3.0 * g).sin();
    let tst = hour * 60.0 + eqt + 4.0 * lon; // temps solaire vrai (minutes)
    let ha = (tst / 4.0 - 180.0).to_radians();
    let latr = lat.to_radians();
    let cos_zen = (latr.sin() * decl.sin() + latr.cos() * decl.cos() * ha.cos()).clamp(-1.0, 1.0);
    (90.0 - cos_zen.acos().to_degrees(), ha > 0.0)
}

fn sun_now(app: &AppHandle) -> (f64, bool) {
    let (lat, lon) = location(app);
    sun_at(lat, lon, chrono::Utc::now())
}

/// Lever et coucher du soleil aujourd'hui (heure locale « HH:MM »), s'il y en a.
fn sun_times(app: &AppHandle) -> (Option<String>, Option<String>) {
    use chrono::TimeZone;
    let (lat, lon) = location(app);
    let today = chrono::Local::now().date_naive();
    let Some(start) = chrono::Local.from_local_datetime(&today.and_hms_opt(0, 0, 0).unwrap()).earliest() else { return (None, None) };
    let (mut rise, mut set) = (None, None);
    let mut prev = sun_at(lat, lon, start.with_timezone(&chrono::Utc)).0;
    for i in 1..=288 {
        let t = start + chrono::Duration::minutes(i * 5);
        let e = sun_at(lat, lon, t.with_timezone(&chrono::Utc)).0;
        if prev < -0.83 && e >= -0.83 && rise.is_none() {
            rise = Some(t.format("%H:%M").to_string());
        }
        if prev >= -0.83 && e < -0.83 {
            set = Some(t.format("%H:%M").to_string());
        }
        prev = e;
    }
    (rise, set)
}

// ---------------------------------------------------------------- dessin

type Rgb = [f64; 3];

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Pal {
    top: Rgb,
    hor: Rgb,
    far: Rgb,
    near: Rgb,
    stars: f64,
}

/// Couleurs du ciel et du paysage selon la hauteur du soleil (le soir, un peu plus rosé).
fn palette(e: f64, evening: bool) -> Pal {
    // (hauteur, haut du ciel, horizon, loin, près, étoiles)
    const K: [(f64, Rgb, Rgb, Rgb, Rgb, f64); 7] = [
        (-18.0, [7.0, 10.0, 28.0], [20.0, 28.0, 60.0], [22.0, 28.0, 56.0], [6.0, 8.0, 18.0], 1.0),
        (-8.0, [16.0, 24.0, 66.0], [66.0, 66.0, 126.0], [50.0, 50.0, 94.0], [14.0, 14.0, 32.0], 0.45),
        (-2.0, [38.0, 50.0, 108.0], [238.0, 142.0, 112.0], [118.0, 80.0, 110.0], [36.0, 24.0, 44.0], 0.0),
        (4.0, [68.0, 100.0, 170.0], [255.0, 182.0, 122.0], [188.0, 122.0, 112.0], [92.0, 54.0, 52.0], 0.0),
        (12.0, [70.0, 130.0, 210.0], [255.0, 214.0, 162.0], [218.0, 168.0, 140.0], [168.0, 104.0, 70.0], 0.0),
        (30.0, [40.0, 118.0, 218.0], [182.0, 214.0, 244.0], [200.0, 196.0, 210.0], [212.0, 158.0, 100.0], 0.0),
        (60.0, [28.0, 108.0, 214.0], [168.0, 208.0, 244.0], [194.0, 202.0, 222.0], [224.0, 174.0, 114.0], 0.0),
    ];
    let e = e.clamp(-18.0, 60.0);
    let i = K.iter().rposition(|k| k.0 <= e).unwrap_or(0).min(K.len() - 2);
    let (a, b) = (&K[i], &K[i + 1]);
    let t = smooth((e - a.0) / (b.0 - a.0));
    let mut p = Pal { top: mix(a.1, b.1, t), hor: mix(a.2, b.2, t), far: mix(a.3, b.3, t), near: mix(a.4, b.4, t), stars: a.5 + (b.5 - a.5) * t };
    if evening && e < 16.0 {
        let k = 1.0 - (e + 4.0).abs() / 20.0;
        p.hor = mix(p.hor, [246.0, 120.0, 150.0], 0.25 * k.max(0.0));
        p.top = mix(p.top, [70.0, 50.0, 120.0], 0.2 * k.max(0.0));
    }
    p
}

fn hash(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}

/// Dessine un fond d'écran (RGBA) : style, hauteur du soleil, soir ou matin.
pub fn render(style: &str, e: f64, evening: bool, w: u32, h: u32) -> Vec<u8> {
    let p = palette(e, evening);
    let (wf, hf) = (w as f64, h as f64);
    let unit = hf.min(wf).max(1.0);
    let mut out = vec![0u8; (w * h * 4) as usize];

    if style == "vagues" {
        // Grandes vagues de couleur superposées (façon fonds abstraits du Mac).
        let cols: [Rgb; 6] = [p.top, mix(p.top, p.hor, 0.35), mix(p.top, p.hor, 0.7), p.hor, mix(p.hor, p.far, 0.6), mix(p.far, p.near, 0.7)];
        let curves: Vec<Vec<f64>> = (0..5)
            .map(|i| {
                let fi = i as f64;
                (0..w)
                    .map(|x| {
                        let u = x as f64 / unit;
                        0.14 + fi * 0.17 + 0.07 * (u * 2.3 + fi * 1.7).sin() + 0.035 * (u * 4.7 + fi * 0.9).sin() + 0.02 * (u * 1.1 - fi).cos()
                    })
                    .collect()
            })
            .collect();
        for y in 0..h {
            let v = y as f64 / hf;
            for x in 0..w {
                let xi = x as usize;
                let band = curves.iter().filter(|c| c[xi] <= v).count();
                let mut c = cols[band];
                // Dégradé léger à l'intérieur d'une vague et ombre douce sous son bord.
                let top_edge = if band == 0 { 0.0 } else { curves[band - 1][xi] };
                let d = v - top_edge;
                c = mix(c, cols[(band + 1).min(5)], (d * 2.2).min(0.35));
                if band > 0 {
                    let shade = (-d * 38.0).exp() * 0.28;
                    c = mix(c, [0.0, 0.0, 0.0], shade);
                    let light = (-d * 260.0).exp() * 0.18;
                    c = mix(c, [255.0, 255.0, 255.0], light);
                }
                put(&mut out, w, x, y, c);
            }
        }
        return out;
    }

    let mountains = style == "montagnes";
    let v0 = 0.6; // horizon
    // Soleil : à l'est le matin, à l'ouest le soir ; sous l'horizon la nuit.
    let side = if evening { 1.0 } else { -1.0 };
    let sun_x = wf / 2.0 + side * wf * 0.28 * (1.0 - (e / 60.0).clamp(0.0, 1.0));
    let sun_y = hf * (v0 - (e / 60.0) * 0.45);
    let sun_col = mix(p.hor, [255.0, 248.0, 225.0], 0.6);
    let sun_on = e > -6.0;
    let moon = (wf / 2.0 - side * wf * 0.22, hf * 0.18);

    // Crêtes des 4 plans (du plus loin au plus proche), une fois par colonne.
    let layers = 4;
    let ridges: Vec<Vec<f64>> = (0..layers)
        .map(|i| {
            let fi = i as f64;
            let base = v0 + 0.035 + fi * 0.085;
            // Montagnes : deux plans de sommets au fond, des collines douces devant.
            let peaks = mountains && i <= 1;
            let amp = if peaks { 0.32 - fi * 0.1 } else if mountains { 0.05 + fi * 0.01 } else { 0.06 + fi * 0.012 };
            (0..w)
                .map(|x| {
                    let u = x as f64 / unit;
                    let s = if peaks {
                        let r = |f: f64, ph: f64| 1.0 - (u * f + ph).sin().abs();
                        // Hauteur des sommets variable (pas une rangée régulière).
                        let env = 0.55 + 0.45 * (u * 0.83 + fi * 2.4).sin() * (u * 0.37 + 1.1).cos();
                        (0.6 * r(1.7 + fi * 0.5, fi * 2.1) + 0.28 * r(3.9 + fi * 0.8, fi * 1.3 + 0.7) + 0.12 * r(8.3, fi * 3.0)) * env
                    } else {
                        let a = u * (2.4 + fi * 0.7) + fi * 1.9;
                        0.5 + 0.35 * a.sin() + 0.12 * (2.0 * a + 0.6).sin() + 0.05 * (u * 9.0 + fi).sin()
                    };
                    base - amp * s
                })
                .collect()
        })
        .collect();

    for y in 0..h {
        let v = y as f64 / hf;
        let sky = mix(p.top, p.hor, smooth(v / v0).powf(1.25));
        for x in 0..w {
            let xi = x as usize;
            let layer = (0..layers).rev().find(|&i| ridges[i][xi] <= v);
            let mut c = match layer {
                None => {
                    let mut c = sky;
                    if sun_on {
                        let d = ((x as f64 - sun_x).powi(2) + (y as f64 - sun_y).powi(2)).sqrt() / unit;
                        let fade = smooth((e + 6.0) / 8.0);
                        c = mix(c, sun_col, (-d * d / 0.012).exp() * 0.55 * fade);
                        if d < 0.032 && e > -1.0 {
                            c = mix(c, [255.0, 250.0, 235.0], smooth((0.032 - d) / 0.004));
                        }
                    }
                    if p.stars > 0.0 {
                        let hs = hash(x, y);
                        if hs % 1400 == 0 {
                            let b = (hs >> 12) % 100;
                            c = mix(c, [255.0, 255.0, 255.0], p.stars * (0.35 + b as f64 / 160.0) * (1.0 - v / v0));
                        }
                        let dm = ((x as f64 - moon.0).powi(2) + (y as f64 - moon.1).powi(2)).sqrt() / unit;
                        c = mix(c, [230.0, 232.0, 245.0], p.stars * ((-dm * dm / 0.002).exp() * 0.25 + smooth((0.022 - dm) / 0.003)));
                    }
                    c
                }
                Some(i) => {
                    let fi = i as f64 / (layers - 1) as f64;
                    let ridge = ridges[i][xi];
                    let mut c = if mountains { mix(mix(p.far, p.top, 0.25), mix(p.near, [40.0, 48.0, 66.0], 0.45), fi) } else { mix(p.far, p.near, fi) };
                    // Brume : les plans lointains se fondent dans l'horizon.
                    c = mix(c, p.hor, (1.0 - fi) * 0.42);
                    let depth = (v - ridge).max(0.0);
                    let base = v0 + 0.035 + i as f64 * 0.085;
                    if mountains && i <= 1 {
                        // Neige : seulement sur les sommets les plus hauts.
                        let alt = (base - v) / 0.32;
                        if alt > 0.55 {
                            c = mix(c, mix([238.0, 242.0, 252.0], p.hor, 0.25), smooth((alt - 0.55) / 0.1) * 0.7);
                        }
                    }
                    if !mountains && xi + 2 < w as usize && xi >= 2 {
                        // Versant tourné vers le soleil plus clair, près de la crête seulement.
                        let slope = (ridges[i][xi + 2] - ridges[i][xi - 2]) * unit / 4.0;
                        let lit = 0.5 + 0.5 * (slope * side * -6.0).tanh();
                        let k = (-depth * if mountains { 30.0 } else { 7.0 }).exp() * smooth((e + 2.0) / 10.0) * if mountains { 0.25 } else { 0.35 };
                        c = mix(c, mix(c, [255.0, 236.0, 200.0], 0.5), lit * k);
                    }
                    mix(c, [0.0, 0.0, 0.0], (depth * 1.6).min(0.3))
                }
            };
            // Tramage léger : pas de bandes visibles dans les dégradés.
            let n = (hash(x.wrapping_add(7), y) % 3) as f64 - 1.0;
            c = [c[0] + n, c[1] + n, c[2] + n];
            put(&mut out, w, x, y, c);
        }
    }
    out
}

fn put(out: &mut [u8], w: u32, x: u32, y: u32, c: Rgb) {
    let i = ((y * w + x) * 4) as usize;
    out[i] = c[0].round().clamp(0.0, 255.0) as u8;
    out[i + 1] = c[1].round().clamp(0.0, 255.0) as u8;
    out[i + 2] = c[2].round().clamp(0.0, 255.0) as u8;
    out[i + 3] = 255;
}

/// Petit aperçu (data URL PNG) d'un style au moment donné (pour les Réglages).
pub fn preview(app: &AppHandle, style: &str, elevation: Option<f64>) -> Option<String> {
    use base64::Engine;
    let (e, evening) = match elevation {
        Some(e) => (e, true),
        None => sun_now(app),
    };
    let (w, h) = screen_size();
    let (pw, ph) = if w >= h { (240, (240 * h / w.max(1)).max(1)) } else { ((240 * w / h.max(1)).max(1), 240) };
    let rgba = render(style, e, evening, pw, ph);
    let png = super::clipboard::encode_png(pw, ph, &rgba)?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

// ---------------------------------------------------------------- fond d'écran Windows

fn screen_size() -> (u32, u32) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        if w > 0 && h > 0 {
            let k = (3840.0 / w.max(h) as f64).min(1.0);
            return ((w as f64 * k) as u32, (h as f64 * k) as u32);
        }
    }
    (1920, 1080)
}

fn wall_dir(app: &AppHandle) -> PathBuf {
    let d = crate::config::config_dir(app).join("wallpapers");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn current_wallpaper() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
        let mut buf = [0u16; 1024];
        unsafe {
            SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&buf[..len]))
    }
    #[cfg(not(windows))]
    None
}

/// Style d'affichage du fond (« WallpaperStyle » de Windows : 10 = remplir, 6 = ajuster…).
fn wallpaper_style() -> String {
    #[cfg(windows)]
    {
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey("Control Panel\\Desktop");
        if let Ok(k) = key {
            return k.get_value::<String, _>("WallpaperStyle").unwrap_or_else(|_| "10".into());
        }
    }
    "10".into()
}

fn set_wallpaper(path: &str, style: &str) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPIF_SENDWININICHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER};
        if let Ok((k, _)) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey("Control Panel\\Desktop") {
            let _ = k.set_value("WallpaperStyle", &style.to_string());
            let _ = k.set_value("TileWallpaper", &"0".to_string());
        }
        let mut w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        return SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(w.as_mut_ptr() as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDWININICHANGE).is_ok();
    }
    #[cfg(not(windows))]
    {
        let _ = (path, style);
        false
    }
}

fn backup_dir(app: &AppHandle) -> PathBuf {
    let d = crate::config::config_dir(app).join("wallpaper-backup");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Wallpaper Engine (ou Lively) dessine son propre fond par-dessus celui de Windows.
pub fn live_wallpaper_running() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        let mut found = false;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
            if name == "wallpaper64.exe" || name == "wallpaper32.exe" || name == "lively.exe" {
                found = true;
                break;
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
        found
    }
    #[cfg(not(windows))]
    false
}

fn is_ours(app: &AppHandle, path: &str) -> bool {
    Path::new(path).starts_with(wall_dir(app))
}

/// Le fond voulu : un style dynamique, une image (fichier), ou rien (celui de l'utilisateur).
enum Want {
    Mine,
    Dynamic(String),
    Image(PathBuf),
}

fn wanted(app: &AppHandle) -> Want {
    let cfg = crate::config::get(app);
    if STYLES.iter().any(|(s, _)| *s == cfg.wallpaper) {
        return Want::Dynamic(cfg.wallpaper);
    }
    if cfg.wallpaper == "theme" || cfg.wallpaper.is_empty() && cfg.theme_wallpaper {
        let theme = crate::themes::load(app, &cfg.theme);
        let w = &theme["wallpaper"];
        if let Some(s) = w["dynamic"].as_str().filter(|s| STYLES.iter().any(|(id, _)| id == s)) {
            return Want::Dynamic(s.to_string());
        }
        if let Some(data) = w["image"].as_str() {
            if let Some(p) = theme_image(app, &cfg.theme, data) {
                return Want::Image(p);
            }
        }
    }
    Want::Mine
}

/// Image intégrée au thème (data URL) écrite une fois dans le dossier des fonds.
fn theme_image(app: &AppHandle, id: &str, data: &str) -> Option<PathBuf> {
    use base64::Engine;
    if data.starts_with("asset:") {
        // Image rangée avec le thème : copiée dans le dossier des fonds (reconnue comme « la nôtre »).
        let src = crate::themes::asset_path(app, data)?;
        let meta = std::fs::metadata(&src).ok()?;
        let ext = src.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "jpg".into());
        let path = wall_dir(app).join(format!("theme-{id}-{}.{ext}", meta.len()));
        if !path.exists() {
            std::fs::copy(&src, &path).ok()?;
        }
        return Some(path);
    }
    let (head, b64) = data.split_once(',')?;
    let ext = if head.contains("png") { "png" } else { "jpg" };
    let mut h: u64 = 1469598103934665603;
    for b in b64.bytes().step_by(97) {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    let path = wall_dir(app).join(format!("theme-{id}-{h:08x}.{ext}"));
    if !path.exists() {
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    Some(path)
}

/// Remplace le fond par le nôtre, en mémorisant d'abord celui de l'utilisateur.
fn apply_ours(app: &AppHandle, path: &Path) {
    let p = path.to_string_lossy().to_string();
    let cur = current_wallpaper().unwrap_or_default();
    if cur.eq_ignore_ascii_case(&p) {
        return;
    }
    if !is_ours(app, &cur) {
        // Copie de secours de ton fond (Windows peut réécrire son fichier « TranscodedWallpaper »).
        let backup = backup_dir(app).join("fond-d-origine");
        let _ = std::fs::copy(&cur, &backup);
        let before = format!("{cur}|{}", wallpaper_style());
        crate::config::update(app, |c| c.wallpaper_before = before);
    }
    if set_wallpaper(&p, "10") {
        crate::config::log(&format!("apparence : fond d'écran {}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    }
    // Ménage : on ne garde que le fond affiché et les images des thèmes.
    if let Ok(rd) = std::fs::read_dir(wall_dir(app)) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("dyn-") && e.path() != path {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Remet le fond de l'utilisateur si c'est le nôtre qui est affiché.
fn restore_mine(app: &AppHandle) {
    let cur = current_wallpaper().unwrap_or_default();
    if !is_ours(app, &cur) {
        return;
    }
    let before = crate::config::get(app).wallpaper_before;
    if before.trim_matches('|').is_empty() {
        return; // fond d'origine inconnu : on ne met jamais un fond vide
    }
    let (path, style) = before.rsplit_once('|').unwrap_or((before.as_str(), "10"));
    // Fichier d'origine disparu ou réécrit : on remet la copie de secours, à son nom d'origine.
    let backup = backup_dir(app).join("fond-d-origine");
    let same = |a: &str, b: &Path| std::fs::metadata(a).ok().map(|m| m.len()) == std::fs::metadata(b).ok().map(|m| m.len());
    // Seulement si le fichier a disparu, ou si c'est la copie interne de Windows : jamais une de tes photos.
    let windows_copy = path.to_lowercase().ends_with("transcodedwallpaper");
    if backup.exists() && (!Path::new(path).exists() || windows_copy && !same(path, &backup)) {
        if std::fs::copy(&backup, path).is_err() {
            let _ = set_wallpaper(&backup.to_string_lossy(), style);
            return;
        }
    }
    if set_wallpaper(path, style) {
        crate::config::log("apparence : fond d'écran d'origine remis");
    }
}

fn update_wallpaper(app: &AppHandle) {
    match wanted(app) {
        Want::Mine => restore_mine(app),
        Want::Image(p) => apply_ours(app, &p),
        Want::Dynamic(style) => {
            let (e, evening) = sun_now(app);
            // Par pas de 2° (≈ toutes les 10 min en journée) ; la nuit noire ne change plus.
            let q = ((e.clamp(-18.0, 60.0) / 2.0).round() * 2.0) as i32;
            let tag = if q <= -18 { "n" } else if evening { "s" } else { "m" };
            let (w, h) = screen_size();
            let path = wall_dir(app).join(format!("dyn-{style}-{q}-{tag}-{w}x{h}.png"));
            if !path.exists() {
                let rgba = render(&style, q as f64, evening, w, h);
                let Some(png) = super::clipboard::encode_png(w, h, &rgba) else { return };
                if std::fs::write(&path, png).is_err() {
                    return;
                }
            }
            apply_ours(app, &path);
        }
    }
}

// ---------------------------------------------------------------- couleur tirée du fond

/// Couleur vive dominante d'une image (RGBA), retouchée pour faire une belle couleur d'accent.
pub fn vibrant(rgba: &[u8]) -> (u8, u8, u8) {
    let mut buckets = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); 24];
    let step = (rgba.len() / 4 / 20000).max(1);
    for px in rgba.chunks_exact(4).step_by(step) {
        let (r, g, b) = (px[0] as f64 / 255.0, px[1] as f64 / 255.0, px[2] as f64 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let (s, v) = (if max > 0.0 { (max - min) / max } else { 0.0 }, max);
        if v < 0.2 || s < 0.25 {
            continue;
        }
        let d = max - min;
        let hue = (if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 }) / 6.0;
        let k = ((hue * 24.0) as usize).min(23);
        let wgt = s * v * s;
        buckets[k].0 += wgt;
        buckets[k].1 += r * wgt;
        buckets[k].2 += g * wgt;
        buckets[k].3 += b * wgt;
    }
    let total: f64 = buckets.iter().map(|b| b.0).sum();
    let best = buckets.iter().max_by(|a, b| a.0.total_cmp(&b.0)).copied().unwrap_or_default();
    if total < 1.0 || best.0 <= 0.0 {
        return (142, 142, 147); // image presque grise : graphite, comme sur Mac
    }
    let (r, g, b) = (best.1 / best.0, best.2 / best.0, best.3 / best.0);
    // Teinte gardée ; saturation et luminosité ramenées à celles des accents d'Apple.
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let s = ((max - min) / max).clamp(0.6, 0.9);
    let v = 0.95;
    let d = max - min;
    let hue = if d == 0.0 { 0.0 } else if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    let c = v * s;
    let x = c * (1.0 - ((hue % 2.0) - 1.0).abs());
    let (r1, g1, b1) = match hue as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let f = |t: f64| ((t + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (f(r1), f(g1), f(b1))
}

/// Image (JPEG, PNG, BMP…) réduite à ~96 px, en RGBA, via le décodeur de Windows.
#[cfg(windows)]
pub fn decode_small(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    let bytes = std::fs::read(path).ok()?;
    super::winrt::com_init();
    let run = || -> windows::core::Result<(u32, u32, Vec<u8>)> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(&bytes)?;
        let store: windows_future::IAsyncOperation<u32> = windows::core::Interface::cast(&writer.StoreAsync()?)?;
        store.join()?;
        writer.FlushAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let dec = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let (w0, h0) = (dec.PixelWidth()?, dec.PixelHeight()?);
        let k = 96.0 / w0.max(h0).max(1) as f64;
        let (w, h) = (((w0 as f64 * k) as u32).max(1), ((h0 as f64 * k) as u32).max(1));
        let t = BitmapTransform::new()?;
        t.SetScaledWidth(w)?;
        t.SetScaledHeight(h)?;
        let data = dec
            .GetPixelDataTransformedAsync(BitmapPixelFormat::Rgba8, BitmapAlphaMode::Ignore, &t, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?
            .join()?
            .DetachPixelData()?;
        Ok((w, h, data.to_vec()))
    };
    run().ok()
}

#[cfg(not(windows))]
pub fn decode_small(_: &Path) -> Option<(u32, u32, Vec<u8>)> {
    None
}

/// Met à jour la couleur tirée du fond quand le fond change. Vrai si elle a changé.
fn update_accent() -> bool {
    let Some(cur) = current_wallpaper().filter(|p| !p.is_empty()) else { return false };
    let stamp = std::fs::metadata(&cur).and_then(|m| m.modified()).ok();
    let key = format!("{cur}|{stamp:?}");
    if WALL_ACCENT.lock().unwrap().as_ref().is_some_and(|(k, _)| *k == key) {
        return false;
    }
    let Some((_, _, rgba)) = decode_small(Path::new(&cur)) else { return false };
    let c = vibrant(&rgba);
    let changed = wallpaper_accent() != Some(c);
    *WALL_ACCENT.lock().unwrap() = Some((key, c));
    changed
}

// ---------------------------------------------------------------- thème jour / nuit

static LAST_PHASE: Mutex<Option<bool>> = Mutex::new(None);

fn update_theme(app: &AppHandle, force: bool) {
    let cfg = crate::config::get(app);
    if !cfg.auto_theme {
        *LAST_PHASE.lock().unwrap() = None;
        return;
    }
    let day = sun_now(app).0 > -3.0;
    let mut last = LAST_PHASE.lock().unwrap();
    // Bascule seulement au lever / au coucher : un thème choisi à la main reste jusqu'au suivant.
    if !force && *last == Some(day) {
        return;
    }
    *last = Some(day);
    drop(last);
    let want = if day { cfg.day_theme } else { cfg.night_theme };
    if !want.is_empty() && want != cfg.theme {
        crate::config::log(&format!("apparence : thème {} ({})", want, if day { "jour" } else { "nuit" }));
        crate::commands::apply_theme(app, &want);
    }
}

// ---------------------------------------------------------------- boucle

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel::<bool>();
    *WAKE.lock().unwrap() = Some(tx);
    let _ = app;
    std::thread::spawn(move || {
        let mut wait = Duration::from_secs(6);
        // force : tout revérifier tout de suite ; theme : réappliquer le thème jour / nuit.
        // Un thème choisi à la main (qui réveille aussi la boucle) reste jusqu'au prochain lever ou coucher.
        let mut force = true;
        let mut theme = true;
        loop {
            match rx.recv_timeout(wait) {
                Ok(t) => {
                    force = true;
                    theme |= t;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            wait = Duration::from_secs(60);
            let app = crate::modules::screens::app();
            if crate::services::watchdog::game() && !force {
                continue;
            }
            update_theme(app, theme);
            update_wallpaper(app);
            if update_accent() && crate::config::get(app).accent == "wallpaper" {
                crate::themes::broadcast(app);
            }
            force = false;
            theme = false;
        }
    });
}

/// État pour les Réglages.
pub fn info(app: &AppHandle) -> Value {
    let cfg = crate::config::get(app);
    let (e, evening) = sun_now(app);
    let (rise, set) = sun_times(app);
    json!({
        "wallpaper": cfg.wallpaper,
        "themeWallpaper": cfg.theme_wallpaper,
        "liveWallpaper": live_wallpaper_running(),
        "autoTheme": cfg.auto_theme,
        "dayTheme": cfg.day_theme,
        "nightTheme": cfg.night_theme,
        "styles": STYLES.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
        "sun": { "elevation": e, "evening": evening, "sunrise": rise, "sunset": set },
    })
}

/// Réglages modifiés (champs présents seulement).
pub fn set(app: &AppHandle, patch: &Value) {
    crate::config::update(app, |c| {
        if let Some(v) = patch["wallpaper"].as_str() {
            c.wallpaper = if v == "theme" || STYLES.iter().any(|(s, _)| *s == v) { v.to_string() } else { String::new() };
        }
        if let Some(v) = patch["themeWallpaper"].as_bool() {
            c.theme_wallpaper = v;
        }
        if let Some(v) = patch["autoTheme"].as_bool() {
            c.auto_theme = v;
        }
        if let Some(v) = patch["dayTheme"].as_str() {
            c.day_theme = v.to_string();
        }
        if let Some(v) = patch["nightTheme"].as_str() {
            c.night_theme = v.to_string();
        }
    });
    if patch.get("autoTheme").is_some() || patch.get("dayTheme").is_some() || patch.get("nightTheme").is_some() {
        *LAST_PHASE.lock().unwrap() = None;
    }
    wake(true);
}

#[cfg(test)]
mod tests {
    /// `SOLA_WALL_OUT=dossier cargo test rend_les_fonds -- --ignored` : écrit des aperçus.
    #[test]
    #[ignore]
    fn rend_les_fonds() {
        let dir = std::env::var("SOLA_WALL_OUT").expect("SOLA_WALL_OUT");
        for (style, _) in super::STYLES {
            for (e, ev) in [(-20.0, true), (-5.0, false), (2.0, true), (12.0, false), (45.0, true)] {
                let (w, h) = (540, 960);
                let rgba = super::render(style, e, ev, w, h);
                let png = crate::services::clipboard::encode_png(w, h, &rgba).unwrap();
                std::fs::write(format!("{dir}/{style}_{e}_{ev}.png"), png).unwrap();
            }
        }
        let c = super::vibrant(&super::render("dunes", 12.0, false, 64, 64));
        println!("accent dunes golden: {c:?}");
    }
}

#[cfg(all(test, windows))]
mod tests_win {
    #[test]
    #[ignore]
    fn soleil_et_couleur() {
        let (e, ev) = super::sun_at(48.85, 2.35, chrono::Utc::now());
        println!("soleil Paris : {e:.1}° soir={ev}");
        let wp = super::current_wallpaper().unwrap_or_default();
        println!("fond : {wp}");
        if let Some((w, h, rgba)) = super::decode_small(std::path::Path::new(&wp)) {
            println!("fond réduit {w}x{h}, accent {:?}", super::vibrant(&rgba));
        }
        let p = crate::services::quicklook::build(std::path::Path::new("Cargo.toml"));
        println!("aperçu Cargo.toml : texte={} image={}", p.text.as_ref().map(|t| t.len()).unwrap_or(0), p.image.is_some());
        let p = crate::services::quicklook::build(&std::env::current_dir().unwrap().join("icons").join("128x128.png"));
        println!("aperçu png : image={} taille={}", p.image.as_ref().map(|t| t.len()).unwrap_or(0), p.size);
    }
}
