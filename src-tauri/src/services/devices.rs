//! Appareils — portage de PrivacyMonitor.cs, BluetoothBattery.cs et DualSenseBattery.cs.
//!
//! - Caméra / micro : quelles applis les utilisent en ce moment (registre « CapabilityAccessManager »,
//!   la même source que l'icône micro de la barre des tâches). Vérifié toutes les 2 s.
//! - Batteries Bluetooth (casques, souris, manettes…) : propriété « niveau de batterie » publiée par
//!   Windows, sinon service Batterie des appareils Low Energy. Vérifié toutes les 30 s.
//! - Manette DualSense / DualSense Edge (USB ou Bluetooth) : lecture passive de ses données HID.
//!
//! L'Island affiche des points vert (caméra) / orange (micro), une notification quand une appli
//! commence à filmer ou écouter, et une alerte quand une batterie passe sous 15 %.

use serde::Serialize;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::config;
use crate::modules::island;
use crate::services::music::now_ms;

pub const EVENT: &str = "sola://devices";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    pub id: String,
    pub name: String,
    pub level: u8,
    /// "bluetooth" | "dualsense"
    pub kind: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DevicesState {
    pub camera: Vec<String>,
    pub microphone: Vec<String>,
    pub batteries: Vec<Battery>,
}

#[derive(Default)]
pub struct DevicesService {
    pub state: Mutex<DevicesState>,
}

fn option_bool(app: &AppHandle, key: &str, default: bool) -> bool {
    config::get(app).modules.get("island").and_then(|m| m.options[key].as_bool()).unwrap_or(default)
}

fn notify(app: &AppHandle, kind: &str, title: String, subtitle: String, icon: &str, ms: u64) {
    notify_with(app, kind, title, subtitle, icon, ms, None);
}

/// Icône selon le nom de l'appareil (écouteurs, manette, souris, clavier…).
fn device_icon(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["dualsense", "dualshock", "manette", "controller", "xbox", "gamepad", "joy-con"].iter().any(|k| n.contains(k)) {
        "gamepad"
    } else if ["mouse", "souris", "aurora", "mx master", "g pro", "viper", "deathadder"].iter().any(|k| n.contains(k)) {
        "mouse"
    } else if ["keyboard", "clavier", "keys"].iter().any(|k| n.contains(k)) {
        "keyboard"
    } else if ["airpods", "buds", "headphone", "headset", "casque", "écouteur", "wh-", "wf-", "beats", "jbl", "bose", "sony", "ear"].iter().any(|k| n.contains(k)) {
        "headphones"
    } else {
        "bluetooth"
    }
}

fn notify_with(app: &AppHandle, kind: &str, title: String, subtitle: String, icon: &str, ms: u64, progress: Option<f64>) {
    island::push_activity(
        app,
        island::Activity {
            started_at: None,
            target: None,
            id: format!("dev-{}-{}", icon, now_ms() as u64),
            kind: kind.into(),
            title,
            subtitle,
            hint: None,
            icon: icon.into(),
            accent: None,
            progress,
            ends_at: None,
            duration_ms: Some(ms),
            image: None,
        },
    );
}

pub fn start(app: &AppHandle) {
    let a = app.clone();
    std::thread::spawn(move || privacy_loop(a));
    let a = app.clone();
    std::thread::spawn(move || battery_loop(a));
}

fn publish(app: &AppHandle, f: impl FnOnce(&mut DevicesState)) {
    let snapshot = {
        let svc = app.state::<DevicesService>();
        let mut s = svc.state.lock().unwrap();
        let before = s.clone();
        f(&mut s);
        if *s == before {
            return;
        }
        s.clone()
    };
    let _ = app.emit(EVENT, snapshot);
}

// ================================================================ caméra / micro

fn privacy_loop(app: AppHandle) {
    let mut first = true;
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let cam = scan("webcam");
        let mic = scan("microphone");
        let (old_cam, old_mic) = {
            let svc = app.state::<DevicesService>();
            let s = svc.state.lock().unwrap();
            (s.camera.clone(), s.microphone.clone())
        };
        if !first && option_bool(&app, "privacyAlerts", true) {
            // Une appli vient de commencer à filmer / écouter : on le dit, avec son nom.
            if let Some(n) = cam.iter().find(|a| !old_cam.contains(a)) {
                notify(&app, "notification", format!("Caméra · {n}"), "utilise ta caméra".into(), "camera", 3500);
            } else if let Some(n) = mic.iter().find(|a| !old_mic.contains(a) && !super::calls::is_call_app(a)) {
                notify(&app, "notification", format!("Micro · {n}"), "écoute ton micro".into(), "mic", 3500);
            }
        }
        first = false;
        // Appel en cours (Discord, Teams…) : affiché dans l'Island tant que l'appli utilise le micro.
        super::calls::update(&mic);
        publish(&app, |s| {
            s.camera = cam;
            s.microphone = mic;
        });
    }
}

/// Applis qui utilisent une capacité (webcam / microphone) en ce moment.
#[cfg(windows)]
fn scan(capability: &str) -> Vec<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let root_path = format!(
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{capability}"
    );
    let mut apps: Vec<String> = Vec::new();
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(root_path) else { return apps };
    let in_use = |k: &RegKey| {
        let start: u64 = k.get_value("LastUsedTimeStart").unwrap_or(0);
        let stop: u64 = k.get_value("LastUsedTimeStop").unwrap_or(1);
        start > 0 && stop == 0
    };
    let running = running_exes();
    for name in root.enum_keys().flatten() {
        if name == "NonPackaged" {
            let Ok(desktop) = root.open_subkey(&name) else { continue };
            for exe_key in desktop.enum_keys().flatten() {
                let Ok(k) = desktop.open_subkey(&exe_key) else { continue };
                if !in_use(&k) {
                    continue;
                }
                let exe = exe_key.replace('#', "\\");
                let file = exe.rsplit('\\').next().unwrap_or(&exe).to_lowercase();
                if running.contains(&file) && !file.starts_with("sola-os") {
                    push_unique(&mut apps, desktop_name(&file));
                }
            }
        } else if let Ok(k) = root.open_subkey(&name) {
            if in_use(&k) {
                push_unique(&mut apps, package_name(&name));
            }
        }
    }
    apps
}

#[cfg(not(windows))]
fn scan(_: &str) -> Vec<String> {
    Vec::new()
}

fn push_unique(v: &mut Vec<String>, s: String) {
    if !v.contains(&s) {
        v.push(s);
    }
}

/// « discord.exe » → « Discord ».
fn desktop_name(file: &str) -> String {
    let stem = file.trim_end_matches(".exe");
    let known = [
        ("discord", "Discord"), ("chrome", "Chrome"), ("msedge", "Edge"), ("firefox", "Firefox"),
        ("opera", "Opera"), ("brave", "Brave"), ("teams", "Teams"), ("zoom", "Zoom"), ("obs64", "OBS"),
        ("obs", "OBS"), ("slack", "Slack"), ("skype", "Skype"), ("steam", "Steam"), ("medal", "Medal"),
        ("robloxplayerbeta", "Roblox"), ("whatsapp", "WhatsApp"), ("telegram", "Telegram"),
    ];
    for (k, v) in known {
        if stem.starts_with(k) {
            return v.into();
        }
    }
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// « Microsoft.WindowsCamera_8wekyb3d8bbwe » → « Caméra » / « WindowsCamera ».
fn package_name(pkg: &str) -> String {
    let base = pkg.split('_').next().unwrap_or(pkg);
    let last = base.rsplit('.').next().unwrap_or(base);
    match last {
        "WindowsCamera" => "Caméra Windows".into(),
        "WindowsSoundRecorder" => "Enregistreur vocal".into(),
        "Teams" | "MSTeams" => "Teams".into(),
        "WhatsAppDesktop" => "WhatsApp".into(),
        other => other.to_string(),
    }
}

/// Noms (minuscules) des exécutables en cours.
#[cfg(windows)]
fn running_exes() -> HashSet<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut out = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                out.insert(String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase());
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

// ================================================================ batteries

fn battery_loop(app: AppHandle) {
    super::winrt::com_init();
    let mut warned: HashSet<String> = HashSet::new();
    let mut first = true;
    std::thread::sleep(Duration::from_secs(5));
    loop {
        let mut found: Vec<Battery> = Vec::new();
        if option_bool(&app, "bluetoothBattery", true) {
            found.extend(dualsense(option_bool(&app, "dualsenseFullMode", true)));
            found.extend(bluetooth());
            // Casques et souris à dongle USB (Logitech, Razer) : voir usbbattery.rs.
            for b in super::usbbattery::read_all() {
                if !found.iter().any(|x| x.name.eq_ignore_ascii_case(&b.name)) {
                    found.push(b);
                }
            }
        }
        let before = app.state::<DevicesService>().state.lock().unwrap().batteries.clone();
        for b in &found {
            let just_connected = !first && !before.iter().any(|x| x.id == b.id);
            if b.level <= 15 && warned.insert(b.id.clone()) {
                notify(&app, "alert", format!("Batterie faible : {}", b.name), format!("{} %", b.level), "battery", 9000);
            } else if just_connected {
                // Carte de connexion (comme les AirPods sur iPhone) : icône, nom, anneau de batterie.
                notify_with(&app, "device", b.name.clone(), "Connecté".into(), device_icon(&b.name), 4500, Some(b.level as f64 / 100.0));
            }
            if b.level > 25 {
                warned.remove(&b.id); // rechargé : on pourra prévenir à nouveau
            }
        }
        first = false;
        publish(&app, |s| s.batteries = found);
        // Toutes les 30 s : lire la batterie interroge l'appareil (des lectures trop fréquentes peuvent
        // provoquer de petites coupures sur un casque ou une souris Bluetooth).
        std::thread::sleep(Duration::from_secs(30));
    }
}

#[cfg(windows)]
fn bluetooth() -> Vec<Battery> {
    use std::collections::HashMap;
    use windows::core::{Interface, GUID, HSTRING, IInspectable};
    use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothDevice, BluetoothLEDevice};
    use windows::Devices::Bluetooth::GenericAttributeProfile::{
        GattCharacteristicUuids, GattCommunicationStatus, GattServiceUuids,
    };
    use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
    use windows::Foundation::IReference;
    use windows::Storage::Streams::DataReader;

    const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
    const CONTAINER: &str = "System.Devices.ContainerId";
    const AEP_CONTAINER: &str = "System.Devices.Aep.ContainerId";
    const AEP_CONNECTED: &str = "System.Devices.Aep.IsConnected";

    let get = |v: &Option<IInspectable>| v.clone();
    let as_bool = |v: Option<IInspectable>| v.and_then(|i| i.cast::<IReference<bool>>().ok()).and_then(|r| r.Value().ok());
    let as_guid = |v: Option<IInspectable>| v.and_then(|i| i.cast::<IReference<GUID>>().ok()).and_then(|r| r.Value().ok());
    let as_u8 = |v: Option<IInspectable>| v.and_then(|i| i.cast::<IReference<u8>>().ok()).and_then(|r| r.Value().ok());

    let run = || -> windows::core::Result<Vec<Battery>> {
        let props = windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from(AEP_CONTAINER), HSTRING::from(AEP_CONNECTED)]);
        let mut endpoints = Vec::new();
        for sel in [BluetoothDevice::GetDeviceSelectorFromPairingState(true)?, BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?] {
            for ep in DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&sel, &props)?.join()? {
                let p = ep.Properties()?;
                let connected = as_bool(get(&p.Lookup(&HSTRING::from(AEP_CONNECTED)).ok())).unwrap_or(false);
                if connected {
                    endpoints.push(ep);
                }
            }
        }
        let mut by_container: HashMap<GUID, DeviceInformation> = HashMap::new();
        for ep in endpoints {
            if let Some(g) = as_guid(ep.Properties()?.Lookup(&HSTRING::from(AEP_CONTAINER)).ok()) {
                by_container.entry(g).or_insert(ep);
            }
        }
        let mut out = Vec::new();
        if by_container.is_empty() {
            return Ok(out);
        }
        let props2 = windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from(BATTERY), HSTRING::from(CONTAINER)]);
        let mut done: HashSet<GUID> = HashSet::new();
        let devices = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &HSTRING::new(),
            &props2,
            DeviceInformationKind::Device,
        )?
        .join()?;
        for d in devices {
            let p = d.Properties()?;
            let Some(level) = as_u8(p.Lookup(&HSTRING::from(BATTERY)).ok()) else { continue };
            let Some(g) = as_guid(p.Lookup(&HSTRING::from(CONTAINER)).ok()) else { continue };
            let Some(ep) = by_container.get(&g) else { continue };
            if !done.insert(g) {
                continue;
            }
            out.push(Battery {
                id: ep.Id()?.to_string(),
                name: clean(&ep.Name()?.to_string()),
                level: level.min(100),
                kind: "bluetooth".into(),
            });
        }
        // Appareils Low Energy sans cette propriété : service Batterie standard (GATT).
        for (g, ep) in &by_container {
            let id = ep.Id()?.to_string();
            if done.contains(g) || !id.to_lowercase().starts_with("bluetoothle") {
                continue;
            }
            let level = (|| -> windows::core::Result<Option<u8>> {
                let dev = BluetoothLEDevice::FromIdAsync(&HSTRING::from(&id))?.join()?;
                let services = dev
                    .GetGattServicesForUuidWithCacheModeAsync(GattServiceUuids::Battery()?, BluetoothCacheMode::Uncached)?
                    .join()?;
                if services.Status()? != GattCommunicationStatus::Success {
                    return Ok(None);
                }
                for s in services.Services()? {
                    let chars = s.GetCharacteristicsForUuidAsync(GattCharacteristicUuids::BatteryLevel()?)?.join()?;
                    if let Ok(ch) = chars.Characteristics()?.GetAt(0) {
                        let r = ch.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)?.join()?;
                        if r.Status()? == GattCommunicationStatus::Success {
                            let v = DataReader::FromBuffer(&r.Value()?)?.ReadByte()?;
                            return Ok(Some(v.min(100)));
                        }
                    }
                }
                Ok(None)
            })()
            .ok()
            .flatten();
            if let Some(l) = level {
                out.push(Battery { id, name: clean(&ep.Name()?.to_string()), level: l, kind: "bluetooth".into() });
            }
        }
        Ok(out)
    };
    run().unwrap_or_default()
}

#[cfg(not(windows))]
fn bluetooth() -> Vec<Battery> {
    Vec::new()
}

fn clean(name: &str) -> String {
    let n = name.trim();
    if n.is_empty() { "Appareil Bluetooth".into() } else { n.into() }
}

/// Manettes PS5 : on écoute passivement les rapports que la manette envoie déjà.
/// En Bluetooth, la batterie n'y figure qu'en mode « complet » (celui qu'active Steam) :
/// si `allow_full_mode`, on le demande comme Steam (lecture du rapport d'étalonnage 0x05).
#[cfg(windows)]
fn dualsense(allow_full_mode: bool) -> Vec<Battery> {
    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid, HidD_GetPreparsedData,
        HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};

    const SONY: u16 = 0x054C;
    let mut out: Vec<Battery> = Vec::new();

    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else {
            return out;
        };
        let mut paths = Vec::new();
        let mut i = 0;
        loop {
            let mut data = SP_DEVICE_INTERFACE_DATA { cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, i, &mut data).is_err() {
                break;
            }
            i += 1;
            let mut size = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &data, None, 0, Some(&mut size), None);
            if size == 0 {
                continue;
            }
            let mut buf = vec![0u8; size as usize];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), size, None, None).is_ok() {
                let p = (*detail).DevicePath.as_ptr();
                let mut len = 0;
                while *p.add(len) != 0 {
                    len += 1;
                }
                paths.push(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);

        for path in paths {
            let lower = path.to_lowercase();
            if !lower.contains("054c") || !(lower.contains("0ce6") || lower.contains("0df2")) {
                continue;
            }
            let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let Ok(h) = CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            ) else {
                continue;
            };
            let level = (|| -> Option<u8> {
                let mut attrs = HIDD_ATTRIBUTES { Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
                if !HidD_GetAttributes(h, &mut attrs) || attrs.VendorID != SONY || !(attrs.ProductID == 0x0CE6 || attrs.ProductID == 0x0DF2) {
                    return None;
                }
                let mut pre = PHIDP_PREPARSED_DATA::default();
                if !HidD_GetPreparsedData(h, &mut pre) {
                    return None;
                }
                let mut caps = HIDP_CAPS::default();
                let st = HidP_GetCaps(pre, &mut caps);
                let _ = HidD_FreePreparsedData(pre);
                if st.0 != 0x0011_0000 {
                    return None;
                }
                let len = caps.InputReportByteLength as usize;
                if len < 64 {
                    return None;
                }
                let event = CreateEventW(None, true, false, PCWSTR::null()).ok()?;
                let mut buf = vec![0u8; len];
                let mut switched = false;
                let mut result = None;
                for _ in 0..6 {
                    let mut ov = OVERLAPPED { hEvent: event, ..Default::default() };
                    let _ = ReadFile(h, Some(&mut buf), None, Some(&mut ov));
                    if WaitForSingleObject(event, 1200) != WAIT_OBJECT_0 {
                        let _ = CancelIo(h);
                        break; // pas de données (manette en veille)
                    }
                    let mut n = 0u32;
                    if GetOverlappedResult(h, &ov, &mut n, false).is_err() {
                        break;
                    }
                    let n = n as usize;
                    let status = if buf[0] == 0x31 && n >= 56 {
                        buf[54] // Bluetooth, mode complet
                    } else if buf[0] == 0x01 && len == 64 && n >= 54 {
                        buf[53] // USB
                    } else {
                        if !allow_full_mode || switched {
                            continue;
                        }
                        switched = true;
                        let mut feature = [0u8; 64];
                        feature[0] = 0x05;
                        if !HidD_GetFeature(h, feature.as_mut_ptr() as *mut _, 41) {
                            break;
                        }
                        continue;
                    };
                    let charge = status >> 4;
                    result = Some(if charge == 2 { 100 } else { ((status & 0x0F) * 10 + 5).min(100) });
                    break;
                }
                let _ = CloseHandle(event);
                result
            })();
            let _ = CloseHandle(HANDLE(h.0));
            if let Some(l) = level {
                let name = if lower.contains("0df2") { "DualSense Edge" } else { "Manette DualSense" };
                if !out.iter().any(|b| b.name == name) {
                    out.push(Battery { id: format!("dualsense:{name}"), name: name.into(), level: l, kind: "dualsense".into() });
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn dualsense(_: bool) -> Vec<Battery> {
    Vec::new()
}

// ---------------------------------------------------------------- appareils jumelés (Centre de contrôle)

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Paired {
    pub name: String,
    pub connected: bool,
    pub icon: String,
}

/// Appareils Bluetooth jumelés (classiques et Low Energy, un par appareil), connectés en premier.
#[cfg(windows)]
pub fn paired() -> Vec<Paired> {
    use std::collections::HashMap;
    use windows::core::{Interface, GUID, HSTRING};
    use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Foundation::IReference;

    const AEP_CONTAINER: &str = "System.Devices.Aep.ContainerId";
    const AEP_CONNECTED: &str = "System.Devices.Aep.IsConnected";
    super::winrt::com_init();
    let run = || -> windows::core::Result<Vec<Paired>> {
        let props = windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from(AEP_CONTAINER), HSTRING::from(AEP_CONNECTED)]);
        let mut by: HashMap<GUID, Paired> = HashMap::new();
        let mut loose = Vec::new();
        for sel in [BluetoothDevice::GetDeviceSelectorFromPairingState(true)?, BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?] {
            for ep in DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&sel, &props)?.join()? {
                let p = ep.Properties()?;
                let connected = p
                    .Lookup(&HSTRING::from(AEP_CONNECTED))
                    .ok()
                    .and_then(|i| i.cast::<IReference<bool>>().ok())
                    .and_then(|r| r.Value().ok())
                    .unwrap_or(false);
                let name = clean(&ep.Name()?.to_string());
                let item = Paired { icon: device_icon(&name).into(), name, connected };
                match p.Lookup(&HSTRING::from(AEP_CONTAINER)).ok().and_then(|i| i.cast::<IReference<GUID>>().ok()).and_then(|r| r.Value().ok()) {
                    Some(g) => {
                        let e = by.entry(g).or_insert_with(|| item.clone());
                        e.connected |= item.connected;
                    }
                    None => loose.push(item),
                }
            }
        }
        let mut out: Vec<Paired> = by.into_values().chain(loose).collect();
        out.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out.dedup_by(|a, b| a.name == b.name);
        Ok(out)
    };
    run().unwrap_or_default()
}
#[cfg(not(windows))]
pub fn paired() -> Vec<Paired> {
    Vec::new()
}
