// Widgets de bureau façon macOS Sonoma : cartes en verre dépoli (fond d'écran flouté),
// mode édition (déplacer avec aimantation, taille S/M/L, ajouter, retirer).
import "../../styles/base.css";
import "./widgets.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { api, EVENTS, on, onModuleOptions, WINDOW_LABEL, type CalendarEvent, type DevicesState, type MusicState, type Weather } from "../../core/api";
import { initTheme } from "../../core/theme";
import { positionOf } from "../../core/lyrics";
import { describe } from "../island/panels";
import { icon } from "../../core/icons";
import { renderFace, type Face } from "../../core/clockface";

// Style du widget horloge (Réglages › Écran verrouillé) : aiguilles ou l'un des styles numériques.
let deskClock: Face | "analog" = "analog";

type Size = "s" | "m" | "l";
type Kind = "clock" | "weather" | "calendar" | "system" | "notes" | "music" | "batteries";
interface W { id: string; type: Kind; x: number; y: number; size: Size }

const S = 164; // petit carré
const GAP = 16;
const DIM: Record<Size, [number, number]> = { s: [S, S], m: [S * 2 + GAP, S], l: [S * 2 + GAP, S * 2 + GAP] };
const SNAP = 8;

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const board = $("board");
const menu = $("menu");
const gallery = $("gallery");

let layout: W[] = [];
let editing = false;
const els = new Map<string, HTMLElement>();
const pad2 = (n: number) => String(n).padStart(2, "0");

// ---------------------------------------------------------------- données partagées
let weather: Weather | null = null;
let events: CalendarEvent[] = [];
let music: MusicState | null = null;
let art: string | null = null;
let devices: DevicesState = { camera: [], microphone: [], batteries: [] };
let stats = { cpu: 0, ram: 0, ramUsed: 0, ramTotal: 0, disk: 0, diskFree: 0, uptime: 0 };

// ---------------------------------------------------------------- verre dépoli (fond d'écran)
let wp: { url: string; w: number; h: number } | null = null;

async function loadWallpaper() {
  const p = await invoke<string | null>("wallpaper_path").catch(() => null);
  if (!p) {
    document.documentElement.classList.add("nowp");
    return;
  }
  const url = convertFileSrc(p);
  const img = new Image();
  img.onload = () => {
    wp = { url, w: img.naturalWidth, h: img.naturalHeight };
    document.documentElement.classList.remove("nowp");
    document.documentElement.style.setProperty("--wp", `url("${url}")`);
    positionAll();
  };
  img.onerror = () => document.documentElement.classList.add("nowp");
  img.src = url;
}

/** Cale le fond d'écran (mode « remplir ») derrière chaque carte, comme s'il était vu à travers. */
function positionGlass(el: HTMLElement, x: number, y: number) {
  if (!wp) return;
  const sw = window.screen.width;
  const sh = window.screen.height;
  const k = Math.max(sw / wp.w, sh / wp.h);
  const bw = wp.w * k;
  const bh = wp.h * k;
  // La fenêtre commence en haut à gauche de l'écran (zone utile, barre des tâches en bas).
  const ox = (sw - bw) / 2 - x;
  const oy = (sh - bh) / 2 - y;
  el.style.setProperty("--bw", `${bw}px`);
  el.style.setProperty("--bh", `${bh}px`);
  el.style.setProperty("--bx", `${ox}px`);
  el.style.setProperty("--by", `${oy}px`);
}

function positionAll() {
  for (const w of layout) {
    const el = els.get(w.id);
    if (el) positionGlass(el, w.x, w.y);
  }
}

// ---------------------------------------------------------------- rendu des contenus

const NOTE = icon("note", "note");
const PLAY = icon("play");
const PAUSE = icon("pause");
const PREV = icon("prev");
const NEXT = icon("next");

function clockSvg(size: number) {
  const r = size / 2;
  let ticks = "";
  for (let i = 0; i < 12; i++) {
    const a = (i * Math.PI) / 6;
    const n = i === 0 ? 12 : i;
    ticks += `<text class="num" x="${r + Math.sin(a) * r * 0.74}" y="${r - Math.cos(a) * r * 0.74}">${n}</text>`;
  }
  return `<svg viewBox="0 0 ${size} ${size}"><circle class="face" cx="${r}" cy="${r}" r="${r - 2}"/>${ticks}
    <line class="hh" data-h x1="${r}" y1="${r}" x2="${r}" y2="${r * 0.48}" stroke-width="4"/>
    <line class="mm" data-m x1="${r}" y1="${r}" x2="${r}" y2="${r * 0.22}" stroke-width="2.6"/>
    <line class="ss" data-s x1="${r}" y1="${r * 1.12}" x2="${r}" y2="${r * 0.16}"/>
    <circle class="hub" cx="${r}" cy="${r}" r="3"/></svg>`;
}

function updateClocks() {
  const d = new Date();
  const s = d.getSeconds();
  const m = d.getMinutes() + s / 60;
  const h = (d.getHours() % 12) + m / 60;
  document.querySelectorAll<SVGSVGElement>(".clock svg").forEach((svg) => {
    const vb = svg.viewBox.baseVal.width / 2;
    const rot = (sel: string, deg: number) => svg.querySelector(sel)?.setAttribute("transform", `rotate(${deg} ${vb} ${vb})`);
    rot("[data-h]", h * 30);
    rot("[data-m]", m * 6);
    rot("[data-s]", s * 6);
  });
  document.querySelectorAll<HTMLElement>("[data-digital]").forEach((el) => (el.textContent = `${pad2(d.getHours())}:${pad2(d.getMinutes())}`));
  if (deskClock !== "analog") document.querySelectorAll<HTMLElement>("[data-face]").forEach((el) => {
    renderFace(el, deskClock as Face, d, true);
    el.classList.add("clock-face");
  });
}

const DAYS = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
const MONTHS = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

function calGrid() {
  const now = new Date();
  const first = new Date(now.getFullYear(), now.getMonth(), 1);
  const start = (first.getDay() + 6) % 7;
  const days = new Date(now.getFullYear(), now.getMonth() + 1, 0).getDate();
  let html = ["L", "M", "M", "J", "V", "S", "D"].map((d) => `<span class="dow">${d}</span>`).join("");
  for (let i = 0; i < 42; i++) {
    const n = i - start + 1;
    if (i >= 35 && n > days) break;
    const date = new Date(now.getFullYear(), now.getMonth(), n);
    const out = n < 1 || n > days;
    html += `<span class="d${out ? " out" : ""}${!out && n === now.getDate() ? " today" : ""}">${date.getDate()}</span>`;
  }
  return `<div class="cal-head">${MONTHS[now.getMonth()]}</div><div class="cal-grid">${html}</div>`;
}

function eventsList(max: number) {
  const now = Date.now();
  const next = events.filter((e) => e.end > now).slice(0, max);
  if (!next.length) return `<div class="muted" style="margin-top:8px">Aucun événement</div>`;
  return next.map((e) => {
    const s = new Date(e.start);
    const today = s.toDateString() === new Date().toDateString();
    const when = e.allDay ? (today ? "Aujourd'hui" : DAYS[s.getDay()]) : `${today ? "" : DAYS[s.getDay()] + " "}${pad2(s.getHours())}:${pad2(s.getMinutes())}`;
    const t = document.createElement("span");
    t.textContent = e.title;
    return `<div class="ev"><i></i><div class="col" style="min-width:0"><b>${t.innerHTML}</b><span class="muted">${when}</span></div></div>`;
  }).join("");
}

/** Couleur du ciel du widget météo (comme l'app Météo du Mac). */
function sky(code: number, isDay: boolean) {
  if (!isDay) return "night";
  if (code <= 2) return "day";
  if (code === 3 || code === 45 || code === 48) return "cloud";
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) return "snow";
  return "rain";
}
/** Icône météo : soleil jaune quand il fait beau, blanche sinon. */
const wxIcon = (code: number, isDay: boolean) => `<span class="wx-g${code <= 1 && isDay ? " sun" : ""}">${describe(code, isDay).svg}</span>`;

function ring(label: string, pct: number, color: string) {
  const c = 2 * Math.PI * 21;
  return `<div class="ring"><svg viewBox="0 0 52 52"><circle class="bg" cx="26" cy="26" r="21"/><circle class="fg" cx="26" cy="26" r="21" stroke="${color}"
    stroke-dasharray="${c}" stroke-dashoffset="${c * (1 - Math.min(100, pct) / 100)}"/></svg><span class="pct">${Math.round(pct)}%</span>${label}</div>`;
}

function content(w: W): string {
  const [, h] = DIM[w.size];
  switch (w.type) {
    case "clock":
      if (deskClock !== "analog") return `<div class="clock-face" data-face style="--cf:${w.size === "s" ? 46 : w.size === "m" ? 64 : 92}px"></div>`;
      if (w.size === "s") return `<div class="clock">${clockSvg(132)}</div>`;
      return `<div class="row fill"><div class="clock" style="width:${h - 32}px">${clockSvg(132)}</div>
        <div class="col"><span class="lbl">${DAYS[new Date().getDay()]} ${new Date().getDate()} ${MONTHS[new Date().getMonth()]}</span><span class="big" data-digital></span></div></div>`;
    case "calendar":
      if (w.size === "s") return calGrid();
      return `<div class="row fill" style="align-items:flex-start;gap:16px"><div style="width:${S - 32}px">${calGrid()}</div><div class="col" style="flex:1;min-width:0">
        <span class="lbl">À venir</span>${eventsList(w.size === "l" ? 9 : 3)}</div></div>`;
    case "weather": {
      if (!weather) return `<span class="lbl">Météo</span><div class="muted" style="margin-top:10px">Indisponible</div>`;
      const d = describe(weather.code, weather.isDay);
      const today = weather.days[0];
      const head = `<div class="row between"><div class="col"><span class="lbl">${weather.place.split(",")[0]}</span><span class="big">${Math.round(weather.temperature)}°</span></div><span class="wx-ico">${wxIcon(weather.code, weather.isDay)}</span></div>
        <div class="muted">${d.label}</div>${today ? `<div class="muted">Max. ${Math.round(today.max)}° Min. ${Math.round(today.min)}°</div>` : ""}`;
      if (w.size === "s") return head;
      // Avec les prévisions, la ligne Max/Min du jour fait doublon et poussait les températures des
      // jours hors du widget : on la retire.
      const headWide = `<div class="row between"><div class="col"><span class="lbl">${weather.place.split(",")[0]}</span><span class="big">${Math.round(weather.temperature)}°</span></div><span class="wx-ico">${wxIcon(weather.code, weather.isDay)}</span></div>
        <div class="muted">${d.label}</div>`;
      const days = weather.days.slice(0, 5).map((x) => {
        const dd = new Date(x.date);
        return `<div class="day"><span class="muted">${DAYS[dd.getDay()]}</span>${wxIcon(x.code, true)}<b>${Math.round(x.max)}°</b><span class="muted">${Math.round(x.min)}°</span></div>`;
      }).join("");
      return headWide + `<div class="days">${days}</div>`;
    }
    case "system": {
      const rings = ring("CPU", stats.cpu, "#5ac8fa") + ring("RAM", stats.ram, "#ffd60a") + (w.size !== "s" ? ring("Disque", stats.disk, "#30d158") : "");
      if (w.size === "s") return `<div class="rings">${ring("CPU", stats.cpu, "#5ac8fa")}${ring("RAM", stats.ram, "#ffd60a")}</div>`;
      return `<span class="lbl">Système</span><div class="rings" style="height:auto;margin-top:10px">${rings}</div>
        <div class="muted" style="margin-top:6px">${stats.diskFree.toFixed(0)} Go libres sur le disque</div>`;
    }
    case "notes":
      return `<span class="lbl">Notes</span><textarea class="notes" data-notes="${w.id}" placeholder="Écris ici…"></textarea>`;
    case "music": {
      if (!music?.hasSession || !(music.title || music.artist)) return `<span class="lbl">Musique</span><div class="muted" style="margin-top:10px">Rien en lecture</div>`;
      const sz = w.size === "s" ? 64 : 92;
      const pos = music.duration > 0 ? Math.min(1, positionOf(music) / music.duration) : 0;
      const ctl = `<div class="ctl"><button data-mc="prev">${PREV}</button><button data-mc="toggle">${music.playing ? PAUSE : PLAY}</button><button data-mc="next">${NEXT}</button></div>`;
      if (w.size === "s") {
        return `<div class="art" style="width:${sz}px;height:${sz}px;background-image:${art ? `url('${art}')` : "none"}">${art ? "" : NOTE}</div>
          <div class="ellipsis" style="margin-top:8px;font-weight:600"></div>${ctl}`;
      }
      return `<div class="row"><div class="art" style="width:${sz}px;height:${sz}px;background-image:${art ? `url('${art}')` : "none"}">${art ? "" : NOTE}</div>
        <div class="col" style="min-width:0;flex:1"><b class="ellipsis" data-mt></b><span class="muted ellipsis" data-ma></span>${ctl}</div></div>
        <div class="bar"><i style="transform:scaleX(${pos})"></i></div>`;
    }
    case "batteries": {
      if (!devices.batteries.length) return `<span class="lbl">Batteries</span><div class="muted" style="margin-top:10px">Aucun appareil</div>`;
      return `<span class="lbl">Batteries</span>` + devices.batteries.map((b) => {
        const c = b.level <= 15 ? "#ff453a" : b.level <= 30 ? "#ff9f0a" : "#30d158";
        const n = document.createElement("span");
        n.textContent = b.name;
        return `<div class="bat"><div class="bt"><span class="n">${n.innerHTML}</span><b>${b.level} %</b></div><span class="g"><i style="width:${b.level}%;background:${c}"></i></span></div>`;
      }).join("");
    }
  }
}

/** Les textes venus de l'extérieur (titres) sont posés en textContent, jamais en HTML. */
function fillTexts(w: W, el: HTMLElement) {
  if (w.type === "weather") {
    if (weather) el.dataset.sky = sky(weather.code, weather.isDay);
    else delete el.dataset.sky;
  }
  if (w.type === "music" && music) {
    const t = el.querySelector<HTMLElement>("[data-mt]") ?? el.querySelector<HTMLElement>(".ellipsis");
    if (t) t.textContent = music.title || music.appName;
    const a = el.querySelector<HTMLElement>("[data-ma]");
    if (a) a.textContent = music.artist;
  }
  if (w.type === "notes") {
    const ta = el.querySelector<HTMLTextAreaElement>("textarea");
    if (ta) {
      ta.value = localStorage.getItem(`sola-note-${w.id}`) ?? "";
      let t = 0;
      ta.addEventListener("input", () => {
        clearTimeout(t);
        t = window.setTimeout(() => localStorage.setItem(`sola-note-${w.id}`, ta.value), 300);
      });
    }
  }
  el.querySelectorAll<HTMLButtonElement>("[data-mc]").forEach((b) =>
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      void api.musicControl(b.dataset.mc as "prev" | "toggle" | "next");
    }),
  );
}

/** Redessine le contenu d'un type de widget (sauf les notes en cours d'écriture). */
function refresh(kind: Kind) {
  for (const w of layout) {
    if (w.type !== kind) continue;
    const el = els.get(w.id);
    const c = el?.querySelector<HTMLElement>(".c");
    if (!el || !c) continue;
    if (kind === "notes" && c.contains(document.activeElement)) continue;
    c.innerHTML = content(w);
    fillTexts(w, el);
  }
  if (kind === "clock") updateClocks();
}

// ---------------------------------------------------------------- tableau

function build(w: W) {
  const el = document.createElement("div");
  el.className = "w";
  el.dataset.id = w.id;
  el.innerHTML = `<button class="rm" title="Retirer">−</button><div class="c"></div>
    <div class="sizes"><button data-s="s">S</button><button data-s="m">M</button><button data-s="l">L</button></div>`;
  el.querySelector(".rm")!.addEventListener("click", (e) => {
    e.stopPropagation();
    remove(w.id);
  });
  el.querySelectorAll<HTMLButtonElement>("[data-s]").forEach((b) =>
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      resize(w.id, b.dataset.s as Size);
    }),
  );
  el.addEventListener("pointerdown", (e) => startDrag(e, w.id));
  el.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    openMenu(e.clientX, e.clientY, w.id);
  });
  return el;
}

function render() {
  const keep = new Set(layout.map((w) => w.id));
  for (const [id, el] of els) if (!keep.has(id)) { el.remove(); els.delete(id); }
  for (const w of layout) {
    let el = els.get(w.id);
    if (!el) {
      el = build(w);
      els.set(w.id, el);
      board.append(el);
    }
    const [wd, ht] = DIM[w.size];
    Object.assign(el.style, { left: `${w.x}px`, top: `${w.y}px`, width: `${wd}px`, height: `${ht}px` });
    el.querySelectorAll<HTMLElement>("[data-s]").forEach((b) => b.classList.toggle("on", b.dataset.s === w.size));
    positionGlass(el, w.x, w.y);
    const c = el.querySelector<HTMLElement>(".c")!;
    c.innerHTML = content(w);
    fillTexts(w, el);
  }
  updateClocks();
  sendRects();
}

function sendRects() {
  const rects = editing ? [] : layout.map((w) => ({ x: w.x, y: w.y, w: DIM[w.size][0], h: DIM[w.size][1] }));
  void invoke("widgets_set_rects", { label: WINDOW_LABEL, rects });
}

const save = () => void api.setModuleOptions("widgets", { layout });

function remove(id: string) {
  const el = els.get(id);
  el?.animate([{ opacity: 1, transform: "scale(1)" }, { opacity: 0, transform: "scale(0.85)" }], { duration: 180, easing: "ease-in" }).finished.then(() => {
    layout = layout.filter((w) => w.id !== id);
    render();
    save();
  });
}

function resize(id: string, size: Size) {
  const w = layout.find((x) => x.id === id);
  if (!w) return;
  w.size = size;
  clamp(w);
  render();
  save();
}

function clamp(w: W) {
  const [wd, ht] = DIM[w.size];
  w.x = Math.max(8, Math.min(window.innerWidth - wd - 8, w.x));
  w.y = Math.max(8, Math.min(window.innerHeight - ht - 8, w.y));
}

/** Première place libre (en colonnes depuis la gauche), pour un nouveau widget. */
function freeSpot(size: Size): [number, number] {
  const [wd, ht] = DIM[size];
  const hit = (x: number, y: number) => layout.some((o) => {
    const [ow, oh] = DIM[o.size];
    return x < o.x + ow + GAP && x + wd + GAP > o.x && y < o.y + oh + GAP && y + ht + GAP > o.y;
  });
  for (let x = 40; x < window.innerWidth - wd; x += S + GAP) {
    for (let y = 80; y < window.innerHeight - ht; y += 24) if (!hit(x, y)) return [x, y];
  }
  return [40, 80];
}

// ---------------------------------------------------------------- édition

function setEditing(on: boolean) {
  editing = on;
  document.body.classList.toggle("editing", on);
  $("editbar").hidden = !on;
  if (!on) gallery.hidden = true;
  void invoke("widgets_edit", { on });
  sendRects();
}

let drag: { id: string; dx: number; dy: number; el: HTMLElement } | null = null;

function startDrag(e: PointerEvent, id: string) {
  if (!editing || e.button !== 0 || (e.target as HTMLElement).closest("button,textarea")) return;
  const w = layout.find((x) => x.id === id)!;
  const el = els.get(id)!;
  drag = { id, dx: e.clientX - w.x, dy: e.clientY - w.y, el };
  el.classList.add("dragging");
  el.setPointerCapture(e.pointerId);
}

document.addEventListener("pointermove", (e) => {
  if (!drag) return;
  const w = layout.find((x) => x.id === drag!.id)!;
  w.x = e.clientX - drag.dx;
  w.y = e.clientY - drag.dy;
  clamp(w);
  drag.el.style.left = `${w.x}px`;
  drag.el.style.top = `${w.y}px`;
  positionGlass(drag.el, w.x, w.y);
});

document.addEventListener("pointerup", () => {
  if (!drag) return;
  const w = layout.find((x) => x.id === drag!.id)!;
  // Aimantation sur une grille fine (alignements faciles, comme sur Mac).
  w.x = Math.round(w.x / SNAP) * SNAP;
  w.y = Math.round(w.y / SNAP) * SNAP;
  drag.el.classList.remove("dragging");
  drag = null;
  render();
  save();
});

const GALLERY: [Kind, string, string, Size][] = [
  ["clock", "Horloge", "clock", "s"],
  ["weather", "Météo", "cloud-sun", "m"],
  ["calendar", "Calendrier", "calendar", "m"],
  ["system", "Système", "chart", "m"],
  ["notes", "Notes", "notes", "s"],
  ["music", "Musique", "music", "m"],
  ["batteries", "Batteries", "battery", "s"],
];

function openGallery() {
  gallery.replaceChildren(
    ...GALLERY.map(([kind, name, glyph, size]) => {
      const b = document.createElement("button");
      b.className = "gi";
      b.innerHTML = `${icon(glyph)}<span></span>`;
      b.querySelector("span")!.textContent = name;
      b.addEventListener("click", () => {
        const [x, y] = freeSpot(size);
        layout.push({ id: `w${Date.now()}`, type: kind, x, y, size });
        gallery.hidden = true;
        render();
        save();
      });
      return b;
    }),
  );
  gallery.hidden = !gallery.hidden;
}

function openMenu(x: number, y: number, id: string) {
  const w = layout.find((l) => l.id === id);
  const items: (["item", string, () => void] | ["sep"])[] = [
    ["item", editing ? "Terminer la modification" : "Modifier les widgets", () => setEditing(!editing)],
    ["sep"],
    ["item", "Petit", () => resize(id, "s")],
    ["item", "Moyen", () => resize(id, "m")],
    ["item", "Grand", () => resize(id, "l")],
    ["sep"],
    ["item", "Retirer ce widget", () => remove(id)],
  ];
  if (!w) return;
  menu.replaceChildren(
    ...items.map((it) => {
      const d = document.createElement("div");
      if (it[0] === "sep") d.className = "ms";
      else {
        d.className = "mi";
        d.textContent = it[1];
        d.addEventListener("click", (e) => {
          e.stopPropagation();
          menu.hidden = true;
          it[2]();
        });
      }
      return d;
    }),
  );
  menu.hidden = false;
  menu.style.left = `${Math.min(x, window.innerWidth - 220)}px`;
  menu.style.top = `${Math.min(y, window.innerHeight - 220)}px`;
}

document.addEventListener("click", () => (menu.hidden = true));
document.addEventListener("contextmenu", (e) => e.preventDefault());
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    menu.hidden = true;
    if (editing) setEditing(false);
  }
});
$("done").addEventListener("click", () => setEditing(false));
$("add").addEventListener("click", (e) => {
  e.stopPropagation();
  openGallery();
});
$("dim").addEventListener("click", () => setEditing(false));

// ---------------------------------------------------------------- démarrage

async function main() {
  // Comme macOS Sonoma : widgets discrets quand une appli est au premier plan, en couleur sur le bureau.
  document.documentElement.classList.add("desk");
  await on<boolean>("widgets://desktop", (d) => document.documentElement.classList.toggle("desk", d));
  await initTheme();
  const o = await api.moduleOptions<{ layout: W[] }>("widgets");
  layout = (o.layout ?? []).map((w) => ({ ...w }));
  await onModuleOptions<{ layout: W[] }>("widgets", (n) => {
    if (drag || !n.layout) return;
    layout = n.layout.map((w) => ({ ...w }));
    render();
  });

  // D'abord écouter, puis lire l'état : une mise à jour arrivée entre les deux n'est plus perdue
  // (la météo restait « Indisponible » 15 min après un démarrage).
  await on<Weather | null>(EVENTS.weather, (w) => { weather = w; refresh("weather"); });
  await on<CalendarEvent[]>(EVENTS.calendar, (e) => { events = e; refresh("calendar"); });
  await on<MusicState>(EVENTS.music, (m) => { music = m; refresh("music"); });
  await on<{ dataUrl: string | null }>(EVENTS.musicArt, (x) => { art = x.dataUrl; refresh("music"); });
  await on<DevicesState>(EVENTS.devices, (d) => { devices = d; refresh("batteries"); });
  weather = await api.weatherState();
  events = await api.calendarEvents();
  music = await api.musicState();
  const a = await api.musicArt();
  art = a;
  devices = await api.devicesState();
  await on<typeof stats>("sola://system", (s) => { stats = s; refresh("system"); });

  const applyStage = (st: { deskClock?: string }) => {
    const v = (st.deskClock ?? "analog") as Face | "analog";
    if (v === deskClock) return;
    deskClock = v;
    render();
    updateClocks();
  };
  await on<{ deskClock?: string }>("sola://stage", applyStage);
  deskClock = (await invoke<{ deskClock?: string }>("stage_get").catch(() => ({ deskClock: "analog" }))).deskClock as Face | "analog" ?? "analog";

  await loadWallpaper();
  render();
  // Horloge chaque seconde, calendrier à minuit, fond d'écran toutes les 5 min (s'il change).
  setInterval(updateClocks, 1000);
  setInterval(() => refresh("calendar"), 60_000);
  setInterval(() => void loadWallpaper(), 300_000);
  window.addEventListener("resize", () => { positionAll(); sendRects(); });
}

void main();
