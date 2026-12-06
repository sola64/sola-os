//! « À propos de ce PC » (comme « À propos de ce Mac ») : modèle, processeur, mémoire, carte
//! graphique, écrans, stockage, version de Windows. Tout est lu sur le PC (registre, Win32),
//! à l'ouverture de la fenêtre seulement. Rien n'est envoyé nulle part.

use serde::Serialize;

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub scale: f64,
    pub primary: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub letter: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub system: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub name: String,
    /// Octets (0 si inconnu).
    pub memory: u64,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PcInfo {
    pub computer: String,
    pub manufacturer: String,
    pub model: String,
    pub laptop: bool,
    pub cpu: String,
    pub cores: u32,
    pub ram: u64,
    pub gpus: Vec<Gpu>,
    pub os: String,
    pub os_version: String,
    pub build: String,
    pub uptime_secs: u64,
    pub displays: Vec<Display>,
    pub drives: Vec<Drive>,
    pub user: String,
}

#[cfg(windows)]
fn reg(path: &str, name: &str) -> String {
    winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(path)
        .and_then(|k| k.get_value::<String, _>(name))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Noms génériques que certains fabricants laissent dans le BIOS.
fn meaningful(s: &str) -> bool {
    let l = s.to_lowercase();
    !(l.is_empty() || l.contains("to be filled") || l.contains("system product name") || l.contains("system manufacturer") || l == "default string" || l == "o.e.m.")
}

#[cfg(windows)]
pub fn collect(app: &tauri::AppHandle) -> PcInfo {
    use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut info = PcInfo::default();
    let bios = "HARDWARE\\DESCRIPTION\\System\\BIOS";
    let (mut man, mut model) = (reg(bios, "SystemManufacturer"), reg(bios, "SystemProductName"));
    if !meaningful(&model) {
        model = reg(bios, "BaseBoardProduct");
        man = reg(bios, "BaseBoardManufacturer");
    }
    // Noms courts, comme on les connaît (« Micro-Star International Co., Ltd. » → « MSI »).
    let l = man.to_lowercase();
    let short = [("micro-star", "MSI"), ("asustek", "ASUS"), ("gigabyte", "Gigabyte"), ("hewlett", "HP"), ("lenovo", "Lenovo"), ("dell", "Dell"), ("acer", "Acer"), ("asrock", "ASRock"), ("microsoft", "Microsoft"), ("samsung", "Samsung"), ("razer", "Razer")];
    if let Some((_, s)) = short.iter().find(|(k, _)| l.contains(k)) {
        man = s.to_string();
    }
    info.manufacturer = if meaningful(&man) { man } else { String::new() };
    info.model = if meaningful(&model) { model } else { String::new() };
    info.computer = std::env::var("COMPUTERNAME").unwrap_or_default();
    info.user = std::env::var("USERNAME").unwrap_or_default();
    // « AMD Ryzen 7 9800X3D 8-Core Processor » → « AMD Ryzen 7 9800X3D » (les cœurs sont affichés à part).
    let cpu = reg("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString").replace("(R)", "").replace("(TM)", "");
    let words: Vec<&str> = cpu.split_whitespace().collect();
    let cut = words.iter().position(|w| w.ends_with("-Core") || *w == "Processor" || *w == "CPU" || *w == "@").unwrap_or(words.len());
    info.cpu = words[..cut.max(1).min(words.len())].join(" ");
    info.cores = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(0);
    unsafe {
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            info.ram = m.ullTotalPhys;
        }
        info.uptime_secs = GetTickCount64() / 1000;
    }
    // Windows : le registre dit encore « Windows 10 » sur Windows 11 ; le numéro de build tranche.
    let nt = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let build = reg(nt, "CurrentBuild");
    let mut os = reg(nt, "ProductName");
    if build.parse::<u32>().unwrap_or(0) >= 22000 {
        os = os.replace("Windows 10", "Windows 11");
    }
    info.os = os.replace(" Home", " Famille").replace(" Professional", " Professionnel");
    info.os_version = reg(nt, "DisplayVersion");
    let ubr = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(nt).and_then(|k| k.get_value::<u32, _>("UBR")).ok();
    info.build = match ubr {
        Some(u) => format!("{build}.{u}"),
        None => build,
    };
    info.laptop = unsafe {
        let mut s = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
        windows::Win32::System::Power::GetSystemPowerStatus(&mut s).is_ok() && s.BatteryFlag != 128 && s.BatteryFlag != 255
    };
    info.gpus = gpus();
    info.displays = displays(app);
    info.drives = drives();
    info
}

#[cfg(windows)]
fn gpus() -> Vec<Gpu> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let class = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let Ok(root) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(class) else { return Vec::new() };
    let mut out: Vec<Gpu> = Vec::new();
    for sub in root.enum_keys().flatten() {
        if !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(k) = root.open_subkey(&sub) else { continue };
        let name: String = k.get_value("DriverDesc").unwrap_or_default();
        let l = name.to_lowercase();
        if name.is_empty() || l.contains("basic") || l.contains("virtual") || l.contains("remote") || l.contains("indirect") || l.contains("parsec") {
            continue;
        }
        let memory = k
            .get_value::<u64, _>("HardwareInformation.qwMemorySize")
            .or_else(|_| k.get_value::<u32, _>("HardwareInformation.MemorySize").map(|v| v as u64))
            .unwrap_or(0);
        if !out.iter().any(|g| g.name == name) {
            out.push(Gpu { name, memory });
        }
    }
    out
}

#[cfg(windows)]
fn displays(app: &tauri::AppHandle) -> Vec<Display> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS};
    let mut out = Vec::new();
    for m in crate::modules::screens::monitors(app) {
        let dev = m.name().cloned().unwrap_or_default();
        let wide: Vec<u16> = dev.encode_utf16().chain(std::iter::once(0)).collect();
        let mut d = Display {
            width: m.size().width,
            height: m.size().height,
            scale: m.scale_factor(),
            primary: m.position().x == 0 && m.position().y == 0,
            ..Default::default()
        };
        unsafe {
            let mut mode = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
            if EnumDisplaySettingsW(PCWSTR(wide.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool() {
                d.hz = mode.dmDisplayFrequency;
            }
            let mut dd = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if EnumDisplayDevicesW(PCWSTR(wide.as_ptr()), 0, &mut dd, 0).as_bool() {
                let n = dd.DeviceString.iter().position(|&c| c == 0).unwrap_or(dd.DeviceString.len());
                d.name = String::from_utf16_lossy(&dd.DeviceString[..n]);
            }
        }
        if d.name.is_empty() || d.name.to_lowercase().contains("generic") || d.name.contains("PnP") {
            d.name = if d.primary { "Écran principal".into() } else { "Écran".into() };
        }
        out.push(d);
    }
    out
}

#[cfg(windows)]
fn drives() -> Vec<Drive> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = format!("{}:", (b'A' + i as u8) as char);
        let root: Vec<u16> = format!("{letter}\\").encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            // 3 = disque fixe, 2 = amovible (clé USB) ; pas les lecteurs réseau ni les CD.
            let t = GetDriveTypeW(PCWSTR(root.as_ptr()));
            if t != 3 && t != 2 {
                continue;
            }
            let (mut free, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut total), Some(&mut free)).is_err() || total == 0 {
                continue;
            }
            let mut name = [0u16; 128];
            let _ = GetVolumeInformationW(PCWSTR(root.as_ptr()), Some(&mut name), None, None, None, None);
            let n = name.iter().position(|&c| c == 0).unwrap_or(0);
            let label = String::from_utf16_lossy(&name[..n]);
            out.push(Drive { system: letter == sys, letter, label, total, free });
        }
    }
    out
}

#[cfg(not(windows))]
pub fn collect(_: &tauri::AppHandle) -> PcInfo {
    PcInfo::default()
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    #[ignore]
    fn lit_le_materiel() {
        println!("gpus: {:?}", super::gpus().iter().map(|g| (&g.name, g.memory)).collect::<Vec<_>>());
        println!("disques: {:?}", super::drives().iter().map(|d| (&d.letter, &d.label, d.total, d.free, d.system)).collect::<Vec<_>>());
        println!("cpu: {}", super::reg(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"));
        let b = r"HARDWARE\DESCRIPTION\System\BIOS";
        println!("modèle: {} / {}", super::reg(b, "SystemManufacturer"), super::reg(b, "SystemProductName"));
    }
}

/// Noms des écrans, dans l'ordre de Sola OS (le principal en premier).
pub fn display_names(app: &tauri::AppHandle) -> Vec<String> {
    #[cfg(windows)]
    return displays(app).into_iter().map(|d| d.name).collect();
    #[cfg(not(windows))]
    {
        let _ = app;
        Vec::new()
    }
}
