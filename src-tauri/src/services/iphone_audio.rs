//! Son de la recopie de l'iPhone. Pendant la recopie, l'iPhone envoie son son en paquets RTP (UDP),
//! chiffrés en AES-128-CBC (clé de la session, IV « eiv » du SETUP, repris à chaque paquet) et
//! compressés en AAC-ELD, un format que ni WebView2 ni Windows ne savent lire.
//!
//! Le décodage passe par `sola_aac.dll` : le décodeur AAC de FFmpeg (LGPL), compilé à part par la
//! publication GitHub (scripts/build-aac.sh, source dans vendor/aac). Sans ce fichier, la recopie
//! marche quand même, sans le son.

use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, KeyIvInit};
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Manager};

type CbcDec = cbc::Decryptor<aes::Aes128>;

/// Configuration AAC-ELD de l'iPhone : 44,1 kHz, stéréo, 480 échantillons par trame (comme UxPlay).
const ELD_CONFIG: [u8; 4] = [0xF8, 0xE8, 0x50, 0x00];
const RATE: i32 = 44_100;
/// Trames de 480 échantillons ; marge large au cas où le décodeur en rendrait plusieurs d'un coup.
const MAX_SAMPLES: usize = 480 * 8;

// ---------------------------------------------------------------- sola_aac.dll

type OpenFn = unsafe extern "C" fn(*const u8, i32, i32, i32) -> *mut core::ffi::c_void;
type DecodeFn = unsafe extern "C" fn(*mut core::ffi::c_void, *const u8, i32, *mut f32, i32) -> i32;
type CloseFn = unsafe extern "C" fn(*mut core::ffi::c_void);

struct Lib {
    _lib: libloading::Library,
    open: OpenFn,
    decode: DecodeFn,
    close: CloseFn,
}

static LIB: OnceLock<Option<Lib>> = OnceLock::new();

fn lib(app: &AppHandle) -> Option<&'static Lib> {
    LIB.get_or_init(|| {
        let mut places = Vec::new();
        if let Ok(r) = app.path().resource_dir() {
            places.push(r.join("aac").join("sola_aac.dll"));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(d) = exe.parent() {
                places.push(d.join("aac").join("sola_aac.dll"));
            }
        }
        let path = places.into_iter().find(|p| p.is_file())?;
        unsafe {
            let l = libloading::Library::new(&path).ok()?;
            let open = *l.get::<OpenFn>(b"sola_aac_open\0").ok()?;
            let decode = *l.get::<DecodeFn>(b"sola_aac_decode\0").ok()?;
            let close = *l.get::<CloseFn>(b"sola_aac_close\0").ok()?;
            Some(Lib { _lib: l, open, decode, close })
        }
    })
    .as_ref()
}

/// Décodeur AAC-ELD d'une session (non partagé entre threads).
struct Decoder {
    lib: &'static Lib,
    h: *mut core::ffi::c_void,
    out: Vec<f32>,
}

impl Decoder {
    fn new(app: &AppHandle) -> Option<Self> {
        let lib = lib(app)?;
        let h = unsafe { (lib.open)(ELD_CONFIG.as_ptr(), ELD_CONFIG.len() as i32, RATE, 2) };
        (!h.is_null()).then(|| Decoder { lib, h, out: vec![0.0; MAX_SAMPLES * 2] })
    }

    /// Échantillons stéréo entrelacés.
    fn decode(&mut self, frame: &[u8]) -> &[f32] {
        let n = unsafe { (self.lib.decode)(self.h, frame.as_ptr(), frame.len() as i32, self.out.as_mut_ptr(), MAX_SAMPLES as i32) };
        if n <= 0 {
            return &[];
        }
        &self.out[..n as usize * 2]
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { (self.lib.close)(self.h) };
    }
}

// ---------------------------------------------------------------- réception

/// Reçoit le son tant que `alive` est vrai et l'envoie à la fenêtre (message 5 : [5,0,0,0, f32 LE stéréo…]).
pub fn start(app: AppHandle, data: UdpSocket, ctrl: UdpSocket, key: [u8; 16], iv: [u8; 16], ct: u64, alive: Arc<AtomicBool>) {
    // Paquets de contrôle (synchro, renvois) : on les vide simplement.
    {
        let alive = alive.clone();
        std::thread::spawn(move || {
            let _ = ctrl.set_read_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0u8; 2048];
            while alive.load(Ordering::SeqCst) {
                let _ = ctrl.recv_from(&mut buf);
            }
        });
    }
    std::thread::spawn(move || {
        if ct != 8 {
            crate::config::log(&format!("iPhone : format audio {ct} non géré (seul l'AAC-ELD de la recopie l'est)"));
            return;
        }
        let Some(mut dec) = Decoder::new(&app) else {
            crate::config::log("iPhone : sola_aac.dll absent, recopie sans le son");
            return;
        };
        let _ = data.set_read_timeout(Some(Duration::from_millis(500)));
        let mut buf = [0u8; 4096];
        let mut last: Option<u16> = None;
        let mut msg: Vec<u8> = Vec::with_capacity(4 + MAX_SAMPLES * 8);
        while alive.load(Ordering::SeqCst) {
            let Ok((n, _)) = data.recv_from(&mut buf) else { continue };
            if n <= 16 || buf[1] & 0x7f != 0x60 {
                continue; // trop court (paquet « sans données ») ou pas de l'audio
            }
            // Paquets en retard ou en double : ignorés (pas de tampon de réordonnancement).
            let seq = u16::from_be_bytes([buf[2], buf[3]]);
            if let Some(l) = last {
                let d = seq.wrapping_sub(l);
                if d == 0 || d > 0x8000 {
                    continue;
                }
            }
            last = Some(seq);
            let payload = &mut buf[12..n];
            let enc = payload.len() / 16 * 16;
            if enc > 0 && CbcDec::new(&key.into(), &iv.into()).decrypt_padded_mut::<NoPadding>(&mut payload[..enc]).is_err() {
                continue;
            }
            let pcm = dec.decode(payload);
            if pcm.is_empty() {
                continue;
            }
            msg.clear();
            msg.extend_from_slice(&[5, 0, 0, 0]);
            for s in pcm {
                msg.extend_from_slice(&s.to_le_bytes());
            }
            super::iphone::send_audio(msg.clone());
        }
    });
}
