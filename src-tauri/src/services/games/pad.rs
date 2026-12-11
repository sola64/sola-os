//! Manette (Xbox, ou toute manette que Steam présente comme une manette Xbox) :
//! maintenir « Affichage » + « Menu » ouvre le Sola Launcher, où qu'on soit.
//! Dans la fenêtre, la navigation à la manette est faite par la page (API Gamepad).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::AppHandle;

static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn start(app: AppHandle) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let mut connected = [false; 4];
        let mut last_probe = Instant::now() - Duration::from_secs(10);
        let mut held: Option<Instant> = None;
        let mut fired = false;
        while RUNNING.load(Ordering::SeqCst) {
            let enabled = super::tracker::options(&app)["pad"].as_bool().unwrap_or(true);
            // Une manette débranchée rend XInput lent : on ne la recherche que toutes les 3 s.
            let probe = last_probe.elapsed() > Duration::from_secs(3);
            if probe {
                last_probe = Instant::now();
            }
            let mut combo = false;
            let mut any = false;
            #[cfg(windows)]
            for i in 0..4u32 {
                if !(connected[i as usize] || probe) {
                    continue;
                }
                use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_START, XINPUT_STATE};
                let mut st = XINPUT_STATE::default();
                let ok = unsafe { XInputGetState(i, &mut st) } == 0;
                connected[i as usize] = ok;
                if ok {
                    any = true;
                    let b = st.Gamepad.wButtons;
                    if b.contains(XINPUT_GAMEPAD_BACK) && b.contains(XINPUT_GAMEPAD_START) {
                        combo = true;
                    }
                }
            }
            if enabled && combo {
                let t = *held.get_or_insert_with(Instant::now);
                if !fired && t.elapsed() > Duration::from_millis(500) {
                    fired = true;
                    crate::modules::screens::on_main(&app, crate::modules::games::show);
                }
            } else {
                held = None;
                fired = false;
            }
            std::thread::sleep(Duration::from_millis(if any && enabled { 120 } else { 1000 }));
        }
    });
}

pub fn stop() {
    RUNNING.store(false, Ordering::SeqCst);
}
