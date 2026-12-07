//! Recopie de l'iPhone : Sola devient un récepteur AirPlay, comme une Apple TV.
//! Sur l'iPhone : Centre de contrôle → Recopie de l'écran → « PC de … ». L'image arrive ici
//! (H.264 chiffré), est déchiffrée puis envoyée telle quelle à la fenêtre « iPhone », qui la décode
//! avec le décodeur vidéo matériel du navigateur (WebCodecs). Pas de son pour l'instant.
//!
//! Protocole repris du récepteur libre UxPlay (GPL v3) : annonce Bonjour (via le DNS-SD intégré à
//! Windows, rien à installer), appairage « legacy » (Ed25519 + X25519), FairPlay v3 (PlayFair, en C
//! dans vendor/playfair) pour obtenir la clé AES, puis flux vidéo AES-CTR.

use std::io::{Cursor, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aes::cipher::{KeyIvInit, StreamCipher};
use ed25519_dalek::{Signer, SigningKey, Verifier, VerifyingKey};
use plist::{Dictionary, Value};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use super::fp_tables;

type Ctr = ctr::Ctr128BE<aes::Aes128>;

extern "C" {
    fn playfair_decrypt(message3: *mut u8, cipher_text: *mut u8, key_out: *mut u8);
}

const MODEL: &str = "AppleTV3,2";
const VERSION: &str = "220.68";
const PI: &str = "2e388006-13ba-4041-9a67-25dd4a43d536";
/// Bits de « features » d'UxPlay : recopie, audio, FairPlay, appairage legacy (bit 27)…
const FEATURES: u64 = 0x5A7F_FEE6;
pub const STATE_EVENT: &str = "iphone://state";

// ---------------------------------------------------------------- état partagé

#[derive(Default)]
struct Shared {
    on: AtomicBool,
    /// Change à chaque arrêt : les fils de l'ancien récepteur s'arrêtent d'eux-mêmes.
    generation: AtomicU64,
    channel: Mutex<Option<Channel<InvokeResponseBody>>>,
    /// Dernière config vidéo et dernière image clé, renvoyées si la fenêtre se recharge.
    last_config: Mutex<Option<Vec<u8>>>,
    last_key: Mutex<Option<Vec<u8>>>,
    /// Connexions à couper pour déconnecter l'iPhone.
    sockets: Mutex<Vec<TcpStream>>,
    client: Mutex<Option<String>>,
    #[cfg(windows)]
    dns: Mutex<Vec<dns::Registration>>,
}

fn shared() -> &'static Shared {
    static S: OnceLock<Shared> = OnceLock::new();
    S.get_or_init(Shared::default)
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    #[serde(default)]
    on: bool,
    #[serde(default)]
    key: String,
    #[serde(default)]
    id: String,
}

struct Identity {
    ed: SigningKey,
    device_id: [u8; 6],
    name: String,
}

fn saved_path(app: &AppHandle) -> std::path::PathBuf {
    crate::config::config_dir(app).join("iphone.json")
}

fn load_saved(app: &AppHandle) -> Saved {
    std::fs::read_to_string(saved_path(app)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn store_saved(app: &AppHandle, s: &Saved) {
    let p = saved_path(app);
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, serde_json::to_string_pretty(s).unwrap_or_default());
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect()
}

/// Clé d'appairage et identifiant gardés d'une fois sur l'autre : l'iPhone reconnaît le PC.
fn identity(app: &AppHandle) -> Identity {
    let mut s = load_saved(app);
    let key: Option<[u8; 32]> = unhex(&s.key).try_into().ok();
    let id: Option<[u8; 6]> = unhex(&s.id).try_into().ok();
    let ed = match key {
        Some(k) => SigningKey::from_bytes(&k),
        None => SigningKey::generate(&mut rand_core::OsRng),
    };
    let device_id = id.unwrap_or_else(|| {
        let mut b = [0u8; 6];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
        b[0] = (b[0] & 0xfe) | 0x02; // adresse « locale », jamais celle d'une vraie carte
        b
    });
    if key.is_none() || id.is_none() {
        s.key = hex(&ed.to_bytes());
        s.id = hex(&device_id);
        store_saved(app, &s);
    }
    Identity { ed, device_id, name: receiver_name() }
}

/// Le nom affiché dans la liste « Recopie de l'écran » de l'iPhone.
fn receiver_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    if user.is_empty() { "PC Sola".to_string() } else { format!("PC de {user}") }
}

fn device_id_str(id: &[u8; 6]) -> String {
    id.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

fn txt_airplay(idn: &Identity) -> Vec<(String, String)> {
    vec![
        ("deviceid".into(), device_id_str(&idn.device_id)),
        ("features".into(), format!("0x{:X},0x{:X}", FEATURES & 0xffff_ffff, FEATURES >> 32)),
        ("flags".into(), "0x4".into()),
        ("model".into(), MODEL.into()),
        ("pk".into(), hex(idn.ed.verifying_key().as_bytes())),
        ("pi".into(), PI.into()),
        ("srcvers".into(), VERSION.into()),
        ("vv".into(), "2".into()),
        ("pw".into(), "false".into()),
    ]
}

fn txt_raop(idn: &Identity) -> Vec<(String, String)> {
    let ft = format!("0x{:X},0x{:X}", FEATURES & 0xffff_ffff, FEATURES >> 32);
    [
        ("ch", "2"),
        ("cn", "0,1,2,3"),
        ("da", "true"),
        ("et", "0,3,5"),
        ("vv", "2"),
        ("ft", ft.as_str()),
        ("am", MODEL),
        ("md", "0,1,2"),
        ("rhd", "5.6.0.0"),
        ("pw", "false"),
        ("sf", "0x4"),
        ("sr", "44100"),
        ("ss", "16"),
        ("sv", "false"),
        ("tp", "UDP"),
        ("txtvers", "1"),
        ("vs", VERSION),
        ("vn", "65537"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .chain([("pk".to_string(), hex(idn.ed.verifying_key().as_bytes()))])
    .collect()
}

/// Enregistrement TXT au format DNS (longueur + « clé=valeur »), renvoyé dans GET /info.
fn txt_bytes(txt: &[(String, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (k, v) in txt {
        let e = format!("{k}={v}");
        out.push(e.len().min(255) as u8);
        out.extend_from_slice(&e.as_bytes()[..e.len().min(255)]);
    }
    out
}

// ---------------------------------------------------------------- marche / arrêt

/// Au lancement de Sola : relance le récepteur s'il était allumé.
pub fn init(app: &AppHandle) {
    if load_saved(app).on {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = start(&app) {
                crate::config::log(&format!("iPhone : récepteur impossible ({e})"));
            }
        });
    }
}

pub fn set(app: &AppHandle, on: bool) -> Result<(), String> {
    let mut s = load_saved(app);
    s.on = on;
    store_saved(app, &s);
    if on {
        start(app)
    } else {
        stop(app);
        Ok(())
    }
}

fn start(app: &AppHandle) -> Result<(), String> {
    let sh = shared();
    if sh.on.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let generation = sh.generation.load(Ordering::SeqCst);
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 7000))
        .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)))
        .map_err(|e| {
            sh.on.store(false, Ordering::SeqCst);
            e.to_string()
        })?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(7000);
    let idn = Arc::new(identity(app));

    #[cfg(windows)]
    {
        let host = format!("{}.local", std::env::var("COMPUTERNAME").unwrap_or_else(|_| "sola".into()));
        let ip = local_ipv4();
        let raop_name = format!("{}@{}", hex(&idn.device_id).to_uppercase(), idn.name);
        let mut regs = sh.dns.lock().unwrap();
        for (inst, txt) in [
            (format!("{}._airplay._tcp.local", idn.name), txt_airplay(&idn)),
            (format!("{raop_name}._raop._tcp.local"), txt_raop(&idn)),
        ] {
            match dns::register(&inst, &host, ip, port, &txt) {
                Ok(r) => regs.push(r),
                Err(e) => crate::config::log(&format!("iPhone : annonce {inst} impossible ({e})")),
            }
        }
    }

    // La fenêtre est prête (cachée) avant la première connexion : aucune image n'est perdue.
    crate::modules::screens::on_main(&app.clone(), move |app| ensure_window(app, false));

    emit_state(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = listener.set_nonblocking(true);
        loop {
            if shared().generation.load(Ordering::SeqCst) != generation {
                break;
            }
            match listener.accept() {
                Ok((stream, peer)) => {
                    let (app, idn) = (app.clone(), idn.clone());
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        if let Ok(c) = stream.try_clone() {
                            shared().sockets.lock().unwrap().push(c);
                        }
                        Conn::new(app, idn, peer, generation).run(stream);
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(150)),
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
    });
    Ok(())
}

fn stop(app: &AppHandle) {
    let sh = shared();
    if !sh.on.swap(false, Ordering::SeqCst) {
        return;
    }
    sh.generation.fetch_add(1, Ordering::SeqCst);
    #[cfg(windows)]
    sh.dns.lock().unwrap().clear();
    disconnect(app);
    emit_state(app);
}

/// Coupe la recopie en cours (bouton rouge de la fenêtre) : l'iPhone affiche « Recopie arrêtée ».
pub fn disconnect(app: &AppHandle) {
    for s in shared().sockets.lock().unwrap().drain(..) {
        let _ = s.shutdown(std::net::Shutdown::Both);
    }
    ended(app);
}

fn ended(app: &AppHandle) {
    let sh = shared();
    *sh.client.lock().unwrap() = None;
    *sh.last_config.lock().unwrap() = None;
    *sh.last_key.lock().unwrap() = None;
    send(vec![2]);
    // La fenêtre se replie en fondu (≈ 260 ms) avant d'être cachée, sauf si une nouvelle recopie a commencé entre-temps.
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(320));
        if shared().last_config.lock().unwrap().is_some() {
            return;
        }
        crate::modules::screens::on_main(&app2.clone(), move |app| {
            if let Some(w) = app.get_webview_window(&label()) {
                let _ = w.hide();
            }
        });
    });
    emit_state(app);
}

#[derive(Serialize, Clone)]
pub struct IphoneState {
    pub on: bool,
    pub client: Option<String>,
    pub name: String,
}

pub fn state() -> IphoneState {
    let sh = shared();
    IphoneState { on: sh.on.load(Ordering::SeqCst), client: sh.client.lock().unwrap().clone(), name: receiver_name() }
}

fn emit_state(app: &AppHandle) {
    let _ = app.emit(STATE_EVENT, state());
}

// ---------------------------------------------------------------- fenêtre

fn label() -> String {
    crate::modules::window_label("iphone")
}

fn ensure_window(app: &AppHandle, show: bool) {
    let win = match app.get_webview_window(&label()) {
        Some(w) => w,
        None => match WebviewWindowBuilder::new(app, label(), WebviewUrl::App("iphone/index.html".into()))
            .additional_browser_args(crate::modules::screens::BROWSER_ARGS)
            .title("Recopie de l'iPhone")
            .inner_size(340.0, 700.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .maximizable(false)
            .visible(false)
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                crate::config::log(&format!("iPhone : fenêtre impossible ({e})"));
                return;
            }
        },
    };
    if show && !win.is_visible().unwrap_or(false) {
        let _ = win.center();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// La fenêtre s'abonne au flux vidéo (messages binaires : 0 = image, 1 = config, 2 = fin).
pub fn attach(channel: Channel<InvokeResponseBody>) {
    let sh = shared();
    let cfg = sh.last_config.lock().unwrap().clone();
    let key = sh.last_key.lock().unwrap().clone();
    for m in [cfg, key].into_iter().flatten() {
        let _ = channel.send(InvokeResponseBody::Raw(m));
    }
    *sh.channel.lock().unwrap() = Some(channel);
}

/// Son décodé (message 5) ou volume (message 6), depuis iphone_audio.rs.
pub fn send_audio(msg: Vec<u8>) {
    send(msg);
}

fn send(msg: Vec<u8>) {
    let ch = shared().channel.lock().unwrap().clone();
    if let Some(ch) = ch {
        let _ = ch.send(InvokeResponseBody::Raw(msg));
    }
}

// ---------------------------------------------------------------- connexion RTSP

struct Conn {
    app: AppHandle,
    idn: Arc<Identity>,
    peer: SocketAddr,
    generation: u64,
    alive: Arc<AtomicBool>,
    ecdh_secret: Option<[u8; 32]>,
    ecdh_ours: [u8; 32],
    ecdh_theirs: [u8; 32],
    ed_theirs: Option<VerifyingKey>,
    keymsg: Option<[u8; 164]>,
    aeskey: Option<[u8; 16]>,
    /// IV du son (AES-CBC), donné au premier SETUP.
    eiv: Option<[u8; 16]>,
    /// Réception du son en cours (coupée au TEARDOWN du son ou en fin de session).
    audio: Option<Arc<AtomicBool>>,
    /// Sockets audio / horloge gardées ouvertes le temps de la session.
    keep: Vec<UdpSocket>,
}

struct Request {
    method: String,
    url: String,
    proto: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

struct Response {
    status: u16,
    reason: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    fn ok() -> Self {
        Response { status: 200, reason: "OK", headers: vec![], body: vec![] }
    }
    fn err(status: u16, reason: &'static str) -> Self {
        Response { status, reason, headers: vec![], body: vec![] }
    }
    fn with(mut self, ctype: &str, body: Vec<u8>) -> Self {
        self.headers.push(("Content-Type".into(), ctype.into()));
        self.body = body;
        self
    }
    fn plist(dict: Dictionary) -> Self {
        let mut out = Vec::new();
        let _ = Value::Dictionary(dict).to_writer_binary(&mut out);
        Response::ok().with("application/x-apple-binary-plist", out)
    }
}

fn read_request(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Option<Request> {
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > 1 << 20 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let url = first.next().unwrap_or("").to_string();
    let proto = first.next().unwrap_or("RTSP/1.0").to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect();
    let len = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("Content-Length"))
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    let start = head_end + 4;
    while buf.len() < start + len {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body = buf[start..start + len].to_vec();
    buf.drain(..start + len);
    Some(Request { method, url, proto, headers, body })
}

fn sha512_16(parts: &[&[u8]]) -> [u8; 16] {
    let mut h = Sha512::new();
    for p in parts {
        h.update(p);
    }
    let d = h.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&d[..16]);
    out
}

fn pv_cipher(secret: &[u8; 32]) -> Ctr {
    let key = sha512_16(&[b"Pair-Verify-AES-Key", secret]);
    let iv = sha512_16(&[b"Pair-Verify-AES-IV", secret]);
    Ctr::new(&key.into(), &iv.into())
}

fn uint(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::Integer(i) => i.as_unsigned().or_else(|| i.as_signed().map(|s| s as u64)),
        _ => None,
    }
}

impl Conn {
    fn new(app: AppHandle, idn: Arc<Identity>, peer: SocketAddr, generation: u64) -> Self {
        Conn {
            app,
            idn,
            peer,
            generation,
            alive: Arc::new(AtomicBool::new(true)),
            ecdh_secret: None,
            ecdh_ours: [0; 32],
            ecdh_theirs: [0; 32],
            ed_theirs: None,
            keymsg: None,
            aeskey: None,
            eiv: None,
            audio: None,
            keep: vec![],
        }
    }

    fn run(mut self, mut stream: TcpStream) {
        let mut buf = Vec::new();
        while shared().generation.load(Ordering::SeqCst) == self.generation {
            let Some(req) = read_request(&mut stream, &mut buf) else { break };
            let mut res = self.handle(&req);
            if let Some(cseq) = req.header("CSeq") {
                res.headers.push(("CSeq".into(), cseq.to_string()));
            }
            res.headers.push(("Server".into(), format!("AirTunes/{VERSION}")));
            let mut out = format!("{} {} {}\r\n", req.proto, res.status, res.reason);
            for (k, v) in &res.headers {
                out.push_str(&format!("{k}: {v}\r\n"));
            }
            out.push_str(&format!("Content-Length: {}\r\n\r\n", res.body.len()));
            let mut bytes = out.into_bytes();
            bytes.extend_from_slice(&res.body);
            if stream.write_all(&bytes).is_err() {
                break;
            }
        }
        let had_session = self.aeskey.is_some();
        self.alive.store(false, Ordering::SeqCst);
        if let Some(a) = self.audio.take() {
            a.store(false, Ordering::SeqCst);
        }
        if had_session {
            ended(&self.app);
        }
    }

    fn handle(&mut self, req: &Request) -> Response {
        match (req.method.as_str(), req.url.as_str()) {
            ("GET", "/info") => self.info(req),
            ("POST", "/pair-setup") => {
                if req.body.len() != 32 {
                    return Response::err(400, "Bad Request");
                }
                Response::ok().with("application/octet-stream", self.idn.ed.verifying_key().as_bytes().to_vec())
            }
            ("POST", "/pair-verify") => self.pair_verify(&req.body),
            ("POST", "/fp-setup") => self.fp_setup(&req.body),
            ("OPTIONS", _) => {
                let mut r = Response::ok();
                r.headers.push(("Public".into(), "SETUP, RECORD, FLUSH, TEARDOWN, OPTIONS, GET_PARAMETER, SET_PARAMETER".into()));
                r
            }
            ("SETUP", _) => self.setup(&req.body),
            ("RECORD", _) => {
                let mut r = Response::ok();
                r.headers.push(("Audio-Latency".into(), "11025".into()));
                r.headers.push(("Audio-Jack-Status".into(), "connected; type=analog".into()));
                r
            }
            ("GET_PARAMETER", _) => {
                if String::from_utf8_lossy(&req.body).contains("volume") {
                    Response::ok().with("text/parameters", b"volume: 0.000000\r\n".to_vec())
                } else {
                    Response::ok()
                }
            }
            ("TEARDOWN", _) => {
                let only_audio = Value::from_reader(Cursor::new(&req.body))
                    .ok()
                    .and_then(|v| v.into_dictionary())
                    .and_then(|d| d.get("streams").and_then(|s| s.as_array()).cloned())
                    .is_some_and(|streams| {
                        !streams.is_empty()
                            && streams.iter().all(|s| uint(s.as_dictionary().and_then(|d| d.get("type"))) == Some(96))
                    });
                if let Some(a) = self.audio.take() {
                    a.store(false, Ordering::SeqCst);
                }
                if !only_audio {
                    self.alive.store(false, Ordering::SeqCst);
                    ended(&self.app);
                }
                Response::ok()
            }
            // Volume de l'iPhone (boutons latéraux) : « volume: -12.5 » en dB, de -30 à 0 (-144 = muet).
            ("SET_PARAMETER", _) => {
                let body = String::from_utf8_lossy(&req.body);
                if let Some(db) = body.lines().find_map(|l| l.strip_prefix("volume:")).and_then(|v| v.trim().parse::<f32>().ok()) {
                    let gain = if db <= -30.0 { 0.0 } else { 10f32.powf(db / 20.0) };
                    let mut m = vec![6, 0, 0, 0];
                    m.extend_from_slice(&gain.to_le_bytes());
                    send(m);
                }
                Response::ok()
            }
            // /feedback (battement de cœur), FLUSH, /audioMode…
            _ => Response::ok(),
        }
    }

    fn info(&self, req: &Request) -> Response {
        let mut d = Dictionary::new();
        if !req.body.is_empty() {
            // Première question : seulement l'enregistrement TXT demandé.
            let q = Value::from_reader(Cursor::new(&req.body))
                .ok()
                .and_then(|v| v.into_dictionary())
                .and_then(|d| d.get("qualifier").and_then(|q| q.as_array()).and_then(|a| a.first()).and_then(|s| s.as_string()).map(String::from));
            match q.as_deref() {
                Some("txtAirPlay") => d.insert("txtAirPlay".into(), Value::Data(txt_bytes(&txt_airplay(&self.idn)))),
                Some("txtRAOP") => d.insert("txtRAOP".into(), Value::Data(txt_bytes(&txt_raop(&self.idn)))),
                _ => None,
            };
            return Response::plist(d);
        }
        let id = device_id_str(&self.idn.device_id);
        d.insert("deviceID".into(), id.clone().into());
        d.insert("macAddress".into(), id.into());
        d.insert("pk".into(), Value::Data(self.idn.ed.verifying_key().as_bytes().to_vec()));
        d.insert("features".into(), Value::Integer(FEATURES.into()));
        d.insert("name".into(), self.idn.name.clone().into());
        d.insert("pi".into(), PI.into());
        d.insert("vv".into(), Value::Integer(2u64.into()));
        d.insert("statusFlags".into(), Value::Integer(68u64.into()));
        d.insert("keepAliveLowPower".into(), true.into());
        d.insert("sourceVersion".into(), VERSION.into());
        d.insert("keepAliveSendStatsAsBody".into(), true.into());
        d.insert("model".into(), MODEL.into());
        d.insert("initialVolume".into(), Value::Real(0.0));
        let lat = |t: u64| {
            let mut x = Dictionary::new();
            x.insert("type".into(), Value::Integer(t.into()));
            x.insert("audioType".into(), "default".into());
            x.insert("inputLatencyMicros".into(), Value::Integer(0u64.into()));
            x.insert("outputLatencyMicros".into(), false.into());
            Value::Dictionary(x)
        };
        d.insert("audioLatencies".into(), Value::Array(vec![lat(100), lat(101)]));
        let fmt = |t: u64| {
            let mut x = Dictionary::new();
            x.insert("type".into(), Value::Integer(t.into()));
            x.insert("audioInputFormats".into(), Value::Integer(0x3fffffcu64.into()));
            x.insert("audioOutputFormats".into(), Value::Integer(0x3fffffcu64.into()));
            Value::Dictionary(x)
        };
        d.insert("audioFormats".into(), Value::Array(vec![fmt(100), fmt(101)]));
        let mut disp = Dictionary::new();
        disp.insert("uuid".into(), "e0ff8a27-6738-3d56-8a16-cc53aacee925".into());
        disp.insert("widthPhysical".into(), Value::Integer(0u64.into()));
        disp.insert("heightPhysical".into(), Value::Integer(0u64.into()));
        for k in ["width", "widthPixels"] {
            disp.insert(k.into(), Value::Integer(1920u64.into()));
        }
        for k in ["height", "heightPixels"] {
            disp.insert(k.into(), Value::Integer(1080u64.into()));
        }
        disp.insert("rotation".into(), false.into());
        disp.insert("refreshRate".into(), Value::Real(1.0 / 60.0));
        disp.insert("maxFPS".into(), Value::Integer(60u64.into()));
        disp.insert("overscanned".into(), false.into());
        disp.insert("features".into(), Value::Integer(14u64.into()));
        d.insert("displays".into(), Value::Array(vec![Value::Dictionary(disp)]));
        Response::plist(d)
    }

    fn pair_verify(&mut self, data: &[u8]) -> Response {
        if data.len() < 4 {
            return Response::err(400, "Bad Request");
        }
        match data[0] {
            1 if data.len() == 4 + 32 + 32 => {
                self.ecdh_theirs.copy_from_slice(&data[4..36]);
                let mut ed = [0u8; 32];
                ed.copy_from_slice(&data[36..68]);
                self.ed_theirs = VerifyingKey::from_bytes(&ed).ok();
                let ours = x25519_dalek::StaticSecret::random_from_rng(rand_core::OsRng);
                self.ecdh_ours = *x25519_dalek::PublicKey::from(&ours).as_bytes();
                let secret = *ours.diffie_hellman(&x25519_dalek::PublicKey::from(self.ecdh_theirs)).as_bytes();
                self.ecdh_secret = Some(secret);
                let mut msg = [0u8; 64];
                msg[..32].copy_from_slice(&self.ecdh_ours);
                msg[32..].copy_from_slice(&self.ecdh_theirs);
                let mut sig = self.idn.ed.sign(&msg).to_bytes();
                pv_cipher(&secret).apply_keystream(&mut sig);
                let mut out = self.ecdh_ours.to_vec();
                out.extend_from_slice(&sig);
                Response::ok().with("application/octet-stream", out)
            }
            0 if data.len() == 4 + 64 => {
                let Some(secret) = self.ecdh_secret else { return Response::err(470, "Connection Authorization Required") };
                let mut c = pv_cipher(&secret);
                c.apply_keystream(&mut [0u8; 64]); // le premier tour a servi à notre propre signature
                let mut sig = [0u8; 64];
                sig.copy_from_slice(&data[4..68]);
                c.apply_keystream(&mut sig);
                let mut msg = [0u8; 64];
                msg[..32].copy_from_slice(&self.ecdh_theirs);
                msg[32..].copy_from_slice(&self.ecdh_ours);
                let good = self
                    .ed_theirs
                    .is_some_and(|k| k.verify(&msg, &ed25519_dalek::Signature::from_bytes(&sig)).is_ok());
                if !good {
                    crate::config::log("iPhone : signature d'appairage incorrecte");
                }
                Response::ok().with("application/octet-stream", vec![])
            }
            _ => Response::err(400, "Bad Request"),
        }
    }

    fn fp_setup(&mut self, data: &[u8]) -> Response {
        if data.len() < 16 || data[4] != 0x03 {
            return Response::err(501, "Not Implemented");
        }
        match data.len() {
            16 if data[14] < 4 => Response::ok().with("application/octet-stream", fp_tables::REPLY[data[14] as usize].to_vec()),
            164 => {
                let mut km = [0u8; 164];
                km.copy_from_slice(data);
                self.keymsg = Some(km);
                let mut out = fp_tables::HEADER.to_vec();
                out.extend_from_slice(&data[144..164]);
                Response::ok().with("application/octet-stream", out)
            }
            _ => Response::err(400, "Bad Request"),
        }
    }

    fn setup(&mut self, body: &[u8]) -> Response {
        let Some(req) = Value::from_reader(Cursor::new(body)).ok().and_then(|v| v.into_dictionary()) else {
            return Response::err(400, "Bad Request");
        };
        let mut res = Dictionary::new();

        if let (Some(ekey), Some(eiv)) = (req.get("ekey").and_then(|v| v.as_data()), req.get("eiv").and_then(|v| v.as_data())) {
            let Some(mut km) = self.keymsg else { return Response::err(400, "Bad Request") };
            if ekey.len() != 72 {
                return Response::err(400, "Bad Request");
            }
            let mut ek = [0u8; 72];
            ek.copy_from_slice(ekey);
            let mut key = [0u8; 16];
            unsafe { playfair_decrypt(km.as_mut_ptr(), ek.as_mut_ptr(), key.as_mut_ptr()) };
            if let Some(secret) = self.ecdh_secret {
                key = sha512_16(&[&key, &secret]);
            }
            self.aeskey = Some(key);
            if eiv.len() == 16 {
                let mut iv = [0u8; 16];
                iv.copy_from_slice(eiv);
                self.eiv = Some(iv);
            }
            let name = req.get("name").and_then(|v| v.as_string()).unwrap_or("iPhone").to_string();
            *shared().client.lock().unwrap() = Some(name.clone());
            emit_state(&self.app);
            // Bannière « iPhone de … connecté », comme la notification de recopie sur Mac.
            crate::modules::banner::push(
                &self.app,
                crate::modules::banner::Banner {
                    id: format!("iphone-{}", self.generation),
                    app: "Recopie de l'iPhone".into(),
                    title: format!("{name} connecté"),
                    body: "La recopie de l'écran commence.".into(),
                    image: None,
                    target: None,
                },
            );

            // Horloge : on interroge l'iPhone de temps en temps (protocole NTP d'AirPlay).
            let timing = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok();
            let tport = timing.as_ref().and_then(|s| s.local_addr().ok()).map(|a| a.port()).unwrap_or(0);
            if let (Some(sock), Some(rport)) = (timing.as_ref().and_then(|s| s.try_clone().ok()), uint(req.get("timingPort"))) {
                let to = SocketAddr::new(self.peer.ip(), rport as u16);
                let alive = self.alive.clone();
                std::thread::spawn(move || ntp_loop(sock, to, alive));
            }
            self.keep.extend(timing);
            res.insert("timingPort".into(), Value::Integer((tport as u64).into()));
            res.insert("eventPort".into(), Value::Integer(0u64.into()));
        }

        if let Some(streams) = req.get("streams").and_then(|v| v.as_array()) {
            let mut out = Vec::new();
            for s in streams {
                let Some(sd) = s.as_dictionary() else { continue };
                match uint(sd.get("type")) {
                    Some(110) => {
                        let (Some(key), Ok(listener)) = (self.aeskey, TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))) else {
                            continue;
                        };
                        let scid = uint(sd.get("streamConnectionID")).unwrap_or(0);
                        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
                        let (app, alive) = (self.app.clone(), self.alive.clone());
                        std::thread::spawn(move || mirror(app, listener, key, scid, alive));
                        let mut r = Dictionary::new();
                        r.insert("type".into(), Value::Integer(110u64.into()));
                        r.insert("dataPort".into(), Value::Integer((port as u64).into()));
                        out.push(Value::Dictionary(r));
                    }
                    Some(96) => {
                        // Son (AAC-ELD chiffré) : voir iphone_audio.rs.
                        let data = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok();
                        let ctrl = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok();
                        let p = |s: &Option<UdpSocket>| s.as_ref().and_then(|s| s.local_addr().ok()).map(|a| a.port() as u64).unwrap_or(0);
                        let mut r = Dictionary::new();
                        r.insert("type".into(), Value::Integer(96u64.into()));
                        r.insert("dataPort".into(), Value::Integer(p(&data).into()));
                        r.insert("controlPort".into(), Value::Integer(p(&ctrl).into()));
                        out.push(Value::Dictionary(r));
                        if let Some(a) = self.audio.take() {
                            a.store(false, Ordering::SeqCst);
                        }
                        match (data, ctrl, self.aeskey, self.eiv) {
                            (Some(data), Some(ctrl), Some(key), Some(iv)) => {
                                let flag = Arc::new(AtomicBool::new(true));
                                self.audio = Some(flag.clone());
                                let ct = uint(sd.get("ct")).unwrap_or(0);
                                super::iphone_audio::start(self.app.clone(), data, ctrl, key, iv, ct, flag);
                            }
                            (data, ctrl, ..) => {
                                self.keep.extend(data);
                                self.keep.extend(ctrl);
                            }
                        }
                    }
                    _ => {}
                }
            }
            res.insert("streams".into(), Value::Array(out));
        }
        Response::plist(res)
    }
}

fn ntp_now() -> [u8; 8] {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = (d.as_secs() + 2_208_988_800) as u32;
    let frac = ((d.subsec_nanos() as u64) << 32) / 1_000_000_000;
    let mut b = [0u8; 8];
    b[..4].copy_from_slice(&secs.to_be_bytes());
    b[4..].copy_from_slice(&(frac as u32).to_be_bytes());
    b
}

fn ntp_loop(sock: UdpSocket, to: SocketAddr, alive: Arc<AtomicBool>) {
    let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
    let mut tick = 0u32;
    let mut buf = [0u8; 128];
    while alive.load(Ordering::SeqCst) {
        if tick % 6 == 0 {
            let mut req = [0u8; 32];
            req[..4].copy_from_slice(&[0x80, 0xd2, 0x00, 0x07]);
            req[24..].copy_from_slice(&ntp_now());
            let _ = sock.send_to(&req, to);
        }
        let _ = sock.recv_from(&mut buf);
        tick += 1;
    }
}

// ---------------------------------------------------------------- flux vidéo

fn mirror(app: AppHandle, listener: TcpListener, aeskey: [u8; 16], scid: u64, alive: Arc<AtomicBool>) {
    let _ = listener.set_nonblocking(true);
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let mut stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(_) if alive.load(Ordering::SeqCst) && std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(_) => return,
        }
    };
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    if let Ok(c) = stream.try_clone() {
        shared().sockets.lock().unwrap().push(c);
    }
    let key = sha512_16(&[format!("AirPlayStreamKey{scid}").as_bytes(), &aeskey]);
    let iv = sha512_16(&[format!("AirPlayStreamIV{scid}").as_bytes(), &aeskey]);
    let mut cipher = Ctr::new(&key.into(), &iv.into());
    let mut header = [0u8; 128];
    let mut shown = false;
    let mut paused = false;
    while alive.load(Ordering::SeqCst) {
        match read_full(&mut stream, &mut header, &alive) {
            Some(()) => {}
            None => break,
        }
        let size = u32::from_le_bytes([header[0], header[1], header[2], header[3]]) as usize;
        if size > 32 << 20 {
            break;
        }
        let mut payload = vec![0u8; size];
        if read_full(&mut stream, &mut payload, &alive).is_none() {
            break;
        }
        match header[4] {
            0 => {
                cipher.apply_keystream(&mut payload);
                let key_frame = has_idr(&payload);
                let mut msg = Vec::with_capacity(payload.len() + 2);
                msg.extend_from_slice(&[0, key_frame as u8]);
                msg.extend_from_slice(&payload);
                if key_frame {
                    *shared().last_key.lock().unwrap() = Some(msg.clone());
                }
                send(msg);
            }
            1 if size > 8 && &payload[4..8] != b"hvc1" => {
                // Octet 6 : 0x56 = l'iPhone se verrouille (le flux s'arrête), 0x16 = il reprend.
                // Messages 3 (verrouillé) et 4 (reprise) pour la fenêtre.
                if header[6] == 0x56 && !paused {
                    paused = true;
                    send(vec![3]);
                } else if header[6] == 0x16 && paused {
                    paused = false;
                    send(vec![4]);
                }
                let f = |o: usize| f32::from_le_bytes([header[o], header[o + 1], header[o + 2], header[o + 3]]).max(0.0) as u16;
                let (w, h) = (f(56), f(60));
                let mut msg = vec![1];
                msg.extend_from_slice(&w.to_le_bytes());
                msg.extend_from_slice(&h.to_le_bytes());
                msg.extend_from_slice(&payload);
                *shared().last_config.lock().unwrap() = Some(msg.clone());
                *shared().last_key.lock().unwrap() = None;
                send(msg);
                if !shown {
                    shown = true;
                    crate::modules::screens::on_main(&app.clone(), move |app| ensure_window(app, true));
                }
            }
            _ => {}
        }
    }
}

/// Lit exactement `buf.len()` octets ; les délais d'attente (iPhone verrouillé) ne coupent pas la recopie.
fn read_full(stream: &mut TcpStream, buf: &mut [u8], alive: &AtomicBool) -> Option<()> {
    let mut got = 0;
    while got < buf.len() {
        match stream.read(&mut buf[got..]) {
            Ok(0) => return None,
            Ok(n) => got += n,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                if !alive.load(Ordering::SeqCst) {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
    Some(())
}

/// Une image clé (IDR, type 5) parmi les unités NAL (taille sur 4 octets + données).
fn has_idr(p: &[u8]) -> bool {
    let mut i = 0;
    while i + 5 <= p.len() {
        let n = u32::from_be_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]) as usize;
        if p[i + 4] & 0x1f == 5 {
            return true;
        }
        i += 4 + n;
    }
    false
}

fn local_ipv4() -> Ipv4Addr {
    // Route vers Internet (rien n'est envoyé) : donne l'adresse de la carte réseau principale.
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| {
            s.connect((Ipv4Addr::new(8, 8, 8, 8), 53))?;
            s.local_addr()
        })
        .ok()
        .and_then(|a| match a.ip() {
            IpAddr::V4(v) => Some(v),
            _ => None,
        })
        .unwrap_or(Ipv4Addr::LOCALHOST)
}

// ---------------------------------------------------------------- annonce Bonjour (DNS-SD de Windows)

#[cfg(windows)]
mod dns {
    use std::net::Ipv4Addr;
    use windows::core::PCWSTR;
    use windows::Win32::NetworkManagement::Dns::*;

    /// Une annonce en cours. Les structures restent en mémoire (quelques octets) : Windows les
    /// utilise encore pendant le retrait, qui se termine plus tard.
    pub struct Registration {
        req: *mut DNS_SERVICE_REGISTER_REQUEST,
    }

    // Les pointeurs ne servent qu'à l'enregistrement et au retrait.
    unsafe impl Send for Registration {}

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe extern "system" fn done(_status: u32, _ctx: *const core::ffi::c_void, _inst: *const DNS_SERVICE_INSTANCE) {}

    pub fn register(instance: &str, host: &str, ip: Ipv4Addr, port: u16, txt: &[(String, String)]) -> Result<Registration, String> {
        let name = wide(instance);
        let host = wide(host);
        let keys: Vec<Vec<u16>> = txt.iter().map(|(k, _)| wide(k)).collect();
        let vals: Vec<Vec<u16>> = txt.iter().map(|(_, v)| wide(v)).collect();
        let kp: Vec<PCWSTR> = keys.iter().map(|k| PCWSTR(k.as_ptr())).collect();
        let vp: Vec<PCWSTR> = vals.iter().map(|v| PCWSTR(v.as_ptr())).collect();
        let ip4 = u32::from_ne_bytes(ip.octets());
        unsafe {
            let inst = DnsServiceConstructInstance(
                PCWSTR(name.as_ptr()),
                PCWSTR(host.as_ptr()),
                Some(&ip4 as *const u32),
                None,
                port,
                0,
                0,
                kp.len() as u32,
                kp.as_ptr(),
                vp.as_ptr(),
            );
            if inst.is_null() {
                return Err("instance".into());
            }
            let req = Box::into_raw(Box::new(DNS_SERVICE_REGISTER_REQUEST {
                Version: 1, // DNS_QUERY_REQUEST_VERSION1
                InterfaceIndex: 0,
                pServiceInstance: inst,
                pRegisterCompletionCallback: Some(done),
                ..Default::default()
            }));
            let r = DnsServiceRegister(req, None);
            if r != 9506 {
                // 9506 = DNS_REQUEST_PENDING : l'annonce part en arrière-plan.
                return Err(format!("code {r}"));
            }
            Ok(Registration { req })
        }
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            unsafe {
                let _ = DnsServiceDeRegister(self.req, None);
            }
        }
    }
}
