// Éditeur de thèmes (aperçu en direct sur toutes les fenêtres) + galerie de thèmes prêts à installer.
import { invoke } from "@tauri-apps/api/core";
import { api, type Theme } from "../core/api";

export const BUNDLED_IDS = ["sola-nuit", "aurore", "graphite", "braise", "clair"];

// ---------------------------------------------------------------- couleurs

const probe = document.createElement("canvas").getContext("2d")!;

/** Couleur CSS quelconque → { hex, a } (via le canvas, qui normalise). */
export function parseColor(css: string): { hex: string; a: number } {
  probe.fillStyle = "#000";
  probe.fillStyle = css;
  const v = probe.fillStyle;
  if (v.startsWith("#")) return { hex: v, a: 1 };
  const m = v.match(/rgba?\(([^)]+)\)/);
  if (!m) return { hex: "#000000", a: 1 };
  const [r, g, b, a = "1"] = m[1].split(",").map((x) => x.trim());
  const hx = (n: string) => Number(n).toString(16).padStart(2, "0");
  return { hex: `#${hx(r)}${hx(g)}${hx(b)}`, a: Number(a) };
}

export function rgba(hex: string, a: number) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${Math.round(a * 1000) / 1000})`;
}

/** Les couleurs secondaires se déduisent du fond et du texte (comme sur macOS : peu de réglages, cohérents). */
function derive(t: Theme, surfaceHex: string, surfaceA: number, textHex: string) {
  t.colors.surface = rgba(surfaceHex, surfaceA);
  t.colors.window = rgba(surfaceHex, Math.min(surfaceA, 0.6));
  t.colors.text = textHex;
  t.colors.textMuted = rgba(textHex, 0.55);
  t.colors.surfaceRaised = rgba(textHex, 0.06);
  t.colors.surfaceHover = rgba(textHex, 0.11);
  t.colors.border = rgba(textHex, 0.12);
}

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v));
export const newId = () => `perso-${Date.now().toString(36)}`;

// ---------------------------------------------------------------- galerie

const FONT = '"Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif';
const MONO = '"Cascadia Mono", "Consolas", monospace';

function make(id: string, name: string, description: string, surface: string, a: number, text: string, accent: string, accent2: string, extra: Partial<Theme> = {}): Theme {
  const t: Theme = {
    id,
    name,
    author: "Sola OS",
    description,
    colors: { window: "", surface: "", surfaceRaised: "", surfaceHover: "", border: "", text: "", textMuted: "", accent, accent2, danger: "#ff5f57", shadow: "rgba(0, 0, 0, 0.55)" },
    blur: { material: "acrylic", amount: 30 },
    radius: { small: 10, medium: 16, large: 24, island: 22 },
    animation: { speed: 1, stiffness: 320, damping: 28 },
    font: { family: FONT, mono: MONO, weight: 500, size: 13 },
    ...extra,
  };
  derive(t, surface, a, text);
  return t;
}

export const GALLERY: Theme[] = [
  make("lagon", "Lagon", "Turquoise et sable.", "#06151a", 0.92, "#e8fbff", "#2ee6d6", "#ffd27a"),
  make("sakura", "Sakura", "Rose poudré sur prune.", "#1a0e16", 0.92, "#fff0f6", "#ff8fc7", "#b69cff"),
  make("matcha", "Matcha", "Vert thé doux.", "#0f150d", 0.93, "#effae6", "#9bdc6a", "#e9c46a"),
  make("neon", "Néon", "Magenta et cyan.", "#0a0814", 0.94, "#f4f0ff", "#ff2bd6", "#22e4ff", {
    radius: { small: 6, medium: 10, large: 14, island: 14 },
    animation: { speed: 1.25, stiffness: 420, damping: 30 },
  } as Partial<Theme>),
  make("minuit", "Minuit OLED", "Noir pur, pour écrans OLED.", "#000000", 1, "#f5f5f7", "#0a84ff", "#bf5af2", {
    blur: { material: "none", amount: 0 },
  } as Partial<Theme>),
  make("sable", "Sable", "Ocre et terracotta.", "#1a130c", 0.92, "#fff6ea", "#f4a259", "#e76f51"),
  make("glacier", "Glacier", "Bleu glacé, coins très arrondis.", "#0b1320", 0.88, "#eef6ff", "#8ecbff", "#c7b8ff", {
    radius: { small: 12, medium: 20, large: 30, island: 26 },
    animation: { speed: 0.85, stiffness: 260, damping: 24 },
  } as Partial<Theme>),
  make("lavande", "Lavande", "Mauve doux.", "#120f1c", 0.92, "#f6f1ff", "#b794f6", "#7dd3fc"),
];

// ---------------------------------------------------------------- éditeur

const FONTS: [string, string][] = [
  [FONT, "Segoe UI (Windows 11)"],
  ['"Bahnschrift", "Segoe UI", sans-serif', "Bahnschrift (technique)"],
  ['"Cascadia Code", "Consolas", monospace', "Cascadia Code (code)"],
  ['"Georgia", "Times New Roman", serif', "Georgia (classique)"],
  ['"Trebuchet MS", "Segoe UI", sans-serif', "Trebuchet (arrondie)"],
];

type H = <K extends keyof HTMLElementTagNameMap>(tag: K, props?: Record<string, unknown>, ...children: (Node | string)[]) => HTMLElementTagNameMap[K];

export function openEditor(h: H, base: Theme, isNew: boolean, done: (savedId: string | null) => void) {
  const draft = clone(base);
  if (isNew || BUNDLED_IDS.includes(draft.id)) {
    draft.id = newId();
    if (!isNew) draft.name = `${base.name} (perso)`;
    draft.author = "Moi";
  }
  const surf = parseColor(draft.colors.surface);
  let surfaceHex = surf.hex;
  let surfaceA = surf.a;
  let textHex = parseColor(draft.colors.text).hex;

  // Aperçu : toutes les fenêtres de Sola OS suivent l'édition (≈ 12 fois par seconde au plus).
  let pt = 0;
  let pending = false;
  const preview = () => {
    derive(draft, surfaceHex, surfaceA, textHex);
    if (pt) { pending = true; return; }
    // Sans les images (lourdes) : l'aperçu ne concerne que les couleurs et les formes.
    const { wallpaper: _w, appIcons: _i, ...light } = draft;
    void api.themePreview(light as Theme);
    pt = window.setTimeout(() => {
      pt = 0;
      if (pending) { pending = false; preview(); }
    }, 80);
  };

  const row = (title: string, control: HTMLElement, sub = "") =>
    h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), sub ? h("div", { class: "row-sub" }, sub) : ""), control);

  const color = (value: string, set: (v: string) => void) => {
    const i = h("input", { type: "color", class: "color", value }) as HTMLInputElement;
    i.addEventListener("input", () => { set(i.value); preview(); });
    return i;
  };

  const range = (min: number, max: number, step: number, value: number, fmt: (v: number) => string, set: (v: number) => void) => {
    const i = h("input", { type: "range", min, max, step, value }) as HTMLInputElement;
    const out = h("output", {}, fmt(value));
    i.addEventListener("input", () => {
      const v = Number(i.value);
      out.textContent = fmt(v);
      set(v);
      preview();
    });
    return h("div", { class: "slider" }, i, out);
  };

  const select = (opts: [string, string][], value: string, set: (v: string) => void) => {
    const s = h("select", { class: "select" }) as HTMLSelectElement;
    for (const [v, l] of opts) {
      const o = h("option", { value: v }, l) as HTMLOptionElement;
      o.selected = v === value;
      s.append(o);
    }
    if (!opts.some(([v]) => v === value)) s.prepend(h("option", { value, selected: true }, "Police du thème") as HTMLOptionElement);
    s.addEventListener("change", () => { set(s.value); preview(); });
    return s;
  };

  const name = h("input", { class: "input grow", type: "text", value: draft.name, maxlength: 40 }) as HTMLInputElement;
  name.addEventListener("input", () => (draft.name = name.value));
  const desc = h("input", { class: "input grow", type: "text", value: draft.description ?? "", maxlength: 90, placeholder: "Une phrase pour le décrire" }) as HTMLInputElement;
  desc.addEventListener("input", () => (draft.description = desc.value));

  // Fond d'écran et icônes du thème (66).
  const wallLabel = () =>
    draft.wallpaper?.dynamic ? `Dynamique : ${({ dunes: "Dunes", montagnes: "Montagnes", vagues: "Vagues" } as Record<string, string>)[draft.wallpaper.dynamic] ?? draft.wallpaper.dynamic}`
    : draft.wallpaper?.image ? "Image" : "Aucun (on garde le fond actuel)";
  const wallSel = h("select", { class: "select" }) as HTMLSelectElement;
  const fillWall = () => {
    const cur = draft.wallpaper?.dynamic ?? (draft.wallpaper?.image ? "image" : "");
    wallSel.replaceChildren(
      ...([["", "Aucun"], ["dunes", "Dunes (dynamique)"], ["montagnes", "Montagnes (dynamique)"], ["vagues", "Vagues (dynamique)"], ["image", draft.wallpaper?.image ? "Image choisie" : "Image…"]] as [string, string][]).map(([v, l]) => {
        const o = h("option", { value: v }, l) as HTMLOptionElement;
        o.selected = v === cur;
        return o;
      }),
    );
    wallSub.textContent = wallLabel();
  };
  const wallSub = h("div", { class: "row-sub" });
  wallSel.addEventListener("change", async () => {
    const v = wallSel.value;
    if (v === "image") {
      try {
        const data = await invoke<string | null>("theme_pick_wallpaper");
        if (data) draft.wallpaper = { image: data };
      } catch (e) {
        alert(String(e));
      }
    } else draft.wallpaper = v ? { dynamic: v } : null;
    fillWall();
  });
  const iconsInfo = h("div", { class: "row-sub" });
  const showIcons = () => {
    const n = Object.keys(draft.appIcons ?? {}).length;
    iconsInfo.textContent = n
      ? `${n} icône${n > 1 ? "s" : ""} : ${Object.keys(draft.appIcons!).slice(0, 6).join(", ")}${n > 6 ? "…" : ""}`
      : "Un dossier de PNG nommés comme l'appli (discord.png, steam.png…). Elles remplacent les vraies icônes dans le Dock, le Launchpad et Alt+Tab.";
    clearIcons.hidden = !n;
  };
  const pickIcons = h("button", { class: "btn" }, "Choisir un dossier…");
  const clearIcons = h("button", { class: "btn ghost" }, "Retirer");
  pickIcons.addEventListener("click", async () => {
    try {
      const map = await invoke<Record<string, string> | null>("theme_pick_icons");
      if (map) draft.appIcons = map;
    } catch (e) {
      alert(String(e));
    }
    showIcons();
  });
  clearIcons.addEventListener("click", () => {
    draft.appIcons = {};
    showIcons();
  });
  const wallRow = h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Fond d'écran"), wallSub), wallSel);
  const iconsRow = h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, "Icônes d'applis"), iconsInfo), h("div", { class: "row-end" }, clearIcons, pickIcons));
  fillWall();
  showIcons();

  const px = (v: number) => `${v} px`;
  const body = h("div", { class: "sheet-body" },
    h("div", { class: "subsection" }, "Identité"),
    h("div", { class: "card list" },
      row("Nom", name),
      row("Description", desc),
    ),
    h("div", { class: "subsection" }, "Couleurs"),
    h("div", { class: "card list" },
      row("Accent", color(parseColor(draft.colors.accent).hex, (v) => (draft.colors.accent = v)), "Boutons, sélection, Island."),
      row("Accent secondaire", color(parseColor(draft.colors.accent2).hex, (v) => (draft.colors.accent2 = v))),
      row("Fond", color(surfaceHex, (v) => (surfaceHex = v)), "Les nuances (survol, bordures…) en sont déduites."),
      row("Opacité du fond", range(0.5, 1, 0.01, surfaceA, (v) => `${Math.round(v * 100)} %`, (v) => (surfaceA = v))),
      row("Texte", color(textHex, (v) => (textHex = v))),
      row("Alerte", color(parseColor(draft.colors.danger).hex, (v) => (draft.colors.danger = v)), "Erreurs, suppression."),
    ),
    h("div", { class: "subsection" }, "Matière"),
    h("div", { class: "card list" },
      row("Matériau des Réglages", select([["acrylic", "Acrylique (flou)"], ["mica", "Mica (Windows 11)"], ["none", "Aucun (opaque)"]], draft.blur.material, (v) => (draft.blur.material = v as Theme["blur"]["material"]))),
      row("Intensité du flou", range(0, 60, 1, draft.blur.amount, px, (v) => (draft.blur.amount = v))),
    ),
    h("div", { class: "subsection" }, "Formes"),
    h("div", { class: "card list" },
      row("Petits arrondis", range(0, 20, 1, draft.radius.small, px, (v) => (draft.radius.small = v)), "Boutons, champs."),
      row("Arrondis moyens", range(0, 30, 1, draft.radius.medium, px, (v) => (draft.radius.medium = v)), "Cartes, menus."),
      row("Grands arrondis", range(0, 40, 1, draft.radius.large, px, (v) => (draft.radius.large = v)), "Panneaux, Dock."),
      row("Arrondi de l'Island ouverte", range(8, 40, 1, draft.radius.island, px, (v) => (draft.radius.island = v))),
    ),
    h("div", { class: "subsection" }, "Texte et mouvement"),
    h("div", { class: "card list" },
      row("Police", select(FONTS, draft.font.family, (v) => (draft.font.family = v))),
      row("Taille", range(11, 16, 0.5, draft.font.size, px, (v) => (draft.font.size = v))),
      row("Graisse", select([["400", "Normale"], ["500", "Moyenne"], ["600", "Demi-grasse"]], String(draft.font.weight), (v) => (draft.font.weight = Number(v)))),
      row("Vitesse des animations", range(0.5, 2, 0.05, draft.animation.speed, (v) => `×${v.toFixed(2)}`, (v) => (draft.animation.speed = v)), "Plus haut = plus vif."),
    ),
    h("div", { class: "subsection" }, "Fond d'écran et icônes"),
    h("div", { class: "card list" }, wallRow, iconsRow),
  );

  const overlay = h("div", { class: "sheet-overlay" });
  const close = async (saved: string | null) => {
    clearTimeout(pt);
    overlay.classList.add("out");
    window.setTimeout(() => overlay.remove(), 220);
    if (!saved) await api.reloadThemes(); // annule l'aperçu : retour au thème actif
    done(saved);
  };
  const save = async () => {
    derive(draft, surfaceHex, surfaceA, textHex);
    draft.name = draft.name.trim() || "Mon thème";
    try {
      const id = await api.themeSave(draft, true);
      void close(id);
    } catch (e) {
      alert(String(e));
    }
  };
  const sheet = h("div", { class: "sheet" },
    h("div", { class: "sheet-head" },
      h("div", {}, h("h2", {}, isNew ? "Nouveau thème" : "Modifier le thème"), h("div", { class: "row-sub" }, "L'aperçu s'applique en direct à toutes les fenêtres de Sola OS.")),
      h("div", { class: "row-end" },
        h("button", { class: "btn ghost", onclick: () => void close(null) }, "Annuler"),
        h("button", { class: "btn primary", onclick: () => void save() }, "Enregistrer"),
      ),
    ),
    body,
  );
  overlay.append(sheet);
  overlay.addEventListener("keydown", (e) => { if (e.key === "Escape") void close(null); });
  document.body.append(overlay);
  name.focus();
  preview();
}

/** Lit un fichier de thème choisi par l'utilisateur ; renvoie le thème validé. */
export async function readThemeFile(file: File): Promise<Theme> {
  // Un thème peut contenir son fond d'écran et ses icônes (images intégrées).
  if (file.size > 60_000_000) throw new Error("fichier trop gros pour un thème");
  const v = JSON.parse(await file.text());
  if (!v || typeof v !== "object" || typeof v.colors !== "object") throw new Error("ce fichier n'est pas un thème Sola OS");
  const t = v as Theme;
  if (!t.name) t.name = file.name.replace(/\.(sola-theme\.)?json$/i, "");
  if (!t.id || BUNDLED_IDS.includes(t.id)) t.id = newId();
  return t;
}
