import { invoke } from "@tauri-apps/api/core";
// Moteur de thèmes : traduit le JSON du thème en variables CSS, à chaud.
import { api, EVENTS, on, type Theme } from "./api";

type Listener = (t: Theme) => void;
const listeners = new Set<Listener>();
let current: Theme | null = null;

export function currentTheme() {
  return current;
}

/** Animations réduites (réglage de Sola OS, ou « réduire les animations » de Windows). */
export function motionReduced() {
  return document.documentElement.classList.contains("reduce-motion") || window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Durée d'une animation scriptée (ms), selon la vitesse choisie ; 0 si les animations sont réduites. */
export function dur(ms: number) {
  if (motionReduced()) return 0;
  return ms / (Number(getComputedStyle(document.documentElement).getPropertyValue("--sola-speed")) || 1);
}

export function onTheme(cb: Listener) {
  listeners.add(cb);
  if (current) cb(current);
  return () => listeners.delete(cb);
}

export function applyTheme(t: Theme, animate = true) {
  const root = document.documentElement;
  const s = root.style;
  const c = t.colors;
  const speed = Math.max(0.2, t.animation.speed || 1);

  if (animate && current) {
    root.classList.add("theme-swap");
    window.setTimeout(() => root.classList.remove("theme-swap"), 520 / speed);
  }

  s.setProperty("--sola-window", c.window);
  s.setProperty("--sola-surface", c.surface);
  s.setProperty("--sola-surface-raised", c.surfaceRaised);
  s.setProperty("--sola-surface-hover", c.surfaceHover);
  s.setProperty("--sola-border", c.border);
  s.setProperty("--sola-text", c.text);
  s.setProperty("--sola-text-muted", c.textMuted);
  s.setProperty("--sola-accent", c.accent);
  s.setProperty("--sola-accent-2", c.accent2);
  s.setProperty("--sola-danger", c.danger);
  s.setProperty("--sola-shadow", c.shadow);

  s.setProperty("--sola-r-s", `${t.radius.small}px`);
  s.setProperty("--sola-r-m", `${t.radius.medium}px`);
  s.setProperty("--sola-r-l", `${t.radius.large}px`);
  s.setProperty("--sola-r-island", `${t.radius.island}px`);

  s.setProperty("--sola-blur", `${t.blur.amount}px`);
  // Comme SF Pro Text / Display sur Mac : la police de Windows existe en coupe « Text » (lisible en
  // petit) et « Display » (grands titres). La police par défaut passe en Text, les grands textes
  // gardent Display. Un thème avec sa propre police n'est pas touché.
  const display = t.font.family;
  const text = display.includes("Segoe UI Variable Display") ? display.replace("Segoe UI Variable Display", "Segoe UI Variable Text") : display;
  s.setProperty("--sola-font", text);
  s.setProperty("--sola-font-display", display);
  s.setProperty("--sola-mono", t.font.mono);
  s.setProperty("--sola-weight", String(t.font.weight));
  s.setProperty("--sola-size", `${t.font.size}px`);

  const reduced = !!t.animation.reduced;
  root.classList.toggle("reduce-motion", reduced);
  s.setProperty("--sola-speed", String(speed));
  s.setProperty("--sola-dur-fast", reduced ? "0ms" : `${Math.round(150 / speed)}ms`);
  s.setProperty("--sola-dur", reduced ? "0ms" : `${Math.round(240 / speed)}ms`);
  s.setProperty("--sola-dur-slow", reduced ? "0ms" : `${Math.round(380 / speed)}ms`);

  root.dataset.material = t.blur.material;
  // Clair ou sombre (d'après la couleur du texte) : certaines vues s'adaptent (widgets, Dock…).
  const light = isDarkColor(c.text);
  root.dataset.scheme = light ? "light" : "dark";
  s.setProperty("color-scheme", light ? "light" : "dark");
  root.dataset.theme = t.id;

  current = t;
  listeners.forEach((l) => l(t));
}

/** Charge le thème actif puis écoute les changements (réglages, tray, fichier modifié). */
export async function initTheme() {
  // Signe de vie pour l'auto-réparation (une page figée est rechargée par Sola OS).
  const alive = () => void invoke("page_alive").catch(() => {});
  alive();
  window.setInterval(alive, 4000);
  // Mode jeu : animations en pause pendant un jeu ou une vidéo en plein écran.
  const game = (on: boolean) => document.documentElement.classList.toggle("game-paused", on);
  void invoke<boolean>("game_active").then(game).catch(() => {});
  void on<boolean>("sola://game", game);
  applyTheme(await api.theme(), false);
  await on<Theme>(EVENTS.theme, (t) => applyTheme(t));
}

/** Couleur sombre ? (texte foncé = thème clair). Accepte #rgb, #rrggbb et rgb()/rgba(). */
function isDarkColor(col: string) {
  let r = 255, g = 255, b = 255;
  const hex = col.trim().match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i);
  if (hex) {
    const h = hex[1].length === 3 ? hex[1].split("").map((x) => x + x).join("") : hex[1];
    [r, g, b] = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
  } else {
    const m = col.match(/rgba?\(\s*(\d+)[ ,]+(\d+)[ ,]+(\d+)/i);
    if (m) [r, g, b] = [m[1], m[2], m[3]].map(Number);
  }
  return 0.299 * r + 0.587 * g + 0.114 * b < 128;
}
