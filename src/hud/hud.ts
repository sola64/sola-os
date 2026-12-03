// Indicateur de volume façon macOS : affiché par Sola OS (hud.rs) à chaque changement de volume.
import "../styles/base.css";
import "./hud.css";
import { EVENTS, on } from "../core/api";
import { initTheme } from "../core/theme";
import { icon } from "../core/icons";

interface Volume {
  level: number;
  muted: boolean;
}

const hud = document.getElementById("hud")!;
const fill = document.getElementById("fill")!;
const ico = document.getElementById("ico")!;

let hideTimer = 0;
let lastIcon = "";

function render(v: Volume) {
  const level = v.muted ? 0 : Math.min(1, Math.max(0, v.level));
  fill.style.width = `${(level * 100).toFixed(1)}%`;
  hud.classList.toggle("muted", v.muted);
  const name = v.muted || level === 0 ? "speaker-x" : level < 0.34 ? "speaker-none" : level < 0.67 ? "speaker-low" : "speaker-high";
  if (name !== lastIcon) {
    lastIcon = name;
    ico.innerHTML = icon(name);
  }
  // La fenêtre est montrée par Sola OS ; ici on joue l'apparition puis le fondu.
  hud.classList.add("on");
  clearTimeout(hideTimer);
  hideTimer = window.setTimeout(() => hud.classList.remove("on"), 1500);
}

async function main() {
  await initTheme();
  await on<Volume>(EVENTS.volume, render);
}

void main();
