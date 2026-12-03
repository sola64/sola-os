// Effet « génie » : l'instantané de la fenêtre qui se réduit est aspiré dans son icône du Dock.
// Affiché par Sola OS (genie.rs), fenêtre traversée par la souris, cachée à la fin.
import "./genie.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { dur, initTheme } from "../core/theme";

interface Play { src: string; from: [number, number, number, number]; to: [number, number, number, number] }

const shot = document.getElementById("shot")!;
let running: Animation | null = null;

async function play(p: Play) {
  running?.cancel();
  const [fx, fy, fw, fh] = p.from;
  const [tx, ty, tw, th] = p.to;
  const url = `${convertFileSrc(p.src)}?t=${Date.now()}`;
  await new Promise<void>((done) => {
    const img = new Image();
    img.onload = img.onerror = () => done();
    img.src = url;
  });
  Object.assign(shot.style, { left: `${fx}px`, top: `${fy}px`, width: `${fw}px`, height: `${fh}px`, backgroundImage: `url("${url}")` });
  // Le bas de la fenêtre se resserre vers l'icône (position relative de l'icône dans la largeur).
  const cx = Math.min(100, Math.max(0, ((tx + tw / 2 - fx) / fw) * 100));
  const lo = (k: number) => `${Math.max(0, cx - k).toFixed(1)}%`;
  const hi = (k: number) => `${Math.min(100, cx + k).toFixed(1)}%`;
  const sx = tw / fw;
  const sy = th / fh;
  const dx = tx - fx;
  const dy = ty - fy;
  running = shot.animate(
    [
      { transform: "none", clipPath: "polygon(0% 0%, 100% 0%, 100% 100%, 0% 100%)", opacity: 1 },
      { transform: `translate(${dx * 0.12}px, ${dy * 0.3}px) scale(${0.55 + sx * 0.45}, ${0.8 + sy * 0.2})`, clipPath: `polygon(0% 0%, 100% 0%, ${hi(16)} 100%, ${lo(16)} 100%)`, opacity: 1, offset: 0.4 },
      { transform: `translate(${dx}px, ${dy}px) scale(${sx}, ${sy})`, clipPath: `polygon(${lo(30)} 0%, ${hi(30)} 0%, ${hi(4)} 100%, ${lo(4)} 100%)`, opacity: 0.4 },
    ],
    { duration: dur(480) || 1, easing: "cubic-bezier(0.55, 0, 0.75, 0.45)", fill: "forwards" },
  );
  const anim = running;
  await anim.finished.catch(() => {});
  if (running !== anim) return; // une autre réduction a pris le relais
  shot.style.backgroundImage = "";
  anim.cancel();
  void invoke("genie_done");
}

async function main() {
  await initTheme();
  await on<Play>("genie://play", (p) => void play(p));
}

void main();
