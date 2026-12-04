// « À propos de ce PC », façon « À propos de ce Mac » : aperçu, écrans, stockage.
import "../styles/base.css";
import "./about.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { on } from "../core/api";
import { initTheme } from "../core/theme";

interface Gpu { name: string; memory: number }
interface Display { name: string; width: number; height: number; hz: number; scale: number; primary: boolean }
interface Drive { letter: string; label: string; total: number; free: number; system: boolean }
interface PcInfo {
  computer: string; manufacturer: string; model: string; laptop: boolean; cpu: string; cores: number; ram: number;
  gpus: Gpu[]; os: string; osVersion: string; build: string; uptimeSecs: number; displays: Display[]; drives: Drive[]; user: string;
}

const $ = (id: string) => document.getElementById(id)!;
const win = getCurrentWindow();
void initTheme();

const go = (b: number) => {
  if (b >= 1e12) return `${(b / 1e12).toFixed(2).replace(".", ",")} To`;
  if (b >= 1e9) return `${Math.round(b / 1e9)} Go`;
  return `${Math.round(b / 1e6)} Mo`;
};
const ram = (b: number) => `${Math.round(b / 1024 ** 3)} Go`;
// Mémoire installée : Windows en réserve un peu (31,2 Go visibles pour 32 Go de barrettes).
const installed = (b: number) => { const g = b / 1024 ** 3; return `${[2, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256].find((s) => s >= g - 0.05) ?? Math.ceil(g)} Go`; };
const uptime = (s: number) => {
  const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60);
  return d ? `${d} j ${h} h` : h ? `${h} h ${m} min` : `${m} min`;
};
const el = (tag: string, cls = "", text = "") => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

// Illustration de l'appareil (portable ou écran de bureau) avec ton fond d'écran dedans.
function device(laptop: boolean, wall: string | null) {
  const img = wall ? `<image href="${wall}" x="0" y="0" width="100%" height="100%" preserveAspectRatio="xMidYMid slice" />` : "";
  const screen = (x: number, y: number, w: number, h: number, r: number) => `
    <defs><clipPath id="scr"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" /></clipPath>
      <linearGradient id="fb" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#4a6fd0"/><stop offset="1" stop-color="#e3826a"/></linearGradient>
      <linearGradient id="alu" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#d9dbe0"/><stop offset="1" stop-color="#9a9ca3"/></linearGradient></defs>
    <g clip-path="url(#scr)"><rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#fb)" /><svg x="${x}" y="${y}" width="${w}" height="${h}">${img}</svg>
    <rect x="${x}" y="${y}" width="${w}" height="${h * 0.5}" fill="#fff" opacity=".06" /></g>`;
  $("device").innerHTML = laptop
    ? `<svg viewBox="0 0 220 150"><rect x="22" y="6" width="176" height="114" rx="9" fill="#1b1b1e" stroke="#3a3a3f" stroke-width="1.2"/>${screen(28, 12, 164, 102, 4)}
       <path d="M6 122h208l-8 10c-2 2.5-5 4-8 4H22c-3 0-6-1.5-8-4z" fill="url(#alu)"/><rect x="92" y="122" width="36" height="4" rx="2" fill="#8d8f96"/></svg>`
    : `<svg viewBox="0 0 220 170"><rect x="8" y="6" width="204" height="124" rx="8" fill="#1b1b1e" stroke="#3a3a3f" stroke-width="1.2"/>${screen(14, 12, 192, 112, 3)}
       <path d="M92 130h36l6 26H86z" fill="url(#alu)"/><rect x="66" y="154" width="88" height="7" rx="3.5" fill="url(#alu)"/></svg>`;
}

function render(p: PcInfo, wall: string | null) {
  p.gpus.sort((a, b) => b.memory - a.memory); // la carte graphique principale d'abord
  device(p.laptop, wall);
  $("os").textContent = p.os || "Windows";
  $("osver").textContent = [p.osVersion && `Version ${p.osVersion}`, p.build && `build ${p.build}`].filter(Boolean).join(" · ");
  const model = [p.manufacturer, p.model].filter(Boolean).join(" ") || (p.laptop ? "PC portable" : "PC");
  const rows: [string, string][] = [
    ["Appareil", model],
    ["Nom", p.computer],
    ["Processeur", p.cpu + (p.cores ? ` · ${p.cores} cœurs` : "")],
    ["Mémoire", p.ram ? installed(p.ram) : "—"],
    ...p.gpus.map((g, i): [string, string] => [i ? "" : p.gpus.length > 1 ? "Graphismes" : "Graphisme", g.name + (g.memory > 256e6 ? ` · ${ram(g.memory)}` : "")]),
    ["Allumé depuis", uptime(p.uptimeSecs)],
  ];
  $("rows").replaceChildren(...rows.filter(([, v]) => v).flatMap(([k, v]) => [el("dt", "", k), el("dd", "", v)]));

  // Écrans : chacun dessiné à ses proportions.
  $("screens").replaceChildren(
    ...p.displays.map((d) => {
      const card = el("div", "screen");
      const pic = el("div", "pic");
      const ratio = d.width / Math.max(1, d.height);
      pic.style.aspectRatio = String(ratio);
      pic.style.width = ratio >= 1 ? "150px" : "84px";
      if (wall) pic.style.backgroundImage = `url("${wall}")`;
      card.append(pic, el("div", "s-name", d.name + (d.primary && p.displays.length > 1 && !/principal/i.test(d.name) ? " (principal)" : "")),
        el("div", "s-sub", `${d.width} × ${d.height}${d.hz ? ` · ${d.hz} Hz` : ""}`),
        el("div", "s-sub", `Échelle ${Math.round(d.scale * 100)} %`));
      return card;
    }),
  );
  const disp = el("button", "btn", "Réglages des écrans…");
  disp.addEventListener("click", () => void invoke("launcher_open", { target: "ms-settings:display" }).catch(() => {}));
  const under = el("div", "under");
  under.append(disp);
  $("screens").append(under);

  // Stockage : une barre par disque, comme sur Mac.
  $("drives").replaceChildren(
    ...p.drives.map((d) => {
      const used = d.total - d.free;
      const row = el("div", "drive");
      const icon = el("div", `d-icon${d.system ? " sys" : ""}`);
      const txt = el("div", "d-text");
      const pct = Math.round((used / d.total) * 100);
      const bar = el("div", "d-bar");
      const fill = el("i");
      fill.style.width = "0%";
      bar.append(fill);
      requestAnimationFrame(() => requestAnimationFrame(() => (fill.style.width = `${pct}%`)));
      bar.classList.toggle("full", pct >= 90);
      txt.append(
        el("div", "d-name", `${d.label || (d.system ? "Windows" : "Disque")} (${d.letter})`),
        el("div", "d-sub", `${go(d.free)} disponibles sur ${go(d.total)}`),
        bar,
      );
      row.append(icon, txt);
      return row;
    }),
  );
}

async function load() {
  const [info, wallPath] = await Promise.all([invoke<PcInfo>("pc_info"), invoke<string | null>("wallpaper_path").catch(() => null)]);
  render(info, wallPath ? convertFileSrc(wallPath) : null);
}

document.querySelectorAll<HTMLButtonElement>("#seg button").forEach((b) =>
  b.addEventListener("click", () => {
    document.querySelectorAll("#seg button").forEach((x) => x.classList.toggle("on", x === b));
    document.querySelectorAll<HTMLElement>(".tab").forEach((t) => t.classList.toggle("on", t.dataset.tab === b.dataset.tab));
  }),
);
const close = () => void win.hide();
$("close").addEventListener("click", close);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" || (e.ctrlKey && e.key.toLowerCase() === "w")) close();
});
$("more").addEventListener("click", () => void invoke("launcher_open", { target: "msinfo32.exe" }).catch(() => {}));
$("update").addEventListener("click", () => void invoke("launcher_open", { target: "ms-settings:windowsupdate" }).catch(() => {}));
document.addEventListener("contextmenu", (e) => e.preventDefault());
void on("about://show", () => {
  // Petite apparition à chaque ouverture, comme une fenêtre du Mac.
  const w = $("win");
  w.style.animation = "none";
  void w.offsetWidth;
  w.style.animation = "";
  void load();
});
void load();
