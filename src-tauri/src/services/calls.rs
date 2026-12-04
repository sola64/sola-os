//! Appels dans l'Island (Discord, Teams, Zoom, WhatsApp…) : détectés quand l'appli utilise le micro.
//! L'Island affiche l'appli et la durée ; clic sur le micro = couper / rétablir le micro du PC
//! (pour toutes les applis) ; clic ailleurs = ramener l'appli devant.
//! Raccrocher n'est pas possible : Windows ne permet pas de piloter l'appel d'une autre appli.

use std::sync::Mutex;

/// Applis d'appel reconnues : (nom affiché par le service Appareils, exe pour la ramener devant).
const CALL_APPS: [(&str, &str); 8] = [
    ("Discord", "discord.exe"),
    ("Teams", "ms-teams.exe"),
    ("Zoom", "zoom.exe"),
    ("Skype", "skype.exe"),
    ("WhatsApp", "whatsapp.exe"),
    ("Telegram", "telegram.exe"),
    ("Slack", "slack.exe"),
    ("Messenger", "messenger.exe"),
];

/// Appel en cours : (appli, début en ms).
static CURRENT: Mutex<Option<(String, f64)>> = Mutex::new(None);

/// « Discord », « Ms-teams », « Zoom Workplace »… → l'appli d'appel reconnue.
fn call_app(name: &str) -> Option<&'static (&'static str, &'static str)> {
    let n = name.to_lowercase();
    CALL_APPS.iter().find(|(a, _)| n.contains(&a.to_lowercase()))
}

pub fn is_call_app(name: &str) -> bool {
    call_app(name).is_some()
}

/// Appelé à chaque relevé du micro (toutes les 2 s) avec les applis qui l'utilisent.
pub fn update(mic_users: &[String]) {
    let app = crate::modules::screens::app();
    let caller = mic_users.iter().find_map(|u| call_app(u));
    let mut cur = CURRENT.lock().unwrap();
    match (caller, cur.as_ref()) {
        (Some((name, exe)), None) => {
            let start = super::music::now_ms();
            *cur = Some((name.to_string(), start));
            crate::modules::island::push_activity(
                app,
                crate::modules::island::Activity {
                    id: "call".into(),
                    kind: "call".into(),
                    title: name.to_string(),
                    subtitle: "En appel".into(),
                    hint: None,
                    icon: "phone".into(),
                    accent: Some("#30d158".into()),
                    progress: None,
                    ends_at: None,
                    duration_ms: Some(0),
                    image: None,
                    started_at: Some(start),
                    target: Some(format!("exe:{exe}")),
                },
            );
        }
        (None, Some(_)) => {
            *cur = None;
            crate::modules::island::end_activity(app, "call");
        }
        _ => {}
    }
}

/// Ouvre la cible d'une activité : « app:<id> » (appli du menu Démarrer) ou « exe:<nom> » (sa fenêtre).
pub fn open_target(target: &str) {
    if let Some(id) = target.strip_prefix("app:") {
        let _ = super::search_index::launch_app(id);
    } else if let Some(exe) = target.strip_prefix("exe:") {
        let app = crate::modules::screens::app();
        use tauri::Manager;
        let list = app.state::<super::windows::WindowsService>().list.lock().unwrap().clone();
        let exe = exe.to_lowercase();
        if let Some(w) = list.iter().find(|w| w.exe.to_lowercase().ends_with(&exe)) {
            super::windows::activate(&w.hwnd);
        }
    }
}

/// Coupe / rétablit le micro par défaut du PC. Renvoie le nouvel état (true = coupé).
#[cfg(windows)]
pub fn toggle_mic() -> Option<bool> {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eCapture, eCommunications, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    super::winrt::com_init();
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eCapture, eCommunications).ok()?;
        let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        let muted = !vol.GetMute().ok()?.as_bool();
        vol.SetMute(muted, std::ptr::null()).ok()?;
        Some(muted)
    }
}
#[cfg(not(windows))]
pub fn toggle_mic() -> Option<bool> {
    None
}
