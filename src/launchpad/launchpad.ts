// Launchpad façon macOS : toutes les applis (index du Lanceur), 35 par page, recherche en haut.
import "../styles/base.css";
import "./launchpad.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { initTheme } from "../core/theme";
import { genericApp, hydrateIcons } from "../core/icons";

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
  document.documentElement.classList.remove("open");
  void invoke("launchpad_hide");
};

async function loadIndex() {
  const idx = await invoke<{ apps: AppEntry[] }>("launcher_index").catch(() => ({ apps: [] as AppEntry[] }));
  const seen = new Set<string>();
  apps = idx.apps
    .filter((a) => a.name && !seen.has(a.name.toLowerCase()) && seen.add(a.name.toLowerCase()))
    .sort((a, b) => a.name.localeCompare(b.name, "fr", { sensitivity: "base" }));
}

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
  if (known) ico.innerHTML = `<img src="${convertFileSrc(known)}" alt="">`;
  else {
    ico.innerHTML = genericApp();
  }
  const name = document.createElement("span");
  name.textContent = a.name;
  b.append(ico, name);
  b.addEventListener("click", (e) => {
    e.stopPropagation();
    launch(a);
  });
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
          box.innerHTML = `<img src="${convertFileSrc(path)}" alt="">`;
        }
      }),
    );
  }
}

function go(p: number) {
  const count = pagesEl.children.length;
  page = Math.max(0, Math.min(count - 1, p));
  pagesEl.style.transform = `translateX(${-page * 100}vw)`;
  [...dotsEl.children].forEach((d, i) => d.classList.toggle("on", i === page));
  void loadIcons(page);
}

// Molette : une page à la fois (avec un petit délai pour les pavés tactiles).
let wheelLock = 0;
window.addEventListener(
  "wheel",
  (e) => {
    const now = Date.now();
    if (now < wheelLock) return;
    const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
    if (Math.abs(d) < 12) return;
    wheelLock = now + 450;
    go(page + (d > 0 ? 1 : -1));
  },
  { passive: true },
);

// Clic sur le fond (hors appli, recherche, points) : fermer.
document.addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  if (!t.closest(".app, .search, .dots")) hide();
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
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
    });
  });
  // Premier affichage (la fenêtre vient d'être créée et montrée).
  requestAnimationFrame(() => {
    document.documentElement.classList.add("open");
    q.focus();
  });
}

void main();
