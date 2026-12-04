// Module Island : pilule animée par ressorts.
// Au repos : l'horloge, ou l'activité la plus prioritaire (alerte > volume > notification >
// minuteur > musique). Au survol : vue agrandie à onglets (Aujourd'hui, Activité).
// Devant une app en plein écran : elle s'efface.
import { invoke } from "@tauri-apps/api/core";
import "../../styles/base.css";
import "./island.css";
import { api, EVENTS, on, onModuleOptions, WINDOW_LABEL, type MusicState, type TimersData } from "../../core/api";
import { dur, initTheme, motionReduced, onTheme, currentTheme } from "../../core/theme";
import { Animator, themedSpring } from "../../core/spring";
import { ActivityQueue, isBanner, type Activity } from "./activities";
import { initClipboard, initFavorites, initShelf, initToday } from "./panels";
import { applyGlassOptions, pauseGlass, syncGlass } from "./glass";
import { currentLine, loadLyrics, positionOf, trackKey, type LoadedLyrics } from "../../core/lyrics";
import type { DevicesState } from "../../core/api";
import { hydrateIcons, icon, type IconName } from "../../core/icons";

hydrateIcons();

interface IslandOptions {
  offsetY: number;
  offsetX: number;
  attachToMenubar: boolean;
  expandOnHover: boolean;
  hoverDelay: number;
  showSeconds: boolean;
  format24h: boolean;
  compactWidth: number;
  hideInFullscreen: boolean;
  glass: boolean;
  glassBlur: number;
  glassRefraction: number;
  bgOpacity: number;
}

const WIN_W = 560; // doit correspondre à island.rs
const COMPACT_H = 34;
const BAR_H = 28; // hauteur de la barre des menus (menubar.rs)
// Barre des menus active sur cet écran : l'Island se place dessous, ou s'y colle en encoche.
let menubarOn = false;
const attached = () => menubarOn && opts.attachToMenubar !== false;
/** Distance réelle au haut de l'écran. */
const topOffset = () => (attached() ? 0 : opts.offsetY + (menubarOn ? BAR_H : 0));
const BANNER_H = 76; // notification : une grande pilule, comme sur iPhone
const EXPANDED_W = 400;
const NOTCH_W = 176; // encoche au repos (collée à la barre), comme celle d'un MacBook
const TABBAR_H = 42;
const TAB_HEIGHT: Record<Tab, number> = {
  today: 172 + TABBAR_H,
  music: 128 + TABBAR_H,
  timer: 136 + TABBAR_H,
  clip: 236 + TABBAR_H,
  fav: 190 + TABBAR_H,
  devices: 170 + TABBAR_H,
  shelf: 200 + TABBAR_H,
  feed: 200 + TABBAR_H,
};

type Tab = "today" | "fav" | "music" | "timer" | "clip" | "shelf" | "devices" | "feed";

let opts: IslandOptions = {
  offsetY: 8,
  offsetX: 0,
  attachToMenubar: true,
  expandOnHover: true,
  hoverDelay: 60,
  showSeconds: false,
  format24h: true,
  compactWidth: 128,
  hideInFullscreen: true,
  glass: false,
  glassBlur: 0.25,
  glassRefraction: 0.7,
  bgOpacity: 60,
};
let hovered = false;
let pinned = false;
let fullscreen = false;
let hoverTimer = 0;
let tab: Tab = "today";
let shownId: string | null = null;
let feedSeen = 0;

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const island = $("island");
const cTime = $("c-time");
const act = $("act");
const aIcon = $("a-icon");
const aTitle = $("a-title");
const aSub = $("a-sub");
// Notifications empilées (comme sur Mac) : une deuxième carte dépasse sous la bannière.
const peek = document.createElement("div");
peek.className = "peek";
island.after(peek);
const stackBadge = document.createElement("b");
stackBadge.className = "stack-n";
const aTrail = $("a-trail");
const eHm = $("e-hm");
const eSec = $("e-sec");
const eAmpm = $("e-ampm");
const eDate = $("e-date");
const tNp = $("t-np");
const tNpArt = $("t-np-art");
const tNpTitle = $("t-np-title");
const tNpArtist = $("t-np-artist");
const feedEl = $("feed");
const feedCount = $("feed-count");
const tabInd = $("tab-ind");
const tabs = [...document.querySelectorAll<HTMLButtonElement>(".tab")];
const pages = [...document.querySelectorAll<HTMLElement>(".page")];

const queue = new ActivityQueue();

// ---------- icônes ----------
// Noms d'icônes envoyés par Sola OS (Rust) → icônes Phosphor.
const ICONS: Record<string, IconName> = {
  bell: "bell",
  alert: "warning",
  volume: "volume",
  timer: "timer",
  music: "music",
  check: "check",
  info: "info",
  calendar: "calendar",
  mute: "mute",
  download: "download",
  camera: "camera",
  mic: "mic",
  battery: "battery",
  star: "star",
  shelf: "tray",
  headphones: "headphones",
  gamepad: "gamepad",
  mouse: "mouse",
  keyboard: "keyboard",
  bluetooth: "bluetooth",
  phone: "phone",
  file: "file",
}
const DEFAULT_ICON: Record<Activity["kind"], string> = {
  alert: "alert",
  volume: "volume",
  device: "bluetooth",
  notification: "bell",
  call: "phone",
  live: "download",
  timer: "timer",
  music: "music",
};
const iconSvg = (a: Activity) =>
  icon(ICONS[a.icon ?? ""] ?? ICONS[DEFAULT_ICON[a.kind]] ?? "info");

// ---------- animation ----------
const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const anim = new Animator(
  { w: 12, h: 12, r: 6, p: 0, q: 0, a: 0 },
  { stiffness: 380, damping: 30 },
  (v) => {
    const s = island.style;
    s.width = `${v.w}px`;
    s.height = `${v.h}px`;
    peek.style.width = `${Math.max(0, v.w - 34)}px`;
    const rr = Math.max(0, v.r);
    s.borderRadius = attached() ? `0 0 ${rr}px ${rr}px` : `${rr}px`;
    s.opacity = String(clamp01(v.a));
    s.setProperty("--p", v.p.toFixed(4));
    s.setProperty("--pc", clamp01(v.p).toFixed(4));
    s.setProperty("--q", clamp01(v.q).toFixed(4));
    syncGlass(v.w, v.h, Math.max(0, v.r), clamp01(v.a));
  },
);

let dragOver = false; // fichier glissé au-dessus : l'Island s'ouvre sur l'étagère

function isOpen() {
  return !fullscreen && (pinned || dragOver || (hovered && opts.expandOnHover));
}

function compactWidth() {
  // En encoche, pas d'horloge (l'heure est déjà dans la barre) : une largeur fixe et sobre.
  if (attached()) return NOTCH_W;
  return opts.compactWidth + (opts.showSeconds ? 26 : 0) + (opts.format24h ? 0 : 22);
}

function islandRadius() {
  // Grands arrondis, comme la Dynamic Island ouverte (le thème ne change plus sa forme).
  void currentTheme;
  return 34;
}

function update() {
  const cur = queue.current();
  renderActivity(cur);

  let w: number, h: number, r: number;
  if (fullscreen) {
    anim.to({ w: 12, h: 12, r: 6, p: 0, a: 0 });
    island.classList.remove("alerting");
    void api.islandSetHitRect({ x: 0, y: 0, w: 0, h: 0 });
    return;
  }
  if (isOpen()) {
    w = EXPANDED_W;
    h = TAB_HEIGHT[tab];
    r = islandRadius();
  } else if (cur) {
    const banner = isBanner(cur.kind);
    h = banner ? BANNER_H : attached() ? BAR_H : COMPACT_H;
    const natural = act.offsetWidth; // largeur réelle du contenu (max-content)
    w = banner
      ? Math.min(460, Math.max(340, natural))
      : attached() && cur.kind === "music"
        ? Math.min(420, Math.max(NOTCH_W + 84, 28 + 22 + 16 + aTitle.scrollWidth + aTrail.offsetWidth)) + dotsWidth() // pochette, titre, ondes
        : Math.min(400, Math.max(compactWidth(), natural)) + dotsWidth();
    r = banner ? Math.min(islandRadius() + 6, h / 2) : attached() ? 10 : h / 2;
  } else {
    w = compactWidth() + dotsWidth();
    h = attached() ? BAR_H : COMPACT_H;
    r = attached() ? 10 : COMPACT_H / 2;
  }
  island.style.setProperty("--dots", `${isOpen() || (cur && isBanner(cur.kind)) ? 0 : dotsWidth()}px`);
  syncVisualizer();
  anim.to({ w, h, r, p: isOpen() ? 1 : 0, q: cur ? 1 : 0, a: 1 });
  island.classList.toggle("alerting", cur?.kind === "alert" && !isOpen());

  // Zone de survol envoyée à Rust : de tout en haut de l'écran jusque sous l'Island,
  // pour qu'un geste « souris collée en haut » ouvre aussi l'Island.
  const pad = 6;
  void api.islandSetHitRect({ x: (WIN_W - w) / 2 - pad, y: 0, w: w + pad * 2, h: topOffset() + h + pad });
}

// ---------- activité compacte ----------
let micMuted = false;
const callTrail = (a: Activity) =>
  `<span class="call-mic${micMuted ? " muted" : ""}" title="Couper le micro">${icon(micMuted ? "mic-off" : "mic")}</span><span class="call-time">${formatCountdown(Date.now() - (a.startedAt ?? Date.now()))}</span>`;

function trailFor(a: Activity) {
  if (a.kind === "call") return callTrail(a);
  // Téléchargement (taille et vitesse) ; une copie de fichiers a un pourcentage : la jauge plus bas.
  if (a.kind === "live" && a.progress == null) {
    const t = document.createElement("span");
    t.className = "live-tr";
    t.textContent = a.subtitle ?? "";
    return t.outerHTML;
  }
  if (a.kind === "music") return '<span class="eq"><i></i><i></i><i></i><i></i><i></i></span>';
  if (a.kind === "device" && a.progress != null) {
    // Anneau de batterie (vert, orange sous 30 %, rouge sous 15 %), le pourcentage au centre.
    const p = clamp01(a.progress);
    const c = 2 * Math.PI * 15;
    const col = p <= 0.15 ? "#ff453a" : p <= 0.3 ? "#ff9f0a" : "#30d158";
    return `<span class="dev-ring"><svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="15" class="bg"/><circle cx="18" cy="18" r="15" class="fg" stroke="${col}" stroke-dasharray="${c}" stroke-dashoffset="${c * (1 - p)}"/></svg><b>${Math.round(p * 100)}</b></span>`;
  }
  if (a.endsAt) return formatCountdown(a.endsAt - Date.now());
  if (a.progress != null) {
    const pct = clamp01(a.progress);
    return `<span class="bar"><i style="transform:scaleX(${pct})"></i></span>`;
  }
  return "";
}

function renderActivity(a: Activity | null) {
  if (!a) {
    shownId = null;
    peek.classList.remove("on");
    return;
  }
  const isNew = a.id !== shownId;
  // Pas d'orange : blanc par défaut, la couleur de la pochette pour la musique.
  island.style.setProperty("--act", a.accent || "#fff");
  act.classList.toggle("banner", isBanner(a.kind));
  act.classList.toggle("music", a.kind === "music");
  act.classList.toggle("device", a.kind === "device");
  aIcon.classList.toggle("art", !!a.image);
  if (a.image) {
    const img = aIcon.querySelector("img");
    if (img) {
      if (img.src !== a.image) img.src = a.image;
    } else aIcon.innerHTML = `<img src="${a.image}" alt="">`;
  } else aIcon.innerHTML = iconSvg(a);
  if (a.kind === "music" && a.subtitle) {
    // Comme NotchIsland : « Titre · Artiste » sur une seule ligne, l'artiste en plus discret.
    const t = document.createElement("span");
    t.textContent = a.title;
    const s = document.createElement("span");
    s.className = "a-artist";
    s.textContent = ` · ${a.subtitle}`;
    aTitle.replaceChildren(t, s);
  } else aTitle.textContent = a.title;
  aSub.textContent = a.hint ?? a.subtitle ?? "";
  const trail = trailFor(a);
  // Ne réécrit la jauge que si sa structure change (sinon la transition CSS est perdue).
  const bar = a.kind === "device" ? null : aTrail.querySelector<HTMLElement>(".bar i");
  if (bar && a.progress != null && !a.endsAt) bar.style.transform = `scaleX(${clamp01(a.progress)})`;
  else if (!(a.kind === "music" && aTrail.querySelector(".eq"))) aTrail.innerHTML = trail;

  // Pile : autres notifications de la même appli encore affichables.
  const appOf = (x: Activity) => x.title.split(" · ")[0];
  const same = a.kind === "notification" ? queue.all().filter((x) => x.kind === "notification" && appOf(x) === appOf(a)).length : 0;
  peek.classList.toggle("on", same > 1);
  stackBadge.textContent = same > 1 ? String(same) : "";
  if (same > 1) aIcon.append(stackBadge);
  else stackBadge.remove();

  if (isNew) {
    if (isBanner(a.kind) && dur(1)) {
      // Arrivée d'une bannière : l'icône « éclot », le texte glisse juste après.
      aIcon.animate([{ transform: "scale(0.35)", opacity: 0 }, { transform: "scale(1.12)", opacity: 1, offset: 0.6 }, { transform: "scale(1)" }], {
        duration: dur(460),
        easing: "cubic-bezier(0.3, 0.9, 0.4, 1)",
      });
      [aTitle, aSub].forEach((el, i) =>
        el.animate([{ transform: "translateX(10px)", opacity: 0, filter: "blur(3px)" }, { transform: "none", opacity: 1, filter: "none" }], {
          duration: dur(380),
          delay: dur(70 + i * 50),
          easing: "cubic-bezier(0.22, 1, 0.36, 1)",
          fill: "backwards",
        }),
      );
    }
    if (shownId !== null) {
      // Une activité en remplace une autre : petit fondu du contenu.
      act.classList.remove("swap");
      void act.offsetWidth;
      act.classList.add("swap");
    }
    if (a.kind === "alert") anim.nudge({ w: 520, h: 240 }); // rebond d'attention
  }
  shownId = a.id;
}

function formatCountdown(ms: number) {
  const s = Math.max(0, Math.ceil(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return h > 0 ? `${h}:${pad2(m)}:${pad2(sec)}` : `${m}:${pad2(sec)}`;
}

/** Chaque seconde : comptes à rebours, et fin des minuteurs → alerte. */
function tickActivities() {
  const now = Date.now();
  for (const a of queue.all()) {
    if (a.kind === "timer" && a.id !== "timer" && a.endsAt && a.endsAt <= now) {
      queue.end(a.id);
      queue.push({
        id: `${a.id}:done`,
        kind: "alert",
        title: `${a.title} terminé`,
        subtitle: `Terminé à ${pad2(new Date().getHours())}:${pad2(new Date().getMinutes())}`,
        hint: "Clique sur l'Island pour fermer",
        icon: "timer",
        accent: a.accent,
      });
    }
  }
  const cur = queue.current();
  if (cur?.endsAt && !isOpen()) {
    aTrail.textContent = formatCountdown(cur.endsAt - now);
  }
  if (cur?.kind === "call" && !isOpen()) {
    const t = aTrail.querySelector(".call-time");
    if (t) t.textContent = formatCountdown(now - (cur.startedAt ?? now));
  }
  renderMusicProgress();
  renderTimer();
}

// ---------- musique ----------
let music: MusicState | null = null;
let musicArt: string | null = null;
let musicAccent: string | null = null;
const mPage = document.querySelector<HTMLElement>(".music-page")!;
const mArt = $("m-art");
const mTitle = $("m-title");
const mArtist = $("m-artist");
const mBar = $("m-bar");
const mPos = $("m-pos");
const mDur = $("m-dur");
const mApp = $("m-app");
const mToggle = $("m-toggle");
const mProgress = $("m-progress");
const PLAY_SVG = icon("play");
const PAUSE_SVG = icon("pause");

function fmtTime(sec: number) {
  if (!isFinite(sec) || sec < 0) sec = 0;
  const s = Math.floor(sec);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h > 0 ? `${h}:${pad2(m)}:${pad2(s % 60)}` : `${m}:${pad2(s % 60)}`;
}

function musicPosition() {
  if (!music) return 0;
  let p = music.position;
  if (music.playing && music.updatedAt > 0) p += (Date.now() - music.updatedAt) / 1000;
  return music.duration > 0 ? Math.min(p, music.duration) : p;
}

function renderMusicProgress() {
  if (!music?.hasSession) return;
  const pos = musicPosition();
  mPos.textContent = fmtTime(pos);
  mBar.style.transform = `scaleX(${music.duration > 0 ? clamp01(pos / music.duration) : 0})`;
}

/** Couleur dominante (vive) de la pochette, pour l'accent de la musique. */
function artColor(src: string): Promise<string | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const c = document.createElement("canvas");
        c.width = c.height = 24;
        const ctx = c.getContext("2d", { willReadFrequently: true })!;
        ctx.drawImage(img, 0, 0, 24, 24);
        const d = ctx.getImageData(0, 0, 24, 24).data;
        let r = 0, g = 0, b = 0, w = 0;
        for (let i = 0; i < d.length; i += 4) {
          const max = Math.max(d[i], d[i + 1], d[i + 2]);
          const min = Math.min(d[i], d[i + 1], d[i + 2]);
          const sat = max === 0 ? 0 : (max - min) / max;
          const weight = sat * sat * (max / 255) + 0.01; // privilégie les couleurs vives
          r += d[i] * weight; g += d[i + 1] * weight; b += d[i + 2] * weight; w += weight;
        }
        // Passage en HSL : pochette quasi grise → couleur du thème ; sinon teinte de la
        // pochette, avec une saturation et une luminosité garanties (lisible sur fond sombre).
        const [R, G, B] = [r / w / 255, g / w / 255, b / w / 255];
        const max = Math.max(R, G, B);
        const min = Math.min(R, G, B);
        const l = (max + min) / 2;
        const dlt = max - min;
        const s = dlt === 0 ? 0 : dlt / (1 - Math.abs(2 * l - 1));
        if (s < 0.12) return resolve(null);
        let hue = 0;
        if (dlt !== 0) {
          if (max === R) hue = ((G - B) / dlt) % 6;
          else if (max === G) hue = (B - R) / dlt + 2;
          else hue = (R - G) / dlt + 4;
        }
        hue = Math.round(((hue * 60) + 360) % 360);
        const sat = Math.round(Math.min(0.9, Math.max(0.55, s)) * 100);
        const lum = Math.round(Math.min(0.72, Math.max(0.58, l)) * 100);
        resolve(`hsl(${hue} ${sat}% ${lum}%)`);
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = src;
  });
}

async function setMusicArt(dataUrl: string | null) {
  musicArt = dataUrl;
  musicAccent = dataUrl ? await artColor(dataUrl) : null;
  mArt.style.backgroundImage = dataUrl ? `url("${dataUrl}")` : "";
  mPage.style.setProperty("--m-accent", musicAccent ?? "var(--sola-accent)");
  tNpArt.style.backgroundImage = dataUrl ? `url("${dataUrl}")` : "";
  tNpArt.innerHTML = dataUrl ? "" : icon("note");
  syncMusicActivity();
}

// ---------- appareils (caméra / micro / batteries) ----------
let devices: DevicesState = { camera: [], microphone: [], batteries: [] };
const dotCam = $("dot-cam");
const dotMic = $("dot-mic");

function dotsWidth() {
  const n = (devices.camera.length ? 1 : 0) + (devices.microphone.length ? 1 : 0);
  return n === 0 ? 0 : 14 + n * 12;
}

function levelColor(l: number) {
  return l <= 15 ? "#ff453a" : l <= 30 ? "#ff9f0a" : "#30d158";
}

function renderDevices() {
  dotCam.classList.toggle("on", devices.camera.length > 0);
  dotMic.classList.toggle("on", devices.microphone.length > 0);
  $("pdots").title = [
    devices.camera.length ? `Caméra : ${devices.camera.join(", ")}` : "",
    devices.microphone.length ? `Micro : ${devices.microphone.join(", ")}` : "",
  ].filter(Boolean).join("\n");

  const list = $("dev-list");
  const rows: HTMLElement[] = [];
  const row = (ic: string, color: string, name: string, sub: string, right?: HTMLElement) => {
    const r = document.createElement("div");
    r.className = "dev";
    r.style.setProperty("--act", color);
    const i = document.createElement("span");
    i.className = "a-icon";
    i.innerHTML = icon(ICONS[ic]);
    const n = document.createElement("div");
    n.className = "dn";
    n.textContent = name;
    const s = document.createElement("small");
    s.textContent = sub;
    n.append(s);
    r.append(i, n);
    if (right) r.append(right);
    rows.push(r);
  };
  // Une ligne par appli : « utilise la caméra et le micro » plutôt que deux lignes.
  const apps = [...new Set([...devices.camera, ...devices.microphone])];
  for (const a of apps) {
    const cam = devices.camera.includes(a);
    const mic = devices.microphone.includes(a);
    if (cam && mic) row("camera", "#30d158", a, "utilise la caméra et le micro");
    else if (cam) row("camera", "#30d158", a, "utilise la caméra");
    else row("mic", "#ff9f0a", a, "utilise le micro");
  }
  for (const b of devices.batteries) {
    const lvl = document.createElement("div");
    lvl.className = "lvl";
    lvl.style.setProperty("--lvl", levelColor(b.level));
    lvl.innerHTML = `<span class="bar"><i style="width:${b.level}%"></i></span>${b.level} %`;
    row("battery", levelColor(b.level), b.name, b.kind === "dualsense" ? "Manette PlayStation" : "Bluetooth", lvl);
  }
  if (!rows.length) {
    list.innerHTML = '<div class="feed-empty">Aucun appareil</div>';
  } else list.replaceChildren(...rows);
  // Hauteur ajustée au contenu (2 à 4 lignes visibles, défilement au-delà).
  const pageH = 40 + Math.min(4, Math.max(2, rows.length)) * 44;
  list.parentElement!.style.height = `${pageH}px`;
  TAB_HEIGHT.devices = pageH + TABBAR_H;
  update();
}

/** Titre trop long : il défile doucement d'un bout à l'autre (comme sur Mac), sinon il reste fixe. */
function setMarquee(el: HTMLElement, text: string) {
  if (el.dataset.text === text) return;
  el.dataset.text = text;
  const span = document.createElement("span");
  span.textContent = text;
  el.replaceChildren(span);
  requestAnimationFrame(() => measureMarquee(el));
}

function measureMarquee(el: HTMLElement) {
  const span = el.firstElementChild as HTMLElement | null;
  if (!span || !el.clientWidth) return; // onglet caché : on mesurera quand il s'affichera
  const over = span.offsetWidth - el.clientWidth;
  el.classList.toggle("marquee", over > 4);
  if (over > 4) {
    el.style.setProperty("--mq", `${-over - 8}px`);
    el.style.setProperty("--mq-d", `${Math.max(5, over / 22 + 3)}s`);
  }
}
// La largeur change (onglet Musique affiché, Island agrandie) : on remesure.
new ResizeObserver(() => measureMarquee(mTitle)).observe(mTitle);

// ---------- visualiseur (vrai spectre) ----------
let vizOn = false;
let lastSpectrum = 0;
const mViz = $("m-viz");
mViz.replaceChildren(...Array.from({ length: 24 }, () => document.createElement("i")));
const vizBars = [...mViz.children] as HTMLElement[];
mViz.classList.add("idle");

function syncVisualizer() {
  const want = !!music?.playing && !fullscreen;
  if (want !== vizOn) {
    vizOn = want;
    void api.visualizerSet(want);
  }
}

function onSpectrum(bands: number[]) {
  const any = bands.some((b) => b > 6);
  if (any) lastSpectrum = Date.now();
  mViz.classList.toggle("idle", Date.now() - lastSpectrum > 1500); // silence : les barres s'effacent
  for (let i = 0; i < vizBars.length; i++) vizBars[i].style.transform = `scaleY(${Math.max(0.02, (bands[i] ?? 0) / 255)})`;
  const eq = aTrail.querySelector<HTMLElement>(".eq");
  if (eq) {
    const groups = [[0, 3], [3, 6], [6, 10], [10, 15], [15, 24]];
    eq.classList.toggle("live", Date.now() - lastSpectrum < 1500);
    if (eq.classList.contains("live")) {
      [...eq.children].forEach((bar, i) => {
        const [a, b] = groups[i];
        let m = 0;
        for (let k = a; k < b; k++) m = Math.max(m, bands[k] ?? 0);
        (bar as HTMLElement).style.transform = `scaleY(${Math.max(0.15, m / 255)})`;
      });
    }
  }
}

// ---------- paroles ----------
let lyrics: LoadedLyrics | null = null;
let lyricsKey = "";
let lyricIndex = -2;
const mLyric = $("m-lyric");

async function refreshLyrics() {
  const key = trackKey(music);
  if (key === lyricsKey) return;
  lyricsKey = key;
  lyrics = null;
  lyricIndex = -2;
  mLyric.textContent = "";
  mPage.classList.add("no-lyrics");
  if (!key || !music) return;
  const opts2 = await api.moduleOptions<{ lyrics?: boolean }>("island");
  if (opts2.lyrics === false) return;
  const l = await loadLyrics(music);
  if (lyricsKey !== key) return; // le morceau a changé entre-temps
  lyrics = l;
  mPage.classList.toggle("no-lyrics", !l || (!l.lines.length && !l.plain.length));
  renderLyric();
}

function renderLyric() {
  if (!lyrics || !music) return;
  if (!lyrics.lines.length) {
    const t = lyrics.instrumental ? "♪ Instrumental" : "";
    if (mLyric.textContent !== t) mLyric.textContent = t;
    return;
  }
  const i = currentLine(lyrics.lines, positionOf(music));
  if (i === lyricIndex) return;
  lyricIndex = i;
  mLyric.textContent = i >= 0 ? lyrics.lines[i].text || "♪" : "";
  mLyric.classList.remove("swap-in");
  void mLyric.offsetWidth;
  mLyric.classList.add("swap-in");
}

// Paroles fluides : 4 fois par seconde, seulement quand l'onglet Musique est ouvert.
setInterval(() => {
  if (isOpen() && tab === "music") renderLyric();
}, 250);

$("m-kara").addEventListener("click", (e) => {
  e.stopPropagation();
  void api.karaokeToggle();
});

function renderMusic() {
  const m = music;
  const has = !!m?.hasSession && !!(m.title || m.artist);
  mPage.classList.toggle("empty", !has);
  setMarquee(mTitle, has ? m!.title || "Sans titre" : "Rien en lecture");
  mArtist.textContent = has ? m!.artist : "";
  mApp.textContent = has ? m!.appName : "";
  mDur.textContent = m && m.duration > 0 ? fmtTime(m.duration) : "";
  mToggle.innerHTML = m?.playing ? PAUSE_SVG : PLAY_SVG;
  // Aujourd'hui : la musique en cours, à droite de l'heure (un clic ouvre l'onglet Musique).
  tNp.hidden = !has;
  tNpTitle.textContent = has ? m!.title || "Sans titre" : "";
  tNpArtist.textContent = has ? m!.artist : "";
  if (!musicArt && !tNpArt.innerHTML) tNpArt.innerHTML = icon("note");
  mProgress.classList.toggle("no-seek", !m?.canSeek || !(m.duration > 0));
  renderMusicProgress();
  syncMusicActivity();
  syncVisualizer();
  void refreshLyrics();
}

/** La musique en lecture occupe la pilule (priorité la plus basse) ; en pause, elle s'efface. */
function syncMusicActivity() {
  const m = music;
  if (m?.hasSession && m.playing && (m.title || m.artist)) {
    queue.push({
      id: "music",
      kind: "music",
      title: m.title || m.appName,
      subtitle: m.artist,
      image: musicArt,
      accent: musicAccent,
    });
  } else queue.end("music");
}

$("m-prev").addEventListener("click", (e) => { e.stopPropagation(); void api.musicControl("prev"); });
$("m-next").addEventListener("click", (e) => { e.stopPropagation(); void api.musicControl("next"); });
mToggle.addEventListener("click", (e) => {
  e.stopPropagation();
  if (music) { music = { ...music, playing: !music.playing }; renderMusic(); } // retour immédiat
  void api.musicControl("toggle");
});
mProgress.addEventListener("click", (e) => {
  e.stopPropagation();
  if (!music?.canSeek || !(music.duration > 0)) return;
  const r = mProgress.getBoundingClientRect();
  const sec = clamp01((e.clientX - r.left) / r.width) * music.duration;
  music = { ...music, position: sec, updatedAt: Date.now() };
  renderMusicProgress();
  void api.musicControl("seek", sec);
});

// ---------- minuteur et rappels ----------
let timers: TimersData = { timer: null, reminders: [] };
const tRunning = $("t-running");
const tIdle = $("t-idle");
const tLeft = $("t-left");
const tLabel = $("t-label");
const tBar = $("t-bar");
const tNext = $("t-next");
const PRESETS = [1, 3, 5, 10, 15, 25, 45, 60];

$("t-presets").replaceChildren(
  ...PRESETS.map((min) => {
    const b = document.createElement("button");
    b.className = "chip";
    b.textContent = min === 60 ? "1 h" : `${min} min`;
    b.addEventListener("click", (e) => { e.stopPropagation(); void api.timerStart(min * 60_000); });
    return b;
  }),
);
document.querySelectorAll<HTMLButtonElement>("[data-add]").forEach((b) =>
  b.addEventListener("click", (e) => { e.stopPropagation(); void api.timerAdd(Number(b.dataset.add)); }),
);
$("t-cancel").addEventListener("click", (e) => { e.stopPropagation(); void api.timerCancel(); });

function nextReminder(): { at: Date; label: string } | null {
  const now = new Date();
  let best: { at: Date; label: string } | null = null;
  for (const r of timers.reminders) {
    if (!r.enabled) continue;
    const [hh, mm] = r.time.split(":").map(Number);
    for (let off = 0; off < 8; off++) {
      const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + off, hh, mm);
      const dow = (d.getDay() + 6) % 7;
      if (d <= now) continue;
      if (r.days.length && !r.days.includes(dow)) continue;
      if (!best || d < best.at) best = { at: d, label: r.label || "Rappel" };
      break;
    }
  }
  return best;
}

function renderTimer() {
  const t = timers.timer;
  tRunning.hidden = !t;
  tIdle.hidden = !!t;
  if (t) {
    const left = t.endsAt - Date.now();
    tLeft.textContent = formatCountdown(left);
    tLabel.textContent = t.label || "Minuteur";
    tBar.style.transform = `scaleX(${t.durationMs > 0 ? clamp01(left / t.durationMs) : 0})`;
  }
  const n = nextReminder();
  const days = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
  if (n) {
    const sameDay = n.at.toDateString() === new Date().toDateString();
    const when = sameDay ? "" : `${days[n.at.getDay()]} `;
    tNext.textContent = `${n.label}, ${when}${pad2(n.at.getHours())}:${pad2(n.at.getMinutes())}`;
  } else tNext.textContent = "Aucun rappel";
}

function applyTimers(d: TimersData) {
  timers = d;
  if (d.timer) {
    queue.push({ id: "timer", kind: "timer", title: d.timer.label || "Minuteur", endsAt: d.timer.endsAt, durationMs: 0 });
  } else queue.end("timer");
  renderTimer();
}

// ---------- historique ----------
function renderFeed() {
  const items = queue.feed;
  if (!items.length) {
    feedEl.innerHTML = '<div class="feed-empty">Rien de nouveau</div>';
  } else {
    feedEl.replaceChildren(
      ...items.map(({ activity: a, at }) => {
        const row = document.createElement("div");
        row.className = "feed-item";
        row.style.setProperty("--act", a.accent || "var(--sola-accent)");
        const icon = document.createElement("span");
        icon.className = "a-icon";
        icon.innerHTML = iconSvg(a);
        const text = document.createElement("div");
        text.className = "ft";
        const b = document.createElement("b");
        b.textContent = a.title;
        const sub = document.createElement("span");
        sub.textContent = a.subtitle ?? "";
        text.append(b, sub);
        const time = document.createElement("time");
        const d = new Date(at);
        time.textContent = `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
        row.append(icon, text, time);
        return row;
      }),
    );
  }
  if (tab === "feed" && isOpen()) feedSeen = items.length;
  const unseen = Math.max(0, items.length - feedSeen);
  const label = unseen ? String(unseen) : "";
  if (feedCount.textContent !== label) {
    feedCount.textContent = label;
    // La pastille change la largeur de l'onglet : on recale l'indicateur.
    moveTabIndicator();
  }
}

// ---------- onglets ----------
function setTab(t: Tab) {
  tab = t;
  // Onglet Favoris ouvert : un fichier déposé sur l'Island devient un favori.
  void api.islandDropToFavorites(t === "fav");
  tabs.forEach((b) => b.classList.toggle("active", b.dataset.tab === t));
  pages.forEach((p) => p.classList.toggle("show", p.dataset.tab === t));
  moveTabIndicator();
  renderFeed();
  update();
}

function moveTabIndicator() {
  const b = tabs.find((x) => x.dataset.tab === tab);
  if (!b) return;
  tabInd.style.width = `${b.offsetWidth}px`;
  // Un point centré sous l'icône active (la largeur est fixée par le CSS).
  tabInd.style.transform = `translateX(${b.offsetLeft + b.offsetWidth / 2}px)`;
}

tabs.forEach((b) =>
  b.addEventListener("click", (e) => {
    e.stopPropagation();
    setTab(b.dataset.tab as Tab);
  }),
);
tNp.addEventListener("click", (e) => {
  e.stopPropagation();
  setTab("music");
});
$("feed-clear").addEventListener("click", (e) => {
  e.stopPropagation();
  queue.clearFeed();
  feedSeen = 0;
});

// ---------- options ----------
function applyOptions(o: IslandOptions) {
  opts = { ...opts, ...o };
  applyPlacement();
  // Opacité du fond (0–100 %) : avec ou sans Liquid Glass.
  document.documentElement.style.setProperty("--bg-opacity", String(Math.min(100, Math.max(0, opts.bgOpacity ?? 60)) / 100));
  renderClock(true);
  update();
}

/** Position verticale et style « encoche » selon la barre des menus. */
function applyPlacement() {
  document.documentElement.style.setProperty("--offset-y", `${topOffset()}px`);
  island.classList.toggle("attached", attached());
  // Encoche noire et opaque : le Liquid Glass ne se verrait pas, on l'éteint (économie).
  // Noire et opaque, comme sur iPhone : jamais d'effet de verre (et rien à capturer derrière).
  applyGlassOptions({ ...opts, glass: false });
}

/** La barre des menus est-elle active sur l'écran de cette Island ? */
async function refreshMenubar() {
  try {
    const snap = await api.snapshot();
    const mb = snap.modules.find((m) => m.id === "menubar");
    let on = !!mb?.enabled;
    if (on && /-\d+$/.test(WINDOW_LABEL)) on = (mb?.options as { allScreens?: boolean }).allScreens !== false;
    if (on !== menubarOn) {
      menubarOn = on;
      applyPlacement();
      update();
    }
  } catch {
    /* réglages indisponibles : on garde l'état actuel */
  }
}

// ---------- horloge ----------
const dateFmt = new Intl.DateTimeFormat("fr-FR", { weekday: "long", day: "numeric", month: "long" });
let lastMinute = -1;

function pad2(n: number) {
  return String(n).padStart(2, "0");
}

function renderClock(force = false) {
  const d = new Date();
  const H = d.getHours();
  const m = d.getMinutes();
  const h = opts.format24h ? H : H % 12 || 12;
  const ampm = opts.format24h ? "" : H < 12 ? "AM" : "PM";
  const hm = `${opts.format24h ? pad2(h) : h}:${pad2(m)}`;

  let compact = hm;
  if (opts.showSeconds) compact += `:${pad2(d.getSeconds())}`;
  if (ampm) compact += ` ${ampm}`;
  cTime.textContent = compact;
  eSec.textContent = pad2(d.getSeconds());

  if (m !== lastMinute || force) {
    if (lastMinute !== -1 && !force) {
      for (const el of [cTime, eHm]) {
        el.classList.remove("tick");
        void el.offsetWidth; // relance l'animation
        el.classList.add("tick");
      }
    }
    lastMinute = m;
    eHm.textContent = hm;
    eAmpm.textContent = ampm;
    eDate.textContent = dateFmt.format(d);
  }
}

function scheduleClock() {
  renderClock();
  tickActivities();
  // Aligné sur la seconde pile : pas de dérive, pas de timer inutile.
  window.setTimeout(scheduleClock, 1000 - (Date.now() % 1000) + 5);
}

// ---------- interactions ----------
function onHover(h: boolean) {
  window.clearTimeout(hoverTimer);
  // Petit délai à l'entrée (évite les ouvertures accidentelles), plus long à la sortie (anti-scintillement).
  hoverTimer = window.setTimeout(
    () => {
      hovered = h;
      if (h && tab === "feed") feedSeen = queue.feed.length;
      update();
      renderFeed();
      if (h) requestAnimationFrame(moveTabIndicator);
    },
    h ? opts.hoverDelay : 160,
  );
}

island.addEventListener("click", (e) => {
  const cur = queue.current();
  // Appel : le micro coupe / rétablit le micro du PC ; ailleurs, on ramène l'appli devant.
  if (cur?.kind === "call" && !isOpen()) {
    if ((e.target as Element).closest(".call-mic")) {
      void invoke<boolean | null>("mic_mute_toggle").then((m) => {
        if (m == null) return;
        micMuted = m;
        aTrail.innerHTML = callTrail(cur);
      });
    } else if (cur.target) void invoke("activity_open", { target: cur.target });
    return;
  }
  // Notification : un clic ouvre l'appli qui l'a envoyée (Windows ne permet pas d'y répondre d'ici).
  if (cur?.kind === "notification" && cur.target && !isOpen()) {
    void invoke("activity_open", { target: cur.target });
    queue.end(cur.id);
    return;
  }
  // Une alerte se ferme d'un clic.
  if (cur?.kind === "alert" && !isOpen()) {
    queue.end(cur.id);
    return;
  }
  // Comme la Dynamic Island : un clic sur l'Island fermée l'ouvre et la garde ouverte. Les clics
  // DANS l'Island ouverte (onglets, pochette, fond, historique…) ne changent plus rien : avant, ils
  // l'épinglaient sans le vouloir et elle restait bloquée ouverte. Elle se referme d'un clic ailleurs.
  if (!isOpen()) {
    pinned = true;
    update();
  }
});

/** Referme une Island épinglée (clic ailleurs, Échap). */
function unpin() {
  if (!pinned) return;
  pinned = false;
  update();
}
window.addEventListener("blur", unpin);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") unpin();
});

// Molette au-dessus de l'Island = volume.
island.addEventListener(
  "wheel",
  (e) => {
    e.preventDefault();
    if (e.deltaY === 0) return;
    void api.volumeStep(e.deltaY < 0 ? 0.02 : -0.02);
  },
  { passive: false },
);

// Clic droit = réglages.
document.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  void api.openSettings();
});

queue.onChange(() => {
  update();
  renderFeed();
});

// ---------- démarrage ----------
async function main() {
  await initTheme();
  onTheme((t) => {
    // Forme : un peu plus de rebond (comme la Dynamic Island) ; animations réduites : quasi immédiat.
    const base = motionReduced() ? { stiffness: 4000, damping: 126 } : themedSpring(t.animation, t.animation.speed, 1.05, 0.82);
    anim.configure(base, {
      // Le contenu suit des ressorts plus amortis (pas de rebond sur les opacités).
      p: themedSpring(t.animation, t.animation.speed, 0.85, 1.25),
      q: themedSpring(t.animation, t.animation.speed, 0.9, 1.3),
      a: themedSpring(t.animation, t.animation.speed, 0.6, 1.3),
    });
    update();
  });

  // Barre des menus d'abord : en encoche, le verre n'est jamais démarré pour rien.
  await refreshMenubar();
  applyOptions(await api.moduleOptions<IslandOptions>("island"));
  await onModuleOptions<IslandOptions>("island", applyOptions);
  await on(EVENTS.config, () => void refreshMenubar());
  await onModuleOptions("menubar", () => void refreshMenubar());
  await on<boolean>(EVENTS.islandHover, onHover);
  await on<boolean>(EVENTS.islandFullscreen, (f) => {
    fullscreen = f;
    pauseGlass(f);
    if (f) {
      hovered = false;
      pinned = false;
    }
    update();
  });
  await on<Activity>(EVENTS.islandActivity, (a) => queue.push(a));
  await on<string>(EVENTS.islandActivityEnd, (id) => queue.end(id));

  // Fichiers glissés au-dessus de l'Island → ouverture sur l'Étagère.
  await on<boolean>(EVENTS.islandDrag, (over) => {
    if (over === dragOver) return;
    dragOver = over;
    island.classList.toggle("drop-target", over);
    if (over && tab !== "shelf" && tab !== "fav") setTab("shelf");
    else update();
  });

  // Lot 2 : météo/agenda, presse-papiers, étagère (chacun se gère seul).
  void initToday();
  void initClipboard();
  void initShelf();
  void initFavorites(() => {
    // Appli lancée : l'Island se referme.
    pinned = false;
    hovered = false;
    update();
  });

  // Appareils, visualiseur
  await on<DevicesState>(EVENTS.devices, (d) => { devices = d; renderDevices(); });
  devices = await api.devicesState();
  renderDevices();
  await on<number[]>(EVENTS.spectrum, onSpectrum);

  // Musique
  await on<MusicState>(EVENTS.music, (m) => { music = m; renderMusic(); });
  await on<{ version: number; dataUrl: string | null }>(EVENTS.musicArt, (a) => void setMusicArt(a.dataUrl));
  music = await api.musicState();
  await setMusicArt(await api.musicArt());
  renderMusic();

  // Minuteur et rappels
  await on<TimersData>(EVENTS.timers, applyTimers);
  applyTimers(await api.timersState());
  renderFeed();
  scheduleClock();
}

void main();
