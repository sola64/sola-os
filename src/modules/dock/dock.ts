// Dock façon macOS : grossissement magnétique (courbe en cloche, un ressort par icône),
// applis épinglées (= tes favoris) + applis ouvertes, point sous les applis ouvertes,
// rebond au lancement jusqu'à l'ouverture de la fenêtre, bulle de nom, menu clic droit,
// masquage automatique, Liquid Glass.
import "../../styles/base.css";
import "./dock.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { api, EVENTS, on, onModuleOptions, WINDOW_LABEL, type Favorite } from "../../core/api";
import { initTheme, motionReduced, onTheme } from "../../core/theme";
import { Spring, themedSpring, type SpringConfig } from "../../core/spring";
import { createGlass, type Rect } from "../../core/glass";
import { genericApp, icon } from "../../core/icons";
import { resetAppIcons, setAppIcon } from "../../core/appicon";

interface DockOptions {
  iconSize: number;
  magnify: number;
  autohide: boolean;
  showMinimized?: boolean;
  showRunning: boolean;
  bottomMargin: number;
  bgOpacity: number;
  glass: boolean;
  captureVisible: boolean;
  glassBlur: number;
  glassRefraction: number;
  stacks: string[];
  position?: Side;
}

interface WinInfo {
  hwnd: string;
  title: string;
  exe: string;
  minimized: boolean;
  foreground: boolean;
}

interface Item {
  key: string;
  kind: "start" | "pinned" | "running" | "system" | "stack" | "minwin";
  /** Fenêtre réduite (kind « minwin ») : sa fenêtre et son icône d'appli (la miniature est dans icon). */
  hwnd?: string;
  appIcon?: string | null;
  action?: string; // groupe système : réglages rapides, notifications, bureau, corbeille
  name: string;
  icon: string | null;
  fav?: Favorite;
  exe?: string; // exe à relier aux fenêtres
  windows: WinInfo[];
  el: HTMLElement;
  spring: Spring;
}

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const wrap = $("wrap");
const dock = $("dock");
const itemsEl = $("items");
const tip = $("tip");
const previews = $("previews");
const menu = $("menu");

const PAD = 5; // marge intérieure de la barre (px)
const GAP = 4; // espace entre deux icônes (2 × margin)
const SEP_W = 15;

let opts: DockOptions = {
  iconSize: 40,
  magnify: 60,
  autohide: false,
  showRunning: true,
  bottomMargin: 6,
  bgOpacity: 45,
  glass: true,
  captureVisible: false,
  glassBlur: 0.45,
  glassRefraction: 0.6,
  stacks: ["downloads"],
};
let favorites: Favorite[] = [];
let windows: WinInfo[] = [];
let items: Item[] = [];
let seps: number[] = []; // un séparateur est inséré avant chacun de ces index
let lastSignature = "";
let trashIcon: string | null = null;
let mouseX: number | null = null;
let hovered = false;
let hidden = false; // masquage auto
let fullscreen = false;
let menuOpen = false;
let springConfig: SpringConfig = { stiffness: 520, damping: 38 };
const springs = new Map<string, Spring>();
const appInfo = new Map<string, { name: string; icon: string | null }>();
const bouncing = new Map<string, number>(); // clé → fin du rebond (ms)
const attention = new Set<string>(); // fenêtres (hwnd) qui réclament l'attention

const lower = (s?: string | null) => (s ?? "").toLowerCase();

// ---------------------------------------------------------------- Dock à gauche / à droite
// Le Dock est toujours construit comme une barre horizontale en bas (repère « barre ») ; sur un
// côté, ce repère est tourné d'un quart de tour (#rot) et les icônes sont redressées en CSS.
// Les bulles, menus, aperçus et piles restent hors rotation, placés en coordonnées de fenêtre.
type Side = "bottom" | "left" | "right";
let side: Side = "bottom";
const rot = $("rot");
/** Longueur (le long du Dock) et épaisseur du repère « barre ». */
const vw = () => (side === "bottom" ? window.innerWidth : window.innerHeight);
const vh = () => (side === "bottom" ? window.innerHeight : window.innerWidth);
/** Point de la fenêtre → repère « barre ». */
function pt(cx: number, cy: number) {
  if (side === "left") return { x: cy, y: window.innerWidth - cx };
  if (side === "right") return { x: window.innerHeight - cy, y: cx };
  return { x: cx, y: cy };
}
interface Box { left: number; right: number; top: number; bottom: number; width: number; height: number }
/** Rectangle d'un élément (à l'écran) → repère « barre ». */
function rr(el: Element): Box {
  const r = el.getBoundingClientRect();
  if (side === "bottom") return r;
  const a = pt(r.left, r.top);
  const b = pt(r.right, r.bottom);
  const left = Math.min(a.x, b.x), right = Math.max(a.x, b.x), top = Math.min(a.y, b.y), bottom = Math.max(a.y, b.y);
  return { left, right, top, bottom, width: right - left, height: bottom - top };
}
/** Rectangle du repère « barre » → fenêtre (zone cliquable envoyée au Rust). */
function toWin(r: Rect): Rect {
  if (side === "left") return { x: window.innerWidth - r.y - r.h, y: r.x, w: r.h, h: r.w };
  if (side === "right") return { x: r.y, y: window.innerHeight - r.x - r.w, w: r.h, h: r.w };
  return r;
}
/** Place le repère tourné sur le bord choisi. */
function orient() {
  const root = document.documentElement;
  root.classList.toggle("side-left", side === "left");
  root.classList.toggle("side-right", side === "right");
  if (side === "bottom") {
    rot.style.cssText = "";
    return;
  }
  const W = window.innerHeight, H = window.innerWidth;
  rot.style.width = `${W}px`;
  rot.style.height = `${H}px`;
  rot.style.transform = side === "left" ? `translateX(${H}px) rotate(90deg)` : `translateY(${W}px) rotate(-90deg)`;
}
/** Place un panneau (bulle, menu, aperçus, pile) à côté d'une zone de l'écran, vers l'intérieur. */
function placeBeside(el: HTMLElement, a: { left: number; right: number; top: number; bottom: number }, gap: number) {
  const w = el.offsetWidth, h = el.offsetHeight;
  const iw = window.innerWidth, ih = window.innerHeight;
  const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi));
  if (side === "bottom") {
    el.style.left = `${clamp((a.left + a.right) / 2 - w / 2, 8, iw - w - 8)}px`;
    el.style.top = `${Math.max(4, a.top - h - gap)}px`;
  } else {
    el.style.top = `${clamp((a.top + a.bottom) / 2 - h / 2, 8, ih - h - 8)}px`;
    el.style.left = `${side === "left" ? Math.min(iw - w - 4, a.right + gap) : Math.max(4, a.left - w - gap)}px`;
  }
}
/** Zone d'ancrage d'une icône : sa place le long du Dock, et le bord intérieur de la barre. */
function anchorOf(el: Element) {
  const r = el.getBoundingClientRect();
  const b = dock.getBoundingClientRect();
  if (side === "bottom") return { left: r.left, right: r.right, top: b.top, bottom: b.bottom };
  return { left: b.left, right: b.right, top: r.top, bottom: r.bottom };
}
/** Déplacement « vers l'intérieur de l'écran » (lancement d'une appli). */
const inward = (d: number) => (side === "left" ? `translateX(${d}px)` : side === "right" ? `translateX(${-d}px)` : `translateY(${-d}px)`);

// ---------------------------------------------------------------- Liquid Glass

let barRect: Rect = { x: 0, y: 0, w: 0, h: 0 };
const glass = createGlass({
  name: "dock",
  root: $("glass-root"),
  bg: $("glass-bg") as HTMLCanvasElement,
  shell: $("glass-shell"),
  host: dock,
  // Bande FIXE en bas de la fenêtre (toute la largeur) : si elle suivait la largeur de la barre
  // pendant le grossissement, le canvas serait vidé/redimensionné à chaque image → scintillement.
  captureRect: () => {
    const m = 18;
    const h = opts.iconSize + 2 * PAD + opts.bottomMargin + m;
    return { x: 0, y: window.innerHeight - h, w: window.innerWidth, h };
  },
});

// ---------------------------------------------------------------- éléments

// Groupe système (remplace la barre Windows) : glyphes dans des tuiles, comme les icônes du Mac.
const SYS_SVG: Record<string, string> = {
  quick: icon("sliders"),
  notifications: icon("bell"),
  desktop: icon("desktop"),
};

// Symbole dans le dossier, selon la pile.
const STACK_GLYPHS: Record<string, string> = {
  downloads: '<path d="M12 10.5v5.5M9.5 13.5L12 16l2.5-2.5" stroke-linecap="round"/>',
  documents: '<path d="M9.5 11.5h5M9.5 14h5M9.5 16.5h3" stroke-linecap="round"/>',
  desktop: '<rect x="8.5" y="10.5" width="7" height="4.6" rx="0.8"/><path d="M10.8 17h2.4" stroke-linecap="round"/>',
  pictures: '<rect x="8.5" y="10.5" width="7" height="6" rx="1"/><path d="M8.8 15.8l2.2-2.2 1.6 1.6 1-1 1.7 1.7" stroke-linejoin="round"/>',
};
const stackSvg = (f: string) =>
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>' + (STACK_GLYPHS[f] ?? "") + "</svg>";
const STACK_NAMES: Record<string, string> = { downloads: "Téléchargements", documents: "Documents", desktop: "Bureau", pictures: "Images" };
const stackName = (f: string) => STACK_NAMES[f] ?? f.split(/[\\/]/).filter(Boolean).pop() ?? f;

const START_SVG =
  '<svg viewBox="0 0 24 24"><rect x="4" y="4" width="6.5" height="6.5" rx="1.8"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.8"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.8"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.8"/></svg>';

function springFor(key: string) {
  let s = springs.get(key);
  if (!s) {
    s = new Spring(0, springConfig); // nouvelle icône : elle « pousse » depuis zéro
    springs.set(key, s);
  }
  return s;
}

function makeEl(it: Omit<Item, "el" | "spring">) {
  const el = document.createElement("div");
  el.className = `item ${it.kind}`;
  if (it.kind === "start") {
    const ph = document.createElement("div");
    ph.className = "ph";
    ph.innerHTML = START_SVG;
    el.append(ph);
  } else if (it.kind === "stack") {
    const ph = document.createElement("div");
    ph.className = "ph stack-ph";
    ph.innerHTML = stackSvg(it.action ?? "");
    el.append(ph);
  } else if (it.kind === "system" && it.action && SYS_SVG[it.action]) {
    const ph = document.createElement("div");
    ph.className = "ph";
    ph.innerHTML = SYS_SVG[it.action];
    el.append(ph);
  } else if (it.kind === "minwin") {
    // Fenêtre réduite : miniature de la fenêtre (instantané pris à la réduction), icône de l'appli en coin.
    const box = document.createElement("div");
    box.className = "min-box";
    if (it.icon) {
      const th = document.createElement("img");
      th.className = "min-thumb";
      th.src = convertFileSrc(it.icon);
      th.draggable = false;
      box.append(th);
    }
    if (it.appIcon) {
      const ic = document.createElement("img");
      ic.className = it.icon ? "min-ic" : "ico";
      setAppIcon(ic, it.appIcon);
      ic.draggable = false;
      box.append(ic);
    } else if (!it.icon) {
      box.innerHTML = genericApp();
    }
    el.append(box);
  } else if (it.icon) {
    const img = document.createElement("img");
    img.className = "ico";
    setAppIcon(img, it.icon);
    img.draggable = false;
    img.alt = "";
    el.append(img);
  } else {
    const ph = document.createElement("div");
    ph.className = "ph gen";
    ph.innerHTML = genericApp();
    el.append(ph);
  }
  const dot = document.createElement("i");
  dot.className = "dot";
  const badge = document.createElement("i");
  badge.className = "badge";
  el.append(dot, badge);
  return el;
}

function rebuild() {
  const next: Omit<Item, "el" | "spring">[] = [
    { key: "start", kind: "start", name: "Launchpad", icon: null, windows: [] },
  ];
  const claimed = new Set<string>();
  for (const f of favorites) {
    const exe = lower(f.target ?? (f.path.toLowerCase().endsWith(".exe") ? f.path : ""));
    const wins = exe ? windows.filter((w) => lower(w.exe) === exe) : [];
    if (exe) claimed.add(exe);
    next.push({ key: `fav:${f.id}`, kind: "pinned", name: f.name, icon: f.icon, fav: f, exe: exe || undefined, windows: wins });
  }
  seps = [];
  if (opts.showRunning) {
    const groups = new Map<string, WinInfo[]>();
    for (const w of windows) {
      const e = lower(w.exe);
      if (claimed.has(e)) continue;
      if (!groups.has(e)) groups.set(e, []);
      groups.get(e)!.push(w);
    }
    if (groups.size) seps.push(next.length);
    for (const [e, wins] of groups) {
      const info = appInfo.get(e);
      if (!info) void loadInfo(wins[0].exe);
      next.push({ key: `run:${e}`, kind: "running", name: info?.name ?? wins[0].title, icon: info?.icon ?? null, exe: e, windows: wins });
    }
  }

  // Groupe système à droite (comme la corbeille du Mac) : il remplace la barre Windows.
  seps.push(next.length);
  next.push({ key: "sys:quick", kind: "system", action: "quick", name: "Réglages rapides (son, Wi-Fi, batterie)", icon: null, windows: [] });
  next.push({ key: "sys:notifications", kind: "system", action: "notifications", name: "Notifications et calendrier", icon: null, windows: [] });
  next.push({ key: "sys:desktop", kind: "system", action: "desktop", name: "Afficher le bureau", icon: null, windows: [] });
  // Fenêtres réduites (comme sur Mac), juste avant les piles et la corbeille.
  if (opts.showMinimized !== false) {
    const mins = windows.filter((w) => w.minimized);
    if (mins.length) seps.push(next.length);
    for (const w of mins.slice(0, 8)) {
      const info = appInfo.get(lower(w.exe));
      next.push({ key: `min:${w.hwnd}`, kind: "minwin", hwnd: w.hwnd, name: w.title || info?.name || "", icon: minThumbs.get(w.hwnd) ?? null, appIcon: info?.icon ?? null, windows: [] });
    }
  }
  // Piles (comme le dossier Téléchargements du Mac), juste avant la corbeille.
  for (const f of opts.stacks ?? []) next.push({ key: `stack:${f}`, kind: "stack", action: f, name: stackName(f), icon: null, windows: [] });
  next.push({ key: "sys:trash", kind: "system", action: "trash", name: "Corbeille", icon: trashIcon, windows: [] });

  // On réutilise les éléments existants (et leurs ressorts) : pas de saut visuel.
  const old = new Map(items.map((i) => [i.key, i]));
  items = next.map((n) => {
    const prev = old.get(n.key);
    const sameIcon = prev && prev.icon === n.icon;
    const el = sameIcon ? prev.el : makeEl(n);
    el.classList.toggle("running", n.windows.length > 0);
    const wants = n.windows.some((w) => attention.has(w.hwnd));
    if (wants && !el.classList.contains("attention")) {
      el.classList.remove("attn-bounce");
      void el.offsetWidth;
      el.classList.add("attn-bounce");
    }
    el.classList.toggle("attention", wants);
    el.dataset.key = n.key;
    return { ...n, el, spring: springFor(n.key) };
  });
  for (const k of springs.keys()) if (!items.some((i) => i.key === k)) springs.delete(k);
  // Une appli dont la fenêtre vient d'apparaître arrête de rebondir.
  for (const it of items) if (it.windows.length && bouncing.has(it.key)) stopBounce(it.key);

  // On ne touche au DOM que si la suite d'icônes a vraiment changé (sinon : seulement les points).
  // Les titres de fenêtres changent sans arrêt (musique, onglets…) : reconstruire à chaque fois
  // détachait et rattachait toutes les icônes → scintillement.
  const signature = items.map((i) => i.key + "|" + (i.icon ?? "")).join(";") + "#" + seps.join(",");
  if (signature === lastSignature) {
    kick();
    return;
  }
  lastSignature = signature;
  const children: HTMLElement[] = [];
  items.forEach((it, i) => {
    if (seps.includes(i)) {
      const sep = document.createElement("div");
      sep.className = "sep";
      children.push(sep);
    }
    children.push(it.el);
  });
  itemsEl.replaceChildren(...children);
  kick();
}

async function loadInfo(exe: string) {
  const key = lower(exe);
  if (appInfo.has(key)) return;
  appInfo.set(key, { name: exe.split("\\").pop()?.replace(/\.exe$/i, "") ?? exe, icon: null });
  const info = await api.appInfo(exe);
  appInfo.set(key, { name: info.name || appInfo.get(key)!.name, icon: info.icon });
  rebuild();
}

// ---------------------------------------------------------------- grossissement (ressorts)

let raf = 0;
let last = 0;

function targets(): number[] {
  const base = opts.iconSize;
  const mag = opts.magnify / 100;
  if (mouseX == null || mag <= 0 || hidden) return items.map(() => base);
  // Centres des icônes à la taille de repos (référence stable, comme macOS).
  const baseW = items.length * (base + GAP) + seps.length * SEP_W + 2 * (PAD + 2);
  let x = vw() / 2 - baseW / 2 + PAD + 2;
  const R = base * 2.7; // rayon d'influence
  return items.map((_, i) => {
    if (seps.includes(i)) x += SEP_W;
    const c = x + GAP / 2 + base / 2;
    x += base + GAP;
    const d = Math.abs(mouseX! - c);
    const f = d >= R ? 0 : (Math.cos((Math.PI * d) / R) + 1) / 2; // cloche douce
    return base * (1 + mag * f);
  });
}

function kick() {
  if (raf) return;
  last = performance.now();
  raf = requestAnimationFrame(frame);
}

function frame(now: number) {
  const dt = Math.min(0.05, (now - last) / 1000);
  last = now;
  const t = targets();
  let moving = false;
  items.forEach((it, i) => {
    it.spring.target = t[i];
    if (!it.spring.settled) {
      it.spring.step(dt);
      moving = true;
    }
    const s = Math.max(0, it.spring.value);
    it.el.style.width = `${s}px`;
    it.el.style.height = `${s}px`;
  });
  layout();
  raf = moving ? requestAnimationFrame(frame) : 0;
}

/** Recalcule la barre (taille, arrondi, zone cliquable, verre) à partir des tailles courantes. */
let lastHit = "";
function layout() {
  const base = opts.iconSize;
  const sizes = items.reduce((a, it) => a + Math.max(0, it.spring.value) + GAP, 0);
  const w = sizes + seps.length * SEP_W + 2 * (PAD + 2);
  const h = base + 2 * PAD;
  const r = Math.round(base * 0.36 + PAD);
  const winW = vw();
  const winH = vh();
  barRect = { x: (winW - w) / 2, y: winH - opts.bottomMargin - h, w, h };
  document.documentElement.style.setProperty("--radius", `${r}px`);
  // Masqué : décalage recalculé avec la VRAIE hauteur de la barre. Calculé une seule fois au masquage,
  // il valait 18 px quand la barre n'était pas encore mesurée (au démarrage) : Dock resté à moitié visible.
  const off = `${hidden ? h + opts.bottomMargin + 12 : 0}px`;
  if (document.documentElement.style.getPropertyValue("--hide") !== off) document.documentElement.style.setProperty("--hide", off);
  glass.sync(w, h, r);

  // Zone qui capte la souris : la barre ; au survol, aussi l'espace des icônes grossies ;
  // menu ouvert : toute la fenêtre ; masqué : un liseré au bas de l'écran.
  let hit: Rect;
  if (fullscreen) hit = { x: 0, y: 0, w: 0, h: 0 };
  else if (menuOpen || drag?.active || stackFor) hit = { x: 0, y: 0, w: winW, h: winH };
  else if (previewFor) {
    // Barre + espace jusqu'au panneau d'aperçus (on peut y monter la souris sans qu'il se ferme).
    const p = rr(previews);
    const top = Math.min(p.top, barRect.y) - 6;
    const left = Math.min(p.left, barRect.x);
    const right = Math.max(p.right, barRect.x + barRect.w);
    hit = { x: left, y: top, w: right - left, h: winH - top };
  }
  else if (hidden) hit = { x: barRect.x - 40, y: winH - 3, w: barRect.w + 80, h: 3 };
  else {
    const extra = hovered ? base * (opts.magnify / 100) + 36 : 0;
    hit = { x: barRect.x, y: barRect.y - extra, w: barRect.w, h: barRect.h + extra + opts.bottomMargin };
  }
  const key = [hit.x, hit.y, hit.w, hit.h].map((v) => Math.round(v)).join(",");
  if (key !== lastHit) {
    lastHit = key;
    void invoke("dock_set_hit_rect", { label: WINDOW_LABEL, rect: toWin(hit) });
  }
  if (tipFor) placeTip(tipFor);
}

// ---------------------------------------------------------------- bulle de nom

let tipFor: Item | null = null;

function placeTip(it: Item) {
  placeTipAt(it.el.getBoundingClientRect());
}
/** Bulle de nom contre une icône (rectangle à l'écran), côté intérieur. */
function placeTipAt(r: DOMRect) {
  if (side === "bottom") {
    tip.style.left = `${r.left + r.width / 2}px`;
    tip.style.top = `${r.top - 38}px`;
  } else {
    tip.style.top = `${r.top + r.height / 2}px`;
    tip.style.left = side === "left" ? `${r.right + 12}px` : `${r.left - 12}px`;
  }
}

function showTip(it: Item | null) {
  if (menuOpen || previewFor) it = null;
  tipFor = it;
  if (!it) {
    tip.classList.remove("show");
    return;
  }
  tip.textContent = it.name;
  placeTip(it);
  tip.classList.add("show");
}

function itemAt(x: number): Item | null {
  for (const it of items) {
    const r = rr(it.el);
    if (x >= r.left - GAP / 2 && x <= r.right + GAP / 2) return it;
  }
  return null;
}

// ---------------------------------------------------------------- aperçus de fenêtres

let previewFor: Item | null = null;
let previewTimer = 0;
let previewCloseTimer = 0;
let previewSlotsTimer = 0;
const MAX_PREVIEWS = 4;

function sendSlots() {
  if (!previewFor) return void invoke("dock_previews", { label: WINDOW_LABEL, slots: [] });
  const slots = [...previews.querySelectorAll<HTMLElement>(".pv")].map((pv) => {
    const r = pv.querySelector(".pv-thumb")!.getBoundingClientRect();
    return { hwnd: pv.dataset.hwnd!, x: r.left, y: r.top, w: r.width, h: r.height };
  });
  void invoke("dock_previews", { label: WINDOW_LABEL, slots });
}

function closePreviews() {
  clearTimeout(previewTimer);
  clearTimeout(previewCloseTimer);
  clearTimeout(previewSlotsTimer);
  if (!previewFor) return;
  previewFor = null;
  previews.hidden = true;
  void invoke("dock_previews", { label: WINDOW_LABEL, slots: [] }); // avant le fondu : pas de miniature qui flotte
  layout();
}

function openPreviews(it: Item, animate = true) {
  if (!it.windows.length) return closePreviews();
  previewFor = it;
  showTip(null);
  const icon = it.icon ? convertFileSrc(it.icon) : null;
  const shown = it.windows.slice(0, MAX_PREVIEWS);
  previews.replaceChildren(
    ...shown.map((w) => {
      const pv = document.createElement("div");
      pv.className = `pv${w.foreground ? " active" : ""}`;
      pv.dataset.hwnd = w.hwnd;
      const thumb = document.createElement("div");
      thumb.className = "pv-thumb";
      if (w.minimized) {
        // Windows ne dessine rien pour une fenêtre réduite : son icône à la place.
        thumb.innerHTML = `<div>${icon ? `<img src="${icon}" alt="">` : ""}<small>Réduite</small></div>`;
      }
      const title = document.createElement("div");
      title.className = "pv-title";
      title.textContent = w.title || it.name;
      const close = document.createElement("button");
      close.className = "pv-close";
      close.textContent = "×";
      close.title = "Fermer cette fenêtre";
      close.addEventListener("click", (e) => {
        e.stopPropagation();
        void invoke("win_close", { hwnd: w.hwnd });
      });
      pv.append(thumb, title, close);
      pv.addEventListener("click", (e) => {
        e.stopPropagation();
        void invoke("win_activate", { hwnd: w.hwnd });
        closePreviews();
      });
      return pv;
    }),
    ...(it.windows.length > MAX_PREVIEWS ? [Object.assign(document.createElement("div"), { className: "pv-more", textContent: `+${it.windows.length - MAX_PREVIEWS}` })] : []),
  );
  if (!animate) previews.style.animation = "none";
  previews.hidden = false;
  // Centré au-dessus de l'icône, sans sortir de l'écran.
  placeBeside(previews, anchorOf(it.el), 12);
  layout();
  // Les miniatures DWM ne suivent pas les animations CSS : on les place une fois le panneau posé.
  clearTimeout(previewSlotsTimer);
  previewSlotsTimer = window.setTimeout(() => {
    previews.style.animation = "";
    sendSlots();
  }, animate ? 180 : 0);
}

/** Survol : ouvre les aperçus d'une appli ouverte après un court instant, les garde tant qu'on y est. */
function trackPreviews(x: number, y: number) {
  const p = previewFor ? rr(previews) : null;
  const overPanel = !!p && x >= p.left - 4 && x <= p.right + 4 && y >= p.top - 4 && y <= barRect.y;
  const it = y >= barRect.y - 4 ? itemAt(x) : null;
  if (overPanel || (it && it === previewFor)) {
    clearTimeout(previewCloseTimer);
    return;
  }
  clearTimeout(previewTimer);
  if (it && it.windows.length && it.kind !== "system") {
    // Passer d'une appli ouverte à une autre : bascule immédiate si un panneau est déjà ouvert.
    if (previewFor) return openPreviews(it, false);
    previewTimer = window.setTimeout(() => openPreviews(it), 450);
  } else if (previewFor) {
    clearTimeout(previewCloseTimer);
    previewCloseTimer = window.setTimeout(closePreviews, 250);
  }
}

// ---------------------------------------------------------------- glisser pour réordonner / retirer

interface Drag {
  it: Item;
  startX: number;
  startY: number;
  active: boolean;
  removing: boolean;
  origin: number; // index parmi les épinglées
  target: number;
  pinned: Item[];
  centers: number[]; // centres des épinglées au début du glisser
  step: number; // largeur d'une icône + espace
}
let drag: Drag | null = null;
let suppressClick = false;

function startDrag(it: Item, e: PointerEvent) {
  const pinned = items.filter((i) => i.kind === "pinned");
  const origin = pinned.indexOf(it);
  if (origin < 0) return;
  drag = {
    it, startX: pt(e.clientX, e.clientY).x, startY: pt(e.clientX, e.clientY).y, active: false, removing: false, origin, target: origin, pinned,
    centers: pinned.map((p) => { const r = rr(p.el); return r.left + r.width / 2; }),
    step: opts.iconSize + GAP,
  };
}

function moveDrag(e: PointerEvent) {
  if (!drag) return;
  const m = pt(e.clientX, e.clientY);
  const dx = m.x - drag.startX;
  const dy = m.y - drag.startY;
  if (!drag.active) {
    if (Math.hypot(dx, dy) < 6) return;
    drag.active = true;
    closePreviews();
    showTip(null);
    mouseX = null; // pas de grossissement pendant le glisser : repères stables
    drag.it.el.classList.add("dragging");
    for (const p of drag.pinned) if (p !== drag.it) p.el.classList.add("shift");
    kick();
    layout();
  }
  const ty = Math.min(0, dy);
  const pos = `translate(${dx}px, ${ty}px)`;
  drag.it.el.style.transform = pos;
  drag.it.el.style.setProperty("--drag-pos", pos);
  // Assez haut au-dessus du Dock : on la retirera en lâchant (comme sur Mac).
  drag.removing = dy < -70;
  drag.it.el.classList.toggle("removing", drag.removing);
  if (drag.removing) {
    tip.textContent = "Retirer du Dock";
    placeTipAt(drag.it.el.getBoundingClientRect());
    tip.classList.add("show");
  } else tip.classList.remove("show");
  // Nouvelle place : les voisines s'écartent en direct.
  const x = drag.centers[drag.origin] + dx;
  let target = 0;
  drag.centers.forEach((c, i) => { if (i !== drag!.origin && x > c) target++; });
  drag.target = drag.removing ? drag.origin : target;
  drag.pinned.forEach((p, i) => {
    if (p === drag!.it) return;
    let shift = 0;
    if (drag!.origin < drag!.target && i > drag!.origin && i <= drag!.target) shift = -drag!.step;
    if (drag!.origin > drag!.target && i >= drag!.target && i < drag!.origin) shift = drag!.step;
    p.el.style.transform = shift ? `translateX(${shift}px)` : "";
  });
}

function endDrag(cancel = false) {
  if (!drag) return;
  const d = drag;
  drag = null;
  tip.classList.remove("show");
  if (!d.active) return;
  suppressClick = true;
  setTimeout(() => (suppressClick = false), 0);
  for (const p of d.pinned) {
    p.el.classList.remove("shift", "dragging", "removing");
    p.el.style.transform = "";
  }
  if (cancel) return layout();
  if (d.removing && d.it.fav) {
    d.it.el.classList.add("poof");
    const id = d.it.fav.id;
    setTimeout(() => void api.favoritesRemove(id), 240);
  } else if (d.target !== d.origin) {
    // Ordre appliqué tout de suite ici (pas de saut), puis enregistré.
    const ids = d.pinned.map((p) => p.fav!.id);
    const [moved] = ids.splice(d.origin, 1);
    ids.splice(d.target, 0, moved);
    favorites = ids.map((id) => favorites.find((f) => f.id === id)!).filter(Boolean);
    rebuild();
    void invoke("favorites_reorder", { ids });
  }
  layout();
}

itemsEl.addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || menuOpen) return;
  const it = itemAt(pt(e.clientX, e.clientY).x);
  if (it?.kind === "pinned") {
    startDrag(it, e);
    itemsEl.setPointerCapture(e.pointerId);
  }
});
itemsEl.addEventListener("pointermove", moveDrag);
itemsEl.addEventListener("pointerup", () => endDrag());
itemsEl.addEventListener("pointercancel", () => endDrag(true));
itemsEl.addEventListener("lostpointercapture", () => endDrag());

// ---------------------------------------------------------------- actions

function startBounce(key: string) {
  const it = items.find((i) => i.key === key);
  if (!it) return;
  it.el.classList.add("bouncing");
  bouncing.set(key, Date.now() + 8000);
  setTimeout(() => stopBounce(key), 8000); // au pire, on arrête au bout de 8 s
}

function stopBounce(key: string) {
  bouncing.delete(key);
  const el = items.find((i) => i.key === key)?.el;
  if (!el?.classList.contains("bouncing")) return;
  // Comme sur Mac : le rebond en cours se termine (l'icône retombe), au lieu de se figer en l'air.
  const v = el.querySelector<HTMLElement>(".ico, .ph");
  if (!v) return el.classList.remove("bouncing");
  const end = () => {
    if (!bouncing.has(key)) el.classList.remove("bouncing");
  };
  v.addEventListener("animationiteration", end, { once: true });
  setTimeout(end, 900); // sécurité (animations réduites, fenêtre cachée…)
}

async function activate(it: Item) {
  // Bouton Démarrer : le Launchpad (toutes les applis), comme sur Mac.
  if (it.kind === "start") return void invoke("launchpad_toggle");
  if (it.kind === "system") return void invoke("shell_action", { name: it.action });
  if (it.kind === "stack") return void toggleStack(it);
  if (it.kind === "minwin") return void invoke("win_activate", { hwnd: it.hwnd });
  if (it.windows.length) {
    const fg = it.windows.find((w) => w.foreground && !w.minimized);
    // Comme sur Mac / Windows : clic sur l'appli au premier plan = réduire ; sinon l'amener devant.
    return void invoke("win_toggle", { hwnd: (fg ?? it.windows[0]).hwnd });
  }
  if (it.fav) {
    launchFx(it);
    startBounce(it.key);
    try {
      await api.favoritesLaunch(it.fav.id);
      if (!it.exe) setTimeout(() => stopBounce(it.key), 1400); // pas d'exe à surveiller : un ou deux rebonds
    } catch {
      stopBounce(it.key);
    }
  }
}

// ---------------------------------------------------------------- menu clic droit

function closeMenu() {
  if (!menuOpen) return;
  menuOpen = false;
  menu.hidden = true;
  layout();
}

type MenuEntry = ["item", string, () => void, boolean?, string?] | ["sep"] | ["head", string];

type Anchor = { left: number; right: number; top: number; bottom: number };
function openMenu(entries: MenuEntry[], anchor: Anchor) {
  menu.replaceChildren(
    ...entries.map((e) => {
      const d = document.createElement("div");
      if (e[0] === "sep") d.className = "ms";
      else if (e[0] === "head") {
        d.className = "mh";
        d.textContent = e[1];
      } else {
        const [, label, fn, checked, iconUrl] = e;
        d.className = "mi";
        const ck = document.createElement("span");
        ck.className = "ck";
        if (iconUrl) {
          const img = document.createElement("img");
          img.src = iconUrl;
          img.className = "mi-ic";
          ck.append(img);
        } else ck.textContent = checked ? "✓" : "";
        const t = document.createElement("span");
        t.textContent = label;
        d.append(ck, t);
        d.addEventListener("click", (ev) => {
          ev.stopPropagation();
          closeMenu();
          fn();
        });
      }
      return d;
    }),
  );
  menuOpen = true;
  menu.hidden = false;
  showTip(null);
  placeBeside(menu, anchor, 10);
  layout();
}

function menuFor(it: Item) {
  const r = it.el.getBoundingClientRect();
  if (it.kind === "system") {
    return openMenu([
      ["item", it.action === "trash" ? "Ouvrir la corbeille" : "Ouvrir", () => void invoke("shell_action", { name: it.action })],
      ["sep"],
      ["item", "Réglages du Dock…", () => void api.openSettings()],
    ], r);
  }
  if (it.kind === "stack") {
    return openMenu([
      ["head", it.name],
      ["item", "Ouvrir le dossier", () => void invoke("launcher_open", { target: stackPath ?? it.action! })],
      ["item", "Retirer du Dock", () => void api.setModuleOptions("dock", { stacks: (opts.stacks ?? []).filter((s) => s !== it.action) })],
      ["sep"],
      ["item", "Réglages du Dock…", () => void api.openSettings()],
    ], r);
  }
  if (it.kind === "minwin") {
    return openMenu([
      ["head", it.name],
      ["item", "Restaurer", () => void invoke("win_activate", { hwnd: it.hwnd })],
      ["item", "Fermer", () => void invoke("win_close", { hwnd: it.hwnd })],
    ], r);
  }
  if (it.kind === "start") {
    return openMenu([
      ["item", "Menu Démarrer", () => void api.startMenu()],
      ["sep"],
      ["item", "Réglages du Dock…", () => void api.openSettings()],
    ], r);
  }
  const e: MenuEntry[] = [["head", it.name]];
  for (const w of it.windows.slice(0, 8)) {
    e.push(["item", w.title || it.name, () => void invoke("win_activate", { hwnd: w.hwnd }), w.foreground]);
  }
  if (it.windows.length) e.push(["sep"]);
  if (it.fav) e.push(["item", it.windows.length ? "Nouvelle fenêtre" : "Ouvrir", () => { startBounce(it.key); void api.favoritesLaunch(it.fav!.id); }]);
  const pinned = it.kind === "pinned";
  const pinPath = it.fav?.target ?? it.fav?.path ?? it.windows[0]?.exe;
  if (pinPath) {
    e.push(["item", "Garder dans le Dock", () => {
      if (pinned) void api.favoritesRemove(it.fav!.id);
      else void api.favoritesAddPath(it.windows[0].exe);
    }, pinned]);
    e.push(["item", "Afficher dans l'Explorateur", () => void api.revealPath(it.fav?.path ?? it.windows[0].exe)]);
  }
  if (it.windows.length) {
    e.push(["sep"]);
    e.push(["item", it.windows.length > 1 ? `Fermer les ${it.windows.length} fenêtres` : "Fermer", () => {
      for (const w of it.windows) void invoke("win_close", { hwnd: w.hwnd });
    }]);
  }
  openMenu(e, r);
  // Liste de raccourcis de l'appli (comme la barre des tâches) : ajoutée dès qu'elle est lue.
  const program = it.fav?.target ?? it.fav?.path ?? it.windows[0]?.exe;
  if (!program) return;
  const token = ++jumpToken;
  void invoke<JumpGroup[]>("dock_jumplist", { exe: program, hwnds: it.windows.map((w) => w.hwnd) }).then((groups) => {
    if (token !== jumpToken || !menuOpen || !groups.length) return;
    const names: Record<string, string> = { pinned: "Épinglés", frequent: "Fréquents", recent: "Récents", tasks: "Tâches" };
    const jl: MenuEntry[] = [];
    for (const g of groups) {
      jl.push(["head", g.section.kind === "custom" ? g.section.name ?? "" : names[g.section.kind] ?? ""]);
      for (const en of g.entries) {
        if (en.kind === "separator") jl.push(["sep"]);
        else jl.push(["item", en.label, () => void invoke("dock_jumplist_open", { target: en.target, program }).catch(() => {}), false, en.icon ?? undefined]);
      }
    }
    jl.push(["sep"]);
    openMenu([...jl, ...e], r);
  }).catch(() => {});
}

interface JumpGroup {
  section: { kind: string; name?: string };
  entries: ({ kind: "separator" } | { kind: "item"; label: string; icon: string | null; target: unknown })[];
}
let jumpToken = 0;
/** Miniatures des fenêtres réduites (fichier pris à la réduction), par fenêtre. */
const minThumbs = new Map<string, string>();

function backgroundMenu(at: { x: number; y: number }) {
  openMenu([
    ["item", "Masquage automatique", () => void api.setModuleOptions("dock", { autohide: !opts.autohide }), opts.autohide],
    ["item", "Afficher les applis ouvertes", () => void api.setModuleOptions("dock", { showRunning: !opts.showRunning }), opts.showRunning],
    ["sep"],
    ["item", "Réglages du Dock…", () => void api.openSettings()],
  ], { left: at.x, right: at.x, top: at.y, bottom: at.y });
}

// ---------------------------------------------------------------- souris

let hideTimer = 0;
// Masquage intelligent : une fenêtre agrandie passe sous le Dock (Windows n'a pas laissé la place).
let covered = false;

function setHidden(h: boolean) {
  if (!opts.autohide && !covered) h = false;
  if (h === hidden) return;
  hidden = h;
  const off = h ? barRect.h + opts.bottomMargin + 12 : 0;
  document.documentElement.style.setProperty("--hide", `${off}px`);
  kick();
  layout();
  settleLater();
}

// Sécurité : quand la fenêtre du Dock est cachée puis remontrée (vidéo ou jeu en plein écran,
// veille…) pendant qu'il glisse, Windows réaffiche la dernière image peinte, figée à mi-chemin (Dock
// à moitié sorti), et plus rien ne la redessine. Une fois la durée écoulée, ou au retour de la
// fenêtre, on pose la position finale sans transition et on force un vrai redessin.
let settleTimer = 0;
function settleLater() {
  clearTimeout(settleTimer);
  settleTimer = window.setTimeout(settle, 420 / speed() + 120);
}
function settle() {
  const root = document.documentElement;
  root.classList.add("settle", "repaint");
  void wrap.offsetHeight;
  requestAnimationFrame(() => requestAnimationFrame(() => root.classList.remove("settle", "repaint")));
}
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) settle();
});
window.addEventListener("focus", settle);

function onHover(h: boolean) {
  hovered = h;
  clearTimeout(hideTimer);
  if (h) {
    setHidden(false);
  } else {
    mouseX = null;
    showTip(null);
    closePreviews();
    if (menuOpen) closeMenu();
    closeStack();
    hideTimer = window.setTimeout(() => setHidden(true), 700);
  }
  kick();
  layout();
}

document.addEventListener("mousemove", (e) => {
  if (menuOpen || hidden || drag?.active) return;
  const m = pt(e.clientX, e.clientY);
  trackPreviews(m.x, m.y);
  const insideBar = m.y >= barRect.y - opts.iconSize * (opts.magnify / 100) - 10;
  mouseX = insideBar ? m.x : null;
  showTip(mouseX != null && m.y >= barRect.y - 4 ? itemAt(m.x) : null);
  kick();
});

dock.addEventListener("click", (e) => {
  if (suppressClick) return;
  const it = itemAt(pt(e.clientX, e.clientY).x);
  closePreviews();
  if (it?.kind === "stack") e.stopPropagation(); // sinon le clic referme aussitôt la pile
  if (it) void activate(it);
});

document.addEventListener("click", (e) => {
  closeMenu();
  if (stackFor && !stackEl.contains(e.target as Node)) closeStack();
});
document.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  if (menuOpen) return closeMenu();
  closePreviews();
  const m = pt(e.clientX, e.clientY);
  if (m.y < barRect.y - 4) return;
  const it = itemAt(m.x);
  if (it) menuFor(it);
  else backgroundMenu({ x: e.clientX, y: side === "bottom" ? dock.getBoundingClientRect().top : e.clientY });
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    closeMenu();
    closeStack();
  }
});

// ---------------------------------------------------------------- effets : lancement, génie

const reduceMotion = motionReduced;

/** Le visuel de l'icône (image ou tuile), pour les fantômes d'animation. */
function iconVisual(it: Item) {
  const v = it.el.querySelector<HTMLElement>(".ico, .ph");
  return v;
}

function ghostFrom(it: Item) {
  const g = document.createElement("div");
  g.className = "fx-ghost";
  if (it.icon) g.style.backgroundImage = `url("${convertFileSrc(it.icon)}")`;
  else g.classList.add("ph");
  document.body.append(g);
  return g;
}

/** Lancement : l'icône « jaillit » vers le haut et s'efface (comme l'ouverture d'une appli sur Mac). */
function launchFx(it: Item) {
  if (reduceMotion() || hidden) return;
  const r = it.el.getBoundingClientRect();
  const g = ghostFrom(it);
  Object.assign(g.style, { left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px` });
  g.animate(
    [
      { transform: `${inward(0)} scale(1)`, opacity: 0.9 },
      { transform: `${inward(90)} scale(2.2)`, opacity: 0.55, offset: 0.55 },
      { transform: `${inward(150)} scale(3)`, opacity: 0 },
    ],
    { duration: 460 / speed(), easing: "cubic-bezier(0.2, 0.8, 0.3, 1)" },
  ).finished.finally(() => g.remove());
}

/** Réduction : un fantôme de l'appli est aspiré dans son icône (effet génie). */
function genieFx(it: Item) {
  if (reduceMotion() || hidden) return;
  if (side !== "bottom") return squash(it); // génie de repli : dessiné pour le bas de l'écran
  const r = it.el.getBoundingClientRect();
  const W = Math.min(340, window.innerWidth * 0.3);
  const H = Math.min(r.top - 14, W * 0.62);
  if (H < 60) return;
  const g = ghostFrom(it);
  g.classList.add("genie");
  const cx = r.left + r.width / 2;
  Object.assign(g.style, { left: `${cx - W / 2}px`, top: "8px", width: `${W}px`, height: `${H}px` });
  const s = r.width / W;
  const dy = r.top + r.height / 2 - (8 + H / 2);
  g.animate(
    [
      { transform: "translateY(0) scale(1)", clipPath: "polygon(0 0, 100% 0, 100% 100%, 0 100%)", opacity: 0.95 },
      { transform: `translateY(${dy * 0.35}px) scale(0.92)`, clipPath: "polygon(0 0, 100% 0, 62% 100%, 38% 100%)", opacity: 0.9, offset: 0.4 },
      { transform: `translateY(${dy}px) scale(${s})`, clipPath: "polygon(30% 0, 70% 0, 52% 100%, 48% 100%)", opacity: 0.25 },
    ],
    { duration: 430 / speed(), easing: "cubic-bezier(0.55, 0, 0.75, 0.4)" },
  ).finished.finally(() => {
    g.remove();
    // L'icône « avale » la fenêtre : petit écrasement.
    iconVisual(it)?.animate(
      [{ transform: "scale(1, 1)" }, { transform: "scale(1.08, 0.86)" }, { transform: "scale(1, 1)" }],
      { duration: 260 / speed(), easing: "ease-out" },
    );
  });
}

/** L'icône « avale » la fenêtre : petit écrasement. */
function squash(it: Item) {
  iconVisual(it)?.animate(
    [{ transform: "scale(1, 1)" }, { transform: "scale(1.08, 0.86)" }, { transform: "scale(1, 1)" }],
    { duration: 260 / speed(), easing: "ease-out" },
  );
}

/** Restauration : l'icône fait un petit saut. */
function restoreFx(it: Item) {
  if (reduceMotion() || hidden) return;
  iconVisual(it)?.animate(
    [{ transform: "translateY(0)" }, { transform: "translateY(-12px)" }, { transform: "translateY(0)" }],
    { duration: 320 / speed(), easing: "cubic-bezier(0.3, 1.4, 0.5, 1)" },
  );
}

function speed() {
  return Number(getComputedStyle(document.documentElement).getPropertyValue("--sola-speed")) || 1;
}

// ---------------------------------------------------------------- piles (dossiers)

const stackEl = document.createElement("div");
stackEl.className = "stack-pop";
stackEl.hidden = true;
document.body.append(stackEl);
let stackFor: Item | null = null;
let stackPath: string | null = null;

interface StackEntry { path: string; name: string; isDir: boolean; modified: number }

function closeStack() {
  if (!stackFor) return;
  stackFor.el.classList.remove("stack-open");
  stackFor = null;
  stackEl.hidden = true;
  layout();
}

async function toggleStack(it: Item) {
  if (stackFor?.key === it.key) return closeStack();
  closeStack();
  closeMenu();
  showTip(null);
  let data: { path: string; name: string; items: StackEntry[]; total: number };
  try {
    data = await invoke("stack_list", { folder: it.action });
  } catch (e) {
    void invoke("debug_log", { message: `dock : pile ${it.action} : ${String(e)}` });
    return;
  }
  stackFor = it;
  stackPath = data.path;
  it.el.classList.add("stack-open");

  const head = document.createElement("div");
  head.className = "st-head";
  const title = document.createElement("b");
  title.textContent = data.name;
  const openBtn = document.createElement("button");
  openBtn.textContent = "Ouvrir dans l'Explorateur ›";
  openBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    closeStack();
    void invoke("launcher_open", { target: data.path });
  });
  head.append(title, openBtn);

  const grid = document.createElement("div");
  grid.className = "st-grid";
  if (!data.items.length) {
    const empty = document.createElement("div");
    empty.className = "st-empty";
    empty.textContent = "Dossier vide";
    grid.append(empty);
  }
  for (const f of data.items) {
    const cell = document.createElement("button");
    cell.className = "st-item";
    cell.title = f.name;
    const img = document.createElement("div");
    img.className = "st-ico";
    const label = document.createElement("span");
    label.textContent = f.name;
    cell.append(img, label);
    cell.addEventListener("click", (e) => {
      e.stopPropagation();
      closeStack();
      void invoke("launcher_open", { target: f.path });
    });
    cell.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      closeStack();
      void api.revealPath(f.path);
    });
    grid.append(cell);
    // Vignettes chargées au fil de l'eau (photos, vidéos, PDF : un aperçu ; sinon l'icône du type).
    void invoke<string | null>("stack_icon", { path: f.path }).then((p) => {
      if (p) img.style.backgroundImage = `url("${convertFileSrc(p)}")`;
      else img.classList.add("none");
    });
  }
  stackEl.replaceChildren(head, grid);
  if (data.total > data.items.length) {
    const more = document.createElement("div");
    more.className = "st-more";
    more.textContent = `+ ${data.total - data.items.length} autres éléments`;
    stackEl.append(more);
  }
  stackEl.hidden = false;
  // Au-dessus de l'icône, sans sortir de l'écran (comme la grille des piles du Mac).
  placeBeside(stackEl, anchorOf(it.el), 12);
  layout();
}

// ---------------------------------------------------------------- options

function applyOptions(o: Partial<DockOptions>) {
  opts = { ...opts, ...o };
  const s = document.documentElement.style;
  s.setProperty("--base", `${opts.iconSize}px`);
  s.setProperty("--margin", `${opts.bottomMargin}px`);
  s.setProperty("--pad", `${PAD}px`);
  s.setProperty("--bg-opacity", String(Math.min(100, Math.max(0, opts.bgOpacity)) / 100));
  // Visible en capture / stream : pas de verre (il exige d'exclure la fenêtre des captures).
  side = opts.position === "left" || opts.position === "right" ? opts.position : "bottom";
  orient();
  // Sur un côté, pas de Liquid Glass (l'arrière-plan capturé serait tourné) : fond translucide simple.
  glass.set(!!opts.glass && !opts.captureVisible && !fullscreen && side === "bottom", { blur: opts.glassBlur, refraction: opts.glassRefraction });
  if (!opts.autohide) setHidden(false);
  else if (!hovered) setHidden(true);
  rebuild();
}

// ---------------------------------------------------------------- démarrage

// Erreurs du Dock → journal (%TEMP%\sola-os.log), pour diagnostiquer sans outils de développement.
window.addEventListener("error", (e) => void invoke("debug_log", { message: `dock : ${e.message} @${e.lineno}` }));
window.addEventListener("unhandledrejection", (e) => void invoke("debug_log", { message: `dock : ${String(e.reason)}` }));

let iconStyle: string | undefined;

async function main() {
  document.documentElement.classList.add("dock-page");
  await initTheme();
  onTheme((t) => {
    // Ressort vif, comme le Dock de macOS (les icônes suivent la souris sans traîner).
    springConfig = themedSpring({ stiffness: 520, damping: 38 }, t.animation.speed);
    for (const s of springs.values()) s.config = springConfig;
    // Réglage « Icônes harmonisées » changé : on redessine les icônes.
    if (iconStyle !== undefined && iconStyle !== t.icons) {
      resetAppIcons();
      for (const it of items) {
        const img = it.el.querySelector<HTMLImageElement>("img.ico");
        if (img && it.icon) setAppIcon(img, it.icon);
      }
    }
    iconStyle = t.icons;
  });
  applyOptions(await api.moduleOptions<DockOptions>("dock"));
  await onModuleOptions<DockOptions>("dock", applyOptions);

  trashIcon = await invoke<string | null>("trash_icon").catch(() => null);
  favorites = await api.favoritesList();
  windows = await invoke<WinInfo[]>("win_list");
  await on<Favorite[]>(EVENTS.favorites, (f) => {
    favorites = f;
    rebuild();
  });
  await on<WinInfo[]>("sola://windows", (w) => {
    windows = w;
    rebuild();
    if (previewFor) {
      const it = items.find((i) => i.key === previewFor!.key);
      if (it && it.windows.length) openPreviews(it, false);
      else closePreviews();
    }
  });
  for (const h of await invoke<string[]>("attention_list")) attention.add(h);
  await on<{ hwnd: string; on: boolean }>("sola://attention", (a) => {
    if (a.on) attention.add(a.hwnd);
    else attention.delete(a.hwnd);
    lastSignature = ""; // force la mise à jour des badges
    rebuild();
  });
  await on<boolean>("dock://drag", (over) => dock.classList.toggle("drop-target", over));
  await on<boolean>("dock://hover", onHover);
  await on<boolean>("dock://covered", (c) => {
    covered = c;
    if (c && !hovered) setHidden(true);
    else if (!c && !opts.autohide) setHidden(false);
  });
  await on<{ exe: string; minimized: boolean; hwnd: string; thumb: string | null; shot: { path: string; x: number; y: number; w: number; h: number } | null }>("sola://minimize", (m) => {
    if (m.minimized && m.thumb) {
      minThumbs.set(m.hwnd, m.thumb);
      rebuild();
    }
    const exe = lower(m.exe);
    const it = items.find((i) => i.exe === exe);
    if (!it) return;
    if (!m.minimized) return restoreFx(it);
    const v = iconVisual(it);
    if (m.shot && v && !reduceMotion()) {
      // Vrai génie : l'instantané de la fenêtre est aspiré dans l'icône (plein écran, genie.rs).
      const r = v.getBoundingClientRect();
      void invoke("genie_play", { shot: m.shot, label: WINDOW_LABEL, icon: [r.left, r.top, r.width, r.height] });
      setTimeout(() => squash(it), 460 / speed());
    } else genieFx(it);
  });
  await on<boolean>("dock://fullscreen", (f) => {
    fullscreen = f;
    wrap.style.opacity = f ? "0" : "";
    // Le verre ne peut pas capturer un jeu : on le cache aussi (sinon il reste figé, en blanc).
    document.getElementById("glass-root")!.style.visibility = f ? "hidden" : "";
    glass.pause(f);
    if (f) onHover(false);
    layout();
    if (!f) setTimeout(settle, 60); // fenêtre remontrée : on redessine pour de bon
  });
  window.addEventListener("resize", () => {
    orient();
    kick();
    layout();
  });
  rebuild();
  void invoke("debug_log", { message: `dock : prêt (${favorites.length} épinglées, ${windows.length} fenêtres)` });
}

void main();
