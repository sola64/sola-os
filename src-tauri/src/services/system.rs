//! Statistiques système pour le widget « Système » (portage de SystemStats.cs) :
//! processeur, mémoire, disque C:, durée depuis le démarrage. Toutes les 2 s, seulement si quelqu'un
//! écoute (widget affiché) — sinon le thread dort.

use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const EVENT: &str = "sola://system";

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub cpu: f64,      // %
    pub ram: f64,      // %
    pub ram_used: f64, // Go
    pub ram_total: f64,
    pub disk: f64, // % utilisé sur C:
    pub disk_free: f64, // Go
    pub uptime: f64, // secondes
}

static WANTED: AtomicBool = AtomicBool::new(false);

/// Le widget s'affiche / disparaît.
pub fn set_wanted(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut prev = cpu_times();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            if !WANTED.load(Ordering::Relaxed) {
                prev = cpu_times();
                continue;
            }
            let now = cpu_times();
            let mut s = read();
            if let (Some((i0, t0)), Some((i1, t1))) = (prev, now) {
                let (di, dt) = ((i1 - i0) as f64, (t1 - t0) as f64);
                if dt > 0.0 {
                    s.cpu = ((1.0 - di / dt) * 100.0).clamp(0.0, 100.0);
                }
            }
            prev = now;
            let _ = app.emit(EVENT, s);
        }
    });
}

/// (temps d'inactivité, temps total) en unités de 100 ns.
#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64)> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    let v = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    // Le temps « noyau » inclut déjà l'inactivité.
    Some((v(idle), v(kernel) + v(user)))
}

#[cfg(not(windows))]
fn cpu_times() -> Option<(u64, u64)> {
    None
}

#[cfg(windows)]
fn read() -> Stats {
    use windows::core::w;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut s = Stats::default();
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    unsafe {
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            s.ram = m.dwMemoryLoad as f64;
            s.ram_total = m.ullTotalPhys as f64 / GB;
            s.ram_used = (m.ullTotalPhys - m.ullAvailPhys) as f64 / GB;
        }
        let (mut free, mut total) = (0u64, 0u64);
        if GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), Some(&mut total), None).is_ok() && total > 0 {
            s.disk = (1.0 - free as f64 / total as f64) * 100.0;
            s.disk_free = free as f64 / GB;
        }
        s.uptime = GetTickCount64() as f64 / 1000.0;
    }
    s
}

#[cfg(not(windows))]
fn read() -> Stats {
    Stats::default()
}

/// Fond d'écran actuel, copié dans le dossier de Sola (le front ne peut lire que ce dossier).
/// Sert au flou « verre dépoli » des widgets, exactement comme sur macOS.
pub fn wallpaper(app: &AppHandle) -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
        let mut buf = [0u16; 1024];
        unsafe {
            SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let src = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]));
        if !src.is_file() {
            return None;
        }
        let meta = std::fs::metadata(&src).ok()?;
        let stamp = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "jpg".into());
        let dir = crate::config::config_dir(app).join("cache");
        let _ = std::fs::create_dir_all(&dir);
        let dst = dir.join(format!("wallpaper-{stamp}-{}.{ext}", meta.len()));
        if !dst.exists() {
            // Anciennes copies : ménage.
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for e in entries.flatten() {
                    if e.file_name().to_string_lossy().starts_with("wallpaper-") {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
            std::fs::copy(&src, &dst).ok()?;
        }
        Some(dst.to_string_lossy().to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        None
    }
}
