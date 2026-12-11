// Launcher façon Spotlight : une barre, des résultats classés, tout au clavier.
import "../styles/base.css";
import "./launcher.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, on, onModuleOptions } from "../core/api";
import { initTheme } from "../core/theme";
import { genericApp, hydrateIcons, icon } from "../core/icons";

hydrateIcons();
import { createGlass } from "../core/glass";
import { calc, convert, fmtNumber, fuzzy, norm, SETTINGS, type Match } from "./engine";

interface AppEntry { name: string; id: string }
interface FileEntry { name: string; path: string; isDir: boolean }
interface Options { webSearch: string; indexFiles: boolean }

type Item = {
  kind: "app" | "file" | "setting" | "web" | "command" | "calc" | "sola";
  title: string;
  sub: string;
  run: (alt: boolean) => void | Promise<void>;
  marks?: number[];
  icon?: string | null; // chemin d'icône (asset)
  iconKey?: string; // pour charger l'icône à la demande
  glyph?: string; // SVG de secours
  score: number;
  usage?: string; // clé de fréquence d'utilisation
};

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const panel = $("panel");
const q = $<HTMLInputElement>("q");
const results = $("results");
const win = getCurrentWindow();

let apps: AppEntry[] = [];
let files: FileEntry[] = [];
let opts: Options = { webSearch: "google", indexFiles: true };
let items: Item[] = [];
let sel = 0;
const icons = new Map<string, string | null>();

// ---------------------------------------------------------------- utilisation (les plus lancés d'abord)
const usage: Record<string, number> = JSON.parse(localStorage.getItem("sola-launcher-usage") ?? "{}");
function bump(key?: string) {
  if (!key) return;
  usage[key] = (usage[key] ?? 0) + 1;
  localStorage.setItem("sola-launcher-usage", JSON.stringify(usage));
}
const boost = (key: string) => Math.min(250, Math.log2(1 + (usage[key] ?? 0)) * 60);

// ---------------------------------------------------------------- glyphes
const G = {
  setting: icon("gear"),
  web: icon("globe"),
  command: icon("terminal"),
  folder: icon("folder"),
  file: icon("file"),
  sola: icon("sola"),
};

const WEB: Record<string, [string, string]> = {
  google: ["Google", "https://www.google.com/search?q="],
  bing: ["Bing", "https://www.bing.com/search?q="],
  duckduckgo: ["DuckDuckGo", "https://duckduckgo.com/?q="],
};

const hide = () => void invoke("launcher_hide");
const done = () => {
  q.value = "";
  hide();
};

// ---------------------------------------------------------------- recherche

function search(raw: string): Item[] {
  const text = raw.trim();
  if (!text) return [];
  const out: Item[] = [];

  // « > commande » : PowerShell.
  if (text.startsWith(">")) {
    const cmd = text.slice(1).trim();
    if (cmd) out.push({ kind: "command", title: cmd, sub: "Exécuter dans PowerShell", glyph: G.command, score: 9999, run: () => void invoke("launcher_run", { command: cmd }).then(done) });
    return out;
  }

  // Calcul / conversion : résultat en grand, en tête. Entrée = copier.
  const conv = convert(text);
  const val = conv ? conv.value : calc(text);
  if (val !== null) {
    const shown = fmtNumber(val) + (conv ? ` ${conv.label}` : "");
    out.push({
      kind: "calc", title: shown, sub: conv ? text : `${text} =`, score: 9000,
      run: async () => {
        await navigator.clipboard.writeText(String(Math.round(val * 1e10) / 1e10)).catch(() => {});
        done();
      },
    });
  }

  const add = (it: Omit<Item, "score">, m: Match | null, extra = 0) => {
    if (m) out.push({ ...it, marks: m.marks, score: m.score + extra + (it.usage ? boost(it.usage) : 0) });
  };

  for (const a of apps) {
    add({ kind: "app", title: a.name, sub: "Application", iconKey: `app:${a.id}`, usage: `app:${a.id}`,
      run: () => { bump(`app:${a.id}`); return invoke("launcher_launch", { id: a.id }).then(done); } }, fuzzy(text, a.name), 120);
  }
  for (const [name, uri, kw] of SETTINGS) {
    const m = fuzzy(text, name) ?? (kw && norm(kw).includes(norm(text)) && text.length > 2 ? { score: 420, marks: [] } : null);
    add({ kind: "setting", title: name, sub: "Paramètres Windows", glyph: G.setting, usage: `set:${uri}`,
      run: () => { bump(`set:${uri}`); return invoke("launcher_open", { target: uri }).then(done); } }, m);
  }
  const sola: [string, () => void][] = [
    ["Sola Launcher (jeux)", () => void invoke("games_open")],
    ["Réglages de Sola OS", () => void api.openSettings()],
    ["Quitter Sola OS", () => void api.quit()],
  ];
  for (const [name, fn] of sola) add({ kind: "sola", title: name, sub: "Sola OS", glyph: G.sola, run: () => { fn(); hide(); } }, fuzzy(text, name));

  if (opts.indexFiles && text.length >= 2) {
    let n = 0;
    for (const f of files) {
      const m = fuzzy(text, f.name);
      if (!m || m.score < 450) continue; // fichiers : seulement les bonnes correspondances
      add({ kind: "file", title: f.name, sub: f.path, iconKey: `file:${f.path}`, glyph: f.isDir ? G.folder : G.file, usage: `file:${f.path}`,
        run: (alt) => { bump(`file:${f.path}`); return (alt ? api.revealPath(f.path) : invoke("launcher_open", { target: f.path })).then(done); } }, m, -60);
      if (++n > 400) break;
    }
  }

  // Classement, avec des quotas par catégorie pour garder une liste lisible.
  out.sort((a, b) => b.score - a.score);
  const quota: Record<string, number> = { calc: 1, app: 7, setting: 4, sola: 2, file: 7, command: 1 };
  const counts: Record<string, number> = {};
  const kept = out.filter((it) => (counts[it.kind] = (counts[it.kind] ?? 0) + 1) <= (quota[it.kind] ?? 5));

  const [engineName, base] = WEB[opts.webSearch] ?? WEB.google;
  kept.push({ kind: "web", title: `Rechercher « ${text} » sur ${engineName}`, sub: "Navigateur", glyph: G.web, score: -1,
    run: () => void invoke("launcher_open", { target: base + encodeURIComponent(text) }).then(done) });
  return kept;
}

// ---------------------------------------------------------------- affichage

const GROUPS: Record<string, string> = { app: "Applications", setting: "Paramètres", file: "Fichiers", web: "Web", command: "Commande", sola: "Sola OS" };

function highlight(title: string, marks?: number[]) {
  const span = document.createElement("span");
  span.className = "t";
  if (!marks?.length) {
    span.textContent = title;
    return span;
  }
  const set = new Set(marks);
  let buf = "";
  let inMark = false;
  const flush = () => {
    if (!buf) return;
    if (inMark) {
      const m = document.createElement("mark");
      m.textContent = buf;
      span.append(m);
    } else span.append(buf);
    buf = "";
  };
  [...title].forEach((ch, i) => {
    const mk = set.has(i);
    if (mk !== inMark) {
      flush();
      inMark = mk;
    }
    buf += ch;
  });
  flush();
  return span;
}

async function loadIcon(it: Item, box: HTMLElement) {
  const key = it.iconKey!;
  if (!icons.has(key)) {
    icons.set(key, null);
    const path = key.startsWith("app:")
      ? await invoke<string | null>("launcher_icon", { id: key.slice(4) }).catch(() => null)
      : (await api.appInfo(key.slice(5)).catch(() => ({ icon: null }))).icon;
    icons.set(key, path);
  }
  const p = icons.get(key);
  if (p && box.isConnected) {
    box.classList.remove("tile", "letter", "gen");
    box.innerHTML = `<img src="${convertFileSrc(p)}" alt="">`;
  }
}

function render() {
  results.replaceChildren();
  let lastGroup = "";
  // Meilleur résultat d'abord (hors calcul), puis groupes.
  items.forEach((it, i) => {
    if (it.kind === "calc") {
      const d = document.createElement("div");
      d.className = `calc${i === sel ? " sel" : ""}`;
      d.innerHTML = `<span class="v"></span><span class="e"></span>`;
      d.querySelector(".v")!.textContent = it.title;
      d.querySelector(".e")!.textContent = `${it.sub}   ·   ↵ copier`;
      d.addEventListener("click", () => void it.run(false));
      results.append(d);
      return;
    }
    const group = i === (items[0]?.kind === "calc" ? 1 : 0) ? "Meilleur résultat" : GROUPS[it.kind] ?? "";
    if (group !== lastGroup) {
      const g = document.createElement("div");
      g.className = "group";
      g.textContent = group;
      results.append(g);
      lastGroup = group;
    }
    const row = document.createElement("div");
    row.className = `row${i === sel ? " sel" : ""}`;
    const ic = document.createElement("div");
    ic.className = `ic${it.iconKey && !icons.get(it.iconKey) ? " tile" : it.iconKey ? "" : " tile"}`;
    ic.innerHTML = it.glyph ?? "";
    // En attendant l'icône (ou s'il n'y en a pas) : l'initiale, comme dans le Dock.
    if (!it.glyph && it.iconKey) {
      ic.classList.add("gen");
      ic.innerHTML = genericApp();
    }
    if (it.iconKey) {
      const cached = icons.get(it.iconKey);
      if (cached) {
        ic.classList.remove("tile", "letter");
        ic.innerHTML = `<img src="${convertFileSrc(cached)}" alt="">`;
      }
      else if (i < 14) void loadIcon(it, ic);
    }
    const tx = document.createElement("div");
    tx.className = "tx";
    const sub = document.createElement("span");
    sub.className = "s";
    sub.textContent = it.sub;
    tx.append(highlight(it.title, it.marks), sub);
    const k = document.createElement("span");
    k.className = "k";
    k.textContent = "↵";
    row.append(ic, tx, k);
    row.addEventListener("mousemove", () => {
      if (sel !== i) {
        sel = i;
        mark();
      }
    });
    row.addEventListener("click", (e) => void it.run(e.ctrlKey));
    results.append(row);
  });
  layout();
}

/** Met à jour la sélection sans tout redessiner. */
function mark() {
  const rows = [...results.querySelectorAll<HTMLElement>(".row, .calc")];
  rows.forEach((r, i) => r.classList.toggle("sel", i === sel));
  rows[sel]?.scrollIntoView({ block: "nearest" });
}

// ---------------------------------------------------------------- Liquid Glass

const glass = createGlass({
  name: "launcher",
  root: $("glass-root"),
  bg: $("glass-bg") as HTMLCanvasElement,
  shell: $("glass-shell"),
  host: panel,
  captureRect: () => {
    const r = panel.getBoundingClientRect();
    return { x: Math.max(0, r.left - 16), y: 0, w: r.width + 32, h: r.height + 16 };
  },
});

function layout() {
  const r = panel.getBoundingClientRect();
  glass.sync(r.width, r.height, 18);
}

// ---------------------------------------------------------------- évènements

q.addEventListener("input", () => {
  items = search(q.value);
  sel = 0;
  render();
});

q.addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown") {
    e.preventDefault();
    sel = Math.min(items.length - 1, sel + 1);
    mark();
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    sel = Math.max(0, sel - 1);
    mark();
  } else if (e.key === "Enter") {
    e.preventDefault();
    void items[sel]?.run(e.ctrlKey);
  } else if (e.key === "Escape") {
    e.preventDefault();
    if (q.value) {
      q.value = "";
      items = [];
      render();
    } else hide();
  }
});

// Clic en dehors du panneau, ou fenêtre qui perd le focus : on se cache.
document.addEventListener("mousedown", (e) => {
  if (!panel.contains(e.target as Node)) hide();
});
// Verre : en pause quand le Launcher est caché, puis libéré (WebGL + capture) après 1 min sans usage.
const GLASS_LOOK = { blur: 0.5, refraction: 0.5 };
let glassRelease = 0;
void win.onFocusChanged(({ payload: focused }) => {
  if (!focused) hide();
  glass.pause(!focused);
  clearTimeout(glassRelease);
  if (!focused) glassRelease = window.setTimeout(() => glass.set(false), 60_000);
});

async function loadIndex() {
  const idx = await invoke<{ apps: AppEntry[]; files: FileEntry[] }>("launcher_index");
  apps = idx.apps;
  files = idx.files;
}

async function main() {
  await initTheme();
  opts = { ...opts, ...(await api.moduleOptions<Options>("launcher")) };
  await onModuleOptions<Options>("launcher", (o) => (opts = { ...opts, ...o }));
  await loadIndex();
  await on("sola://search-index", () => void loadIndex());
  await on("launcher://show", () => {
    panel.classList.remove("enter");
    void panel.offsetWidth;
    panel.classList.add("enter");
    q.focus();
    q.select();
    if (q.value) {
      items = search(q.value);
      render();
    }
    clearTimeout(glassRelease);
    glass.set(true, GLASS_LOOK);
    glass.pause(false);
  });
  // Caché au départ : le verre ne démarre qu'à la première ouverture.
  glass.pause(true);
  layout();
  document.addEventListener("contextmenu", (e) => e.preventDefault());
}

void main();
