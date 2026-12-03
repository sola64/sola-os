//! Détails des menus Batterie et Réseau de la barre des menus (comme sur Mac) :
//! débit actuel et adresse IP ; autonomie restante et applis qui consomment le plus.
//! Mesures à la demande seulement (menu ouvert) : rien ne tourne le reste du temps.

use serde::Serialize;
use std::time::Duration;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct NetDetails {
    /// Octets par seconde.
    pub down: u64,
    pub up: u64,
    pub ip: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EnergyApp {
    pub name: String,
    /// Part du processeur (% d'un PC entier).
    pub cpu: f32,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct BatteryDetails {
    /// Minutes restantes (None : inconnu, ou sur secteur).
    pub minutes_left: Option<u32>,
    pub plugged: bool,
    pub apps: Vec<EnergyApp>,
}

/// Adresse IP locale de la route par défaut. Un socket UDP « connecté » n'envoie aucun paquet.
fn local_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.0.2.1:9")?; // adresse de documentation : rien n'est envoyé
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_default()
}

#[cfg(windows)]
fn octets() -> (u64, u64) {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return (0, 0);
        }
        let t = &*table;
        let rows = std::slice::from_raw_parts(t.Table.as_ptr(), t.NumEntries as usize);
        let (mut down, mut up) = (0u64, 0u64);
        for r in rows {
            // Cartes physiques actives seulement (pas de boucle locale, ni de filtres en double).
            let hardware = r.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            if hardware && r.OperStatus == IfOperStatusUp && r.Type != 24 {
                down += r.InOctets;
                up += r.OutOctets;
            }
        }
        FreeMibTable(table as *const _);
        (down, up)
    }
}
#[cfg(not(windows))]
fn octets() -> (u64, u64) {
    (0, 0)
}

pub fn net() -> NetDetails {
    let a = octets();
    std::thread::sleep(Duration::from_millis(1000));
    let b = octets();
    NetDetails { down: b.0.saturating_sub(a.0), up: b.1.saturating_sub(a.1), ip: local_ip() }
}

/// Temps processeur (100 ns) de chaque processus, regroupé par nom d'exe.
#[cfg(windows)]
fn cpu_by_exe() -> std::collections::HashMap<String, u64> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let mut out = std::collections::HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..n]);
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                // Chemin complet (pour le vrai nom de l'appli), sinon le nom de l'exe.
                let mut buf = [0u16; 520];
                let mut len = buf.len() as u32;
                let key = if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                    String::from_utf16_lossy(&buf[..len as usize])
                } else {
                    name.clone()
                };
                let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                if GetProcessTimes(h, &mut c, &mut x, &mut k, &mut u).is_ok() {
                    let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
                    *out.entry(key).or_insert(0) += t(k) + t(u);
                }
                let _ = CloseHandle(h);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}
#[cfg(not(windows))]
fn cpu_by_exe() -> std::collections::HashMap<String, u64> {
    Default::default()
}

/// Nom lisible d'un exe (« Discord.exe » → « Discord »). Les processus de Windows sont écartés.
fn friendly(path: &str) -> Option<String> {
    let exe = path.rsplit(['\\', '/']).next().unwrap_or(path);
    const SYSTEM: [&str; 22] = [
        "system", "idle", "registry", "smss", "csrss", "wininit", "services", "lsass", "svchost", "fontdrvhost", "winlogon", "dwm",
        "memory compression", "audiodg", "searchindexer", "msmpeng", "wmiprvse", "spoolsv", "sihost", "taskhostw", "ctfmon", "conhost",
    ];
    let stem = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe);
    let low = stem.to_lowercase();
    if SYSTEM.contains(&low.as_str()) || low.starts_with("system idle") || low == "sola-os" || low == "msedgewebview2" {
        return None;
    }
    if path.contains('\\') {
        // Nom déclaré par l'appli (« Roblox » plutôt que « RobloxPlayerBeta »).
        return Some(super::windows::app_name(crate::modules::screens::app(), path));
    }
    let mut c = stem.chars();
    Some(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default())
}

pub fn battery() -> BatteryDetails {
    let mut d = BatteryDetails::default();
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut s = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut s).is_ok() {
            d.plugged = s.ACLineStatus == 1;
            if !d.plugged && s.BatteryLifeTime != u32::MAX {
                d.minutes_left = Some(s.BatteryLifeTime / 60);
            }
        }
    }
    // Applis qui consomment le plus : temps processeur pris sur une seconde.
    let a = cpu_by_exe();
    std::thread::sleep(Duration::from_millis(1000));
    let b = cpu_by_exe();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f32;
    let mut apps: Vec<EnergyApp> = b
        .iter()
        .filter_map(|(exe, &t)| {
            let used = t.saturating_sub(*a.get(exe)?) as f32 / 10_000_000.0; // secondes de processeur
            let cpu = used / cores * 100.0;
            (cpu >= 1.5).then(|| friendly(exe).map(|name| EnergyApp { name, cpu }))?
        })
        .collect();
    apps.sort_by(|x, y| y.cpu.total_cmp(&x.cpu));
    apps.truncate(4);
    d.apps = apps;
    d
}

