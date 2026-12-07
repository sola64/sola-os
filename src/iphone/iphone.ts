// Recopie de l'iPhone : reçoit le flux H.264 du récepteur AirPlay de Sola (côté Rust) et le
// décode avec le décodeur matériel du navigateur (WebCodecs). Messages binaires :
// 0 = image (octet 1 : image clé), 1 = config vidéo (largeur, hauteur, avcC), 2 = fin.
import "../styles/base.css";
import "./iphone.css";
import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize, currentMonitor } from "@tauri-apps/api/window";
import { on } from "../core/api";
import { initTheme } from "../core/theme";

const $ = (id: string) => document.getElementById(id)!;
const win = getCurrentWindow();
const canvas = $("video") as HTMLCanvasElement;
const ctx = canvas.getContext("2d", { alpha: false, desynchronized: true })!;
void initTheme();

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
  if (w !== canvas.width || h !== canvas.height) {
    canvas.width = w;
    canvas.height = h;
  }
  ctx.drawImage(f, 0, 0, w, h);
  f.close();
  if (w !== size.w || h !== size.h) void fit(w, h);
  $("wait").classList.add("gone");
}

// La fenêtre prend la forme de l'écran de l'iPhone (portrait ou paysage), à 80 % de la hauteur de l'écran du PC.
async function fit(w: number, h: number) {
  size = { w, h };
  const mon = await currentMonitor();
  const sf = mon?.scaleFactor ?? 1;
  const availH = (mon?.size.height ?? 1080) / sf;
  const availW = (mon?.size.width ?? 1920) / sf;
  let ch = Math.min(availH * 0.8, 900);
  let cw = (ch * w) / h;
  if (cw > availW * 0.8) {
    cw = availW * 0.8;
    ch = (cw * h) / w;
  }
  // Coins comme ceux de l'iPhone : environ 12 % de la largeur en portrait.
  document.documentElement.style.setProperty("--r", `${Math.round(Math.min(cw, ch) * 0.125)}px`);
  await win.setSize(new LogicalSize(Math.round(cw + 36), Math.round(ch + 34 + 22)));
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
      if (w && h && !size.w) void fit(w, h);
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
      $("wait").classList.remove("gone");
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
const setTitle = (s: IphoneState) => ($("title").textContent = s.client || "iPhone");
void invoke<IphoneState>("iphone_get").then(setTitle);
void on<IphoneState>("iphone://state", setTitle);

const stop = () => void invoke("iphone_disconnect");
$("close").addEventListener("click", stop);
window.addEventListener("keydown", (e) => {
  if (e.ctrlKey && e.key.toLowerCase() === "w") stop();
});
