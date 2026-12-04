//! État du système pour la barre des menus et le Centre de contrôle :
//! batterie, réseau, radios (Wi-Fi / Bluetooth), mode sombre, luminosité, Ne pas déranger.
//! Un thread relit l'état toutes les 2 s, seulement quand la barre des menus est ouverte.

use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const EVENT: &str = "sola://status";

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub saver: bool,
}

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
pub struct Net {
    /// "wifi", "ethernet" ou "none"
    pub kind: String,
    pub name: String,
    /// 0 à 4 (Wi-Fi)
    pub bars: u8,
}

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub battery: Option<Battery>,
    pub net: Net,
    /// None = pas de carte Wi-Fi / Bluetooth (ou accès refusé)
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub dark: bool,
    pub dnd: bool,
    /// Mode Concentration : "", "dnd", "work", "game" ou "sleep".
    pub focus: String,
}

static WANTED: AtomicBool = AtomicBool::new(false);
/// Mode Concentration actif ("" = aucun). Lu depuis la config au démarrage, gardé au redémarrage.
static FOCUS: Mutex<String> = Mutex::new(String::new());
static LAST: Mutex<Option<Status>> = Mutex::new(None);

pub fn set_wanted(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

/// Un mode Concentration est-il actif ?
pub fn dnd() -> bool {
    !FOCUS.lock().unwrap().is_empty()
}

pub fn focus() -> String {
    FOCUS.lock().unwrap().clone()
}

pub fn set_dnd(on: bool) {
    set_focus(if on { "dnd" } else { "" });
}

/// Change de mode Concentration ("" pour l'arrêter) et le garde pour le prochain démarrage.
pub fn set_focus(mode: &str) {
    let mode = if ["dnd", "work", "game", "sleep"].contains(&mode) { mode } else { "" };
    *FOCUS.lock().unwrap() = mode.to_string();
    let app = crate::modules::screens::app();
    crate::config::update(app, |c| c.focus = mode.to_string());
    refresh_now();
}

/// Les notifications de cette appli sont-elles bloquées par le mode Concentration actif ?
pub fn focus_blocks(app_name: &str) -> bool {
    let mode = focus();
    match mode.as_str() {
        "" => false,
        "work" | "game" => {
            let cfg = crate::config::get(crate::modules::screens::app());
            let name = app_name.to_lowercase();
            !cfg.focus_allow.get(&mode).is_some_and(|l| l.iter().any(|a| !a.trim().is_empty() && name.contains(&a.trim().to_lowercase())))
        }
        _ => true,
    }
}

pub fn current() -> Status {
    LAST.lock().unwrap().clone().unwrap_or_else(read)
}

pub fn start(app: &AppHandle) {
    *FOCUS.lock().unwrap() = crate::config::get(app).focus;
    std::thread::spawn(|| {
        super::winrt::com_init();
        loop {
            if WANTED.load(Ordering::Relaxed) {
                publish(read());
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

fn publish(s: Status) {
    let mut last = LAST.lock().unwrap();
    if last.as_ref() != Some(&s) {
        *last = Some(s.clone());
        let _ = crate::modules::screens::app().emit(EVENT, s);
    }
}

/// Relit et envoie l'état tout de suite (après un changement fait depuis le Centre de contrôle).
pub fn refresh_now() {
    std::thread::spawn(|| {
        super::winrt::com_init();
        publish(read());
    });
}

fn read() -> Status {
    let (wifi, bluetooth) = radios();
    Status { battery: battery(), net: net(), wifi, bluetooth, dark: dark(), dnd: dnd(), focus: focus() }
}

// ---------------------------------------------------------------- batterie

#[cfg(windows)]
fn battery() -> Option<Battery> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    // 128 = pas de batterie, 255 = inconnu (PC fixe)
    if s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255 || s.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery { percent: s.BatteryLifePercent, charging: s.ACLineStatus == 1, saver: s.SystemStatusFlag == 1 })
}
#[cfg(not(windows))]
fn battery() -> Option<Battery> {
    None
}

// ---------------------------------------------------------------- réseau

#[cfg(windows)]
fn net() -> Net {
    use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
    let run = || -> windows::core::Result<Net> {
        let p = NetworkInformation::GetInternetConnectionProfile()?;
        let level = p.GetNetworkConnectivityLevel()?;
        if level == NetworkConnectivityLevel::None {
            return Ok(Net { kind: "none".into(), ..Default::default() });
        }
        let wlan = p.IsWlanConnectionProfile().unwrap_or(false);
        let name = if wlan {
            p.WlanConnectionProfileDetails().and_then(|d| d.GetConnectedSsid()).map(|s| s.to_string()).unwrap_or_default()
        } else {
            String::new()
        };
        let name = if name.is_empty() { p.ProfileName().map(|s| s.to_string()).unwrap_or_default() } else { name };
        let bars = p.GetSignalBars().ok().and_then(|r| r.Value().ok()).unwrap_or(if wlan { 3 } else { 0 });
        Ok(Net { kind: if wlan { "wifi".into() } else { "ethernet".into() }, name, bars })
    };
    run().unwrap_or(Net { kind: "none".into(), ..Default::default() })
}
#[cfg(not(windows))]
fn net() -> Net {
    Net::default()
}

// ---------------------------------------------------------------- radios

#[cfg(windows)]
fn radios() -> (Option<bool>, Option<bool>) {
    use windows::Devices::Radios::{Radio, RadioKind, RadioState};
    let run = || -> windows::core::Result<(Option<bool>, Option<bool>)> {
        let list = Radio::GetRadiosAsync()?.join()?;
        let (mut wifi, mut bt) = (None, None);
        for r in list {
            let on = r.State()? == RadioState::On;
            match r.Kind()? {
                RadioKind::WiFi => wifi = Some(wifi.unwrap_or(false) || on),
                RadioKind::Bluetooth => bt = Some(bt.unwrap_or(false) || on),
                _ => {}
            }
        }
        Ok((wifi, bt))
    };
    run().unwrap_or((None, None))
}
#[cfg(not(windows))]
fn radios() -> (Option<bool>, Option<bool>) {
    (None, None)
}

/// Allume / éteint le Wi-Fi ou le Bluetooth ("wifi" | "bluetooth").
#[cfg(windows)]
pub fn set_radio(kind: &str, on: bool) -> Result<(), String> {
    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
    super::winrt::com_init();
    let want = if kind == "wifi" { RadioKind::WiFi } else { RadioKind::Bluetooth };
    let run = || -> windows::core::Result<Result<(), String>> {
        if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
            return Ok(Err("Windows refuse l'accès aux radios (Paramètres › Confidentialité › Radios)".into()));
        }
        let mut found = false;
        for r in Radio::GetRadiosAsync()?.join()? {
            if r.Kind()? == want {
                found = true;
                let st = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()?;
                if st != RadioAccessStatus::Allowed {
                    return Ok(Err("changement refusé par Windows".into()));
                }
            }
        }
        Ok(if found { Ok(()) } else { Err("aucune carte trouvée".into()) })
    };
    let r = run().map_err(|e| e.message().to_string())?;
    refresh_now();
    r
}
#[cfg(not(windows))]
pub fn set_radio(_: &str, _: bool) -> Result<(), String> {
    Err("Windows uniquement".into())
}

// ---------------------------------------------------------------- mode sombre

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

fn dark() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(PERSONALIZE)
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(true)
}

/// Mode sombre de Windows (applis + système), appliqué tout de suite.
pub fn set_dark(on: bool) -> Result<(), String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(PERSONALIZE).map_err(|e| e.to_string())?;
    let v: u32 = if on { 0 } else { 1 };
    key.set_value("AppsUseLightTheme", &v).map_err(|e| e.to_string())?;
    key.set_value("SystemUsesLightTheme", &v).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
    refresh_now();
    Ok(())
}

// ---------------------------------------------------------------- luminosité

/// Luminosité (0-100) : écrans externes par DDC/CI, sinon écran de portable (WMI).
/// Lent (jusqu'à ~1 s) : appelé seulement à l'ouverture du Centre de contrôle.
pub fn brightness() -> Option<u8> {
    #[cfg(windows)]
    {
        if let Some(v) = ddc::get() {
            return Some(v);
        }
        let out = powershell("(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1).CurrentBrightness")?;
        out.trim().parse().ok()
    }
    #[cfg(not(windows))]
    None
}

pub fn set_brightness(v: u8) {
    let v = v.min(100);
    #[cfg(windows)]
    {
        if !ddc::set(v) {
            let _ = powershell(&format!(
                "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop) | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=0;Brightness={v}}}"
            ));
        }
    }
}

#[cfg(windows)]
fn powershell(cmd: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string()).filter(|s| !s.trim().is_empty())
}

#[cfg(windows)]
mod ddc {
    use windows::core::BOOL;
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
    };
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

    fn monitors() -> Vec<HMONITOR> {
        unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
            (*(l.0 as *mut Vec<HMONITOR>)).push(h);
            true.into()
        }
        let mut v: Vec<HMONITOR> = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
        }
        v
    }

    /// Applique `f` à chaque écran physique compatible DDC/CI.
    fn each(mut f: impl FnMut(&PHYSICAL_MONITOR)) {
        for hm in monitors() {
            unsafe {
                let mut n = 0u32;
                if GetNumberOfPhysicalMonitorsFromHMONITOR(hm, &mut n).is_err() || n == 0 {
                    continue;
                }
                let mut list = vec![PHYSICAL_MONITOR::default(); n as usize];
                if GetPhysicalMonitorsFromHMONITOR(hm, &mut list).is_ok() {
                    for m in &list {
                        f(m);
                    }
                    let _ = DestroyPhysicalMonitors(&list);
                }
            }
        }
    }

    pub fn get() -> Option<u8> {
        let mut out = None;
        each(|m| {
            if out.is_some() {
                return;
            }
            let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
            if unsafe { GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut cur, &mut max) } != 0 && max > min {
                out = Some((((cur - min) * 100) / (max - min)) as u8);
            }
        });
        out
    }

    pub fn set(v: u8) -> bool {
        let mut ok = false;
        each(|m| unsafe {
            let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0 && max > min {
                let val = min + (max - min) * v as u32 / 100;
                ok |= SetMonitorBrightness(m.hPhysicalMonitor, val) != 0;
            }
        });
        ok
    }
}

// ---------------------------------------------------------------- alimentation

/// Veille, redémarrage, arrêt, verrouillage, déconnexion.
pub fn power(action: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::process::Command;
        match action {
            // « Verrouiller » : le rideau Sola (façon Mac) s'il est activé, qui passe ensuite la main à Windows.
            "lock" if crate::modules::lockscreen::wanted(crate::modules::screens::app()) => {
                let app = crate::modules::screens::app();
                crate::modules::screens::on_main(app, crate::modules::lockscreen::show);
            }
            "lock" | "lock_windows" => unsafe {
                windows::Win32::System::Shutdown::LockWorkStation().map_err(|e| e.to_string())?;
            },
            "sleep" => unsafe {
                // false, false, false = veille (pas d'hibernation forcée)
                windows::Win32::System::Power::SetSuspendState(false, false, false);
            },
            "restart" => {
                Command::new("shutdown").args(["/r", "/t", "0"]).spawn().map_err(|e| e.to_string())?;
            }
            "shutdown" => {
                Command::new("shutdown").args(["/s", "/t", "0"]).spawn().map_err(|e| e.to_string())?;
            }
            "logout" => {
                Command::new("shutdown").args(["/l"]).spawn().map_err(|e| e.to_string())?;
            }
            _ => return Err(format!("action inconnue : {action}")),
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        Err("Windows uniquement".into())
    }
}
