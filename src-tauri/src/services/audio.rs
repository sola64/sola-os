//! Visualiseur audio réel — portage d'AudioVisualizer.cs.
//!
//! Écoute ce qui sort des haut-parleurs (capture « loopback » de Windows : rien n'est enregistré
//! ni envoyé) et le découpe en 24 bandes de fréquences (FFT 2048 points, fenêtre de Hann).
//! Gain automatique : les barres utilisent toute leur hauteur, quel que soit le volume.
//! Ne tourne que quand le front le demande (musique en lecture et Island visible) : 0 % CPU sinon.
//! Émet `sola://spectrum` (24 valeurs 0..255) ~30 fois par seconde.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const EVENT: &str = "sola://spectrum";
pub const BANDS: usize = 24;
const N: usize = 2048;

#[derive(Default)]
pub struct AudioService {
    active: AtomicBool,
    wake: Mutex<Option<Sender<()>>>,
    /// Fenêtres qui veulent le spectre (une Island par écran) : actif tant qu'il en reste une.
    wanted: Mutex<std::collections::HashSet<String>>,
}

pub fn set_active(app: &AppHandle, who: &str, on: bool) {
    let svc = app.state::<AudioService>();
    let on = {
        let mut w = svc.wanted.lock().unwrap();
        if on { w.insert(who.to_string()); } else { w.remove(who); }
        !w.is_empty()
    };
    let was = svc.active.swap(on, Ordering::SeqCst);
    if on && !was {
        if let Some(tx) = svc.wake.lock().unwrap().as_ref() {
            let _ = tx.send(());
        }
    }
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    *app.state::<AudioService>().wake.lock().unwrap() = Some(tx);
    let app = app.clone();
    std::thread::spawn(move || run(app, rx));
}

// ---------------------------------------------------------------- FFT

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}

/// Limites des bandes (en cases FFT) : échelle log de 45 Hz à 14 kHz, chaque bande ayant
/// au moins une case à elle (sinon les basses se partagent la même case et se ressemblent).
fn band_edges(rate: f32) -> Vec<usize> {
    let (lo, hi) = (45.0f32, 14_000.0f32);
    let mut edges = Vec::with_capacity(BANDS + 1);
    let mut prev = 0usize;
    for b in 0..=BANDS {
        let f = lo * (hi / lo).powf(b as f32 / BANDS as f32);
        let k = ((f * N as f32 / rate) as usize).max(prev + 1).min(N / 2);
        edges.push(k);
        prev = k;
    }
    edges
}

/// Échantillons (mono) → 24 niveaux en dB.
fn spectrum_db(samples: &[f32], edges: &[usize], hann: &[f32]) -> [f32; BANDS] {
    let mut re: Vec<f32> = samples.iter().zip(hann).map(|(s, w)| s * w).collect();
    let mut im = vec![0.0f32; N];
    fft(&mut re, &mut im);
    let mut out = [0.0f32; BANDS];
    for (b, slot) in out.iter_mut().enumerate() {
        let (k0, k1) = (edges[b], edges[b + 1].max(edges[b] + 1));
        let mut peak = 0.0f32;
        for k in k0..k1.min(N / 2) {
            peak = peak.max((re[k] * re[k] + im[k] * im[k]).sqrt());
        }
        // Léger relèvement des aigus (naturellement plus faibles) pour un spectre équilibré.
        let tilt = 1.0 + b as f32 * 0.12;
        *slot = 20.0 * (peak * tilt * 4.0 / N as f32 + 1e-9).log10();
    }
    out
}

// ---------------------------------------------------------------- capture

#[cfg(windows)]
fn run(app: AppHandle, rx: Receiver<()>) {
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

    super::winrt::com_init();
    let hann: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).collect();

    loop {
        // Attend qu'on ait besoin du visualiseur.
        while !app.state::<AudioService>().active.load(Ordering::SeqCst) {
            if rx.recv().is_err() {
                return;
            }
        }
        let session = unsafe {
            (|| -> windows::core::Result<(IAudioClient, IAudioCaptureClient, u32, u16, bool)> {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
                let fmt: *mut WAVEFORMATEX = client.GetMixFormat()?;
                let f = *fmt;
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt, None)?;
                CoTaskMemFree(Some(fmt as *const _));
                let capture: IAudioCaptureClient = client.GetService()?;
                client.Start()?;
                // 32 bits = flottant (format de mixage habituel) ; 16 bits = entier.
                Ok((client, capture, f.nSamplesPerSec, f.nChannels, f.wBitsPerSample == 32))
            })()
        };
        let Ok((client, capture, rate, channels, is_float)) = session else {
            crate::config::log("visualiseur : capture audio indisponible");
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };

        let mut ring = vec![0.0f32; N];
        let mut pos = 0usize;
        let mut smooth = [0.0f32; BANDS];
        let edges = band_edges(rate as f32);
        // Gain automatique : plafond qui suit le niveau le plus fort, et redescend lentement.
        let mut ceiling = -30.0f32;
        let mut last_emit = Instant::now();
        let ch = channels.max(1) as usize;

        while app.state::<AudioService>().active.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
            unsafe {
                loop {
                    let Ok(packet) = capture.GetNextPacketSize() else { break };
                    if packet == 0 {
                        break;
                    }
                    let mut data: *mut u8 = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    if capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).is_err() {
                        break;
                    }
                    let silent = flags & 0x2 != 0; // AUDCLNT_BUFFERFLAGS_SILENT
                    for i in 0..frames as usize {
                        let mut m = 0.0f32;
                        if !silent && !data.is_null() {
                            for c in 0..ch {
                                m += if is_float {
                                    *(data as *const f32).add(i * ch + c)
                                } else {
                                    *(data as *const i16).add(i * ch + c) as f32 / 32768.0
                                };
                            }
                        }
                        ring[pos] = m / ch as f32;
                        pos = (pos + 1) % N;
                    }
                    let _ = capture.ReleaseBuffer(frames);
                }
            }
            if last_emit.elapsed() >= Duration::from_millis(33) {
                last_emit = Instant::now();
                let ordered: Vec<f32> = ring[pos..].iter().chain(&ring[..pos]).copied().collect();
                let db = spectrum_db(&ordered, &edges, &hann);
                let loudest = db.iter().copied().fold(f32::MIN, f32::max);
                ceiling = if loudest > ceiling { loudest } else { (ceiling - 0.25).max(loudest).max(-70.0) };
                // Plage affichée : 42 dB sous le plafond (le silence reste à zéro).
                let bands = db.map(|d| if loudest < -85.0 { 0.0 } else { ((d - (ceiling - 42.0)) / 42.0).clamp(0.0, 1.0) });
                for (s, b) in smooth.iter_mut().zip(bands) {
                    // Monte vite, retombe en douceur (comme un vrai VU-mètre).
                    *s = if b > *s { *s * 0.35 + b * 0.65 } else { *s * 0.82 + b * 0.18 };
                }
                let out: Vec<u8> = smooth.iter().map(|v| (v * 255.0) as u8).collect();
                let _ = app.emit(EVENT, out);
            }
        }
        unsafe {
            let _ = client.Stop();
        }
        let _ = app.emit(EVENT, vec![0u8; BANDS]);
    }
}

#[cfg(not(windows))]
fn run(_: AppHandle, _: Receiver<()>) {}
