// Capture de zone (Alt+Maj+4) : on trace un rectangle sur l'écran figé ; Échap annule.
import "../styles/base.css";
import "./shot.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { initTheme } from "../core/theme";

const frozen = document.getElementById("frozen") as HTMLImageElement;
const sel = document.getElementById("sel")!;
const size = document.getElementById("size")!;

let start: { x: number; y: number } | null = null;
let rect = { x: 0, y: 0, w: 0, h: 0 };

const cancel = () => {
  start = null;
  sel.hidden = true;
  document.documentElement.classList.remove("dragging");
  void invoke("shot_cancel");
};

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") cancel();
});
document.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  cancel();
});

document.addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  start = { x: e.clientX, y: e.clientY };
  rect = { x: e.clientX, y: e.clientY, w: 0, h: 0 };
  document.documentElement.classList.add("dragging");
  draw();
});

document.addEventListener("mousemove", (e) => {
  if (!start) return;
  rect = {
    x: Math.min(start.x, e.clientX),
    y: Math.min(start.y, e.clientY),
    w: Math.abs(e.clientX - start.x),
    h: Math.abs(e.clientY - start.y),
  };
  draw();
});

document.addEventListener("mouseup", () => {
  if (!start) return;
  start = null;
  document.documentElement.classList.remove("dragging");
  sel.hidden = true;
  if (rect.w < 4 || rect.h < 4) return cancel();
  // Pixels réels de l'écran (le zoom de Windows est pris en compte).
  const k = window.devicePixelRatio || 1;
  void invoke("shot_finish", {
    x: Math.round(rect.x * k),
    y: Math.round(rect.y * k),
    w: Math.round(rect.w * k),
    h: Math.round(rect.h * k),
  });
});

function draw() {
  sel.hidden = false;
  Object.assign(sel.style, { left: `${rect.x}px`, top: `${rect.y}px`, width: `${rect.w}px`, height: `${rect.h}px` });
  const k = window.devicePixelRatio || 1;
  size.textContent = `${Math.round(rect.w * k)} × ${Math.round(rect.h * k)}`;
}

async function main() {
  await initTheme();
  const show = ([path, stamp]: [string, number]) => {
    sel.hidden = true;
    start = null;
    frozen.src = `${convertFileSrc(path)}?${stamp}`;
  };
  await on<[string, number]>("shot://start", show);
  // Première capture : la page vient d'être créée et a pu manquer l'annonce.
  const p = await invoke<[string, number] | null>("shot_pending").catch(() => null);
  if (p) show(p);
}

void main();
