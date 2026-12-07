//! Batteries des accessoires sans fil à dongle USB (pas en Bluetooth) : casques et souris Logitech
//! (protocole HID++ 2.0) et souris Razer (protocole Razer, comme OpenRazer). Lecture seule : on ne
//! fait que demander le niveau de batterie, rien n'est modifié dans l'appareil.
//!
//! - Logitech : on demande à l'appareil quelle fonction de batterie il a (0x1004 « Unified Battery »,
//!   0x1000 « Battery Level », ou 0x1F20 « ADC » qui donne une tension), via la fonction racine
//!   0x0000. Marche pour la plupart des casques (G535, G435, Pro X…) et des souris Lightspeed.
//! - Razer : commande 0x07/0x80 (niveau, 0 à 255) en rapport « feature » de 90 octets.

use super::devices::Battery;

#[cfg(windows)]
mod hid {
    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData, HidD_GetProductString, HidP_GetCaps,
        HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};

    pub struct Dev {
        pub path: String,
        pub vid: u16,
        pub pid: u16,
        pub usage_page: u16,
        #[allow(dead_code)]
        pub usage: u16,
        pub out_len: usize,
        pub feat_len: usize,
        pub name: String,
    }

    pub fn list(vids: &[u16]) -> Vec<Dev> {
        let mut out = Vec::new();
        unsafe {
            let guid = HidD_GetHidGuid();
            let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else { return out };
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
                if SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), size, None, None).is_err() {
                    continue;
                }
                let p = (*detail).DevicePath.as_ptr();
                let mut len = 0;
                while *p.add(len) != 0 {
                    len += 1;
                }
                let path = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                // Sans droit d'accès : suffit pour lire les attributs, même d'une souris.
                let Some(h) = open(&path, 0) else { continue };
                let mut attrs = HIDD_ATTRIBUTES { Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
                if !HidD_GetAttributes(h, &mut attrs) || !vids.contains(&attrs.VendorID) {
                    let _ = CloseHandle(h);
                    continue;
                }
                let mut pre = PHIDP_PREPARSED_DATA::default();
                let mut caps = HIDP_CAPS::default();
                if HidD_GetPreparsedData(h, &mut pre) {
                    let _ = HidP_GetCaps(pre, &mut caps);
                    let _ = HidD_FreePreparsedData(pre);
                }
                let mut name = [0u16; 128];
                let _ = HidD_GetProductString(h, name.as_mut_ptr() as *mut _, (name.len() * 2) as u32);
                let n = name.iter().position(|&c| c == 0).unwrap_or(0);
                let _ = CloseHandle(h);
                out.push(Dev {
                    path,
                    vid: attrs.VendorID,
                    pid: attrs.ProductID,
                    usage_page: caps.UsagePage,
                    usage: caps.Usage,
                    out_len: caps.OutputReportByteLength as usize,
                    feat_len: caps.FeatureReportByteLength as usize,
                    name: String::from_utf16_lossy(&name[..n]).trim().to_string(),
                });
            }
            let _ = SetupDiDestroyDeviceInfoList(set);
        }
        out
    }

    pub fn open(path: &str, access: u32) -> Option<HANDLE> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            CreateFileW(PCWSTR(wide.as_ptr()), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()
        }
    }
}

// ---------------------------------------------------------------- Logitech HID++ 2.0

#[cfg(windows)]
mod logi {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};

    const SW_ID: u8 = 0x0B; // identifiant de Sola OS dans les messages (n'importe quelle valeur 1..15)

    struct Link {
        h: HANDLE,
        ev: HANDLE,
    }

    impl Drop for Link {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.ev);
                let _ = CloseHandle(self.h);
            }
        }
    }

    impl Link {
        /// Envoie un message long (0x11, 20 octets) et attend la réponse qui lui correspond.
        fn call(&self, dev: u8, feature: u8, func: u8, params: &[u8]) -> Option<[u8; 20]> {
            let mut req = [0u8; 20];
            req[0] = 0x11;
            req[1] = dev;
            req[2] = feature;
            req[3] = (func << 4) | SW_ID;
            req[4..4 + params.len().min(16)].copy_from_slice(&params[..params.len().min(16)]);
            unsafe {
                let mut ov = OVERLAPPED { hEvent: self.ev, ..Default::default() };
                let _ = WriteFile(self.h, Some(&req), None, Some(&mut ov));
                if WaitForSingleObject(self.ev, 500) != WAIT_OBJECT_0 {
                    let _ = CancelIo(self.h);
                    return None;
                }
                let mut n = 0u32;
                GetOverlappedResult(self.h, &ov, &mut n, false).ok()?;
                // Plusieurs messages peuvent arriver (notifications) : on garde celui qui répond.
                for _ in 0..12 {
                    let mut buf = [0u8; 20];
                    let mut ov = OVERLAPPED { hEvent: self.ev, ..Default::default() };
                    let _ = ReadFile(self.h, Some(&mut buf), None, Some(&mut ov));
                    if WaitForSingleObject(self.ev, 600) != WAIT_OBJECT_0 {
                        let _ = CancelIo(self.h);
                        return None;
                    }
                    let mut n = 0u32;
                    if GetOverlappedResult(self.h, &ov, &mut n, false).is_err() {
                        return None;
                    }
                    #[cfg(test)]
                    println!("      reçu {:02x?}", &buf[..10]);
                    if buf[0] == 0x11 && buf[1] == dev && buf[2] == 0xFF {
                        return None; // erreur HID++ (fonction absente…)
                    }
                    if buf[0] == 0x11 && buf[1] == dev && buf[2] == feature && buf[3] == req[3] {
                        return Some(buf);
                    }
                }
                None
            }
        }

        /// Index d'une fonction (0 = absente), via la fonction racine.
        fn feature(&self, dev: u8, id: u16) -> u8 {
            self.call(dev, 0, 0, &id.to_be_bytes()).map(|r| r[4]).unwrap_or(0)
        }
    }

    /// Tension (mV) → pourcentage, courbe typique d'une batterie lithium d'accessoire.
    fn percent_from_mv(mv: u16) -> u8 {
        const CURVE: [(u16, u8); 11] = [
            (4150, 100), (4040, 90), (3960, 80), (3890, 70), (3830, 60), (3790, 50), (3760, 40), (3730, 30), (3690, 20), (3620, 10), (3500, 0),
        ];
        if mv >= CURVE[0].0 {
            return 100;
        }
        for w in CURVE.windows(2) {
            let ((v1, p1), (v2, p2)) = (w[0], w[1]);
            if mv >= v2 {
                let k = (mv - v2) as f32 / (v1 - v2) as f32;
                return (p2 as f32 + k * (p1 - p2) as f32).round() as u8;
            }
        }
        0
    }

    #[cfg(test)]
    pub fn trace(path: &str) {
        let Some(h) = super::hid::open(path, GENERIC_READ.0 | GENERIC_WRITE.0) else { println!("ouverture impossible"); return };
        let ev = unsafe { CreateEventW(None, true, false, PCWSTR::null()).unwrap() };
        let link = Link { h, ev };
        for dev in [0xFFu8, 1] {
            println!("ping {dev:02x}: {:?}", link.call(dev, 0, 1, &[0, 0, 0x5A]).map(|r| r[4..8].to_vec()));
            for id in [0x0005u16, 0x1004, 0x1000, 0x1F20] {
                let i = link.feature(dev, id);
                println!("  fonction {id:04x} -> index {i}");
                if i != 0 {
                    for f in 0..2 {
                        println!("    appel {f}: {:?}", link.call(dev, i, f, &[]).map(|r| r[4..10].to_vec()));
                    }
                }
            }
        }
    }

    /// Niveau (et en charge ?) d'un appareil HID++ : index 0xFF (casque, dongle direct) ou 1..6 (récepteur).
    pub fn battery(path: &str) -> Option<(u8, bool)> {
        let h = super::hid::open(path, GENERIC_READ.0 | GENERIC_WRITE.0)?;
        let ev = unsafe { CreateEventW(None, true, false, PCWSTR::null()).ok()? };
        let link = Link { h, ev };
        for dev in [0xFFu8, 1, 2, 3] {
            let unified = link.feature(dev, 0x1004);
            if unified != 0 {
                if let Some(r) = link.call(dev, unified, 1, &[]) {
                    // r[4] = pourcentage, r[6] = état de charge (1 = en charge, 2 = presque, 3 = plein…)
                    if r[4] <= 100 {
                        return Some((r[4], matches!(r[6], 1 | 2)));
                    }
                }
            }
            let level = link.feature(dev, 0x1000);
            if level != 0 {
                if let Some(r) = link.call(dev, level, 0, &[]) {
                    if r[4] > 0 && r[4] <= 100 {
                        return Some((r[4], r[6] == 1 || r[6] == 2));
                    }
                }
            }
            let adc = link.feature(dev, 0x1F20);
            if adc != 0 {
                if let Some(r) = link.call(dev, adc, 0, &[]) {
                    let mv = u16::from_be_bytes([r[4], r[5]]);
                    if mv > 2500 {
                        return Some((percent_from_mv(mv), r[6] & 0x03 != 0));
                    }
                }
            }
        }
        None
    }
}

// ---------------------------------------------------------------- Razer

#[cfg(windows)]
mod razer {
    use windows::Win32::Devices::HumanInterfaceDevice::{HidD_GetFeature, HidD_SetFeature};
    use windows::Win32::Foundation::CloseHandle;

    fn request(transaction: u8, class: u8, id: u8, size: u8) -> [u8; 91] {
        let mut r = [0u8; 91];
        // r[0] = numéro de rapport (0) ; puis le paquet Razer de 90 octets.
        r[2] = transaction;
        r[6] = size;
        r[7] = class;
        r[8] = id;
        let mut crc = 0u8;
        for b in &r[3..89] {
            crc ^= b;
        }
        r[89] = crc;
        r
    }

    /// Niveau de batterie (0..100) d'une souris Razer sans fil, sur l'une de ses interfaces.
    pub fn battery(path: &str) -> Option<(u8, bool)> {
        let h = super::hid::open(path, 0)?;
        let read = |class: u8, id: u8| -> Option<[u8; 91]> {
            // Transaction 0x1F (souris récentes), sinon 0xFF (anciennes).
            for tr in [0x1Fu8, 0xFF, 0x3F] {
                let mut req = request(tr, class, id, 2);
                unsafe {
                    if !HidD_SetFeature(h, req.as_mut_ptr() as *mut _, 91) {
                        #[cfg(test)]
                        println!("      razer : envoi refusé ({:?})", windows::core::Error::from_thread());
                        return None;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    let mut resp = [0u8; 91];
                    let mut ok = HidD_GetFeature(h, resp.as_mut_ptr() as *mut _, 91);
                    // 0x01 = occupé : la souris répond un peu plus tard.
                    for _ in 0..4 {
                        if !(ok && resp[1] == 0x01) {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(80));
                        ok = HidD_GetFeature(h, resp.as_mut_ptr() as *mut _, 91);
                    }
                    #[cfg(test)]
                    println!("      razer tr={tr:02x} lu={ok:?} {:02x?}", &resp[..12]);
                    if ok && resp[1] == 0x02 && resp[7] == class && resp[8] == id {
                        return Some(resp);
                    }
                }
            }
            None
        };
        let level = read(0x07, 0x80).map(|r| ((r[10] as u32 * 100 + 127) / 255) as u8);
        let charging = read(0x07, 0x84).is_some_and(|r| r[10] == 1);
        unsafe {
            let _ = CloseHandle(h);
        }
        level.map(|l| (l, charging))
    }
}

/// Batteries des accessoires à dongle USB branchés (Logitech, Razer).
#[cfg(windows)]
pub fn read_all() -> Vec<Battery> {
    let mut out: Vec<Battery> = Vec::new();
    let devs = hid::list(&[0x046D, 0x1532]);
    // Logitech : l'interface HID++ « longue » (page 0xFF00 ou 0xFF43, rapports de 20 octets).
    for d in devs.iter().filter(|d| d.vid == 0x046D && (d.usage_page == 0xFF00 || d.usage_page == 0xFF43) && d.out_len == 20) {
        let id = format!("usb:{:04x}:{:04x}", d.vid, d.pid);
        if out.iter().any(|b| b.id == id) {
            continue;
        }
        if let Some((level, _charging)) = logi::battery(&d.path) {
            let name = if d.name.is_empty() { "Accessoire Logitech".to_string() } else { d.name.replace("Gaming ", "") };
            let kind = if name.to_lowercase().contains("headset") || name.to_lowercase().contains("casque") { "headset" } else { "mouse" };
            out.push(Battery { id, name, level, kind: kind.into() });
        }
    }
    // Razer : on essaie chaque interface jusqu'à ce que l'une réponde.
    for d in devs.iter().filter(|d| d.vid == 0x1532 && d.feat_len >= 91) {
        let id = format!("usb:{:04x}:{:04x}", d.vid, d.pid);
        if out.iter().any(|b| b.id == id) {
            continue;
        }
        if let Some((level, _charging)) = razer::battery(&d.path) {
            let name = if d.name.is_empty() { "Souris Razer".to_string() } else { d.name.clone() };
            out.push(Battery { id, name, level, kind: "mouse".into() });
        }
    }
    out
}

#[cfg(not(windows))]
pub fn read_all() -> Vec<Battery> {
    Vec::new()
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    #[ignore]
    fn lit_les_batteries_usb() {
        for d in super::hid::list(&[0x046D, 0x1532]) {
            println!("{:04x}:{:04x} page={:04x} usage={:04x} out={} feat={} « {} »", d.vid, d.pid, d.usage_page, d.usage, d.out_len, d.feat_len, d.name);
        }
        for d in super::hid::list(&[0x046D]).iter().filter(|d| d.out_len == 20) {
            println!("--- trace {}", d.name);
            super::logi::trace(&d.path);
        }
        for d in super::hid::list(&[0x1532]).iter().filter(|d| d.feat_len >= 91) {
            println!("--- razer {}", d.name);
            println!("{:?}", super::razer::battery(&d.path));
        }
        for b in super::read_all() {
            println!("=> {} : {} % ({})", b.name, b.level, b.kind);
        }
    }
}
