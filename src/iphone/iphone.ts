// Recopie de l'iPhone : reçoit le flux H.264 du récepteur AirPlay de Sola (côté Rust) et le
// décode avec le décodeur matériel du navigateur (WebCodecs). Messages binaires :
// 0 = image (octet 1 : image clé), 1 = config vidéo (largeur, hauteur, avcC), 2 = fin,
// 3 = iPhone verrouillé (le flux s'arrête), 4 = reprise, 5 = son (flottants stéréo après 4 octets),
// 6 = volume de l'iPhone (gain en flottant après 4 octets).
import "../styles/base.css";
import "./iphone.css";
import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalPosition, LogicalSize, currentMonitor } from "@tauri-apps/api/window";
import { on } from "../core/api";
import { initTheme } from "../core/theme";

const $ = (id: string) => document.getElementById(id)!;
const win = getCurrentWindow();
const winEl = $("win");
const screenEl = $("screen");
const canvas = $("video") as HTMLCanvasElement;
const ctx = canvas.getContext("2d", { alpha: false, desynchronized: true })!;
void initTheme();

// Marges autour de l'écran dans la fenêtre : 18 px de chaque côté, barre de 34 px en haut, 22 px en bas.
const PAD_W = 36;
const PAD_H = 34 + 22;
const SIZE_KEY = "sola.iphone.long"; // longueur du grand côté de l'écran, en px logiques
const PIN_KEY = "sola.iphone.pin";

let decoder: VideoDecoder | null = null;
let avcc: Uint8Array | null = null;
let needKey = true;
let ts = 0;
let size = { w: 0, h: 0 };

function configure() {
  if (!avcc) return;
  try {
    decoder?.close();
  } catch {
    /* déjà fermé */
  }
  const codec = "avc1." + [1, 2, 3].map((i) => avcc![i].toString(16).padStart(2, "0")).join("");
  decoder = new VideoDecoder({
    output: draw,
    error: (e) => {
      console.warn("décodeur", e);
      needKey = true;
      setTimeout(configure, 0); // on repart à la prochaine image clé
    },
  });
  decoder.configure({ codec, description: avcc, optimizeForLatency: true, hardwareAcceleration: "prefer-hardware" });
  needKey = true;
}

function decode(key: boolean, data: Uint8Array) {
  if (!decoder || decoder.state !== "configured") return;
  if (needKey && !key) return;
  // En retard (PC occupé) : on saute les images intermédiaires jusqu'à la prochaine image clé.
  if (!key && decoder.decodeQueueSize > 8) {
    needKey = true;
    return;
  }
  needKey = false;
  ts += 16_667;
  decoder.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp: ts, data }));
}

function draw(f: VideoFrame) {
  const w = f.displayWidth;
  const h = f.displayHeight;
  if (w !== size.w || h !== size.h) {
    // Rotation (portrait ↔ paysage) : la fenêtre change de forme en douceur.
    const turned = size.w > 0 && w > h !== size.w > size.h;
    void fit(w, h, turned);
  }
  if (w !== canvas.width || h !== canvas.height) {
    canvas.width = w;
    canvas.height = h;
  }
  ctx.drawImage(f, 0, 0, w, h);
  f.close();
  $("wait").classList.add("gone");
}

// ---------------------------------------------------------------- forme de la fenêtre

// Arrondi réel de l'écran, en part du petit côté, selon la définition du modèle (points Apple).
const CORNERS: [number, number][] = [
  [828, 41.5 / 414], // XR, 11
  [1080, 44 / 375], // 12 mini, 13 mini
  [1125, 39 / 375], // X, XS, 11 Pro
  [1170, 47.33 / 390], // 12, 13, 14
  [1179, 55 / 393], // 14 Pro, 15, 16
  [1206, 62 / 402], // 16 Pro, 17
  [1242, 39 / 414], // XS Max, 11 Pro Max
  [1284, 53.33 / 428], // 12/13 Pro Max, 14 Plus
  [1290, 55 / 430], // 14 Pro Max, 15 Plus/Pro Max, 16 Plus
  [1320, 62 / 440], // 16 Pro Max, 17 Pro Max
];
function cornerRatio(w: number, h: number): number {
  const s = Math.min(w, h);
  const l = Math.max(w, h);
  if (l / s < 1.9) return 0.03; // iPhone à bouton d'accueil (SE, 8) : écran presque carré
  const hit = CORNERS.find(([px]) => Math.abs(px - s) <= 4);
  return hit ? hit[1] : 0.13; // flux réduit : valeur moyenne des iPhone récents
}

async function monitorBox() {
  const mon = await currentMonitor();
  const sf = mon?.scaleFactor ?? 1;
  return {
    sf,
    x: (mon?.position.x ?? 0) / sf,
    y: (mon?.position.y ?? 0) / sf,
    w: (mon?.size.width ?? 1920) / sf,
    h: (mon?.size.height ?? 1080) / sf,
  };
}

/** Taille de l'écran affiché (sans les marges) pour un grand côté donné, bornée à l'écran du PC. */
function contentFor(long: number, w: number, h: number, mon: { w: number; h: number }) {
  let cw = w >= h ? long : (long * w) / h;
  let ch = w >= h ? (long * h) / w : long;
  const k = Math.min(1, (mon.w * 0.92 - PAD_W) / cw, (mon.h * 0.92 - PAD_H) / ch);
  cw *= k;
  ch *= k;
  return { cw, ch };
}

function savedLong(mon: { h: number }) {
  const v = Number(localStorage.getItem(SIZE_KEY));
  return v >= 280 ? v : Math.min(mon.h * 0.8, 900);
}

async function geometry() {
  const sf = await win.scaleFactor();
  const p = await win.outerPosition();
  const s = await win.innerSize();
  return { x: p.x / sf, y: p.y / sf, w: s.width / sf, h: s.height / sf };
}

let anim = 0;
/** Amène la fenêtre à la taille voulue en gardant son centre (animé pour les rotations). */
async function resizeTo(W: number, H: number, animate: boolean) {
  const g = await geometry();
  const cx = g.x + g.w / 2;
  const cy = g.y + g.h / 2;
  const id = ++anim;
  const apply = (w: number, h: number) =>
    Promise.all([win.setSize(new LogicalSize(Math.round(w), Math.round(h))), win.setPosition(new LogicalPosition(Math.round(cx - w / 2), Math.round(cy - h / 2)))]);
  if (!animate) {
    await apply(W, H);
    return;
  }
  const t0 = performance.now();
  const D = 340;
  const ease = (t: number) => 1 - Math.pow(1 - t, 3);
  await new Promise<void>((done) => {
    const step = async () => {
      if (id !== anim) return done();
      const t = Math.min(1, (performance.now() - t0) / D);
      const e = ease(t);
      await apply(g.w + (W - g.w) * e, g.h + (H - g.h) * e);
      if (t < 1) requestAnimationFrame(() => void step());
      else done();
    };
    void step();
  });
}

function setCorner(cw: number, ch: number) {
  document.documentElement.style.setProperty("--r", `${Math.round(Math.min(cw, ch) * cornerRatio(size.w, size.h))}px`);
}

// La fenêtre prend la forme de l'écran de l'iPhone (portrait ou paysage), à la taille mémorisée.
async function fit(w: number, h: number, turned = false) {
  size = { w, h };
  const mon = await monitorBox();
  const { cw, ch } = contentFor(savedLong(mon), w, h, mon);
  setCorner(cw, ch);
  if (turned) {
    screenEl.classList.add("turn");
    await resizeTo(cw + PAD_W, ch + PAD_H, true);
    setTimeout(() => screenEl.classList.remove("turn"), 60);
  } else {
    await resizeTo(cw + PAD_W, ch + PAD_H, false);
  }
}

// ---------------------------------------------------------------- redimensionnement par les coins

for (const grip of document.querySelectorAll<HTMLElement>(".grip")) {
  grip.addEventListener("pointerdown", async (e) => {
    if (!size.w || e.button !== 0) return;
    e.preventDefault();
    grip.setPointerCapture(e.pointerId);
    const left = grip.dataset.corner === "bl";
    const g = await geometry();
    const mon = await monitorBox();
    const sx = e.screenX;
    const sy = e.screenY;
    const ratio = size.w / size.h;
    const cw0 = g.w - PAD_W;
    const ch0 = g.h - PAD_H;
    const right = g.x + g.w;
    let pending = false;
    let last = { cw: cw0, ch: ch0 };
    const move = (ev: PointerEvent) => {
      const dx = (ev.screenX - sx) * (left ? -1 : 1);
      const dy = ev.screenY - sy;
      // On suit le mouvement le plus grand, en gardant les proportions de l'iPhone.
      let ch = Math.max(ch0 + dy, (cw0 + dx) / ratio);
      ch = Math.max(ratio < 1 ? 320 : 180, Math.min(ch, mon.h * 0.95 - PAD_H));
      let cw = ch * ratio;
      if (cw > mon.w * 0.95 - PAD_W) {
        cw = mon.w * 0.95 - PAD_W;
        ch = cw / ratio;
      }
      last = { cw, ch };
      if (pending) return;
      pending = true;
      requestAnimationFrame(async () => {
        const { cw, ch } = last;
        setCorner(cw, ch);
        const W = Math.round(cw + PAD_W);
        await win.setSize(new LogicalSize(W, Math.round(ch + PAD_H)));
        if (left) await win.setPosition(new LogicalPosition(Math.round(right - W), Math.round(g.y)));
        pending = false;
      });
    };
    const up = () => {
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("pointerup", up);
      grip.removeEventListener("pointercancel", up);
      localStorage.setItem(SIZE_KEY, String(Math.round(Math.max(last.cw, last.ch))));
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", up);
    grip.addEventListener("pointercancel", up);
  });
}

// ---------------------------------------------------------------- bouton vert : premier plan

let pinned = localStorage.getItem(PIN_KEY) === "1";
function renderPin() {
  $("pin").classList.toggle("on", pinned);
  $("pin").title = pinned ? "Ne plus garder au premier plan" : "Garder au premier plan";
}
renderPin();
void win.setAlwaysOnTop(pinned);
$("pin").addEventListener("click", () => {
  pinned = !pinned;
  localStorage.setItem(PIN_KEY, pinned ? "1" : "0");
  renderPin();
  void win.setAlwaysOnTop(pinned);
  winEl.classList.add("flash");
  setTimeout(() => winEl.classList.remove("flash"), 900);
});

// ---------------------------------------------------------------- son

let actx: AudioContext | null = null;
let gain: GainNode | null = null;
let volume = 1;
let next = 0;

function audio() {
  if (!actx) {
    actx = new AudioContext({ sampleRate: 44_100, latencyHint: "interactive" });
    gain = actx.createGain();
    gain.gain.value = volume;
    gain.connect(actx.destination);
    next = 0;
  }
  if (actx.state === "suspended") void actx.resume();
  return actx;
}

/** Trames d'environ 11 ms mises bout à bout, avec une petite réserve pour absorber les à-coups du Wi-Fi. */
function play(m: Uint8Array) {
  const n = (m.byteLength - 4) >> 3;
  if (n <= 0) return;
  const pcm = new Float32Array(m.slice(4, 4 + n * 8).buffer);
  const ctx = audio();
  const buf = ctx.createBuffer(2, n, 44_100);
  const l = buf.getChannelData(0);
  const r = buf.getChannelData(1);
  for (let i = 0; i < n; i++) {
    l[i] = pcm[2 * i];
    r[i] = pcm[2 * i + 1];
  }
  const now = ctx.currentTime;
  if (next < now + 0.02) next = now + 0.08; // départ ou trou : on reprend avec 80 ms d'avance
  if (next > now + 0.4) return; // trop de retard accumulé : on saute cette trame
  const src = ctx.createBufferSource();
  src.buffer = buf;
  src.connect(gain!);
  src.start(next);
  next += buf.duration;
}

function setVolume(v: number) {
  volume = v;
  if (actx && gain) gain.gain.setTargetAtTime(v, actx.currentTime, 0.05);
}

function stopAudio() {
  void actx?.close();
  actx = null;
  gain = null;
}

// ---------------------------------------------------------------- ouverture / fermeture

function enter() {
  winEl.classList.remove("out", "in");
  void winEl.offsetWidth; // relance l'animation
  winEl.classList.add("in");
}

function handle(m: Uint8Array) {
  switch (m[0]) {
    case 0:
      decode(m[1] === 1, m.subarray(2));
      break;
    case 1: {
      const dv = new DataView(m.buffer, m.byteOffset, m.byteLength);
      const w = dv.getUint16(1, true);
      const h = dv.getUint16(3, true);
      avcc = m.slice(5);
      configure();
      if (!size.w) {
        enter();
        if (w && h) void fit(w, h);
      }
      break;
    }
    case 2:
      avcc = null;
      needKey = true;
      size = { w: 0, h: 0 };
      try {
        decoder?.close();
      } catch {
        /* déjà fermé */
      }
      decoder = null;
      stopAudio();
      winEl.classList.remove("in");
      winEl.classList.add("out");
      // Une fois cachée (côté Sola), la fenêtre repart propre pour la prochaine recopie.
      setTimeout(() => {
        screenEl.classList.remove("locked");
        $("wait").classList.remove("gone");
      }, 300);
      break;
    case 5:
      play(m);
      break;
    case 6:
      setVolume(new DataView(m.buffer, m.byteOffset, m.byteLength).getFloat32(4, true));
      break;
    case 3:
      screenEl.classList.add("locked");
      break;
    case 4:
      screenEl.classList.remove("locked");
      break;
  }
}

const channel = new Channel<ArrayBuffer | number[]>();
channel.onmessage = (data) => handle(data instanceof ArrayBuffer ? new Uint8Array(data) : Uint8Array.from(data));
void invoke("iphone_attach", { channel });

interface IphoneState {
  on: boolean;
  client: string | null;
}
const setTitle = (s: IphoneState) => {
  $("title").textContent = s.client || "iPhone";
  $("wait-name").textContent = s.client || "iPhone";
};
void invoke<IphoneState>("iphone_get").then(setTitle);
void on<IphoneState>("iphone://state", setTitle);

const stop = () => void invoke("iphone_disconnect");
$("close").addEventListener("click", stop);
window.addEventListener("keydown", (e) => {
  if (e.ctrlKey && e.key.toLowerCase() === "w") stop();
});
