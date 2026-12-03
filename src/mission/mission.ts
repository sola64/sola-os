// Mission Control : les fenêtres de l'écran quittent leur place et se rangent côte à côte,
// en aperçus EN DIRECT (Windows les dessine aux rectangles qu'on lui donne, image par image).
import "../styles/base.css";
import "./mission.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { setAppIcon } from "../core/appicon";
import { dur as scaled, initTheme } from "../core/theme";

interface MW { hwnd: string; title: string; app: string; icon: string | null; x: number; y: number; w: number; h: number }
interface Rect { x: number; y: number; w: number; h: number }

const tilesEl = document.getElementById("tiles")!;
const emptyEl = document.getElementById("empty")!;
const root = document.documentElement;

let wins: MW[] = [];
let targets: Rect[] = [];
let anim = 0;
let shown = false;

// Ouverture : arrivée avec un très léger dépassement (comme sur Mac) ; fermeture : douce, sans rebond.
const easeOpen = (t: number) => 1 + 2.1 * Math.pow(t - 1, 3) + 1.1 * Math.pow(t - 1, 2);
const easeClose = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

/** Grille : le nombre de colonnes qui laisse les aperçus les plus grands (jamais agrandis). */
function layout(list: MW[]): Rect[] {
  const W = window.innerWidth;
  const H = window.innerHeight;
  const M = { top: 70, side: 60, bottom: 90 };
  const gap = 36;
  const labelH = 34;
  const n = list.length;
  let best: { scale: number; cols: number } = { scale: 0, cols: 1 };
  for (let cols = 1; cols <= n; cols++) {
    const rows = Math.ceil(n / cols);
    const cw = (W - 2 * M.side - gap * (cols - 1)) / cols;
    const ch = (H - M.top - M.bottom - (gap + labelH) * (rows - 1) - labelH) / rows;
    if (cw <= 0 || ch <= 0) continue;
    const s = Math.min(...list.map((w) => Math.min(cw / w.w, ch / w.h, 1)));
    if (s > best.scale) best = { scale: s, cols };
  }
  const cols = best.cols;
  const rows = Math.ceil(n / cols);
  const cw = (W - 2 * M.side - gap * (cols - 1)) / cols;
  const ch = (H - M.top - M.bottom - (gap + labelH) * (rows - 1) - labelH) / rows;
  const out: Rect[] = [];
  for (let r = 0; r < rows; r++) {
    const row = list.slice(r * cols, (r + 1) * cols);
    // Rangée centrée horizontalement.
    const used = row.length * cw + (row.length - 1) * gap;
    const x0 = (W - used) / 2;
    row.forEach((w, i) => {
      const s = Math.min(cw / w.w, ch / w.h, 1);
      const tw = w.w * s;
      const th = w.h * s;
      const cx = x0 + i * (cw + gap) + cw / 2;
      const cy = M.top + r * (ch + gap + labelH) + ch / 2;
      out.push({ x: cx - tw / 2, y: cy - th / 2, w: tw, h: th });
    });
  }
  return out;
}

function sendSlots(t: number) {
  const slots = wins.map((w, i) => {
    const a = targets[i];
    return { hwnd: w.hwnd, x: lerp(w.x, a.x, t), y: lerp(w.y, a.y, t), w: lerp(w.w, a.w, t), h: lerp(w.h, a.h, t) };
  });
  void invoke("mission_slots", { slots });
}

/** Animation des aperçus entre leur vraie place (0) et la grille (1). */
function animate(from: number, to: number, ms: number, done?: () => void) {
  cancelAnimationFrame(anim);
  const t0 = performance.now();
  const dur = scaled(ms);
  const ease = to > from ? easeOpen : easeClose;
  const step = (now: number) => {
    const p = dur > 0 ? Math.min(1, Math.max(0, (now - t0) / dur)) : 1;
    sendSlots(lerp(from, to, ease(p)));
    if (p < 1) anim = requestAnimationFrame(step);
    else done?.();
  };
  anim = requestAnimationFrame(step);
}

function buildTiles() {
  tilesEl.replaceChildren(
    ...wins.map((w, i) => {
      const r = targets[i];
      const t = document.createElement("div");
      t.className = "tile";
      Object.assign(t.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.w}px`, height: `${r.h}px` });
      const label = document.createElement("div");
      label.className = "label";
      if (w.icon) {
        const img = document.createElement("img");
        setAppIcon(img, w.icon);
        img.alt = "";
        label.append(img);
      }
      const s = document.createElement("span");
      s.textContent = w.app;
      label.append(s);
      t.title = w.title;
      t.append(label);
      t.addEventListener("click", (e) => {
        e.stopPropagation();
        close(w.hwnd);
      });
      return t;
    }),
  );
}

function open(list: MW[]) {
  // Ordre « spatial » : de haut en bas puis de gauche à droite, comme elles étaient à l'écran.
  wins = [...list].sort((a, b) => (Math.abs(a.y - b.y) > 120 ? a.y - b.y : a.x - b.x));
  targets = layout(wins);
  shown = true;
  emptyEl.hidden = wins.length > 0;
  buildTiles();
  root.classList.remove("ready");
  root.classList.add("open");
  if (!wins.length) return;
  sendSlots(0);
  animate(0, 1, 420, () => root.classList.add("ready"));
}

/** Fermeture animée ; avec une fenêtre choisie, elle passe ensuite au premier plan. */
function close(hwnd?: string) {
  if (!shown) return;
  shown = false;
  root.classList.remove("ready", "open");
  const finish = () => void invoke(hwnd ? "mission_activate" : "mission_hide", hwnd ? { hwnd } : {});
  if (!wins.length) return finish();
  animate(1, 0, 300, finish);
}

document.addEventListener("click", () => close());
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") close();
});
document.addEventListener("contextmenu", (e) => e.preventDefault());

async function loadWallpaper() {
  const p = await invoke<string | null>("wallpaper_path").catch(() => null);
  if (!p) return root.classList.add("nowp");
  root.style.setProperty("--wp", `url("${convertFileSrc(p)}")`);
}

async function main() {
  await initTheme();
  void loadWallpaper();
  await on<MW[]>("mission://show", open);
  await on("mission://close", () => close());
  // Perte du focus (Alt+Tab ailleurs…) : on range tout de suite, sans animation.
  await on("mission://blur", () => {
    if (!shown) return;
    shown = false;
    cancelAnimationFrame(anim);
    root.classList.remove("ready", "open");
    void invoke("mission_hide");
  });
}

void main();
