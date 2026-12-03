//! Centre de contrôle détaillé : réseaux Wi-Fi à proximité (et connexion), éclairage nocturne.
//! Les appareils Bluetooth jumelés sont dans `devices::paired`.

use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WifiNetwork {
    pub ssid: String,
    /// 0 à 4.
    pub bars: u8,
    pub secured: bool,
    pub connected: bool,
}

// ---------------------------------------------------------------- Wi-Fi

#[cfg(windows)]
mod wifi {
    use super::WifiNetwork;
    use windows::core::HSTRING;
    use windows::Devices::WiFi::{WiFiAccessStatus, WiFiAdapter, WiFiAvailableNetwork, WiFiConnectionStatus, WiFiReconnectionKind};
    use windows::Networking::Connectivity::NetworkAuthenticationType;
    use windows::Security::Credentials::PasswordCredential;

    fn adapter() -> Result<WiFiAdapter, String> {
        crate::services::winrt::com_init();
        let run = || -> windows::core::Result<Result<WiFiAdapter, String>> {
            if WiFiAdapter::RequestAccessAsync()?.join()? != WiFiAccessStatus::Allowed {
                return Ok(Err("Windows refuse l'accès au Wi-Fi (Paramètres › Confidentialité › Localisation)".into()));
            }
            let list = WiFiAdapter::FindAllAdaptersAsync()?.join()?;
            Ok(if list.Size()? > 0 { Ok(list.GetAt(0)?) } else { Err("aucune carte Wi-Fi".into()) })
        };
        run().map_err(|e| e.message().to_string())?
    }

    fn connected_ssid(a: &WiFiAdapter) -> String {
        (|| -> windows::core::Result<String> {
            let p = a.NetworkAdapter()?.GetConnectedProfileAsync()?.join()?;
            Ok(p.WlanConnectionProfileDetails()?.GetConnectedSsid()?.to_string())
        })()
        .unwrap_or_default()
    }

    fn secured(n: &WiFiAvailableNetwork) -> bool {
        n.SecuritySettings()
            .and_then(|s| s.NetworkAuthenticationType())
            .map(|t| t != NetworkAuthenticationType::Open80211 && t != NetworkAuthenticationType::None)
            .unwrap_or(true)
    }

    /// Lance une recherche (2 à 4 s) puis renvoie les réseaux, le réseau connecté en premier.
    pub fn list(scan: bool) -> Result<Vec<WifiNetwork>, String> {
        let a = adapter()?;
        if scan {
            let _ = a.ScanAsync().and_then(|op| op.join());
        }
        let current = connected_ssid(&a);
        let report = a.NetworkReport().map_err(|e| e.message().to_string())?;
        let mut out: Vec<WifiNetwork> = Vec::new();
        for n in report.AvailableNetworks().map_err(|e| e.message().to_string())? {
            let ssid = n.Ssid().map(|s| s.to_string()).unwrap_or_default();
            if ssid.trim().is_empty() {
                continue; // réseau masqué
            }
            let bars = n.SignalBars().unwrap_or(0).min(4);
            if let Some(e) = out.iter_mut().find(|e| e.ssid == ssid) {
                e.bars = e.bars.max(bars);
                continue;
            }
            out.push(WifiNetwork { connected: ssid == current, secured: secured(&n), ssid, bars });
        }
        out.sort_by(|x, y| y.connected.cmp(&x.connected).then(y.bars.cmp(&x.bars)).then(x.ssid.to_lowercase().cmp(&y.ssid.to_lowercase())));
        out.truncate(24);
        Ok(out)
    }

    /// "ok" une fois connecté, "password" s'il faut (re)demander le mot de passe.
    pub fn connect(ssid: &str, password: Option<String>) -> Result<String, String> {
        let a = adapter()?;
        let report = a.NetworkReport().map_err(|e| e.message().to_string())?;
        let net = report
            .AvailableNetworks()
            .map_err(|e| e.message().to_string())?
            .into_iter()
            .filter(|n| n.Ssid().map(|s| s.to_string() == ssid).unwrap_or(false))
            .max_by_key(|n| n.SignalBars().unwrap_or(0))
            .ok_or_else(|| "réseau introuvable".to_string())?;
        let is_secured = secured(&net);
        let run = || -> windows::core::Result<WiFiConnectionStatus> {
            let op = match &password {
                Some(p) => {
                    let cred = PasswordCredential::new()?;
                    cred.SetPassword(&HSTRING::from(p.as_str()))?;
                    a.ConnectWithPasswordCredentialAsync(&net, WiFiReconnectionKind::Automatic, &cred)?
                }
                None => a.ConnectAsync(&net, WiFiReconnectionKind::Automatic)?,
            };
            op.join()?.ConnectionStatus()
        };
        let st = run().map_err(|e| e.message().to_string())?;
        crate::services::status::refresh_now();
        if st == WiFiConnectionStatus::Success {
            return Ok("ok".into());
        }
        if is_secured && (password.is_none() || st == WiFiConnectionStatus::InvalidCredential) {
            return Ok("password".into());
        }
        Err(match st {
            WiFiConnectionStatus::Timeout => "le réseau ne répond pas".into(),
            WiFiConnectionStatus::NetworkNotAvailable => "réseau hors de portée".into(),
            WiFiConnectionStatus::AccessRevoked => "accès refusé par Windows".into(),
            _ => "connexion impossible".into(),
        })
    }

    pub fn disconnect() -> Result<(), String> {
        adapter()?.Disconnect().map_err(|e| e.message().to_string())?;
        crate::services::status::refresh_now();
        Ok(())
    }
}

#[cfg(windows)]
pub use wifi::{connect as wifi_connect, disconnect as wifi_disconnect, list as wifi_list};

#[cfg(not(windows))]
pub fn wifi_list(_: bool) -> Result<Vec<WifiNetwork>, String> {
    Err("Windows uniquement".into())
}
#[cfg(not(windows))]
pub fn wifi_connect(_: &str, _: Option<String>) -> Result<String, String> {
    Err("Windows uniquement".into())
}
#[cfg(not(windows))]
pub fn wifi_disconnect() -> Result<(), String> {
    Err("Windows uniquement".into())
}

// ---------------------------------------------------------------- éclairage nocturne
//
// Windows n'a pas d'API publique : l'état est une petite valeur binaire du registre (CloudStore),
// relue en direct par Windows. Disposition observée :
//   [0..2] = 43 42, [8..10] = 2A 06, [10..15] = horodatage (secondes Unix, varint sur 5 octets),
//   [15] = 2A, [18] = 13 (éteint) ou 15 (allumé), [19..23] = 43 42 01 00,
//   puis, seulement quand c'est allumé, 10 00 en [23..25].
// On n'écrit QUE si la valeur a exactement cette forme ; sinon l'appelant ouvre les Paramètres.

#[cfg(windows)]
const NIGHT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

#[cfg(windows)]
fn night_blob() -> Option<Vec<u8>> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let v = RegKey::predef(HKEY_CURRENT_USER).open_subkey(NIGHT_KEY).ok()?.get_raw_value("Data").ok()?;
    Some(v.bytes)
}

fn night_layout_ok(d: &[u8]) -> bool {
    d.len() >= 30 && d[0..2] == [0x43, 0x42] && d[8..10] == [0x2A, 0x06] && d[15] == 0x2A && d[19..23] == [0x43, 0x42, 0x01, 0x00]
        && (d[18] == 0x13 && d[23] != 0x10 || d[18] == 0x15 && d[23..25] == [0x10, 0x00])
}

/// `None` = état illisible (ex. pas d'écran compatible).
#[cfg(windows)]
pub fn night_light() -> Option<bool> {
    let d = night_blob()?;
    night_layout_ok(&d).then(|| d[18] == 0x15)
}
#[cfg(not(windows))]
pub fn night_light() -> Option<bool> {
    None
}

/// Nouvelle valeur (pure, testable) : `None` si la disposition n'est pas celle attendue.
fn night_toggled(d: &[u8], on: bool, unix_secs: u64) -> Option<Vec<u8>> {
    if !night_layout_ok(d) {
        return None;
    }
    let mut v = d.to_vec();
    let is_on = v[18] == 0x15;
    if on && !is_on {
        v.splice(23..23, [0x10, 0x00]);
        v[18] = 0x15;
    } else if !on && is_on {
        v.drain(23..25);
        v[18] = 0x13;
    }
    // Horodatage plus récent : sinon Windows ignore le changement.
    let mut t = unix_secs;
    let mut bytes = Vec::new();
    loop {
        let b = (t & 0x7F) as u8;
        t >>= 7;
        if t == 0 {
            bytes.push(b);
            break;
        }
        bytes.push(b | 0x80);
    }
    if bytes.len() != 5 {
        return None;
    }
    v[10..15].copy_from_slice(&bytes);
    Some(v)
}

#[cfg(windows)]
pub fn set_night_light(on: bool) -> Result<(), String> {
    use winreg::{enums::HKEY_CURRENT_USER, enums::KEY_SET_VALUE, enums::RegType, RegKey, RegValue};
    let d = night_blob().ok_or("éclairage nocturne indisponible")?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let v = night_toggled(&d, on, now).ok_or("format inattendu")?;
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(NIGHT_KEY, KEY_SET_VALUE).map_err(|e| e.to_string())?;
    key.set_raw_value("Data", &RegValue { bytes: v, vtype: RegType::REG_BINARY }).map_err(|e| e.to_string())
}
#[cfg(not(windows))]
pub fn set_night_light(_: bool) -> Result<(), String> {
    Err("Windows uniquement".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Valeur réelle relevée sur un PC (éclairage éteint).
    const OFF: [u8; 41] = [
        0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0xDE, 0xC4, 0xBD, 0xD8, 0x06, 0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00,
        0xD0, 0x0A, 0x02, 0xC6, 0x14, 0x9D, 0xE4, 0xE4, 0xC0, 0x9C, 0xBE, 0xE0, 0xEE, 0x01, 0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn night_light_round_trip() {
        let on = night_toggled(&OFF, true, 1_796_170_400).unwrap();
        assert_eq!(on.len(), 43);
        assert_eq!(on[18], 0x15);
        assert_eq!(on[23..27], [0x10, 0x00, 0xD0, 0x0A]);
        let off = night_toggled(&on, false, 1_796_170_334).unwrap();
        assert_eq!(off, OFF.to_vec()); // même horodatage d'origine : identique à l'octet près
        assert!(night_toggled(&OFF[..20], true, 0).is_none());
    }
}
