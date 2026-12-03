//! Service volume : volume principal de Windows (Core Audio).
//!
//! Un thread lit le volume du périphérique de sortie par défaut toutes les 100 ms
//! (un appel COM en mémoire, négligeable). Quand il change, l'Island affiche une activité
//! « volume ». La molette au-dessus de l'Island le règle (commande `volume_step`).
//! Changer de périphérique (casque branché…) n'affiche rien : seul un vrai changement de volume compte.

use serde::Serialize;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

use crate::modules::island;

pub const EVENT: &str = "sola://volume";

#[derive(Serialize, Clone, Copy, Default, PartialEq, Debug)]
pub struct VolumeState {
    pub level: f32,
    pub muted: bool,
}

pub enum Command {
    Step(f32),
    Set(f32),
    ToggleMute,
}

#[derive(Default)]
pub struct VolumeService {
    tx: Mutex<Option<Sender<Command>>>,
    pub state: Mutex<VolumeState>,
}

pub fn send(app: &AppHandle, cmd: Command) {
    if let Some(tx) = app.state::<VolumeService>().tx.lock().unwrap().as_ref() {
        let _ = tx.send(cmd);
    }
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    *app.state::<VolumeService>().tx.lock().unwrap() = Some(tx);
    let app = app.clone();
    std::thread::spawn(move || run(app, rx));
}

fn show(app: &AppHandle, s: VolumeState) {
    // Indicateur façon Mac actif : c'est lui qui s'affiche (pas de doublon dans l'Island).
    if crate::modules::hud::enabled() {
        crate::modules::hud::flash(app);
        return;
    }
    let pct = (s.level * 100.0).round() as i32;
    island::push_activity(
        app,
        island::Activity {
            started_at: None,
            target: None,
            id: "volume".into(),
            kind: "volume".into(),
            title: if s.muted { "Son coupé".into() } else { format!("{pct} %") },
            subtitle: String::new(),
            hint: None,
            icon: if s.muted || pct == 0 { "mute".into() } else { "volume".into() },
            accent: None,
            progress: Some(if s.muted { 0.0 } else { s.level as f64 }),
            ends_at: None,
            duration_ms: None,
            image: None,
        },
    );
}

#[cfg(windows)]
fn run(app: AppHandle, rx: Receiver<Command>) {
    use windows::core::PWSTR;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let enumerator: Option<IMMDeviceEnumerator> =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
    let Some(enumerator) = enumerator else {
        crate::config::log("volume : Core Audio indisponible");
        return;
    };

    let mut endpoint: Option<IAudioEndpointVolume> = None;
    let mut device_id = String::new();
    let mut last: Option<VolumeState> = None;
    let mut last_device_check = Instant::now() - Duration::from_secs(10);

    loop {
        let cmd = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };

        // Toutes les 2 s : le périphérique par défaut a-t-il changé ?
        if endpoint.is_none() || last_device_check.elapsed() > Duration::from_secs(2) {
            last_device_check = Instant::now();
            unsafe {
                if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                    let id = dev
                        .GetId()
                        .map(|p: PWSTR| {
                            let s = p.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(p.0 as *const _));
                            s
                        })
                        .unwrap_or_default();
                    if id != device_id || endpoint.is_none() {
                        device_id = id;
                        endpoint = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
                        last = None; // nouveau périphérique : pas d'affichage
                    }
                } else {
                    endpoint = None;
                }
            }
        }
        let Some(ep) = endpoint.as_ref() else { continue };

        unsafe {
            if let Some(cmd) = cmd {
                let cur = ep.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                match cmd {
                    Command::Step(d) => {
                        let _ = ep.SetMute(false, std::ptr::null());
                        let _ = ep.SetMasterVolumeLevelScalar((cur + d).clamp(0.0, 1.0), std::ptr::null());
                    }
                    Command::Set(v) => {
                        let _ = ep.SetMute(false, std::ptr::null());
                        let _ = ep.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
                    }
                    Command::ToggleMute => {
                        let m = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        let _ = ep.SetMute(!m, std::ptr::null());
                    }
                }
            }

            let (Ok(level), Ok(muted)) = (ep.GetMasterVolumeLevelScalar(), ep.GetMute()) else {
                endpoint = None;
                continue;
            };
            let st = VolumeState { level, muted: muted.as_bool() };
            if let Some(prev) = last {
                if (prev.level - st.level).abs() > 0.004 || prev.muted != st.muted {
                    *app.state::<VolumeService>().state.lock().unwrap() = st;
                    let _ = app.emit(EVENT, st);
                    show(&app, st);
                }
            } else {
                *app.state::<VolumeService>().state.lock().unwrap() = st;
            }
            last = Some(st);
        }
    }
}

#[cfg(not(windows))]
fn run(_: AppHandle, _: Receiver<Command>) {}
