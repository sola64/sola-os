// Launchpad façon macOS : toutes les applis (index du Lanceur), 35 par page, recherche en haut.
import "../styles/base.css";
import "./launchpad.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { dur, initTheme } from "../core/theme";
import { genericApp, hydrateIcons } from "../core/icons";
import { setAppIcon } from "../core/appicon";

hydrateIcons();

interface AppEntry { name: string; id: string }

const PER_PAGE = 35;
const $ = (id: string) => document.getElementById(id)!;
const q = $("q") as HTMLInputElement;
const pagesEl = $("pages");
const dotsEl = $("dots");

let apps: AppEntry[] = [];
let shown: AppEntry[] = [];
let page = 0;
let sel = -1; // appli sélectionnée au clavier (dans la recherche)
const icons = new Map<string, string | null>();

const hide = () => {
  setJiggle(false);
  document.documentElement.classList.remove("open");
  void invoke("launchpad_hide");
};

async function loadIndex() {
  const idx = await invoke<{ apps: AppEntry[] }>("launcher_index").catch(() => ({ apps: [] as AppEntry[] }));
  const seen = new Set<string>();
  apps = idx.apps
    .filter((a) => a.name && !seen.has(a.name.toLowerCase()) && seen.add(a.name.toLowerCase()))
    .sort((a, b) => a.name.localeCompare(b.name, "fr", { sensitivity: "base" }));
  // Ordre choisi en mode « icônes qui tremblent » ; les nouvelles applis vont à la fin.
  const saved: string[] = JSON.parse(localStorage.getItem(ORDER_KEY) ?? "[]");
  if (saved.length) {
    const rank = new Map(saved.map((id, i) => [id, i]));
    apps.sort((a, b) => (rank.get(a.id) ?? 1e6) - (rank.get(b.id) ?? 1e6));
  }
}

const ORDER_KEY = "sola-launchpad-order";
const saveOrder = () => localStorage.setItem(ORDER_KEY, JSON.stringify(apps.map((a) => a.id)));

const norm = (s: string) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();

function render() {
  const text = norm(q.value.trim());
  shown = text ? apps.filter((a) => norm(a.name).includes(text)) : apps;
  const count = Math.max(1, Math.ceil(shown.length / PER_PAGE));
  page = Math.min(page, count - 1);
  pagesEl.replaceChildren();
  for (let p = 0; p < count; p++) {
    const pg = document.createElement("div");
    pg.className = "page";
    const slice = shown.slice(p * PER_PAGE, (p + 1) * PER_PAGE);
    if (!slice.length) {
      const e = document.createElement("div");
      e.className = "empty";
      e.textContent = "Aucun résultat";
      pg.append(e);
    }
    slice.forEach((a, i) => pg.append(tile(a, p * PER_PAGE + i)));
    pagesEl.append(pg);
  }
  dotsEl.replaceChildren(
    ...(count > 1
      ? Array.from({ length: count }, (_, i) => {
          const d = document.createElement("button");
          d.className = i === page ? "on" : "";
          d.addEventListener("click", (e) => {
            e.stopPropagation();
            go(i);
          });
          return d;
        })
      : []),
  );
  go(page);
  void loadIcons(page);
}

function tile(a: AppEntry, index: number) {
  const b = document.createElement("button");
  b.className = `app${index === sel ? " sel" : ""}`;
  b.dataset.id = a.id;
  const ico = document.createElement("div");
  ico.className = "ico";
  const known = icons.get(a.id);
  if (known) {
    const img = document.createElement("img");
    img.alt = "";
    setAppIcon(img, known);
    ico.replaceChildren(img);
  } else {
    ico.innerHTML = genericApp();
  }
  const name = document.createElement("span");
  name.textContent = a.name;
  b.append(ico, name);
  b.addEventListener("click", (e) => {
    e.stopPropagation();
    if (suppressClick || jiggle) return;
    launch(a);
  });
  b.addEventListener("pointerdown", (e) => onTilePointerDown(e, b, a));
  return b;
}

function launch(a: AppEntry) {
  hide();
  void invoke("launcher_launch", { id: a.id });
}

/** Icônes de la page visible d'abord (puis la suivante), une fois chacune (mises en cache). */
async function loadIcons(p: number) {
  for (const pp of [p, p + 1]) {
    const slice = shown.slice(pp * PER_PAGE, (pp + 1) * PER_PAGE);
    await Promise.all(
      slice.map(async (a) => {
        if (icons.has(a.id)) return;
        icons.set(a.id, null);
        const path = await invoke<string | null>("launcher_icon", { id: a.id }).catch(() => null);
        icons.set(a.id, path);
        if (!path) return;
        const box = pagesEl.querySelector<HTMLElement>(`.app[data-id="${CSS.escape(a.id)}"] .ico`);
        if (box) {
          const img = document.createElement("img");
          img.alt = "";
          setAppIcon(img, path);
          box.replaceChildren(img);
        }
      }),
    );
  }
}

function go(p: number) {
  const count = pagesEl.children.length;
  page = Math.max(0, Math.min(count - 1, p));
  pagesEl.style.transition = "";
  pagesEl.style.transform = `translateX(${-page * 100}vw)`;
  [...dotsEl.children].forEach((d, i) => d.classList.toggle("on", i === page));
  void loadIcons(page);
}

// Molette : une page à la fois. Pavé tactile (défilement horizontal) : les pages suivent le doigt,
// puis se posent sur la plus proche (ou la suivante si le geste était rapide).
let wheelLock = 0;
let swipeX = 0;
let swipeTimer = 0;
let swipeV = 0;
window.addEventListener(
  "wheel",
  (e) => {
    if (Math.abs(e.deltaX) > Math.abs(e.deltaY) && e.deltaMode === 0) {
      swipeX -= e.deltaX;
      swipeV = -e.deltaX;
      follow(swipeX);
      clearTimeout(swipeTimer);
      swipeTimer = window.setTimeout(() => {
        settle(swipeX, swipeV * 8);
        swipeX = 0;
      }, 90);
      return;
    }
    const now = Date.now();
    if (now < wheelLock) return;
    const d = e.deltaY;
    if (Math.abs(d) < 12) return;
    wheelLock = now + 450;
    go(page + (d > 0 ? 1 : -1));
  },
  { passive: true },
);

/** Pages décalées de `dx` px sous le doigt (avec résistance aux bords). */
function follow(dx: number) {
  const count = pagesEl.children.length;
  const atEdge = (page === 0 && dx > 0) || (page === count - 1 && dx < 0);
  const d = atEdge ? dx / 3 : dx;
  pagesEl.style.transition = "none";
  pagesEl.style.transform = `translateX(${-page * window.innerWidth + d}px)`;
}

/** Fin du geste : page la plus proche, ou la suivante si l'élan (px/s) est suffisant. */
function settle(dx: number, velocity: number) {
  const w = window.innerWidth;
  let target = page;
  if (dx < -w * 0.25 || velocity < -900) target = page + 1;
  else if (dx > w * 0.25 || velocity > 900) target = page - 1;
  go(target);
}

// Glisser à la souris sur le fond : même chose qu'au pavé tactile.
let drag: { x: number; t: number; lastX: number; lastT: number; moved: boolean } | null = null;
let suppressClick = false;
window.addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || jiggle || (e.target as HTMLElement).closest(".search, .dots")) return;
  drag = { x: e.clientX, t: e.timeStamp, lastX: e.clientX, lastT: e.timeStamp, moved: false };
});
window.addEventListener("pointermove", (e) => {
  if (!drag) return;
  const dx = e.clientX - drag.x;
  if (!drag.moved && Math.abs(dx) < 8) return;
  if (!drag.moved) cancelLongPress();
  drag.moved = true;
  drag.lastX = e.clientX;
  drag.lastT = e.timeStamp;
  follow(dx);
});
window.addEventListener("pointerup", (e) => {
  if (!drag) return;
  const d = drag;
  drag = null;
  if (!d.moved) return;
  suppressClick = true;
  setTimeout(() => (suppressClick = false), 0);
  const dt = Math.max(1, e.timeStamp - d.lastT);
  const v = dt < 80 ? ((e.clientX - d.lastX) / dt) * 1000 * 6 : 0;
  settle(e.clientX - d.x, v);
});

// ---------- mode « icônes qui tremblent » : appui long, puis glisser pour réorganiser ----------
let jiggle = false;
let pressTimer = 0;
let moving: { el: HTMLElement; app: AppEntry; x: number; y: number } | null = null;

function setJiggle(on: boolean) {
  jiggle = on;
  document.documentElement.classList.toggle("jiggle", on);
}
function cancelLongPress() {
  clearTimeout(pressTimer);
}

function onTilePointerDown(e: PointerEvent, el: HTMLElement, a: AppEntry) {
  if (e.button !== 0 || q.value) return;
  if (jiggle) {
    e.stopPropagation();
    moving = { el, app: a, x: e.clientX, y: e.clientY };
    el.classList.add("moving");
    el.setPointerCapture(e.pointerId);
    return;
  }
  cancelLongPress();
  pressTimer = window.setTimeout(() => {
    drag = null;
    suppressClick = true;
    setJiggle(true);
    window.addEventListener("click", () => setTimeout(() => (suppressClick = false), 0), { once: true, capture: true });
  }, 550);
}
window.addEventListener("pointerup", cancelLongPress);

window.addEventListener("pointermove", (e) => {
  if (!moving) return;
  moving.el.style.transform = `translate(${e.clientX - moving.x}px, ${e.clientY - moving.y}px) scale(1.12)`;
});
window.addEventListener("pointerup", (e) => {
  if (!moving) return;
  const m = moving;
  moving = null;
  m.el.classList.remove("moving");
  m.el.style.transform = "";
  m.el.style.visibility = "hidden";
  const over = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>(".app");
  m.el.style.visibility = "";
  const to = over ? apps.findIndex((x) => x.id === over.dataset.id) : -1;
  const from = apps.findIndex((x) => x.id === m.app.id);
  if (to < 0 || from < 0 || to === from) return;
  apps.splice(to, 0, ...apps.splice(from, 1));
  saveOrder();
  render();
});

// Clic sur le fond (hors appli, recherche, points) : fermer (ou quitter le mode tremblement).
document.addEventListener("click", (e) => {
  if (suppressClick) return;
  const t = e.target as HTMLElement;
  if (t.closest(".app, .search, .dots")) return;
  if (jiggle) return setJiggle(false);
  hide();
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    if (jiggle) return setJiggle(false);
    if (q.value) {
      q.value = "";
      sel = -1;
      render();
    } else hide();
    return;
  }
  if (e.key === "ArrowRight" && !q.value) return go(page + 1);
  if (e.key === "ArrowLeft" && !q.value) return go(page - 1);
  if (e.key === "Enter" && shown.length) {
    launch(shown[Math.max(0, sel)]);
  }
});

q.addEventListener("input", () => {
  page = 0;
  sel = q.value.trim() ? 0 : -1;
  render();
});

// Fond : le fond d'écran Windows, flouté.
async function loadWallpaper() {
  const p = await invoke<string | null>("wallpaper_path").catch(() => null);
  if (!p) {
    document.documentElement.classList.add("nowp");
    return;
  }
  document.documentElement.style.setProperty("--wp", `url("${convertFileSrc(p)}")`);
}

async function main() {
  await initTheme();
  void loadWallpaper();
  await loadIndex();
  render();
  await on("launchpad://show", async () => {
    q.value = "";
    sel = -1;
    page = 0;
    await loadIndex();
    render();
    document.documentElement.classList.remove("open");
    requestAnimationFrame(() => {
      document.documentElement.classList.add("open");
      q.focus();
      arrive();
    });
  });
  // Premier affichage (la fenêtre vient d'être créée et montrée).
  requestAnimationFrame(() => {
    document.documentElement.classList.add("open");
    q.focus();
    arrive();
  });
}

/** Ouverture : les icônes de la page arrivent depuis le centre de l'écran. */
function arrive() {
  const ms = dur(420);
  if (!ms) return;
  const cx = window.innerWidth / 2;
  const cy = window.innerHeight / 2;
  const pg = pagesEl.children[page] as HTMLElement | undefined;
  pg?.querySelectorAll<HTMLElement>(".app").forEach((el) => {
    const r = el.getBoundingClientRect();
    const dx = (cx - (r.left + r.width / 2)) * 0.35;
    const dy = (cy - (r.top + r.height / 2)) * 0.35;
    el.animate([{ transform: `translate(${dx}px, ${dy}px) scale(0.6)`, opacity: 0 }, { transform: "none", opacity: 1 }], {
      duration: ms,
      easing: "cubic-bezier(0.22, 1, 0.36, 1)",
    });
  });
}

void main();
