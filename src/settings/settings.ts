// Réglages Sola OS.
import "../styles/base.css";
import "./settings.css";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { api, EVENTS, on, type Favorite, type ModuleInfo, type NotchStatus, type PlayerInfo, type Reminder, type Snapshot, type Theme, type TimersData } from "../core/api";
import { currentTheme, initTheme } from "../core/theme";
import { BUNDLED_IDS, GALLERY, openEditor, readThemeFile } from "./theme-editor";
import { genericApp, hydrateIcons, icon } from "../core/icons";
import { showWelcome, welcomeDone } from "./welcome";
import { FACES, renderFace, type Face } from "../core/clockface";

hydrateIcons();

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const win = getCurrentWindow();
let snap: Snapshot;

// ---------- utilitaires ----------
function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Record<string, unknown> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") el.className = String(v);
    else if (k === "html") el.innerHTML = String(v);
    else if (k.startsWith("on") && typeof v === "function")
      el.addEventListener(k.slice(2), v as EventListener);
    else if (v !== undefined && v !== false) el.setAttribute(k, String(v));
  }
  el.append(...children);
  return el;
}

let toastTimer = 0;
function toast(msg: string) {
  const t = $("toast");
  t.textContent = msg;
  t.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => t.classList.remove("show"), 2200);
}

function switchEl(checked: boolean, onChange: (v: boolean) => void, disabled = false) {
  const sw = h("button", {
    class: "switch",
    role: "switch",
    "aria-checked": String(checked),
    disabled,
  }, h("span"));
  sw.addEventListener("click", () => {
    const v = sw.getAttribute("aria-checked") !== "true";
    sw.setAttribute("aria-checked", String(v)); // retour visuel immédiat
    onChange(v);
  });
  return sw;
}

// Icône des modules (clé envoyée par Sola OS) → glyphe plein sur tuile colorée.
const ICONS: Record<string, string> = {
  island: "nav-island",
  dock: "nav-dock",
  launcher: "nav-launcher",
  notch: "nav-notch",
  switcher: "nav-switcher",
  corners: "nav-corners",
  menubar: "nav-menubar",
  widgets: "nav-widgets",
  hud: "nav-hud",
  snap: "nav-snap",
  mission: "nav-mission",
  screensaver: "nav-screensaver",
  lights: "nav-lights",
  games: "nav-games",
}

// ---------- navigation ----------
function setupNav() {
  const items = [...document.querySelectorAll<HTMLButtonElement>(".nav-item")];
  const indicator = $("nav-indicator");
  const move = (btn: HTMLElement) => {
    indicator.style.transform = `translateY(${btn.offsetTop}px)`;
  };
  const go = (page: string) => {
    currentPage = page;
    items.forEach((b) => b.classList.toggle("active", b.dataset.page === page));
    document
      .querySelectorAll<HTMLElement>(".page")
      .forEach((p) => p.classList.toggle("active", p.dataset.page === page));
    const btn = items.find((b) => b.dataset.page === page);
    indicator.style.opacity = btn ? "1" : "0"; // page de recherche : pas d'élément sélectionné
    if (btn) move(btn);
  };
  items.forEach((b) =>
    b.addEventListener("click", () => {
      ($("search") as HTMLInputElement).value = "";
      go(b.dataset.page!);
    }),
  );
  // Première image : pastille sur la page ACTIVE (si on a déjà changé de page entre-temps, on ne la ramène pas en haut).
  requestAnimationFrame(() => {
    const active = items.find((b) => b.classList.contains("active"));
    if (active) move(active);
  });
  return go;
}

// ---------- À propos ----------
function setupAbout() {
  const status = $("about-status");
  $("about-site").addEventListener("click", () => void invoke("launcher_open", { target: "https://github.com/sola64/sola-os" }));
  $("about-bug").addEventListener("click", async () => {
    try {
      await invoke("bug_report");
      status.textContent = "Rapport créé dans Téléchargements.";
    } catch (e) {
      status.textContent = String(e);
    }
  });
  const btn = $("about-update");
  let ready = false;
  btn.addEventListener("click", async () => {
    btn.setAttribute("disabled", "");
    try {
      if (ready) {
        status.textContent = "Installation… Sola OS va redémarrer.";
        await invoke("update_install");
        return;
      }
      status.textContent = "Recherche…";
      const u = await invoke<{ configured: boolean; current: string; available: string | null }>("update_check");
      if (u.available) {
        ready = true;
        status.textContent = `La version ${u.available} est disponible.`;
        btn.textContent = "Installer et redémarrer";
      } else status.textContent = "Sola OS est à jour.";
    } catch {
      status.textContent = "Impossible de vérifier pour le moment.";
    } finally {
      btn.removeAttribute("disabled");
    }
  });
}

// ---------- recherche (comme les Réglages du Mac) ----------
let currentPage = "modules";
const norm = (s: string) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();

function setupSearch(go: (page: string) => void) {
  const input = $("search") as HTMLInputElement;
  const box = $("search-results");
  let before = "modules";
  const pageName = (p: string) => document.querySelector(`.nav-item[data-page="${p}"] span`)?.textContent ?? p;
  input.addEventListener("input", () => {
    const q = norm(input.value.trim());
    if (!q) return go(before);
    if (currentPage !== "search") before = currentPage;
    const words = q.split(/\s+/);
    const hits: { page: string; title: string; sub: string; el: HTMLElement }[] = [];
    document.querySelectorAll<HTMLElement>(".page").forEach((p) => {
      const page = p.dataset.page!;
      if (page === "search") return;
      p.querySelectorAll<HTMLElement>(".row, .module, .theme").forEach((r) => {
        const title = r.querySelector(".row-title, .module-name, .theme-name")?.textContent?.trim() ?? "";
        const sub = r.querySelector(".row-sub, .module-desc, .theme-desc")?.textContent?.trim() ?? "";
        const hay = norm(`${pageName(page)} ${title} ${sub}`);
        if (title && words.every((w) => hay.includes(w))) hits.push({ page, title, sub, el: r });
      });
    });
    box.replaceChildren(
      ...(hits.length
        ? hits.slice(0, 40).map((hit) => {
            const row = h("button", { class: "row result" },
              h("div", { class: "row-text" }, h("div", { class: "row-title" }, hit.title), h("div", { class: "row-sub" }, `${pageName(hit.page)}${hit.sub ? " · " + hit.sub : ""}`)),
              h("span", { class: "result-go", html: icon("caret-right") }),
            );
            row.addEventListener("click", () => {
              input.value = "";
              go(hit.page);
              hit.el.scrollIntoView({ behavior: "smooth", block: "center" });
              hit.el.classList.remove("flash");
              void hit.el.offsetWidth;
              hit.el.classList.add("flash");
            });
            return row;
          })
        : [h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Aucun résultat"), h("div", { class: "row-sub" }, "Essaie un autre mot : « verre », « météo », « raccourci »…")))]),
    );
    go("search");
  });
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey && e.key.toLowerCase() === "f") || (e.key === "/" && document.activeElement?.tagName !== "INPUT")) {
      e.preventDefault();
      input.focus();
      input.select();
    }
    if (e.key === "Escape" && document.activeElement === input && input.value) {
      input.value = "";
      go(before);
    }
  });
}

// ---------- couleur d'accent ----------
async function renderAccent() {
  const box = $("accent-row");
  const src = await invoke<string>("accent_get").catch(() => "windows");
  // Comme les Réglages du Mac : une rangée de pastilles de couleur.
  const SWATCHES: [string, string, string][] = [
    ["windows", "Windows", "conic-gradient(#ff453a, #ff9f0a, #ffd60a, #32d74b, #0a84ff, #bf5af2, #ff453a)"],
    ["blue", "Bleu", "#0a84ff"],
    ["purple", "Violet", "#bf5af2"],
    ["pink", "Rose", "#ff375f"],
    ["red", "Rouge", "#ff453a"],
    ["orange", "Orange", "#ff9f0a"],
    ["yellow", "Jaune", "#ffd60a"],
    ["green", "Vert", "#32d74b"],
    ["graphite", "Graphite", "#8e8e93"],
    ["wallpaper", "Fond d'écran", "radial-gradient(circle at 30% 30%, #ffd27a, #e8745a 45%, #3d5aa8 80%)"],
    ["theme", "Thème", "linear-gradient(135deg, var(--sola-accent), var(--sola-accent-2))"],
  ];
  const label = h("span", { class: "swatch-name" }, SWATCHES.find(([v]) => v === src)?.[1] ?? "");
  const swatches = h("div", { class: "swatches" },
    ...SWATCHES.map(([v, name, bg]) => {
      const b = h("button", { class: `swatch${v === src ? " on" : ""}`, title: name, "aria-label": name }) as HTMLButtonElement;
      b.style.background = bg;
      b.addEventListener("click", () => {
        swatches.querySelectorAll(".swatch").forEach((e) => e.classList.toggle("on", e === b));
        label.textContent = name;
        void invoke("accent_set", { source: v });
      });
      return b;
    }),
  );
  box.replaceChildren(
    h("div", { class: "row" },
      h("div", { class: "row-text" },
        h("div", { class: "row-title" }, "Couleur d'accent"),
        h("div", { class: "row-sub" }, "Boutons, interrupteurs, sélections et pastilles partout dans Sola OS. « Windows » suit la couleur choisie dans Windows, « Fond d'écran » la couleur dominante de ton fond."),
      ),
      h("div", { class: "swatch-col" }, swatches, label),
    ),
    await motionRow(),
    await iconsRow(),
  );
}

// ---------- fond d'écran dynamique et thème jour / nuit ----------
interface SunInfo {
  wallpaper: string;
  themeWallpaper: boolean;
  liveWallpaper?: boolean;
  autoTheme: boolean;
  dayTheme: string;
  nightTheme: string;
  styles: { id: string; name: string }[];
  sun: { elevation: number; evening: boolean; sunrise: string | null; sunset: string | null };
}

async function renderSun() {
  const info = await invoke<SunInfo>("appearance_get").catch(() => null);
  if (!info) return;
  const set = (patch: Partial<SunInfo>) => invoke("appearance_set", { patch }).catch(() => {});

  // Tuiles des fonds : « Le mien » puis les fonds dynamiques, avec un aperçu à l'heure actuelle.
  const grid = $("wall-grid");
  const tiles: HTMLButtonElement[] = [];
  const pick = (id: string, b: HTMLButtonElement) => {
    tiles.forEach((t) => t.classList.toggle("on", t === b));
    void set({ wallpaper: id });
    toast(id ? "Fond d'écran dynamique appliqué" : "Ton fond d'écran est remis");
  };
  const tile = (id: string, name: string, sub: string) => {
    const img = h("div", { class: "wall-img" });
    const b = h("button", { class: `wall-tile${info.wallpaper === id ? " on" : ""}` }, img, h("div", { class: "wall-name" }, name), h("div", { class: "wall-sub" }, sub)) as HTMLButtonElement;
    b.addEventListener("click", () => pick(id, b));
    tiles.push(b);
    return { b, img };
  };
  const mine = tile("", "Le mien", "Celui de Windows");
  mine.img.classList.add("mine");
  void invoke<string | null>("wallpaper_path").then((p) => {
    if (p) mine.img.style.backgroundImage = `url("${convertFileSrc(p)}")`;
  });
  const dyn = info.styles.map((s) => {
    const t = tile(s.id, s.name, "Dynamique");
    // Survol : le fond défile de l'aube à la nuit, comme l'aperçu des fonds dynamiques du Mac.
    const frames: string[] = [];
    void invoke<string | null>("wallpaper_preview", { style: s.id }).then((u) => u && (t.img.style.backgroundImage = `url("${u}")`));
    let timer = 0;
    t.b.addEventListener("mouseenter", async () => {
      if (!frames.length) {
        for (const e of [-14, -4, 2, 10, 30, 50, 10, 2, -4]) frames.push((await invoke<string | null>("wallpaper_preview", { style: s.id, elevation: e })) ?? "");
      }
      let i = 0;
      clearInterval(timer);
      timer = window.setInterval(() => {
        if (frames[i]) t.img.style.backgroundImage = `url("${frames[i]}")`;
        i = (i + 1) % frames.length;
      }, 420);
    });
    t.b.addEventListener("mouseleave", () => {
      clearInterval(timer);
      void invoke<string | null>("wallpaper_preview", { style: s.id }).then((u) => u && (t.img.style.backgroundImage = `url("${u}")`));
    });
    return t.b;
  });
  grid.replaceChildren(mine.b, ...dyn);
  // Wallpaper Engine dessine par-dessus le fond de Windows : on prévient, sinon on croirait que rien ne change.
  document.getElementById("live-note")?.remove();
  if (info.liveWallpaper) grid.after(h("p", { class: "hint warn-note", id: "live-note" }, "Wallpaper Engine est lancé : il affiche son propre fond par-dessus celui de Windows. Pour voir un fond dynamique, mets Wallpaper Engine en pause ou quitte-le."));

  const themeSel = (cur: string, onPick: (v: string) => void) => {
    const sel = h("select", { class: "select" }) as HTMLSelectElement;
    for (const t of snap.themes) {
      const o = h("option", { value: t.id }, t.name) as HTMLOptionElement;
      o.selected = t.id === cur;
      sel.append(o);
    }
    sel.addEventListener("change", () => onPick(sel.value));
    return sel;
  };
  const sunTxt = info.sun.sunrise && info.sun.sunset ? `Aujourd'hui : lever à ${info.sun.sunrise}, coucher à ${info.sun.sunset}.` : "";
  const day = themeSel(info.dayTheme, (v) => void set({ dayTheme: v }));
  const night = themeSel(info.nightTheme, (v) => void set({ nightTheme: v }));
  const pair = h("div", { class: "sun-pair" }, h("label", {}, h("span", { html: icon("sun") }), day), h("label", {}, h("span", { html: icon("moon") }), night));
  pair.classList.toggle("off", !info.autoTheme);
  $("sun-card").replaceChildren(
    h("div", { class: "row" },
      h("div", { class: "row-text" },
        h("div", { class: "row-title" }, "Thème automatique"),
        h("div", { class: "row-sub" }, `Un thème le jour, un autre la nuit, comme l'apparence « Auto » du Mac. ${sunTxt} La ville de la météo (Island) sert à calculer l'heure du soleil.`),
      ),
      switchEl(info.autoTheme, (v) => {
        pair.classList.toggle("off", !v);
        void set({ autoTheme: v });
      }),
    ),
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Thèmes du jour et de la nuit")), pair),
    h("div", { class: "row" },
      h("div", { class: "row-text" },
        h("div", { class: "row-title" }, "Fond d'écran des thèmes"),
        h("div", { class: "row-sub" }, "Quand « Le mien » est choisi, un thème qui a son propre fond d'écran l'applique avec lui."),
      ),
      switchEl(info.themeWallpaper, (v) => void set({ themeWallpaper: v })),
    ),
  );
}

async function iconsRow() {
  const cur = await invoke<string>("icons_get").catch(() => "uniform");
  return h("div", { class: "row" },
    h("div", { class: "row-text" },
      h("div", { class: "row-title" }, "Icônes d'applis harmonisées"),
      h("div", { class: "row-sub" }, "Comme sur Mac : toutes les icônes en carré arrondi (Dock, Launchpad, Alt+Tab)."),
    ),
    switchEl(cur !== "original", (v) => void invoke("icons_set", { value: v ? "uniform" : "original" })),
  );
}

async function motionRow() {
  const cur = await invoke<string>("motion_get").catch(() => "normal");
  const sel = h("select", { class: "select" }) as HTMLSelectElement;
  for (const [v, l] of [["normal", "Normales"], ["fast", "Rapides"], ["reduced", "Réduites"]]) {
    const o = h("option", { value: v }, l) as HTMLOptionElement;
    o.selected = cur === v;
    sel.append(o);
  }
  sel.addEventListener("change", () => void invoke("motion_set", { value: sel.value }));
  return h("div", { class: "row" },
    h("div", { class: "row-text" },
      h("div", { class: "row-title" }, "Animations"),
      h("div", { class: "row-sub" }, "« Réduites » : presque plus de mouvement, utile sur un PC peu puissant."),
    ),
    sel,
  );
}

// ---------- modules ----------
function renderModules() {
  const grid = $("module-grid");
  grid.replaceChildren(
    ...snap.modules.filter((m) => m.listed !== false).map((m) => {
      const card = h(
        "div",
        { class: `module${m.enabled ? " on" : ""}${m.available ? "" : " soon"}` },
        h(
          "div",
          { class: "module-head" },
          h("div", { class: "module-icon", "data-id": m.id, html: icon(ICONS[m.icon] ?? "nav-modules") }),
          switchEl(m.enabled, (v) => toggleModule(m, v, card), !m.available),
        ),
        h(
          "div",
          {},
          h(
            "div",
            { class: "module-name" },
            m.name,
            ...(m.available ? [] : [h("span", { class: "badge" }, "Bientôt")]),
            ...(m.id === "island" && (m.options as { engine?: string }).engine === "notchisland"
              ? [h("span", { class: "badge warn", title: "L'Island est affichée par l'app NotchIsland" }, "via NotchIsland")]
              : []),
          ),
          h("div", { class: "module-desc" }, m.description),
        ),
      );
      return card;
    }),
  );
}

async function toggleModule(m: Pick<ModuleInfo, "id" | "name">, enabled: boolean, card: HTMLElement) {
  card.classList.toggle("on", enabled);
  try {
    await api.setModuleEnabled(m.id, enabled);
    toast(`${m.name} ${enabled ? "activée" : "désactivée"}`);
  } catch (e) {
    toast(String(e));
    await refresh();
  }
}

// ---------- thèmes ----------
function themePreview(t: Theme) {
  const c = t.colors;
  const p = h("div", { class: "theme-preview" });
  p.style.background = `radial-gradient(120% 90% at 20% 0%, ${c.accent}33, transparent 60%), linear-gradient(160deg, ${c.surface}, #000)`;
  const pill = h("div", { class: "pill" }, h("i"), "9:41");
  pill.style.cssText += `background:${c.surface};color:${c.text};box-shadow:inset 0 0 0 1px ${c.border};border-radius:${Math.min(9, t.radius.island)}px`;
  (pill.firstChild as HTMLElement).style.background = c.accent;
  const panel = h("div", { class: "panel" });
  panel.style.cssText = `background:${c.surfaceRaised};box-shadow:inset 0 0 0 1px ${c.border};border-radius:${Math.round(t.radius.medium / 1.6)}px`;
  const bars: [string, string][] = [
    [c.text, "62%"],
    [c.textMuted, "40%"],
  ];
  for (const [col, w] of bars) {
    const b = h("div", { class: "bar" });
    b.style.cssText = `background:${col};width:${w};opacity:.8`;
    panel.append(b);
  }
  const dots = h("div", { class: "dots" });
  for (const col of [c.accent, c.accent2]) {
    const d = h("i");
    d.style.background = col;
    dots.append(d);
  }
  panel.append(dots);
  p.append(pill, panel);
  return p;
}

const ICON_EDIT = icon("edit");
const ICON_COPY = icon("copy");
const ICON_EXPORT = icon("export");
const ICON_TRASH = icon("trash");

function themeCard(t: Theme, actions: HTMLElement[], onPick?: () => void, active = false) {
  const card = h(
    "div",
    { class: `theme${active ? " active" : ""}`, tabindex: 0, role: "button" },
    themePreview(t),
    h("div", { class: "theme-meta" },
      h("div", { class: "theme-name" }, t.name, h("span", { class: "check", html: '<svg viewBox="0 0 12 12"><path d="M2.5 6.2l2.3 2.3 4.7-5"/></svg>' })),
      h("div", { class: "theme-desc" }, t.description ?? ""),
    ),
    h("div", { class: "theme-actions" }, ...actions),
  );
  if (onPick) {
    card.addEventListener("click", (e) => { if (!(e.target as HTMLElement).closest(".theme-actions")) onPick(); });
    card.addEventListener("keydown", (e) => { if (e.key === "Enter") onPick(); });
  }
  return card;
}

function actionBtn(icon: string, title: string, fn: () => void, cls = "") {
  return h("button", { class: `ta ${cls}`, title, html: icon, onclick: (e: Event) => { e.stopPropagation(); fn(); } });
}

function editTheme(t: Theme, isNew: boolean) {
  openEditor(h, t, isNew, (id) => {
    if (id) {
      toast(isNew ? "Thème créé et appliqué" : "Thème enregistré");
      void refresh(false);
    }
  });
}

function renderThemes() {
  const mine = new Set(snap.themes.map((t) => t.id));
  $("theme-grid").replaceChildren(
    ...snap.themes.map((t) => {
      const bundled = BUNDLED_IDS.includes(t.id);
      const acts = [
        actionBtn(bundled ? ICON_COPY : ICON_EDIT, bundled ? "Personnaliser (crée une copie)" : "Modifier", () => editTheme(t, false)),
        actionBtn(ICON_EXPORT, "Exporter (dans Téléchargements)", async () => {
          try { await api.themeExport(t.id); toast("Thème exporté dans Téléchargements"); } catch (e) { toast(String(e)); }
        }),
      ];
      if (!bundled) acts.push(actionBtn(ICON_TRASH, "Supprimer", async () => {
        if (!confirm(`Supprimer le thème « ${t.name} » ? Cette action est définitive.`)) return;
        try { await api.themeDelete(t.id); toast("Thème supprimé"); await refresh(false); } catch (e) { toast(String(e)); }
      }, "danger"));
      return themeCard(t, acts, () => {
        snap.theme = t.id;
        renderThemes();
        void api.setTheme(t.id);
      }, t.id === snap.theme);
    }),
  );
  $("theme-gallery").replaceChildren(
    ...GALLERY.map((t) => {
      const installed = mine.has(t.id);
      const btn = h("button", { class: `btn ${installed ? "ghost" : ""}`, disabled: installed }, installed ? "Installé" : "Installer");
      btn.addEventListener("click", async (e) => {
        e.stopPropagation();
        try { await api.themeSave(t, true); toast(`« ${t.name} » installé et appliqué`); await refresh(false); } catch (err) { toast(String(err)); }
      });
      return themeCard(t, [btn]);
    }),
  );
}

// ---------- island ----------
interface IslandOptions {
  offsetY: number;
  attachToMenubar: boolean;
  offsetX: number;
  expandOnHover: boolean;
  hoverDelay: number;
  showSeconds: boolean;
  format24h: boolean;
  compactWidth: number;
  hideInFullscreen: boolean;
  engine: "sola" | "notchisland";
  player: string;
  weatherCity: string;
  calendarUrl: string;
  clipboardHistory: boolean;
  clipboardOcr: boolean;
  downloadsToShelf: boolean;
  privacyAlerts: boolean;
  windowsNotifications: boolean;
  notifStyle?: "island" | "banner";
  bluetoothBattery: boolean;
  dualsenseFullMode: boolean;
  visualizer: boolean;
  lyrics: boolean;
  glass: boolean;
  captureVisible: boolean;
  glassBlur: number;
  glassRefraction: number;
  bgOpacity: number;
  allScreens: boolean;
}

type Field =
  | { key: keyof IslandOptions; kind: "switch"; title: string; sub: string }
  | { key: keyof IslandOptions; kind: "range"; title: string; sub: string; min: number; max: number; step: number; unit: string };

const ISLAND_FIELDS: Field[] = [
  { key: "allScreens", kind: "switch", title: "Sur tous les écrans", sub: "Une Island en haut de chaque écran (sinon : seulement l'écran principal)." },
  { key: "expandOnHover", kind: "switch", title: "Agrandir au survol", sub: "Affiche la date, la semaine et la progression du jour." },
  { key: "showSeconds", kind: "switch", title: "Secondes dans la pilule", sub: "Affiche hh:mm:ss au repos." },
  { key: "format24h", kind: "switch", title: "Format 24 heures", sub: "Sinon : 12 h avec AM / PM." },
  { key: "clipboardHistory", kind: "switch", title: "Historique du presse-papiers", sub: "Texte, liens et images copiés. Les mots de passe sont ignorés." },
  { key: "clipboardOcr", kind: "switch", title: "Lire le texte des captures", sub: "OCR hors ligne de Windows sur les images copiées (Win+Maj+S…)." },
  { key: "downloadsToShelf", kind: "switch", title: "Téléchargements vers l'étagère", sub: "Chaque fichier téléchargé arrive sur l'étagère." },
  { key: "visualizer", kind: "switch", title: "Visualiseur audio réel", sub: "Suit le son des haut-parleurs. Rien n'est enregistré." },
  { key: "lyrics", kind: "switch", title: "Paroles synchronisées", sub: "LRCLIB, gratuit et sans compte : seuls l'artiste, le titre et la durée sont envoyés." },
  { key: "windowsNotifications", kind: "switch", title: "Notifications Windows", sub: "Discord, WhatsApp, mails… dans l'Island ou en bannières (voir « Style des notifications »). Rien n'est enregistré." },
  { key: "privacyAlerts", kind: "switch", title: "Alerte caméra / micro", sub: "Prévient quand une appli se met à filmer ou à écouter." },
  { key: "bluetoothBattery", kind: "switch", title: "Batteries des accessoires", sub: "Casques, souris, manettes en Bluetooth ou à dongle USB (Logitech, Razer) : niveau dans l'onglet Appareils, alerte sous 15 %." },
  { key: "dualsenseFullMode", kind: "switch", title: "Batterie de la DualSense en Bluetooth", sub: "Nécessaire pour lire sa batterie, comme le fait Steam." },
  { key: "hideInFullscreen", kind: "switch", title: "S'effacer en plein écran", sub: "Jeux et vidéos en plein écran." },
  { key: "attachToMenubar", kind: "switch", title: "Encoche dans la barre des menus", sub: "L'Island se colle en haut, comme l'encoche d'un MacBook." },
  { key: "compactWidth", kind: "range", title: "Largeur au repos", sub: "Taille de la pilule compacte.", min: 96, max: 220, step: 2, unit: "px" },
  { key: "offsetY", kind: "range", title: "Distance au bord haut", sub: "Décale la pilule vers le bas.", min: 0, max: 48, step: 1, unit: "px" },
  { key: "offsetX", kind: "range", title: "Décalage horizontal", sub: "Utile si une autre appli occupe déjà le centre.", min: -900, max: 900, step: 10, unit: "px" },
  { key: "hoverDelay", kind: "range", title: "Délai avant agrandissement", sub: "Évite les ouvertures accidentelles.", min: 0, max: 500, step: 10, unit: "ms" },
];

function renderIsland() {
  const m = snap.modules.find((x) => x.id === "island") as ModuleInfo<IslandOptions> | undefined;
  const box = $("island-options");
  if (!m) return box.replaceChildren();
  const opts = m.options;
  const rows: HTMLElement[] = [];

  rows.push(
    h(
      "div",
      { class: "row" },
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Activer l'Island"), h("div", { class: "row-sub" }, "Affiche la pilule en haut de l'écran.")),
      switchEl(m.enabled, (v) => toggleModule(m, v, document.createElement("div"))),
    ),
  );

  // Moteur : une seule Island, affichée soit par Sola, soit par l'app NotchIsland.
  const engine = opts.engine ?? "sola";
  const seg = h(
    "div",
    { class: "seg" },
    ...(["sola", "notchisland"] as const).map((e) =>
      h(
        "button",
        {
          class: e === engine ? "active" : "",
          onclick: async () => {
            if (e === engine) return;
            toast(e === "sola" ? "Passage à l'Island Sola…" : "Passage à NotchIsland…");
            try {
              await api.setModuleOptions("island", { engine: e });
            } catch (err) {
              toast(String(err));
            }
            await refresh();
          },
        },
        e === "sola" ? "Sola" : "NotchIsland",
      ),
    ),
  );
  rows.push(
    h(
      "div",
      { class: "row" },
      h(
        "div",
        { class: "row-text" },
        h("div", { class: "row-title" }, "Moteur"),
        h(
          "div",
          { class: "row-sub" },
          engine === "sola"
            ? "Sola : la nouvelle Island. Ses fonctions arrivent au fil de la migration."
            : "NotchIsland : ton app actuelle, avec toutes ses fonctions, lancée par Sola OS.",
        ),
      ),
      seg,
    ),
  );

  // Où s'affichent les notifications de Windows : dans l'Island, ou en bannières comme sur Mac.
  const style = opts.notifStyle ?? "island";
  const notifSeg = h(
    "div",
    { class: "seg" },
    ...(["island", "banner"] as const).map((s) =>
      h(
        "button",
        {
          class: s === style ? "active" : "",
          onclick: async () => {
            if (s === (opts.notifStyle ?? "island")) return;
            await api.setModuleOptions("island", { notifStyle: s }).catch((e) => toast(String(e)));
            toast(s === "banner" ? "Notifications en bannières, en haut à droite" : "Notifications dans l'Island");
            await refresh();
          },
        },
        s === "island" ? "Dans l'Island" : "Bannières",
      ),
    ),
  );
  rows.push(
    h(
      "div",
      { class: "row" },
      h(
        "div",
        { class: "row-text" },
        h("div", { class: "row-title" }, "Style des notifications"),
        h("div", { class: "row-sub" }, "« Bannières » : en haut à droite de l'écran, comme sur Mac. Elles s'empilent, partent seules, un clic ouvre l'appli, un glissé vers la droite efface."),
      ),
      notifSeg,
    ),
  );

  let pending: Partial<IslandOptions> = {};
  let timer = 0;
  const send = (patch: Partial<IslandOptions>) => {
    Object.assign(pending, patch);
    if (timer) return;
    timer = window.setTimeout(() => {
      const p = pending;
      pending = {};
      timer = 0;
      void api.setModuleOptions("island", p);
    }, 40);
  };

  if (engine === "sola") rows.push(playerRow(opts.player ?? ""), weatherRow(opts.weatherCity ?? ""), calendarRow(opts.calendarUrl ?? ""));

  for (const f of engine === "notchisland" ? [] : ISLAND_FIELDS) {
    const text = h("div", { class: "row-text" }, h("div", { class: "row-title" }, f.title), h("div", { class: "row-sub" }, f.sub));
    let control: HTMLElement;
    if (f.kind === "switch") {
      control = switchEl(Boolean(opts[f.key]), (v) => send({ [f.key]: v }));
    } else {
      const val = Number(opts[f.key]);
      const input = h("input", { type: "range", min: f.min, max: f.max, step: f.step, value: val }) as HTMLInputElement;
      const out = h("output", {}, `${val} ${f.unit}`);
      const fill = () => input.style.setProperty("--fill", `${((Number(input.value) - f.min) / (f.max - f.min)) * 100}%`);
      fill();
      input.addEventListener("input", () => {
        out.textContent = `${input.value} ${f.unit}`;
        fill();
        send({ [f.key]: Number(input.value) });
      });
      control = h("div", { class: "slider" }, input, out);
    }
    rows.push(h("div", { class: "row" }, text, control));
  }
  box.replaceChildren(...rows);
  renderIslandTests(m.enabled && !m.suppressed);
  $("island-tests").hidden = engine === "notchisland";
  $("notch-panel").hidden = engine !== "notchisland";
  $("reminders-panel").hidden = engine === "notchisland";
  $("favorites-panel").hidden = engine === "notchisland";
  void renderFavorites();
  void renderReminders();
}

// ---------- lecteur multimédia ----------
function playerRow(current: string) {
  const select = h("select", { class: "select" }) as HTMLSelectElement;
  const fill = (players: PlayerInfo[]) => {
    const opts = [{ appId: "", name: "Automatique (celui qui joue)" }, ...players];
    if (current && !players.some((p) => p.appId === current)) opts.push({ appId: current, name: "Lecteur choisi (fermé)" });
    select.replaceChildren(...opts.map((p) => {
      const o = h("option", { value: p.appId }, p.name) as HTMLOptionElement;
      o.selected = p.appId === current;
      return o;
    }));
  };
  fill([]);
  void api.musicPlayers().then(fill);
  select.addEventListener("change", async () => {
    await api.setModuleOptions("island", { player: select.value });
    void api.musicControl("refresh");
    toast("Lecteur multimédia mis à jour");
  });
  return h(
    "div",
    { class: "row" },
    h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Lecteur multimédia"), h("div", { class: "row-sub" }, "Quelle appli l'Island suit quand plusieurs jouent (Spotify, navigateur…).")),
    select,
  );
}

// ---------- Dock ----------
const DOCK_FIELDS: { key: string; kind: "switch" | "range"; title: string; sub: string; min?: number; max?: number; step?: number; unit?: string }[] = [
  { key: "iconSize", kind: "range", title: "Taille des icônes", sub: "40 px correspond au Dock du Mac.", min: 28, max: 72, step: 2, unit: "px" },
  { key: "magnify", kind: "range", title: "Grossissement", sub: "Agrandissement magnétique sous la souris (0 = aucun).", min: 0, max: 120, step: 5, unit: "%" },
  { key: "allScreens", kind: "switch", title: "Sur tous les écrans", sub: "Un Dock en bas de chaque écran (sinon : seulement l'écran principal)." },
  { key: "autohide", kind: "switch", title: "Masquage automatique", sub: "Le Dock se cache ; touche le bas de l'écran pour le faire revenir." },
  { key: "smartHide", kind: "switch", title: "Masquage intelligent", sub: "Si Windows ne laisse pas la place en bas, le Dock ne rentre que quand une fenêtre agrandie passe dessous." },
  { key: "reserveSpace", kind: "switch", title: "Réserver la place", sub: "Les fenêtres agrandies s'arrêtent au-dessus du Dock." },
  { key: "showMinimized", kind: "switch", title: "Fenêtres réduites", sub: "Une miniature de chaque fenêtre réduite, à droite du Dock (comme sur Mac)." },
  { key: "showRunning", kind: "switch", title: "Applis ouvertes", sub: "Affiche aussi les applis ouvertes non épinglées, après le séparateur." },
  { key: "hideWindowsTaskbar", kind: "switch", title: "Remplacer la barre des tâches Windows", sub: "Le Dock prend sa place. Elle revient si le Dock est désactivé ou Sola OS fermé." },
  { key: "bottomMargin", kind: "range", title: "Distance au bord de l'écran", sub: "", min: 0, max: 24, step: 1, unit: "px" },
  { key: "bgOpacity", kind: "range", title: "Opacité du fond", sub: "Avec l'effet de verre : plus bas, plus de verre visible.", min: 0, max: 100, step: 5, unit: "%" },
  { key: "glass", kind: "switch", title: "Liquid Glass", sub: "Effet de verre sur ce qu'il y a derrière. L'élément devient invisible dans les captures d'écran." },
  { key: "captureVisible", kind: "switch", title: "Visible en capture et en stream", sub: "Apparaît dans les captures et les streams (Discord, OBS). Remplace le verre par un fond translucide." },
  { key: "glassBlur", kind: "range", title: "Flou du verre", sub: "", min: 0, max: 1, step: 0.05, unit: "" },
  { key: "glassRefraction", kind: "range", title: "Déformation des bords", sub: "Intensité de la déformation sur les bords.", min: 0, max: 1, step: 0.05, unit: "" },
];

function renderDock() {
  const m = snap.modules.find((x) => x.id === "dock") as ModuleInfo<Record<string, number | boolean>> | undefined;
  const box = $("dock-options");
  if (!m) return box.replaceChildren();
  const o = m.options;
  const rows: HTMLElement[] = [
    h("div", { class: "row" },
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Activer le Dock"), h("div", { class: "row-sub" }, "Barre d'applis en bas de l'écran.")),
      switchEl(m.enabled, (v) => toggleModule(m, v, document.createElement("div"))),
    ),
  ];
  // Bord de l écran (comme dans les réglages du Dock sur Mac).
  const pos = String(o.position ?? "bottom");
  rows.push(h("div", { class: "row" },
    h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Position à l'écran"), h("div", { class: "row-sub" }, "En bas, à gauche ou à droite. Sur un côté, le verre est remplacé par un fond translucide.")),
    h("div", { class: "seg" }, ...([["left", "Gauche"], ["bottom", "En bas"], ["right", "Droite"]] as const).map(([k, label]) =>
      h("button", {
        class: k === pos ? "active" : "",
        onclick: async () => {
          if (k === pos) return;
          await api.setModuleOptions("dock", { position: k });
          await refresh();
        },
      }, label))),
  ));
  let pending: Record<string, unknown> = {};
  let timer = 0;
  const send = (patch: Record<string, unknown>) => {
    Object.assign(pending, patch);
    if (timer) return;
    timer = window.setTimeout(() => {
      const p = pending;
      pending = {};
      timer = 0;
      void api.setModuleOptions("dock", p);
    }, 40);
  };
  for (const f of DOCK_FIELDS) {
    const text = h("div", { class: "row-text" }, h("div", { class: "row-title" }, f.title), ...(f.sub ? [h("div", { class: "row-sub" }, f.sub)] : []));
    let control: HTMLElement;
    if (f.kind === "switch") control = switchEl(Boolean(o[f.key]), (v) => send({ [f.key]: v }));
    else {
      const val = Number(o[f.key]);
      const input = h("input", { type: "range", min: f.min, max: f.max, step: f.step, value: val }) as HTMLInputElement;
      const out = h("output", {}, `${val} ${f.unit}`);
      const fill = () => input.style.setProperty("--fill", `${((Number(input.value) - f.min!) / (f.max! - f.min!)) * 100}%`);
      fill();
      input.addEventListener("input", () => {
        out.textContent = `${input.value} ${f.unit}`;
        fill();
        send({ [f.key]: Number(input.value) });
      });
      control = h("div", { class: "slider" }, input, out);
    }
    rows.push(h("div", { class: "row" }, text, control));
  }
  // Piles : dossiers à côté de la corbeille (clic = grille des fichiers récents, comme sur Mac).
  const stacks = new Set((o.stacks as unknown as string[]) ?? []);
  for (const [key, label] of [["downloads", "Téléchargements"], ["documents", "Documents"], ["desktop", "Bureau"], ["pictures", "Images"]]) {
    rows.push(h("div", { class: "row" },
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, `Pile « ${label} »`), h("div", { class: "row-sub" }, "Dossier à côté de la corbeille : un clic affiche ses fichiers les plus récents.")),
      switchEl(stacks.has(key), (v) => {
        if (v) stacks.add(key);
        else stacks.delete(key);
        void api.setModuleOptions("dock", { stacks: [...stacks] });
      })));
  }
  box.replaceChildren(...rows);
}

// ---------- Launcher ----------
function renderLauncher() {
  const m = snap.modules.find((x) => x.id === "launcher") as ModuleInfo<{ hotkey: string; webSearch: string; indexFiles: boolean }> | undefined;
  const box = $("launcher-options");
  if (!m) return box.replaceChildren();
  const o = m.options;
  const row = (title: string, sub: string, control: HTMLElement) =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), h("div", { class: "row-sub" }, sub)), control);

  const hotkey = h("input", { class: "input", type: "text", value: o.hotkey, placeholder: "Alt+Space", maxlength: 40 }) as HTMLInputElement;
  const saveKey = async () => {
    const v = hotkey.value.trim() || "Alt+Space";
    await api.setModuleOptions("launcher", { hotkey: v });
    toast(`Raccourci : ${v}`);
  };
  hotkey.addEventListener("keydown", (e) => { if (e.key === "Enter") void saveKey(); });

  const engine = h("select", { class: "select" }) as HTMLSelectElement;
  for (const [v, label] of [["google", "Google"], ["bing", "Bing"], ["duckduckgo", "DuckDuckGo"]]) {
    const op = h("option", { value: v }, label) as HTMLOptionElement;
    op.selected = o.webSearch === v;
    engine.append(op);
  }
  engine.addEventListener("change", () => void api.setModuleOptions("launcher", { webSearch: engine.value }));

  box.replaceChildren(
    row("Activer le Launcher", "Le raccourci ouvre la recherche sur l'écran où se trouve la souris.", switchEl(m.enabled, (v) => toggleModule(m, v, document.createElement("div")))),
    row("Raccourci", "Ex. Alt+Space, Ctrl+Space, Super+S. Entrée pour valider.", h("div", { class: "row-end" }, hotkey, h("button", { class: "btn", onclick: saveKey }, "Valider"))),
    row("Recherche web", "Proposée en dernier résultat.", engine),
    row("Chercher dans mes fichiers", "Bureau, Documents, Téléchargements, Images, Vidéos, Musique (noms seulement, sur ton PC).", switchEl(o.indexFiles, (v) => void api.setModuleOptions("launcher", { indexFiles: v }))),
  );
}

// ---------- Barre des menus ----------
function renderMenubar() {
  const m = snap.modules.find((x) => x.id === "menubar") as ModuleInfo<{ allScreens: boolean; reserveSpace: boolean; opacity: number; showDate: boolean; showSeconds: boolean; showBatteryPercent: boolean; showWeather?: boolean; mascot?: boolean; showNextEvent?: boolean; showTrayApps?: boolean; mascotNotifs?: boolean; mascotSongs?: boolean; mascotSneeze?: boolean; mascotIdle?: boolean; mascotDaypart?: boolean; mascotSize?: string; mascotColor?: string; mascotBirthday?: string }> | undefined;
  const box = $("menubar-options");
  if (!m) return box.replaceChildren();
  const o = m.options;
  const set = (patch: Record<string, unknown>) => void api.setModuleOptions("menubar", patch);
  const row = (title: string, sub: string, control: HTMLElement) =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), h("div", { class: "row-sub" }, sub)), control);
  const op = h("input", { type: "range", min: 0, max: 1, step: 0.05, value: o.opacity }) as HTMLInputElement;
  const out = h("output", {}, `${Math.round(o.opacity * 100)} %`);
  op.addEventListener("input", () => { out.textContent = `${Math.round(Number(op.value) * 100)} %`; });
  op.addEventListener("change", () => set({ opacity: Number(op.value) }));
  box.replaceChildren(
    row("Activer la barre des menus", "Une barre fine en haut de chaque écran. L'Island reste par-dessus, comme l'encoche d'un Mac.", switchEl(m.enabled, (v) => toggleModule(m, v, document.createElement("div")))),
    row("Sur tous les écrans", "Sinon, seulement sur l'écran principal.", switchEl(o.allScreens, (v) => set({ allScreens: v }))),
    row("Réserver la place", "Les fenêtres agrandies commencent sous la barre au lieu de passer dessous.", switchEl(o.reserveSpace, (v) => set({ reserveSpace: v }))),
    row("Opacité du fond", "0 % = transparente, 100 % = opaque.", h("div", { class: "slider" }, op, out)),
    row("Afficher la date", "Ex. « mer. 3 déc. » avant l'heure.", switchEl(o.showDate, (v) => set({ showDate: v }))),
    row("Afficher les secondes", "", switchEl(o.showSeconds, (v) => set({ showSeconds: v }))),
    row("Pourcentage de batterie", "Sur les PC portables.", switchEl(o.showBatteryPercent, (v) => set({ showBatteryPercent: v }))),
    row("Météo", "La température et le temps qu'il fait, à côté de l'heure.", switchEl(o.showWeather !== false, (v) => set({ showWeather: v }))),
    row("Petit nuage", "Une mascotte en pixel-art : elle danse avec la musique, se mouille quand il pleut, dort la nuit et te prévient si la batterie ou le réseau lâchent. Clic droit dessus : minuteur.", switchEl(o.mascot !== false, (v) => set({ mascot: v }))),
    ...(o.mascot === false ? [] : mascotRows(o, set, row)),
    row("Applis en arrière-plan", "Discord, Steam… (les icônes près de l'horloge de Windows), avec la flèche des icônes cachées. Clic : ouvrir · clic droit : menu de l'appli.", switchEl(o.showTrayApps !== false, (v) => set({ showTrayApps: v }))),
    row("Prochain rendez-vous", "Ex. « Réunion · Dans 15 min », quand il commence dans moins de 2 h.", switchEl(o.showNextEvent !== false, (v) => set({ showNextEvent: v }))),
  );
}

/** Réglages de Petit nuage (affichés sous son interrupteur quand il est activé). */
function mascotRows(
  o: { mascotNotifs?: boolean; mascotSongs?: boolean; mascotSneeze?: boolean; mascotIdle?: boolean; mascotDaypart?: boolean; mascotSize?: string; mascotColor?: string; mascotBirthday?: string },
  set: (patch: Record<string, unknown>) => void,
  row: (title: string, sub: string, control: HTMLElement) => HTMLElement,
): HTMLElement[] {
  const pick = (cur: string, list: [string, string][], key: string) => {
    const sel = h("select", { class: "select" }) as HTMLSelectElement;
    for (const [v, label] of list) {
      const op = h("option", { value: v }, label) as HTMLOptionElement;
      op.selected = v === cur;
      sel.append(op);
    }
    sel.addEventListener("change", () => set({ [key]: sel.value }));
    return sel;
  };
  // Anniversaire : on ne garde que le jour et le mois (MM-JJ).
  const bday = h("input", { class: "input", type: "date" }) as HTMLInputElement;
  if (o.mascotBirthday) bday.value = `2000-${o.mascotBirthday}`;
  bday.addEventListener("change", () => set({ mascotBirthday: bday.value ? bday.value.slice(5) : "" }));
  const sub = (r: HTMLElement) => {
    r.classList.add("sub-row");
    return r;
  };
  return [
    sub(row("Taille", "", pick(o.mascotSize ?? "m", [["s", "Petite"], ["m", "Normale"], ["l", "Grande"]], "mascotSize"))),
    sub(row("Couleur", "Pendant la musique, il prend la couleur de la pochette.", pick(o.mascotColor ?? "white", [["white", "Blanc"], ["pink", "Rose"], ["blue", "Bleu"], ["mint", "Menthe"], ["lavender", "Lavande"], ["accent", "Couleur d'accent"]], "mascotColor"))),
    sub(row("Annonce les notifications", "« Discord : Salut » dans une bulle (jamais en mode Concentration).", switchEl(o.mascotNotifs !== false, (v) => set({ mascotNotifs: v })))),
    sub(row("Annonce les chansons", "« ♪ Titre – Artiste » quand le morceau change.", switchEl(o.mascotSongs !== false, (v) => set({ mascotSongs: v })))),
    sub(row("S'endort quand tu t'absentes", "Après 10 minutes sans clavier ni souris.", switchEl(o.mascotIdle !== false, (v) => set({ mascotIdle: v })))),
    sub(row("Humeur de la journée", "Café le matin, en forme l'après-midi, fatigué le soir.", switchEl(o.mascotDaypart !== false, (v) => set({ mascotDaypart: v })))),
    sub(row("Éternuements", "« Atchoum ! » de temps en temps.", switchEl(o.mascotSneeze !== false, (v) => set({ mascotSneeze: v })))),
    sub(row("Ton anniversaire", "Ce jour-là : chapeau de fête et confettis.", bday)),
  ];
}

// ---------- Coins actifs ----------
const CORNER_ACTIONS: [string, string][] = [
  ["none", "—"],
  ["mission", "Toutes les fenêtres"],
  ["desktop", "Bureau"],
  ["launcher", "Launcher (recherche)"],
  ["launchpad", "Launchpad (toutes les applis)"],
  ["notifications", "Notifications"],
  ["quick", "Réglages rapides"],
  ["start", "Menu Démarrer"],
  ["lock", "Verrouiller l'écran"],
  ["screen_off", "Éteindre les écrans"],
  ["settings", "Réglages de Sola OS"],
];
function renderCorners() {
  const m = snap.modules.find((x) => x.id === "hotcorners") as ModuleInfo<Record<string, string>> | undefined;
  if (!m) return;
  $("corners-enable").replaceChildren(
    h("div", { class: "row" },
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Activer les coins actifs"), h("div", { class: "row-sub" }, "Sur tous les écrans.")),
      switchEl(m.enabled, (v) => toggleModule(m, v, document.createElement("div")))),
  );
  const corner = (k: string, label: string) => {
    const s = h("select", { class: "select" }) as HTMLSelectElement;
    for (const [v, l] of CORNER_ACTIONS) {
      const o = h("option", { value: v }, l) as HTMLOptionElement;
      o.selected = (m.options[k] ?? "none") === v;
      s.append(o);
    }
    s.addEventListener("change", () => void api.setModuleOptions("hotcorners", { [k]: s.value }));
    const tryBtn = h("button", { class: "btn ghost", title: "Essayer cette action", onclick: () => s.value !== "none" && void invoke("hotcorner_try", { action: s.value }) }, "Essayer");
    return h("div", { class: `corner ${k}` }, h("div", { class: "corner-label" }, label), h("div", { class: "row-end" }, s, tryBtn));
  };
  $("corners").replaceChildren(
    corner("tl", "Haut à gauche"),
    corner("tr", "Haut à droite"),
    h("div", { class: "corner-screen" }, h("div", { class: "corner-dot tl" }), h("div", { class: "corner-dot tr" }), h("div", { class: "corner-dot bl" }), h("div", { class: "corner-dot br" })),
    corner("bl", "Bas à gauche"),
    corner("br", "Bas à droite"),
  );
}

// ---------- Économiseur d'écran ----------
function renderSaver() {
  const m = snap.modules.find((x) => x.id === "screensaver") as ModuleInfo<{ minutes: number }> | undefined;
  const box = $("saver-options");
  if (!m) return box.replaceChildren();
  const row = (title: string, sub: string, control: HTMLElement) =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), h("div", { class: "row-sub" }, sub)), control);
  const delay = h("select", { class: "select" }) as HTMLSelectElement;
  for (const n of [1, 2, 3, 5, 10, 15, 20, 30, 60]) {
    const o = h("option", { value: n }, n === 60 ? "1 heure" : `${n} min`) as HTMLOptionElement;
    o.selected = (m.options.minutes ?? 5) === n;
    delay.append(o);
  }
  delay.addEventListener("change", () => void api.setModuleOptions("screensaver", { minutes: Number(delay.value) }));
  box.replaceChildren(
    row("Économiseur d'écran", "L'heure en grand sur ton fond d'écran flouté. Jamais pendant un jeu ou une vidéo.", switchEl(m.enabled, (v) => toggleModule(m, v, document.createElement("div")))),
    row("Démarrer après", "Sans toucher à la souris ni au clavier.", h("div", { class: "row-end" }, delay, h("button", { class: "btn", onclick: () => void invoke("screensaver_preview") }, "Aperçu"))),
    h("div", { class: "row", id: "game-row" }),
    h("div", { class: "row", id: "ql-row" }),
    h("div", { class: "row", id: "lock-row" }),
  );
  void invoke<boolean>("lock_screen_get").then((on) => {
    $("lock-row").replaceChildren(
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Écran de verrouillage Sola"), h("div", { class: "row-sub" }, "« Verrouiller l'écran » (menu Sola, coin actif) affiche une grande horloge et la musique, comme sur Mac. Glisse vers le haut : le vrai verrouillage de Windows prend le relais (PIN, Windows Hello). Sola OS ne voit jamais ton mot de passe ; Win+L verrouille directement Windows.")),
      switchEl(on, (v) => void invoke("lock_screen_set", { on: v })),
    );
  });
  void invoke<boolean>("quicklook_get").then((on) => {
    $("ql-row").replaceChildren(
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Aperçu rapide"), h("div", { class: "row-sub" }, "Comme sur Mac : barre Espace sur un fichier sélectionné dans l'Explorateur ou sur le bureau pour le voir en grand. Espace ou Échap pour refermer.")),
      switchEl(on, (v) => void invoke("quicklook_set", { on: v })),
    );
  });
  void invoke<boolean>("game_mode_get").then((on) => {
    $("game-row").replaceChildren(
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Mode jeu automatique"), h("div", { class: "row-sub" }, "Pendant un jeu ou une vidéo en plein écran, Sola OS se met en pause : aucun impact sur les FPS.")),
      switchEl(on, (v) => void invoke("game_mode_set", { on: v })),
    );
  });
}

// ---------- Modes Concentration ----------
async function renderFocus() {
  const allow = await invoke<Record<string, string[]>>("focus_allow_get").catch(() => ({}) as Record<string, string[]>);
  const row = (title: string, sub: string, control: HTMLElement) =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), h("div", { class: "row-sub" }, sub)), control);
  const field = (mode: string) => {
    const i = h("input", { class: "input", type: "text", value: (allow[mode] ?? []).join(", "), placeholder: "Ex. Teams, Outlook" }) as HTMLInputElement;
    const save = () => {
      void invoke("focus_allow_set", { mode, apps: i.value.split(",") });
      toast("Applis autorisées enregistrées");
    };
    i.addEventListener("change", save);
    i.addEventListener("keydown", (e) => { if (e.key === "Enter") i.blur(); });
    return i;
  };
  $("focus-options").replaceChildren(
    row("Concentration · Travail", "Applis dont les notifications passent quand même (séparées par des virgules).", field("work")),
    row("Concentration · Jeu", "Pareil pour le mode Jeu. « Ne pas déranger » et « Sommeil » bloquent tout.", field("game")),
  );
}

// ---------- Widgets ----------
function renderWidgets() {
  const m = snap.modules.find((x) => x.id === "widgets");
  const box = $("widgets-options");
  if (!m) return box.replaceChildren();
  box.replaceChildren(
    h("div", { class: "row" },
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Activer les widgets"), h("div", { class: "row-sub" }, "Horloge, météo, calendrier, système, notes, musique, batteries. La météo et l'agenda se règlent dans Island.")),
      switchEl(m.enabled, (v) => toggleModule(m, v, document.createElement("div")))),
  );
}

// ---------- météo et agenda ----------
function weatherRow(city: string) {
  const input = h("input", { class: "input", type: "text", placeholder: "Ville (ex. Lyon)", value: city, maxlength: 80 }) as HTMLInputElement;
  const save = async () => {
    try {
      const name = await api.weatherSetCity(input.value);
      input.value = name;
      toast(name ? `Météo : ${name}` : "Météo désactivée");
    } catch (e) {
      toast(String(e));
    }
  };
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") void save();
  });
  return h(
    "div",
    { class: "row" },
    h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Météo"), h("div", { class: "row-sub" }, "Open-Meteo, gratuit et sans compte : seul le nom de la ville puis ses coordonnées sont envoyés.")),
    h("div", { class: "row-end" }, input, h("button", { class: "btn", onclick: save }, "Valider")),
  );
}

function calendarRow(url: string) {
  // Lien secret : masqué à l'écran, stocké seulement dans la config locale.
  const input = h("input", { class: "input", type: "password", placeholder: "https://… .ics", value: url, autocomplete: "off" }) as HTMLInputElement;
  const save = async () => {
    try {
      await api.calendarSetUrl(input.value);
      toast(input.value.trim() ? "Agenda enregistré, chargement…" : "Agenda retiré");
    } catch (e) {
      toast(String(e));
    }
  };
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") void save();
  });
  return h(
    "div",
    { class: "row" },
    h(
      "div",
      { class: "row-text" },
      h("div", { class: "row-title" }, "Agenda (lien iCal)"),
      h("div", { class: "row-sub" }, "Google Agenda : Paramètres › ton agenda › « Adresse secrète au format iCal ». Outlook : calendrier publié (.ics). Alerte 5 min avant chaque événement."),
    ),
    h("div", { class: "row-end" }, input, h("button", { class: "btn", onclick: save }, "Enregistrer")),
  );
}

// ---------- favoris ----------
const UP = icon("caret-up");
const DOWN = icon("caret-down");
const DEL = icon("trash");

async function renderFavorites() {
  const box = $("favorites");
  const items: Favorite[] = await api.favoritesList();
  const rows: HTMLElement[] = [
    h(
      "div",
      { class: "row" },
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Applis et jeux favoris"), h("div", { class: "row-sub" }, "Lancés d'un clic depuis l'onglet ★ de l'Island. Tu peux aussi déposer un .exe ou un raccourci sur l'Island quand cet onglet est ouvert.")),
      h("button", { class: "btn", onclick: async () => {
        const n = await api.favoritesPick();
        if (n) toast(n === 1 ? "Favori ajouté" : `${n} favoris ajoutés`);
      } }, "Ajouter…"),
    ),
  ];
  items.forEach((f, i) => {
    const icon = f.icon ? h("img", { src: convertFileSrc(f.icon), alt: "" }) : h("div", { class: "fph gen", html: genericApp() });
    const name = h("input", { class: "input name", value: f.name, maxlength: 40, title: f.path }) as HTMLInputElement;
    const commit = () => {
      if (name.value.trim() && name.value.trim() !== f.name) void api.favoritesRename(f.id, name.value.trim());
    };
    name.addEventListener("change", commit);
    name.addEventListener("keydown", (e) => {
      if (e.key === "Enter") name.blur();
    });
    rows.push(
      h(
        "div",
        { class: "row fav-row" },
        h("div", { class: "reminder-left" }, icon, h("div", { class: "row-text" }, name, h("div", { class: "row-sub mono" }, f.path))),
        h(
          "div",
          { class: "row-end" },
          h("button", { class: "icon-btn", title: "Monter", html: UP, disabled: i === 0, onclick: () => void api.favoritesMove(f.id, -1) }),
          h("button", { class: "icon-btn", title: "Descendre", html: DOWN, disabled: i === items.length - 1, onclick: () => void api.favoritesMove(f.id, 1) }),
          h("button", { class: "icon-btn", title: "Retirer", html: DEL, onclick: () => void api.favoritesRemove(f.id) }),
        ),
      ),
    );
  });
  box.replaceChildren(...rows);
}

// ---------- rappels ----------
const DAY_LETTERS = ["L", "M", "M", "J", "V", "S", "D"];
const DAY_NAMES = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];

function daysText(days: number[]) {
  if (!days.length) return "Une seule fois";
  if (days.length === 7) return "Tous les jours";
  const s = [...days].sort().join(",");
  if (s === "0,1,2,3,4") return "En semaine";
  if (s === "5,6") return "Le week-end";
  return [...days].sort().map((d) => DAY_NAMES[d]).join(" ");
}

let reminderDays: number[] = [];

async function renderReminders() {
  const box = $("reminders");
  const data: TimersData = await api.timersState();
  const rows: HTMLElement[] = [];

  // Formulaire d'ajout.
  const time = h("input", { class: "input", type: "time", value: "09:00" }) as HTMLInputElement;
  const label = h("input", { class: "input grow", type: "text", placeholder: "Libellé (ex. Sport)", maxlength: 60 }) as HTMLInputElement;
  const days = h("div", { class: "days" }, ...DAY_LETTERS.map((l, i) => {
    const b = h("button", { class: `day${reminderDays.includes(i) ? " on" : ""}`, title: DAY_NAMES[i] }, l);
    b.addEventListener("click", () => {
      reminderDays = reminderDays.includes(i) ? reminderDays.filter((d) => d !== i) : [...reminderDays, i];
      b.classList.toggle("on");
    });
    return b;
  }));
  const add = h("button", { class: "btn", onclick: async () => {
    if (!time.value) return;
    const r: Reminder = { id: `r${Date.now()}`, time: time.value, label: label.value.trim(), days: [...reminderDays].sort(), enabled: true };
    await api.reminderSave(r);
    reminderDays = [];
    toast(`Rappel ajouté : ${r.time} · ${daysText(r.days)}`);
  } }, "Ajouter");
  rows.push(h("div", { class: "row reminder-form" }, time, label, days, add));

  const sorted = [...data.reminders].sort((a, b) => a.time.localeCompare(b.time));
  for (const r of sorted) {
    const row = h(
      "div",
      { class: `row reminder-row${r.enabled ? "" : " off"}` },
      h("div", { class: "reminder-left" },
        h("span", { class: "reminder-time" }, r.time),
        h("div", { class: "row-text" }, h("div", { class: "row-title" }, r.label || "Rappel"), h("div", { class: "row-sub" }, daysText(r.days))),
      ),
      h("div", { class: "row-end" },
        switchEl(r.enabled, (v) => void api.reminderSave({ ...r, enabled: v })),
        h("button", { class: "icon-btn", title: "Supprimer", html: icon("trash"), onclick: () => void api.reminderDelete(r.id) }),
      ),
    );
    rows.push(row);
  }
  if (!sorted.length) {
    rows.push(h("div", { class: "row" }, h("div", { class: "row-sub" }, "Aucun rappel. Choisis une heure, un libellé et (facultatif) des jours, puis « Ajouter ». Sans jour : une seule fois.")));
  }
  box.replaceChildren(...rows);
}

// Boutons de démonstration du moteur d'activités.
function renderIslandTests(visible: boolean) {
  const box = $("island-tests");
  const demo = (label: string, run: () => void) =>
    h("button", { class: "btn", disabled: !visible, onclick: run }, label);
  box.replaceChildren(
    h(
      "div",
      { class: "row" },
      h(
        "div",
        { class: "row-text" },
        h("div", { class: "row-title" }, "Essayer"),
        h("div", { class: "row-sub" }, visible
          ? "Affiche un exemple de chaque activité dans l'Island."
          : "Active l'Island pour essayer."),
      ),
    ),
    h(
      "div",
      { class: "row demo-row" },
      demo("Notification", () =>
        void api.islandPushActivity({ id: `demo-notif-${Date.now()}`, kind: "notification", title: "Léa", subtitle: "On se retrouve à 18 h ?", icon: "bell" })),
      demo("Alerte", () =>
        void api.islandPushActivity({ id: `demo-alert-${Date.now()}`, kind: "alert", title: "Réunion dans 5 minutes", subtitle: "Salle 204", icon: "calendar" })),
      demo("Volume", () => {
        [0.2, 0.35, 0.5, 0.65, 0.8].forEach((p, i) =>
          setTimeout(() => void api.islandPushActivity({ id: "demo-volume", kind: "volume", title: `${Math.round(p * 100)} %`, progress: p }), i * 180));
      }),
      demo("Minuteur 10 s", () =>
        void api.islandPushActivity({ id: "demo-timer", kind: "timer", title: "Minuteur", endsAt: Date.now() + 10_000, durationMs: 0 })),
    ),
  );
}

// ---------- NotchIsland ----------
let notch: NotchStatus | null = null;

function renderNotch() {
  const box = $("notch-rows");
  const m = snap?.modules.find((x) => x.id === "notchisland");
  if (!m || !notch) return box.replaceChildren();
  const s = notch;
  const row = (title: string, sub: Node | string, control?: HTMLElement) =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), h("div", { class: "row-sub" }, sub)), ...(control ? [control] : []));

  const state = h(
    "span",
    {},
    h("span", { class: `status-dot${s.running ? " on" : s.stopped ? " err" : ""}` }),
    s.running
      ? "En cours d'exécution"
      : !s.installed
        ? "Non installé"
        : s.stopped
          ? "S'est arrêté tout seul (plantage ?) : l'Island de Sola a repris sa place."
          : "Arrêté",
  );
  const rows: HTMLElement[] = [
    row(
      "État",
      state,
      s.stopped
        ? h("button", { class: "btn", onclick: async () => {
            try { await api.setModuleEnabled("notchisland", true); toast("Relance de NotchIsland…"); } catch (e) { toast(String(e)); }
          } }, "Relancer")
        : h("button", { class: "btn", disabled: !s.installed, onclick: async () => {
            try { await api.notchOpenSettings(); } catch (e) { toast(String(e)); }
          } }, "Réglages NotchIsland"),
    ),
    row("Emplacement", h("span", { class: "mono" }, s.exePath)),
  ];

  // Démarrage autonome : on ne le change que sur clic explicite de l'utilisateur.
  const autoBtn = h("button", { class: s.ownAutostart ? "btn" : "btn ghost", onclick: async () => {
    try {
      const now = await api.notchSetOwnAutostart(!s.ownAutostart);
      s.ownAutostart = now;
      toast(now ? "Démarrage autonome de NotchIsland réactivé" : "NotchIsland ne démarre plus seul : Sola OS s'en charge");
      renderNotch();
    } catch (e) { toast(String(e)); }
  } }, s.ownAutostart ? "Couper" : "Réactiver");
  rows.push(
    row(
      "Démarrage autonome de NotchIsland",
      s.ownAutostart
        ? m.enabled
          ? "NotchIsland se lance aussi tout seul avec Windows. Coupe-le pour que seul Sola OS le lance."
          : "NotchIsland se lance tout seul avec Windows, même quand le moteur Sola est choisi : les deux Islands se chevauchent."
        : m.enabled
          ? "Coupé : c'est Sola OS qui lance NotchIsland."
          : "Coupé. Attention : avec le moteur Sola, NotchIsland ne se lancera plus du tout au démarrage.",
      autoBtn,
    ),
  );
  box.replaceChildren(...rows);
}

async function refreshNotch() {
  notch = await api.notchStatus();
  renderNotch();
}

// ---------- général ----------
function renderGeneral() {
  const sw = $("sw-autostart");
  sw.setAttribute("aria-checked", String(snap.autostart));
  $("themes-dir").textContent = snap.themesDir;
  $("version").textContent = `Sola OS ${snap.version}`;
  $("about-version").textContent = `Version ${snap.version}`;
}

function setupGeneral() {
  const sw = $("sw-autostart");
  sw.addEventListener("click", async () => {
    const want = sw.getAttribute("aria-checked") !== "true";
    sw.setAttribute("aria-checked", String(want));
    try {
      const ok = await api.setAutostart(want);
      sw.setAttribute("aria-checked", String(ok));
      toast(ok ? "Lancement au démarrage activé" : "Lancement au démarrage désactivé");
    } catch (e) {
      sw.setAttribute("aria-checked", String(!want));
      toast(String(e));
    }
  });
  $("btn-quit").addEventListener("click", () => void api.quit());
  const upBtn = $("btn-update");
  const upSub = $("update-sub");
  let updateReady = false;
  upBtn.addEventListener("click", async () => {
    upBtn.setAttribute("disabled", "");
    try {
      if (updateReady) {
        upSub.textContent = "Téléchargement et installation… Sola OS va redémarrer.";
        await invoke("update_install");
        return;
      }
      upSub.textContent = "Recherche en cours…";
      const u = await invoke<{ configured: boolean; current: string; available: string | null; notes: string | null }>("update_check");
      if (!u.configured) upSub.textContent = `Version ${u.current}. Les mises à jour seront actives dès que le dépôt GitHub sera branché.`;
      else if (u.available) {
        updateReady = true;
        upSub.textContent = `Nouvelle version ${u.available} disponible (tu as la ${u.current}).${u.notes ? " " + u.notes : ""}`;
        upBtn.textContent = "Mettre à jour";
      } else upSub.textContent = `Sola OS est à jour (version ${u.current}).`;
    } catch (e) {
      upSub.textContent = `Vérification impossible : ${String(e)}`;
    } finally {
      upBtn.removeAttribute("disabled");
    }
  });
  $("btn-log").addEventListener("click", () => void invoke("open_log").catch((e) => toast(String(e))));
  $("btn-report").addEventListener("click", async () => {
    try {
      await invoke<string>("bug_report");
      toast("Rapport créé dans Téléchargements");
    } catch (e) {
      toast(`Rapport impossible : ${String(e)}`);
    }
  });
  $("btn-themes-folder").addEventListener("click", () => void api.openThemesFolder());
  $("btn-theme-new").addEventListener("click", () => {
    const base = currentTheme() ?? snap.themes[0];
    if (base) editTheme({ ...base, name: "Mon thème", description: "" }, true);
  });
  const file = $("theme-file") as HTMLInputElement;
  $("btn-theme-import").addEventListener("click", () => file.click());
  file.addEventListener("change", async () => {
    const f = file.files?.[0];
    file.value = "";
    if (!f) return;
    try {
      const t = await readThemeFile(f);
      await api.themeSave(t, true);
      toast(`« ${t.name} » importé et appliqué`);
      await refresh(false);
    } catch (e) {
      toast(`Import impossible : ${e instanceof Error ? e.message : String(e)}`);
    }
  });
  $("btn-themes-reload").addEventListener("click", async () => {
    await api.reloadThemes();
    toast("Thèmes rechargés");
  });
  $("btn-min").addEventListener("click", () => void win.minimize());
  $("btn-close").addEventListener("click", () => void win.close());
}

// ---------- cycle ----------
async function refresh(full = true) {
  snap = await api.snapshot();
  renderModules();
  void renderAccent();
  void renderSun();
  void renderLockSettings();
  void renderDisplays();
  renderThemes();
  renderGeneral();
  if (full) {
    renderIsland();
    renderDock();
    renderLauncher();
    renderWidgets();
    renderMenubar();
    renderCorners();
    renderSaver();
    void renderFocus();
  }
  await refreshNotch();
}

async function main() {
  document.addEventListener("contextmenu", (e) => e.preventDefault());
  await initTheme();
  const go = setupNav();
  setupSearch(go);
  setupAbout();
  // Ouverture directe sur une page (ex. « À propos de Sola OS » dans le menu du logo).
  const pending = await invoke<string | null>("settings_take_page").catch(() => null);
  if (pending) go(pending);
  await on<string>("settings://go", (p) => go(p));
  setupGeneral();
  await refresh();
  // Premier lancement : l'accueil en 3 étapes (une seule fois).
  if (!welcomeDone()) showWelcome(snap, () => void refresh());
  // Un changement venu d'ailleurs (tray, autre fenêtre) → on resynchronise.
  await on(EVENTS.config, () => void refresh(true));
  await on<TimersData>(EVENTS.timers, () => void renderReminders());
  await on(EVENTS.favorites, () => void renderFavorites());
  await on<NotchStatus>(EVENTS.notchStatus, (s) => {
    notch = s;
    renderNotch();
    void api.snapshot().then((x) => { snap = x; renderModules(); });
  });
}

void main();

// ---------- Écran verrouillé : horloges et lecteur ----------
interface StageCfg { lockClock: Face; deskClock: Face | "analog"; lockGlass: string; lockOpacity: number; lockSize: number; albumDesktop: string; beatGlow: string }
const setStage = (patch: Partial<StageCfg>) => invoke("stage_set", { patch }).catch(() => {});

async function renderLockSettings() {
  const st = await invoke<StageCfg>("stage_get").catch(() => null);
  if (!st) return;
  const faceGrid = (cur: string, withAnalog: boolean, pick: (f: string) => void) => {
    const grid = h("div", { class: "face-grid" });
    const opts: [string, string][] = withAnalog ? [["analog", "Aiguilles"], ...FACES] : FACES;
    for (const [id, name] of opts) {
      const prev = h("div", { class: "face-prev" });
      if (id === "analog") prev.innerHTML = `<svg viewBox="0 0 40 40"><circle cx="20" cy="20" r="17" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M20 20V9M20 20l7 4" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>`;
      else {
        const f = h("div");
        f.style.setProperty("--cf", id === "weekday" ? "30px" : "30px");
        renderFace(f, id as Face, new Date(2026, 0, 1, 9, 41), false);
        prev.append(f);
      }
      const b = h("button", { class: `face${id === cur ? " on" : ""}` }, prev, h("span", {}, name));
      b.addEventListener("click", () => {
        grid.querySelectorAll(".face").forEach((e) => e.classList.toggle("on", e === b));
        pick(id);
      });
      grid.append(b);
    }
    return grid;
  };
  const glass = h("div", { class: "seg" },
    ...([["liquid", "Liquide"], ["frosted", "Dépoli"], ["dark", "Sombre"]] as [string, string][]).map(([v, l]) => {
      const b = h("button", { class: v === st.lockGlass ? "active" : "" }, l);
      b.addEventListener("click", () => {
        b.parentElement!.querySelectorAll("button").forEach((x) => x.classList.toggle("active", x === b));
        void setStage({ lockGlass: v });
      });
      return b;
    }),
  );
  const slider = (min: number, max: number, step: number, value: number, fmt: (v: number) => string, set: (v: number) => void) => {
    const i = h("input", { type: "range", min, max, step, value }) as HTMLInputElement;
    const out = h("output", {}, fmt(value));
    let t = 0;
    i.addEventListener("input", () => {
      out.textContent = fmt(Number(i.value));
      clearTimeout(t);
      t = window.setTimeout(() => set(Number(i.value)), 120);
    });
    return h("div", { class: "slider" }, i, out);
  };
  const row = (title: string, sub: string, ctl: HTMLElement) =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), sub ? h("div", { class: "row-sub" }, sub) : ""), ctl);
  $("lock-settings").replaceChildren(
    h("h2", { class: "section-title" }, "Horloge de l'écran de verrouillage"),
    faceGrid(st.lockClock, false, (f) => void setStage({ lockClock: f as Face })),
    h("h2", { class: "section-title" }, "Lecteur"),
    h("div", { class: "card list" },
      row("Verre", "L'aspect de la carte du lecteur, sous l'horloge.", glass),
      row("Opacité de la carte", "0 % : seuls la pochette, le titre et les boutons restent, posés sur l'image.", slider(0, 1, 0.05, st.lockOpacity, (v) => `${Math.round(v * 100)} %`, (v) => void setStage({ lockOpacity: v }))),
      row("Taille", "", slider(0.7, 1.5, 0.05, st.lockSize, (v) => `${Math.round(v * 100)} %`, (v) => void setStage({ lockSize: v }))),
      row("Aperçu", "Affiche l'écran de verrouillage pour voir le résultat. Glisse vers le haut pour verrouiller Windows.", h("button", { class: "btn", onclick: () => void invoke("power_action", { action: "lock" }) }, "Verrouiller")),
    ),
    h("h2", { class: "section-title" }, "Widget horloge du bureau"),
    faceGrid(st.deskClock, true, (f) => void setStage({ deskClock: f as Face | "analog" })),
  );
}

// ---------- Écrans ----------
interface Disp { index: number; name: string; x: number; y: number; width: number; height: number; scale: number; primary: boolean }

async function renderDisplays() {
  const [list, st] = await Promise.all([invoke<Disp[]>("displays_list").catch(() => [] as Disp[]), invoke<StageCfg>("stage_get").catch(() => null)]);
  if (!st || !list.length) return;
  // Schéma des écrans à leur place et à leurs proportions.
  const minX = Math.min(...list.map((d) => d.x)), minY = Math.min(...list.map((d) => d.y));
  const maxX = Math.max(...list.map((d) => d.x + d.width)), maxY = Math.max(...list.map((d) => d.y + d.height));
  const k = Math.min(420 / (maxX - minX), 150 / (maxY - minY));
  const map = h("div", { class: "disp-map" });
  map.style.width = `${(maxX - minX) * k}px`;
  map.style.height = `${(maxY - minY) * k}px`;
  for (const d of list) {
    const b = h("div", { class: `disp${d.primary ? " main" : ""}` }, h("b", {}, String(d.index + 1)));
    b.style.cssText = `left:${(d.x - minX) * k}px;top:${(d.y - minY) * k}px;width:${d.width * k - 6}px;height:${d.height * k - 6}px`;
    map.append(b);
  }
  const names = h("div", { class: "card list" },
    ...list.map((d) => h("div", { class: "row" },
      h("div", { class: "disp-num" }, String(d.index + 1)),
      h("div", { class: "row-text" }, h("div", { class: "row-title" }, d.name), h("div", { class: "row-sub" }, `${d.width} × ${d.height} · ${Math.round(d.scale * 100)} %`)),
      d.primary ? h("span", { class: "badge" }, "Principal") : "",
    )),
  );
  const pick = (cur: string, opts: [string, string][], set: (v: string) => void) => {
    const sel = h("select", { class: "select" }) as HTMLSelectElement;
    for (const [v, l] of opts) {
      const o = h("option", { value: v }, l) as HTMLOptionElement;
      o.selected = v === cur;
      sel.append(o);
    }
    sel.addEventListener("change", () => set(sel.value));
    return sel;
  };
  const screens: [string, string][] = list.length > 1 ? list.map((d) => [String(d.index), `Écran ${d.index + 1}`]) : [];
  const mod = (id: string) => snap.modules.find((m) => m.id === id);
  const allOf = (id: string) => ((mod(id)?.options as { allScreens?: boolean })?.allScreens ?? true) ? "all" : "main";
  const modRow = (id: string, title: string, sub: string) =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), h("div", { class: "row-sub" }, sub)),
      pick(allOf(id), [["main", "Écran principal"], ["all", "Tous les écrans"]], (v) => void api.setModuleOptions(id, { allScreens: v === "all" }).then(() => refresh())));
  const row = (title: string, sub: string, ctl: HTMLElement) =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), h("div", { class: "row-sub" }, sub)), ctl);
  $("displays-settings").replaceChildren(
    h("h2", { class: "section-title" }, "Branchés"),
    h("div", { class: "disp-wrap" }, map),
    names,
    h("h2", { class: "section-title" }, "Afficher sur"),
    h("div", { class: "card list" },
      modRow("island", "Island", "En haut de l'écran."),
      modRow("menubar", "Barre des menus", "Une barre par écran, ou seulement sur le principal."),
      modRow("dock", "Dock", "En bas de l'écran."),
      row("Album sur le bureau", "La pochette du morceau en cours, en grand sur le fond d'écran, derrière les fenêtres.",
        pick(st.albumDesktop, [["off", "Désactivé"], ["main", "Écran principal"], ["all", "Tous les écrans"], ...screens], (v) => void setStage({ albumDesktop: v }))),
      row("Beat Glow", "Une lueur autour de l'écran qui bat avec la musique, aux couleurs de la pochette. Coupée pendant les jeux en plein écran.",
        pick(st.beatGlow, [["off", "Désactivé"], ["island", "Avec l'Island"], ["main", "Écran principal"], ["all", "Tous les écrans"], ...screens], (v) => void setStage({ beatGlow: v }))),
      row("Écran de verrouillage Sola", "Il couvre toujours tous les écrans : rien ne reste visible sur un autre écran.", h("span", { class: "badge" }, "Tous les écrans")),
    ),
    h("p", { class: "hint" }, "Un écran choisi puis débranché rend sa place à l'écran principal jusqu'à ce qu'il soit rebranché."),
  );
}
