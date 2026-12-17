// Sola Launcher : la bibliothèque de jeux (jaquettes, temps de jeu, statistiques, Boost, réglages).
// Tout se fait aussi à la manette : croix / stick pour bouger, A jouer, Y favori, LB/RB onglets, B retour.
import "../styles/base.css";
import "./games.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, on, onModuleOptions } from "../core/api";
import { initTheme } from "../core/theme";
import { artColor } from "../core/artcolor";

import i_grid from "@phosphor-icons/core/regular/squares-four.svg?raw";
import i_star from "@phosphor-icons/core/regular/star.svg?raw";
import i_starf from "@phosphor-icons/core/fill/star-fill.svg?raw";
import i_clock from "@phosphor-icons/core/regular/clock-counter-clockwise.svg?raw";
import i_chart from "@phosphor-icons/core/regular/chart-bar.svg?raw";
import i_bolt from "@phosphor-icons/core/regular/lightning.svg?raw";
import i_boltf from "@phosphor-icons/core/fill/lightning-fill.svg?raw";
import i_gear from "@phosphor-icons/core/regular/gear-six.svg?raw";
import i_plus from "@phosphor-icons/core/regular/plus.svg?raw";
import i_search from "@phosphor-icons/core/regular/magnifying-glass.svg?raw";
import i_refresh from "@phosphor-icons/core/regular/arrow-clockwise.svg?raw";
import i_play from "@phosphor-icons/core/fill/play-fill.svg?raw";
import i_folder from "@phosphor-icons/core/regular/folder-open.svg?raw";
import i_hide from "@phosphor-icons/core/regular/eye-slash.svg?raw";
import i_show from "@phosphor-icons/core/regular/eye.svg?raw";
import i_trash from "@phosphor-icons/core/regular/trash.svg?raw";
import i_more from "@phosphor-icons/core/regular/dots-three-outline.svg?raw";
import i_pad from "@phosphor-icons/core/fill/game-controller-fill.svg?raw";
import i_pen from "@phosphor-icons/core/regular/pencil-simple.svg?raw";
import i_trophy from "@phosphor-icons/core/regular/trophy.svg?raw";
import i_fire from "@phosphor-icons/core/regular/fire.svg?raw";
import i_discord from "@phosphor-icons/core/regular/discord-logo.svg?raw";
import i_info from "@phosphor-icons/core/regular/info.svg?raw";
import i_back from "@phosphor-icons/core/regular/arrow-left.svg?raw";
import i_prev from "@phosphor-icons/core/regular/caret-left.svg?raw";
import i_next from "@phosphor-icons/core/regular/caret-right.svg?raw";
import i_cal from "@phosphor-icons/core/regular/calendar-blank.svg?raw";
import i_hour from "@phosphor-icons/core/regular/hourglass.svg?raw";
import i_close from "@phosphor-icons/core/regular/x.svg?raw";

const ICONS: Record<string, string> = {
  grid: i_grid, star: i_star, starf: i_starf, clock: i_clock, chart: i_chart, bolt: i_bolt, boltf: i_boltf, gear: i_gear,
  plus: i_plus, search: i_search, refresh: i_refresh, play: i_play, folder: i_folder, hide: i_hide, show: i_show,
  trash: i_trash, more: i_more, pad: i_pad, pen: i_pen, trophy: i_trophy, fire: i_fire, discord: i_discord, info: i_info, back: i_back, prev: i_prev, next: i_next, cal: i_cal, hour: i_hour, close: i_close,
};

interface Game {
  id: string; name: string; store: string; cover: string | null; hero: string | null; logo: string | null; iconPath: string;
  titleLogo: string | null; wide: string | null; about: string | null; shots: { thumb: string; full: string }[];
  favorite: boolean; hidden: boolean; custom: boolean; total: number; last: number; dir: string;
}
interface Boost { active: boolean; powerPlan: boolean; timer: boolean; priority: boolean; noHighPlan: boolean }
interface Snap { games: Game[]; running: string | null; runningSince: number | null; boost: Boost }
interface Session { game: string; start: number; secs: number }
interface Stats { games: Record<string, { total: number; last: number }>; sessions: Session[] }
interface Opts { boost: boolean; boostPriority: boolean; discord: boolean; discordAppId: string; pad: boolean; showHidden: boolean }

// Logos des lanceurs : Simple Icons (CC0), en une couleur.
import b_steam from "./brands/steam.svg?raw";
import b_epic from "./brands/epicgames.svg?raw";
import b_riot from "./brands/riotgames.svg?raw";
import b_xbox from "./brands/xbox.svg?raw";
import b_ubisoft from "./brands/ubisoft.svg?raw";
import b_gog from "./brands/gogdotcom.svg?raw";
import b_ea from "./brands/ea.svg?raw";
import b_bnet from "./brands/battledotnet.svg?raw";

const STORES: Record<string, { name: string; color: string; icon: string }> = {
  steam: { name: "Steam", color: "#66c0f4", icon: b_steam },
  epic: { name: "Epic Games", color: "#e8e8e8", icon: b_epic },
  riot: { name: "Riot Games", color: "#ff4655", icon: b_riot },
  xbox: { name: "Xbox", color: "#5dc21e", icon: b_xbox },
  ubisoft: { name: "Ubisoft Connect", color: "#3d8bff", icon: b_ubisoft },
  gog: { name: "GOG", color: "#b35cf0", icon: b_gog },
  ea: { name: "EA app", color: "#ff5a4f", icon: b_ea },
  battlenet: { name: "Battle.net", color: "#29a8ff", icon: b_bnet },
  custom: { name: "Ajoutés à la main", color: "#ffb347", icon: i_pad },
};
const brand = (store: string, cls = "brand-ic") => h("i", { class: cls, html: (STORES[store]?.icon ?? i_pad).replace(/<title>.*?<\/title>/, "") });

const $ = (id: string) => document.getElementById(id)!;
const win = getCurrentWindow();
void initTheme();

function h(tag: string, attrs: Record<string, unknown> = {}, ...kids: (Node | string | null | undefined | false)[]) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith("on") && typeof v === "function") e.addEventListener(k.slice(2), v as EventListener);
    else if (k === "html") e.innerHTML = String(v);
    else e.setAttribute(k, String(v));
  }
  for (const k of kids) if (k !== null && k !== undefined && k !== false) e.append(k);
  return e;
}
const ic = (name: string, cls = "ic") => h("i", { class: cls, html: ICONS[name] ?? "" });
const hydrate = (root: ParentNode = document) =>
  root.querySelectorAll<HTMLElement>("i[data-icon]").forEach((e) => { e.innerHTML = ICONS[e.dataset.icon!] ?? ""; e.classList.add("ic"); });

// ---------------------------------------------------------------- formats
const dur = (s: number, short = false) => {
  if (s < 60) return s > 0 ? "< 1 min" : "Jamais joué";
  const hrs = Math.floor(s / 3600), m = Math.round((s % 3600) / 60);
  if (hrs >= 100 || (short && hrs >= 10)) return `${hrs} h`;
  return hrs ? `${hrs} h ${String(m).padStart(2, "0")}` : `${m} min`;
};
const ago = (t: number) => {
  if (!t) return "";
  const d = Math.floor((Date.now() / 1000 - t) / 86400);
  if (d <= 0) return "Aujourd'hui";
  if (d === 1) return "Hier";
  if (d < 7) return `Il y a ${d} jours`;
  if (d < 31) return `Il y a ${Math.round(d / 7)} sem.`;
  return new Date(t * 1000).toLocaleDateString("fr-FR", { day: "numeric", month: "short", year: d > 330 ? "numeric" : undefined });
};
const src = (p: string | null) => (p ? convertFileSrc(p) : "");

function toast(msg: string) {
  const t = $("toast");
  t.textContent = msg;
  t.classList.add("on");
  clearTimeout((t as unknown as { _t: number })._t);
  (t as unknown as { _t: number })._t = window.setTimeout(() => t.classList.remove("on"), 2600);
}

// ---------------------------------------------------------------- état
let snap: Snap = { games: [], running: null, runningSince: null, boost: { active: false, powerPlan: false, timer: false, priority: false, noHighPlan: false } };
let opts: Opts = { boost: true, boostPriority: false, discord: false, discordAppId: "", pad: true, showHidden: false };
let view = "library";
let store = "";
let selected = "";
let sortMode = localStorage.getItem("games.sort") ?? "name";
let heroAt = Date.now();
let userPicked = 0;
let heroHover = false;
const SPOT_MS = 9000;
const icons = new Map<string, string | null>();

async function load() {
  [snap, opts] = await Promise.all([invoke<Snap>("games_list"), api.moduleOptions<Opts>("games").catch(() => opts)]);
  render();
}

const visible = () => snap.games.filter((g) => opts.showHidden || !g.hidden);

function list(): Game[] {
  const q = (($("q") as HTMLInputElement).value || "").trim().toLowerCase();
  let gs = visible();
  if (store) gs = gs.filter((g) => g.store === store);
  if (view === "favorites") gs = gs.filter((g) => g.favorite);
  if (q) gs = gs.filter((g) => g.name.toLowerCase().includes(q));
  if (view === "recent") gs = gs.filter((g) => g.last).sort((a, b) => b.last - a.last);
  else gs = [...gs].sort((a, b) =>
    Number(b.favorite) - Number(a.favorite) ||
    (sortMode === "recent" ? b.last - a.last : sortMode === "played" ? b.total - a.total : 0) ||
    a.name.localeCompare(b.name, "fr"));
  return gs;
}

function render() {
  void renderWeek();
  const all = visible();
  $("count").textContent = `${all.length} jeu${all.length > 1 ? "x" : ""}`;
  renderStores();
  renderRunning();
  if (["library", "favorites", "recent"].includes(view)) renderGames();
  else if (view === "stats") void renderStats();
  else if (view === "boost") renderBoost();
  else if (view === "settings") renderSettings();
  else if (view === "game") void renderDetail();
}

function renderStores() {
  const counts = new Map<string, number>();
  for (const g of visible()) counts.set(g.store, (counts.get(g.store) ?? 0) + 1);
  const btn = (id: string, name: string, n: number, color: string) =>
    h("button", { class: `store${store === id ? " on" : ""}`, style: `--brand:${color}`, onclick: () => { store = store === id ? "" : id; setView(["library", "favorites", "recent"].includes(view) ? view : "library"); } },
      brand(id), h("span", { class: "s-name" }, name), h("span", { class: "s-n" }, String(n)));
  $("stores").replaceChildren(
    ...Object.entries(STORES).filter(([id]) => counts.get(id)).map(([id, s]) => btn(id, s.name, counts.get(id)!, s.color)),
  );
}

function renderRunning() {
  $("running").hidden = true;
  const box = $("now");
  const g = snap.games.find((x) => x.id === snap.running);
  box.hidden = !g;
  if (!g) return;
  const bg = g.wide ?? g.hero ?? g.cover;
  box.replaceChildren(
    h("div", { class: "now-art" }, bg ? img(bg) : "", g.titleLogo && !g.wide ? h("div", { class: "now-logo" }, img(g.titleLogo)) : !bg ? nowIcon(g) : ""),
    h("div", { class: "now-text" },
      h("div", { class: "now-label" }, h("span", { class: "pulse" }), "En cours", snap.boost.active ? h("span", { class: "b-on" }, ic("boltf"), "Boost") : ""),
      h("div", { class: "now-name" }, g.name),
      h("div", { class: "now-time", id: "now-time" }, "")),
  );
  box.onclick = () => { selected = g.id; setView("library"); $("scroll").scrollTo({ top: 0, behavior: "smooth" }); };
  tickNow();
}
/** Chrono de la partie en cours (mis à jour chaque seconde). */
function tickNow() {
  const t = document.getElementById("now-time");
  if (!t || !snap.runningSince) return;
  const s = Math.max(0, Math.floor(Date.now() / 1000 - snap.runningSince));
  const hh = Math.floor(s / 3600), mm = Math.floor((s % 3600) / 60), ss = s % 60;
  t.textContent = `${hh ? `${hh}:` : ""}${String(mm).padStart(hh ? 2 : 1, "0")}:${String(ss).padStart(2, "0")}`;
}
setInterval(tickNow, 1000);

// ---------------------------------------------------------------- jaquettes
function img(path: string, cls = "", onFail?: () => void) {
  const i = h("img", { src: src(path), alt: "", draggable: "false", class: cls, decoding: "async" }) as HTMLImageElement;
  i.addEventListener("load", () => i.classList.add("in"));
  if (onFail) i.addEventListener("error", onFail);
  return i;
}

function cover(g: Game) {
  const box = h("div", { class: "cover", style: `--tint:${STORES[g.store]?.color ?? "#888"}` });
  const fb = () => { box.replaceChildren(); fallback(box, g); };
  if (g.cover) box.append(img(g.cover, "art", fb), h("i", { class: "shine" }));
  else fallback(box, g);
  return box;
}

/** Pas de jaquette : le logo du jeu (ou son icône) sur un fond à sa couleur. */
function fallback(box: HTMLElement, g: Game) {
  box.classList.add("none");
  if (g.titleLogo) {
    box.append(h("div", { class: "fb-logo" }, img(g.titleLogo)), h("i", { class: "shine" }));
    return;
  }
  const art = h("div", { class: "fb-art" });
  box.append(art, h("div", { class: "fb-name" }, g.name), h("i", { class: "shine" }));
  const put = (p: string | null) => art.replaceChildren(p ? img(p) : ic("pad"));
  if (g.logo) return put(g.logo);
  if (!g.iconPath) return put(null);
  if (icons.has(g.iconPath)) return put(icons.get(g.iconPath)!);
  put(null);
  void invoke<string | null>("games_icon", { path: g.iconPath }).then((p) => { icons.set(g.iconPath, p); put(p); }).catch(() => {});
}

/** Inclinaison 3D de la jaquette sous la souris. */
function tilt(card: HTMLElement) {
  const c = () => card.querySelector<HTMLElement>(".cover");
  card.addEventListener("pointermove", (e) => {
    const el = c(); if (!el) return;
    const r = el.getBoundingClientRect();
    const x = (e.clientX - r.left) / r.width - 0.5, y = (e.clientY - r.top) / r.height - 0.5;
    el.style.setProperty("--rx", `${(-y * 10).toFixed(2)}deg`);
    el.style.setProperty("--ry", `${(x * 12).toFixed(2)}deg`);
    el.style.setProperty("--mx", `${((x + 0.5) * 100).toFixed(1)}%`);
    el.style.setProperty("--my", `${((y + 0.5) * 100).toFixed(1)}%`);
  });
  card.addEventListener("pointerleave", () => { const el = c(); el?.style.removeProperty("--rx"); el?.style.removeProperty("--ry"); });
}

// ---------------------------------------------------------------- bibliothèque
function gameCard(g: Game) {
  const live = g.id === snap.running;
  const card = h("button", { class: `card${g.id === selected ? " sel" : ""}${g.hidden ? " hid" : ""}${live ? " live" : ""}`, "data-id": g.id, title: g.name },
    h("div", { class: "c-wrap" }, cover(g),
      g.favorite ? h("span", { class: "c-fav" }, ic("starf")) : "",
      live ? h("span", { class: "c-live" }, h("span", { class: "pulse" }), "En cours") : "",
      h("span", { class: "c-play" }, ic("play"))),
    h("div", { class: "c-meta" },
      h("div", { class: "c-name" }, g.name),
      h("div", { class: "c-sub" }, brand(g.store, "c-brand"), g.total ? dur(g.total, true) : g.last ? ago(g.last) : "Jamais joué")),
  );
  card.addEventListener("click", (e) => { if ((e.target as HTMLElement).closest(".c-play")) return void play(g); select(g.id); });
  card.addEventListener("dblclick", () => void play(g));
  card.addEventListener("focus", () => select(g.id));
  card.addEventListener("contextmenu", (e) => { e.preventDefault(); menu(g, e.clientX, e.clientY); });
  tilt(card);
  return card;
}

/** « Reprendre » : les derniers jeux lancés, en grandes vignettes. */
function resumeRow(gs: Game[]) {
  const recent = gs.filter((g) => g.last).sort((a, b) => b.last - a.last).slice(0, 4);
  if (recent.length < 2) return null;
  return h("div", { class: "resume" },
    ...recent.map((g) => {
      const bg = g.wide ?? g.hero ?? g.cover;
      const card = h("button", { class: `wide${g.id === snap.running ? " live" : ""}`, "data-id": g.id, style: `--tint:${STORES[g.store]?.color}` },
        bg ? img(bg, `w-bg${g.wide ? "" : " blur"}`) : h("div", { class: "w-bg grad" }),
        !g.wide && g.titleLogo ? h("div", { class: "w-logo" }, img(g.titleLogo)) : !bg ? h("div", { class: "w-logo w-icon" }, nowIcon(g)) : "",
        h("div", { class: "w-meta" },
          h("span", { class: "w-name" }, g.name),
          h("span", { class: "w-sub" }, g.id === snap.running ? "En cours" : `${ago(g.last)} · ${dur(g.total, true)}`)),
        h("span", { class: "c-play" }, ic("play")),
      );
      card.addEventListener("click", (e) => { if ((e.target as HTMLElement).closest(".c-play")) return void play(g); select(g.id); $("scroll").scrollTo({ top: 0, behavior: "smooth" }); });
      card.addEventListener("dblclick", () => void play(g));
      card.addEventListener("contextmenu", (e) => { e.preventDefault(); menu(g, e.clientX, e.clientY); });
      return card;
    }));
}

function renderGames() {
  const gs = list();
  const q = ($("q") as HTMLInputElement).value.trim();
  const titles: Record<string, string> = { library: "Tous les jeux", favorites: "Favoris", recent: "Joués récemment" };
  $("shelf-title").textContent = store ? STORES[store]?.name ?? titles[view] : titles[view];
  $("shelf-count").textContent = gs.length ? String(gs.length) : "";
  $("sort").hidden = view === "recent";
  if (!gs.some((g) => g.id === selected)) {
    const recent = [...gs].filter((g) => g.last).sort((a, b) => b.last - a.last)[0];
    selected = (gs.some((g) => g.id === snap.running) ? snap.running : recent?.id) ?? gs[0]?.id ?? "";
  }
  renderHero();
  const resume = view === "library" && !store && !q ? resumeRow(gs) : null;
  $("resume").replaceChildren(...(resume ? [h("div", { class: "shelf-head" }, h("h2", {}, "Reprendre")), resume] : []));
  $("grid").replaceChildren(...gs.map(gameCard));
  const empty = $("empty");
  empty.hidden = gs.length > 0;
  if (!gs.length) {
    empty.replaceChildren(
      ic("pad", "big-ic"),
      h("div", { class: "e-title" }, q ? `Aucun jeu ne s'appelle « ${q} »` : view === "favorites" ? "Pas encore de favoris" : view === "recent" ? "Aucune partie pour l'instant" : "Aucun jeu trouvé"),
      h("div", { class: "e-sub" }, view === "favorites" ? "Clic droit sur un jeu (ou Y à la manette) pour l'ajouter." : "Les jeux Steam, Epic, Riot, Xbox, Ubisoft, GOG, EA et Battle.net sont trouvés tout seuls. Sinon, ajoute-le à la main."),
      view === "library" && !q ? h("button", { class: "btn", onclick: add }, ic("plus"), "Ajouter un jeu") : "",
    );
  }
}

function select(id: string, user = true) {
  if (user) userPicked = Date.now();
  if (selected === id) return;
  selected = id;
  document.querySelectorAll(".card").forEach((c) => c.classList.toggle("sel", (c as HTMLElement).dataset.id === id));
  renderHero();
}

/** Couleur de l'ambiance : la teinte dominante de la jaquette du jeu choisi. */
let tintFor = "";
function ambient(g: Game) {
  const bgImg = g.hero ?? g.cover;
  const amb = $("ambient");
  if (amb.dataset.id !== g.id) {
    amb.dataset.id = g.id;
    const layer = h("div", { class: "amb-layer", style: bgImg ? `background-image:url("${src(bgImg)}")` : "" });
    amb.append(layer);
    requestAnimationFrame(() => layer.classList.add("in"));
    setTimeout(() => { while (amb.children.length > 1) amb.firstElementChild!.remove(); }, 900);
  }
  if (tintFor === g.id) return;
  tintFor = g.id;
  const pick = g.cover ?? g.titleLogo ?? g.hero;
  const fallbackTint = STORES[g.store]?.color ?? "#888";
  if (!pick) return void document.documentElement.style.setProperty("--game", fallbackTint);
  void artColor(src(pick)).then((c) => { if (tintFor === g.id) document.documentElement.style.setProperty("--game", c ?? fallbackTint); });
}

function renderHero() {
  heroAt = Date.now();
  const g = snap.games.find((x) => x.id === selected);
  const hero = $("hero");
  renderMini();
  if (!g) return hero.replaceChildren();
  ambient(g);
  const live = g.id === snap.running;
  const st = STORES[g.store];
  const banner = g.hero ?? g.cover;
  const title = g.titleLogo
    ? h("div", { class: "h-logo", title: "Fiche du jeu", onclick: () => openDetail(g.id) }, img(g.titleLogo, "", () => { hero.querySelector(".h-logo")?.replaceWith(h("h1", {}, g.name)); }))
    : h("h1", {}, g.name);
  hero.replaceChildren(
    banner
      ? h("div", { class: `h-bg${g.hero ? "" : " blur"}`, style: `background-image:url("${src(banner)}")` })
      : h("div", { class: "h-bg deco", style: g.titleLogo ? `--logo:url("${src(g.titleLogo)}")` : "" }),
    h("div", { class: "h-shade" }),
    spotDots(g.id),
    h("div", { class: "h-body" },
      title,
      g.about ? h("p", { class: "h-about" }, g.about) : "",
      h("div", { class: "h-chips" },
        h("span", { class: "chip", style: `--brand:${st?.color}` }, brand(g.store), st?.name ?? g.store),
        h("span", { class: "chip" }, ic("clock"), g.total ? dur(g.total) : "Jamais joué"),
        live ? h("span", { class: "chip live" }, h("span", { class: "pulse" }), "En cours") : g.last ? h("span", { class: "chip" }, ago(g.last)) : "",
      ),
      h("div", { class: "h-actions" },
        h("button", { class: `play${live ? " live" : ""}`, onclick: () => play(g) }, ic("play"), live ? "En cours" : "Jouer"),
        h("button", { class: `round${g.favorite ? " on" : ""}`, title: g.favorite ? "Retirer des favoris" : "Ajouter aux favoris", onclick: () => fav(g) }, ic(g.favorite ? "starf" : "star")),
        h("button", { class: "round", title: "Fiche du jeu", onclick: () => openDetail(g.id) }, ic("info")),
        h("button", { class: "round", title: "Plus", onclick: (e: MouseEvent) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); menu(g, r.left, r.bottom + 6); } }, ic("more")),
      ),
    ),
  );
  decoIcon(hero, g);
}

async function play(g: Game) {
  if (g.id === snap.running) return toast(`${g.name} est déjà lancé.`);
  try {
    await invoke("games_launch", { id: g.id });
    launching(g);
    document.querySelector(`.card[data-id="${CSS.escape(g.id)}"]`)?.classList.add("launch");
  } catch (e) {
    toast(String(e));
  }
}

/** Écran de lancement : l'image du jeu qui s'approche, son logo, puis « C'est parti ! » quand il tourne. */
let launchFor = "";
let launchTimer = 0;
function launching(g: Game) {
  const el = $("launching");
  launchFor = g.id;
  const bg = g.hero ?? g.cover ?? g.wide;
  el.replaceChildren(
    h("div", { class: "l-bg", style: bg ? `background-image:url("${src(bg)}")` : "" }),
    h("div", { class: "l-shade" }),
    h("div", { class: "l-center" },
      g.titleLogo ? h("div", { class: "l-logo" }, img(g.titleLogo)) : h("div", { class: "l-title" }, g.name),
      h("div", { class: "l-state", id: "l-state" }, h("span", { class: "l-spin" }), "Lancement…"),
      h("div", { class: "l-bar" }, h("i")),
    ),
  );
  el.hidden = false;
  el.classList.remove("out");
  el.onclick = () => endLaunch();
  clearTimeout(launchTimer);
  launchTimer = window.setTimeout(() => endLaunch(), 14000);
}
function endLaunch(ok = false) {
  const el = $("launching");
  if (el.hidden) return;
  clearTimeout(launchTimer);
  if (ok) {
    const s = document.getElementById("l-state");
    if (s) s.replaceChildren(ic("play"), "C'est parti !");
    el.classList.add("ok");
  }
  launchTimer = window.setTimeout(() => {
    el.classList.add("out");
    launchTimer = window.setTimeout(() => { el.hidden = true; el.classList.remove("ok", "out"); launchFor = ""; }, 450);
  }, ok ? 1100 : 0);
}

async function fav(g: Game) {
  await invoke("games_set", { id: g.id, favorite: !g.favorite });
  toast(g.favorite ? "Retiré des favoris" : "Ajouté aux favoris");
}

async function add() {
  const name = await invoke<string | null>("games_add");
  if (name) toast(`${name} ajouté`);
}

function menu(g: Game, x: number, y: number) {
  const m = $("menu");
  const item = (icon: string, label: string, fn: () => void, danger = false) =>
    h("button", { class: danger ? "danger" : "", onclick: () => { hideMenu(); fn(); } }, ic(icon), label);
  m.replaceChildren(
    item("play", "Jouer", () => void play(g)),
    item("info", "Fiche du jeu", () => openDetail(g.id)),
    item(g.favorite ? "starf" : "star", g.favorite ? "Retirer des favoris" : "Ajouter aux favoris", () => void fav(g)),
    h("hr"),
    g.dir ? item("folder", "Ouvrir le dossier du jeu", () => void invoke("games_folder", { id: g.id }).catch((e) => toast(String(e)))) : "",
    g.custom ? item("pen", "Renommer…", () => rename(g)) : "",
    item(g.hidden ? "show" : "hide", g.hidden ? "Ne plus cacher" : "Cacher de la bibliothèque", () => void invoke("games_set", { id: g.id, hidden: !g.hidden })),
    g.custom ? item("trash", "Retirer du Launcher", () => void invoke("games_remove", { id: g.id }), true) : "",
  );
  m.hidden = false;
  const r = m.getBoundingClientRect();
  m.style.left = `${Math.min(x, innerWidth - r.width - 8)}px`;
  m.style.top = `${Math.min(y, innerHeight - r.height - 8)}px`;
  (m.querySelector("button") as HTMLElement | null)?.focus();
}
const hideMenu = () => ($("menu").hidden = true);

function rename(g: Game) {
  const card = document.querySelector<HTMLElement>(`.card[data-id="${CSS.escape(g.id)}"] .c-name`);
  if (!card) return;
  const input = h("input", { class: "rename", value: g.name }) as HTMLInputElement;
  card.replaceChildren(input);
  input.focus();
  input.select();
  const done = (save: boolean) => { if (save && input.value.trim()) void invoke("games_rename", { id: g.id, name: input.value.trim() }); else render(); };
  input.addEventListener("keydown", (e) => { e.stopPropagation(); if (e.key === "Enter") done(true); if (e.key === "Escape") done(false); });
  input.addEventListener("blur", () => done(true));
}

// ---------------------------------------------------------------- statistiques
async function renderStats() {
  const st = await invoke<Stats>("games_stats");
  const box = $("stats");
  const byId = new Map(snap.games.map((g) => [g.id, g]));
  const sessions = st.sessions.filter((s) => byId.has(s.game));
  const now = new Date();
  const monthStart = new Date(now.getFullYear(), now.getMonth(), 1).getTime() / 1000;
  const weekAgo = Date.now() / 1000 - 7 * 86400;
  const total = Object.entries(st.games).filter(([id]) => byId.has(id)).reduce((a, [, g]) => a + g.total, 0);
  const month = sessions.filter((s) => s.start >= monthStart).reduce((a, s) => a + s.secs, 0);
  const week = sessions.filter((s) => s.start >= weekAgo).reduce((a, s) => a + s.secs, 0);

  // Jours (clé AAAA-MM-JJ locale) → secondes.
  const dayKey = (d: Date) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
  const days = new Map<string, number>();
  const hours = Array.from({ length: 7 }, () => new Array(24).fill(0));
  for (const s of sessions) {
    const d = new Date(s.start * 1000);
    days.set(dayKey(d), (days.get(dayKey(d)) ?? 0) + s.secs);
    hours[(d.getDay() + 6) % 7][d.getHours()] += s.secs;
  }

  const kpi = (icon: string, value: string, label: string) => h("div", { class: "kpi" }, ic(icon), h("b", {}, value), h("span", {}, label));
  const top = Object.entries(st.games).filter(([id, g]) => byId.has(id) && g.total > 0).sort((a, b) => b[1].total - a[1].total);

  // Calendrier des 52 dernières semaines (colonnes = semaines, lignes = lundi → dimanche).
  const heat = h("div", { class: "heat" });
  const start = new Date(now);
  start.setDate(start.getDate() - ((now.getDay() + 6) % 7) - 51 * 7);
  const max = Math.max(3600, ...days.values());
  let streak = 0, best = 0, run = 0;
  for (let w = 0; w < 52; w++) {
    const col = h("div", { class: "hcol" });
    for (let d = 0; d < 7; d++) {
      const day = new Date(start);
      day.setDate(start.getDate() + w * 7 + d);
      const secs = days.get(dayKey(day)) ?? 0;
      const future = day > now;
      const lvl = future ? -1 : secs === 0 ? 0 : Math.min(4, 1 + Math.floor((secs / max) * 4));
      if (!future) { run = secs > 0 ? run + 1 : 0; best = Math.max(best, run); }
      col.append(h("i", { class: `l${lvl}`, title: future ? "" : `${day.toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" })} · ${secs ? dur(secs) : "pas joué"}` }));
    }
    heat.append(col);
  }
  streak = run;

  // Habitudes : jour × heure.
  const hmax = Math.max(1, ...hours.flat());
  const habits = h("div", { class: "habits" },
    ...["L", "M", "M", "J", "V", "S", "D"].map((dname, d) =>
      h("div", { class: "hrow" }, h("span", {}, dname), ...hours[d].map((v, hr) => h("i", { style: `--a:${v ? 0.15 + 0.85 * (v / hmax) : 0}`, title: `${hr} h · ${v ? dur(v) : "—"}` })))),
    h("div", { class: "hrow axis" }, h("span"), ...Array.from({ length: 24 }, (_, i) => h("em", {}, i % 6 === 0 ? `${i} h` : ""))),
  );

  // Récap du mois.
  const monthGames = new Map<string, number>();
  for (const s of sessions.filter((s) => s.start >= monthStart)) monthGames.set(s.game, (monthGames.get(s.game) ?? 0) + s.secs);
  const fave = [...monthGames.entries()].sort((a, b) => b[1] - a[1])[0];
  const fg = fave ? byId.get(fave[0]) : undefined;
  const monthName = now.toLocaleDateString("fr-FR", { month: "long" });
  const nightOwl = sessions.filter((s) => s.start >= monthStart && new Date(s.start * 1000).getHours() >= 23).length;

  box.replaceChildren(
    h("div", { class: "page-head" }, h("h2", {}, "Statistiques"), h("p", {}, "Le temps compté par Sola OS, plus celui que Steam avait déjà compté.")),
    h("div", { class: "kpis" },
      kpi("clock", dur(total, true), "Au total"),
      kpi("chart", dur(month, true), `En ${monthName}`),
      kpi("fire", `${streak} j`, `Série en cours (record ${best} j)`),
      kpi("pad", String(sessions.filter((s) => s.start >= weekAgo).length), `Parties cette semaine · ${dur(week, true)}`),
    ),
    h("div", { class: "panel recap", style: fg?.hero || fg?.cover ? `--img:url("${src(fg.hero ?? fg.cover)}")` : "" },
      h("div", { class: "r-label" }, `Ton ${monthName}`),
      fg ? h("div", { class: "r-big" }, fg.name) : h("div", { class: "r-big" }, "Pas encore de partie ce mois-ci"),
      fg ? h("div", { class: "r-sub" }, `Ton jeu du mois · ${dur(fave![1])} · ${monthGames.size} jeu${monthGames.size > 1 ? "x" : ""} lancé${monthGames.size > 1 ? "s" : ""}${nightOwl ? ` · ${nightOwl} partie${nightOwl > 1 ? "s" : ""} après 23 h` : ""}`) : "",
    ),
    h("div", { class: "panel" }, h("h3", {}, "Activité sur un an"), heat,
      h("div", { class: "legend" }, "Moins", ...[0, 1, 2, 3, 4].map((l) => h("i", { class: `l${l}` })), "Plus")),
    h("div", { class: "two" },
      h("div", { class: "panel" }, h("h3", {}, "Jeux les plus joués"),
        top.length ? h("div", { class: "rank" }, ...top.slice(0, 8).map(([id, g], i) => {
          const game = byId.get(id)!;
          const thumb = game.cover ?? game.wide ?? game.hero;
          return h("button", { class: `r-row${i === 0 ? " first" : ""}`, onclick: () => openDetail(id), style: `--tint:${STORES[game.store]?.color}` },
            h("span", { class: "r-n" }, String(i + 1)),
            h("span", { class: "r-art" }, thumb ? img(thumb) : game.titleLogo ? img(game.titleLogo) : ic("pad")),
            h("span", { class: "r-text" },
              h("span", { class: "r-name" }, game.name),
              h("span", { class: "b-track" }, h("i", { style: `width:${Math.max(2, (g.total / top[0][1].total) * 100)}%` }))),
            h("span", { class: "b-val" }, dur(g.total, true)));
        })) : h("p", { class: "muted" }, "Lance un jeu : il apparaîtra ici.")),
      h("div", { class: "panel" }, h("h3", {}, "Tes habitudes"), habits),
    ),
  );
}

// ---------------------------------------------------------------- Boost
function renderBoost() {
  const b = snap.boost;
  const set = async (patch: Partial<Opts>) => { opts = await api.setModuleOptions<Opts>("games", patch); renderBoost(); };
  const live = snap.games.find((g) => g.id === snap.running);
  const state = b.active ? "on" : opts.boost ? "ready" : "off";
  const tile = (ok: boolean, icon: string, label: string, sub: string) =>
    h("div", { class: `b-tile${ok ? " ok" : ""}` }, h("div", { class: "b-ic" }, ic(icon)), h("b", {}, label), h("span", {}, sub), h("i", { class: "b-led" }));
  $("boost").replaceChildren(
    h("div", { class: `b-hero ${state}` },
      h("div", { class: "b-ring" }, h("div", { class: "b-core" }, ic(b.active ? "boltf" : "bolt"))),
      h("div", { class: "b-text" },
        h("div", { class: "r-label" }, "Boost"),
        h("div", { class: "b-title" }, b.active ? `Actif · ${live?.name ?? "partie en cours"}` : opts.boost ? "Prêt pour ta prochaine partie" : "Désactivé"),
        h("p", {}, b.active ? "Ton PC est en mode performance. Tout redevient comme avant à la fin de la partie." : "Pendant une partie, Sola OS met ton PC en mode performance, puis remet tout comme avant quand tu quittes le jeu."),
      ),
      toggle(opts.boost, (v) => void set({ boost: v })),
    ),
    h("div", { class: "b-grid" },
      tile(b.active ? b.powerPlan : opts.boost && !b.noHighPlan, "bolt", "Performances élevées", b.noHighPlan ? "Ce PC n'a pas ce plan : rien n'est changé." : "Le processeur reste à pleine vitesse."),
      tile(b.active ? b.timer : opts.boost, "clock", "Minuterie précise", "Images plus régulières (1 ms)."),
      tile(b.active ? b.priority : opts.boost && opts.boostPriority, "trophy", "Priorité au jeu", opts.boostPriority ? "Le jeu passe avant le reste." : "Désactivée (option plus bas)."),
      tile(opts.boost, "pad", "Sola OS au ralenti", "Animations en pause en plein écran."),
    ),
    h("div", { class: "panel" }, h("h3", {}, "Options"),
      row("Donner la priorité au jeu", "« Supérieure à la normale ». Jamais pour les jeux à anti-triche (Valorant, League of Legends, Fortnite…), qu'on ne touche pas.", toggle(opts.boostPriority, (v) => void set({ boostPriority: v }))),
      h("p", { class: "muted small" }, "Le Boost ne modifie aucun fichier de jeu et n'injecte rien : sans risque pour les anti-triches."),
    ),
  );
}

// ---------------------------------------------------------------- réglages
function row(title: string, sub: string, control: HTMLElement) {
  return h("div", { class: "row" }, h("div", { class: "row-text" }, h("div", { class: "row-title" }, title), sub ? h("div", { class: "row-sub" }, sub) : ""), control);
}
function toggle(on0: boolean, cb: (v: boolean) => void) {
  const b = h("button", { class: `switch${on0 ? " on" : ""}`, role: "switch", "aria-checked": String(on0) }, h("i"));
  b.addEventListener("click", () => { const v = !b.classList.contains("on"); b.classList.toggle("on", v); b.setAttribute("aria-checked", String(v)); cb(v); });
  return b;
}

function renderSettings() {
  const set = async (patch: Partial<Opts>) => { opts = await api.setModuleOptions<Opts>("games", patch); };
  const appId = h("input", { class: "input", value: opts.discordAppId, placeholder: "Ex. 1316812345678901234", inputmode: "numeric", spellcheck: "false" }) as HTMLInputElement;
  appId.addEventListener("change", () => { void set({ discordAppId: appId.value.replace(/\D/g, "") }); toast("Identifiant enregistré"); });
  const hidden = snap.games.filter((g) => g.hidden).length;
  $("settings").replaceChildren(
    h("div", { class: "page-head" }, h("h2", {}, "Réglages")),
    h("div", { class: "panel" }, h("h3", {}, ic("discord"), "Statut Discord"),
      row("Afficher le jeu en cours sur Discord", "Le nom du jeu, le temps écoulé et sa jaquette, sous ton pseudo.", toggle(opts.discord, (v) => { void set({ discord: v }); renderSettings(); })),
      opts.discord ? row("Identifiant d'application Discord", "Discord en demande un (gratuit). Sur discord.com/developers : « New Application », nomme-la « Sola OS », puis copie l'« Application ID » ici.", appId) : "",
    ),
    h("div", { class: "panel" }, h("h3", {}, ic("pad"), "Manette"),
      row("Ouvrir le Launcher avec la manette", "Maintiens les boutons « Affichage » et « Menu » (les deux petits au centre) une demi-seconde.", toggle(opts.pad, (v) => void set({ pad: v }))),
      h("p", { class: "muted small" }, "Dans le Launcher : croix ou stick pour bouger, A pour jouer, Y pour les favoris, LB / RB pour changer d'onglet, B pour revenir."),
    ),
    h("div", { class: "panel" }, h("h3", {}, ic("grid"), "Bibliothèque"),
      row("Montrer les jeux cachés", hidden ? `${hidden} jeu${hidden > 1 ? "x" : ""} caché${hidden > 1 ? "s" : ""}.` : "Aucun jeu caché.", toggle(opts.showHidden, (v) => { opts.showHidden = v; void set({ showHidden: v }); })),
      row("Chercher à nouveau les jeux", "Après avoir installé ou désinstallé un jeu.", h("button", { class: "btn", onclick: () => void rescan() }, ic("refresh"), "Chercher")),
      row("Ajouter un jeu à la main", "Un .exe (ou un raccourci) que les lanceurs ne connaissent pas.", h("button", { class: "btn", onclick: add }, ic("plus"), "Ajouter")),
    ),
  );
}

async function rescan() {
  const b = $("rescan");
  b.classList.add("spin");
  await invoke("games_rescan");
  b.classList.remove("spin");
  toast("Bibliothèque à jour");
}

// ---------------------------------------------------------------- navigation
const ORDER = ["library", "favorites", "recent", "stats", "boost", "settings"];
function setView(v: string) {
  view = v;
  document.querySelectorAll<HTMLElement>("#nav button").forEach((b) => b.classList.toggle("on", b.dataset.view === (v === "game" ? backView : v)));
  const games = ["library", "favorites", "recent"].includes(v);
  if (!games) $("mini").classList.remove("on");
  document.querySelectorAll<HTMLElement>(".view").forEach((s) => s.classList.toggle("on", s.dataset.view === (games ? "games" : v)));
  render();
  if (games) $("scroll").scrollTop = 0;
  if (games) onScroll(); else document.querySelector(".top")!.classList.remove("solid");
}
document.querySelectorAll<HTMLElement>("#nav button").forEach((b) => b.addEventListener("click", () => setView(b.dataset.view!)));
$("q").addEventListener("input", () => { if (!["library", "favorites", "recent"].includes(view)) setView("library"); else renderGames(); });
$("rescan").addEventListener("click", () => void rescan());
$("add").addEventListener("click", () => void add());
$("w-close").addEventListener("click", () => void win.hide());
$("w-min").addEventListener("click", () => void win.minimize());
$("w-max").addEventListener("click", () => void win.toggleMaximize());
document.addEventListener("click", (e) => { if (!(e.target as HTMLElement).closest("#menu")) hideMenu(); });
document.addEventListener("contextmenu", (e) => e.preventDefault());
$("logo").innerHTML = ICONS.pad;

/** Déplacement « spatial » entre les éléments visibles (cartes, boutons), au clavier ou à la manette. */
function move(dx: number, dy: number) {
  const items = [...document.querySelectorAll<HTMLElement>(
    "#menu:not([hidden]) button, .view.on .card, .view.on .play, .view.on .round, .view.on .bar, .view.on .switch, .view.on .btn",
  )].filter((e) => e.offsetParent !== null);
  const menuOpen = !$("menu").hidden;
  const pool = menuOpen ? items.filter((e) => e.closest("#menu")) : items;
  const cur = document.activeElement as HTMLElement | null;
  if (!cur || !pool.includes(cur)) {
    const first = pool.find((e) => e.classList.contains("sel")) ?? pool[0];
    first?.focus();
    first?.scrollIntoView({ block: "nearest", behavior: "smooth" });
    return;
  }
  const a = cur.getBoundingClientRect();
  const ax = a.left + a.width / 2, ay = a.top + a.height / 2;
  let best: HTMLElement | null = null, bestScore = Infinity;
  for (const e of pool) {
    if (e === cur) continue;
    const b = e.getBoundingClientRect();
    const bx = b.left + b.width / 2, by = b.top + b.height / 2;
    const ddx = bx - ax, ddy = by - ay;
    const along = dx ? ddx * dx : ddy * dy;
    if (along <= 4) continue;
    const across = dx ? Math.abs(ddy) : Math.abs(ddx);
    const score = along + across * 2.5;
    if (score < bestScore) { bestScore = score; best = e; }
  }
  if (best) {
    best.focus();
    best.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }
}

function focusedGame(): Game | undefined {
  const id = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>(".card")?.dataset.id ?? selected;
  return snap.games.find((g) => g.id === id);
}

document.addEventListener("keydown", (e) => {
  if ((e.target as HTMLElement).tagName === "INPUT") {
    if (e.key === "Escape") (e.target as HTMLInputElement).blur();
    if (e.key === "ArrowDown") { (e.target as HTMLElement).blur(); move(0, 1); }
    return;
  }
  const k = e.key;
  if (k === "Escape") { if (!$("menu").hidden) hideMenu(); else if (view === "game") setView(backView); else void win.hide(); }
  else if (k === "ArrowLeft") move(-1, 0);
  else if (k === "ArrowRight") move(1, 0);
  else if (k === "ArrowUp") move(0, -1);
  else if (k === "ArrowDown") move(0, 1);
  else if ((e.ctrlKey && k.toLowerCase() === "f") || k === "/") { e.preventDefault(); ($("q") as HTMLInputElement).focus(); }
  else if (k.length === 1 && /\S/.test(k) && !e.ctrlKey && !e.altKey) { const q = $("q") as HTMLInputElement; q.focus(); }
  else return;
  e.preventDefault();
});

// ---------------------------------------------------------------- manette (API Gamepad)
const prev = new Map<number, boolean>();
let repeatAt = 0;
function padLoop() {
  const pads = navigator.getGamepads?.() ?? [];
  const p = [...pads].find((x) => x && x.connected);
  $("pad-hint").hidden = !p;
  if (p && document.hasFocus()) {
    const pressed = (i: number) => !!p.buttons[i]?.pressed;
    const edge = (i: number) => { const v = pressed(i); const was = prev.get(i) ?? false; prev.set(i, v); return v && !was; };
    const ax = p.axes[0] ?? 0, ay = p.axes[1] ?? 0;
    const dir: [number, number] | null =
      pressed(14) || ax < -0.55 ? [-1, 0] : pressed(15) || ax > 0.55 ? [1, 0] : pressed(12) || ay < -0.55 ? [0, -1] : pressed(13) || ay > 0.55 ? [0, 1] : null;
    const now = performance.now();
    if (dir && now >= repeatAt) {
      const first = repeatAt === 0;
      move(dir[0], dir[1]);
      repeatAt = now + (first ? 380 : 120);
    } else if (!dir) repeatAt = 0;
    if (edge(0)) {
      const a = document.activeElement as HTMLElement | null;
      const card = a?.closest<HTMLElement>(".card");
      if (card) { const g = focusedGame(); if (g) void play(g); }
      else a?.click();
    }
    if (edge(1)) { if (!$("lightbox").hidden) $("lightbox").hidden = true; else if (!$("menu").hidden) hideMenu(); else if (view === "game") setView(backView); else if (view !== "library") setView("library"); else void win.hide(); }
    if (edge(3)) { const g = focusedGame(); if (g) void fav(g); }
    if (edge(2)) { const g = focusedGame(); const a = document.activeElement?.getBoundingClientRect(); if (g && a) menu(g, a.left + 20, a.top + 20); }
    if (edge(4)) setView(ORDER[(ORDER.indexOf(view) + ORDER.length - 1) % ORDER.length]);
    if (edge(5)) setView(ORDER[(ORDER.indexOf(view) + 1) % ORDER.length]);
    if (edge(9)) setView("settings");
  }
  requestAnimationFrame(padLoop);
}
requestAnimationFrame(padLoop);

// ---------------------------------------------------------------- événements
let pending = 0;
const reload = () => { clearTimeout(pending); pending = window.setTimeout(() => void load(), 250); };
void on("games://changed", reload);
void on<string | null>("games://running", (id) => { snap.running = id; if (id && id === launchFor) endLaunch(true); reload(); });
void on("games://show", () => { void load(); const a = $("app"); a.classList.remove("pop", "intro"); void a.offsetWidth; a.classList.add("pop", "intro"); });
document.querySelectorAll<HTMLElement>("#nav button").forEach((b, i) => b.style.setProperty("--i", String(i)));
$("app").classList.add("intro");
void on<string>("games://page", (p) => {
  // « stats » ou « library:steam:730 » (un onglet, puis un jeu choisi).
  const [v, ...rest] = p.split(":");
  const id = rest.join(":");
  if (id) { selected = id; tintFor = ""; }
  if (v === "game" && id) openDetail(id);
  else if (ORDER.includes(v)) setView(v);
});
void onModuleOptions<Opts>("games", (o) => { opts = o; });
hydrate();
void load();

// ---------------------------------------------------------------- barre compacte, tri, taille
/** Quand l'affiche sort de l'écran : le jeu choisi reste en haut, avec son bouton Jouer. */
function renderMini() {
  const g = snap.games.find((x) => x.id === selected);
  const mini = $("mini");
  if (!g) return mini.replaceChildren();
  const live = g.id === snap.running;
  mini.replaceChildren(
    h("div", { class: "m-art" }, g.cover ? img(g.cover) : g.titleLogo ? img(g.titleLogo) : ic("pad")),
    h("div", { class: "m-text" }, h("div", { class: "m-name" }, g.name), h("div", { class: "m-sub" }, live ? "En cours" : g.total ? dur(g.total, true) : STORES[g.store]?.name ?? "")),
    h("button", { class: `m-play${live ? " live" : ""}`, onclick: () => play(g) }, ic("play"), live ? "En cours" : "Jouer"),
  );
}
function onScroll() {
  const sc = $("scroll");
  const past = sc.scrollTop > $("hero").offsetHeight - 110;
  document.querySelector(".top")!.classList.toggle("solid", sc.scrollTop > 30);
  $("mini").classList.toggle("on", past && ["library", "favorites", "recent"].includes(view));
}
$("scroll").addEventListener("scroll", onScroll, { passive: true });

function initTools() {
  const seg = $("sort");
  const mark = () => seg.querySelectorAll<HTMLElement>("button").forEach((b) => b.classList.toggle("on", b.dataset.sort === sortMode));
  seg.querySelectorAll<HTMLElement>("button").forEach((b) => b.addEventListener("click", () => {
    sortMode = b.dataset.sort!;
    localStorage.setItem("games.sort", sortMode);
    mark();
    renderGames();
  }));
  mark();
  const size = $("size") as HTMLInputElement;
  const apply = () => document.documentElement.style.setProperty("--card", `${size.value}px`);
  size.value = localStorage.getItem("games.size") ?? "146";
  apply();
  size.addEventListener("input", apply);
  size.addEventListener("change", () => localStorage.setItem("games.size", size.value));
}
initTools();

// ---------------------------------------------------------------- fiche d'un jeu
let detailId = "";
let backView = "library";
function openDetail(id: string) {
  if (view !== "game") backView = view;
  detailId = id;
  selected = id;
  setView("game");
  $("detail").scrollTop = 0;
}

async function renderDetail() {
  const g = snap.games.find((x) => x.id === detailId);
  const box = $("detail");
  if (!g) return box.replaceChildren();
  ambient(g);
  const st = await invoke<Stats>("games_stats");
  const sessions = st.sessions.filter((s) => s.game === g.id).sort((a, b) => b.start - a.start);
  const live = g.id === snap.running;
  const store = STORES[g.store];
  const banner = g.hero ?? g.cover;

  // 30 derniers jours : une barre par jour.
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const days = Array.from({ length: 30 }, (_, i) => {
    const d = new Date(today);
    d.setDate(today.getDate() - 29 + i);
    return { d, secs: 0 };
  });
  for (const s of sessions) {
    const d = new Date(s.start * 1000);
    d.setHours(0, 0, 0, 0);
    const i = Math.round((d.getTime() - days[0].d.getTime()) / 86400000);
    if (i >= 0 && i < 30) days[i].secs += s.secs;
  }
  const max = Math.max(1800, ...days.map((x) => x.secs));
  const month = days.reduce((a, x) => a + x.secs, 0);
  const first = sessions.length ? sessions[sessions.length - 1].start : 0;
  const avg = sessions.length ? sessions.reduce((a, s) => a + s.secs, 0) / sessions.length : 0;

  const fact = (icon: string, label: string, value: string) => h("div", { class: "fact" }, ic(icon), h("div", {}, h("span", {}, label), h("b", {}, value)));
  const fmtDate = (t: number) => new Date(t * 1000).toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" });
  const fmtHour = (t: number) => new Date(t * 1000).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });

  box.replaceChildren(
    h("div", { class: "d-hero" },
      banner ? h("div", { class: `h-bg${g.hero ? "" : " blur"}`, style: `background-image:url("${src(banner)}")` }) : h("div", { class: "h-bg deco", style: g.titleLogo ? `--logo:url("${src(g.titleLogo)}")` : "" }),
      h("div", { class: "h-shade" }),
      h("button", { class: "back", onclick: () => setView(backView) }, ic("back"), "Bibliothèque"),
      h("div", { class: "h-body" },
        g.titleLogo ? h("div", { class: "h-logo" }, img(g.titleLogo)) : h("h1", {}, g.name),
        h("div", { class: "h-actions" },
          h("button", { class: `play${live ? " live" : ""}`, onclick: () => play(g) }, ic("play"), live ? "En cours" : "Jouer"),
          h("button", { class: `round${g.favorite ? " on" : ""}`, title: g.favorite ? "Retirer des favoris" : "Ajouter aux favoris", onclick: () => fav(g) }, ic(g.favorite ? "starf" : "star")),
          g.dir ? h("button", { class: "round", title: "Ouvrir le dossier du jeu", onclick: () => void invoke("games_folder", { id: g.id }).catch((e) => toast(String(e))) }, ic("folder")) : "",
          h("button", { class: "round", title: "Plus", onclick: (e: MouseEvent) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); menu(g, r.left, r.bottom + 6); } }, ic("more")),
        ),
      ),
    ),
    h("div", { class: "d-body" },
      h("div", { class: "d-main" },
        g.about ? h("div", { class: "panel" }, h("h3", {}, "À propos"), h("p", { class: "d-about" }, g.about)) : "",
        h("div", { class: "panel" },
          h("div", { class: "d-chart-head" }, h("h3", {}, "30 derniers jours"), h("span", { class: "muted" }, month ? dur(month) : "Pas joué")),
          h("div", { class: "d-chart" },
            ...days.map((x, i) => h("i", {
              class: `${i === 29 ? "today" : ""}${x.secs ? "" : " zero"}`,
              style: `--v:${x.secs ? Math.max(0.06, x.secs / max) : 0}`,
              title: `${x.d.toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" })} · ${x.secs ? dur(x.secs) : "pas joué"}`,
            }))),
          h("div", { class: "d-axis" }, h("span", {}, days[0].d.toLocaleDateString("fr-FR", { day: "numeric", month: "short" })), h("span", {}, "Aujourd'hui")),
        ),
        g.shots.length ? h("div", { class: "panel" }, h("h3", {}, "Captures d'écran"),
          h("div", { class: "shots" }, ...g.shots.map((s, i) => {
            const b = h("button", { class: "shot", onclick: () => lightbox(g.shots.map((x) => x.full), i) }, h("img", { src: s.thumb, alt: "", loading: "lazy", draggable: "false" }));
            return b;
          }))) : "",
      ),
      h("div", { class: "d-side" },
        h("div", { class: "panel facts" },
          fact("pad", "Lanceur", store?.name ?? g.store),
          fact("clock", "Temps de jeu", g.total ? dur(g.total) : "Jamais joué"),
          fact("cal", "Dernière partie", live ? "Maintenant" : g.last ? ago(g.last) : "—"),
          fact("hour", "Partie moyenne", avg ? dur(Math.round(avg)) : "—"),
          fact("chart", "Parties comptées", String(sessions.length)),
          first ? fact("trophy", "Première partie avec Sola", new Date(first * 1000).toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" })) : "",
        ),
        h("div", { class: "panel" }, h("h3", {}, "Dernières parties"),
          sessions.length
            ? h("div", { class: "sess" }, ...sessions.slice(0, 8).map((s) => h("div", { class: "s-row" }, h("span", {}, fmtDate(s.start)), h("span", { class: "muted" }, fmtHour(s.start)), h("b", {}, dur(s.secs)))))
            : h("p", { class: "muted small" }, "Les parties lancées pendant que Sola OS tourne apparaîtront ici."),
        ),
      ),
    ),
  );
  decoIcon(box, g);
}

/** Grande image (captures d'écran) : flèches pour changer, Échap pour fermer. */
let lbList: string[] = [];
let lbIndex = 0;
function lightbox(list: string[], i: number) {
  lbList = list;
  lbIndex = i;
  const lb = $("lightbox");
  lb.hidden = false;
  const show = () => lb.replaceChildren(
    h("img", { src: lbList[lbIndex], alt: "", draggable: "false" }),
    h("button", { class: "lb-btn prev", onclick: (e: Event) => { e.stopPropagation(); lbIndex = (lbIndex + lbList.length - 1) % lbList.length; show(); } }, ic("prev")),
    h("button", { class: "lb-btn next", onclick: (e: Event) => { e.stopPropagation(); lbIndex = (lbIndex + 1) % lbList.length; show(); } }, ic("next")),
    h("button", { class: "lb-btn close", onclick: () => (lb.hidden = true) }, ic("close")),
    h("div", { class: "lb-count" }, `${lbIndex + 1} / ${lbList.length}`),
  );
  show();
  lb.onclick = (e) => { if (e.target === lb) lb.hidden = true; };
  lbKeys = (k: string) => {
    if (k === "Escape") lb.hidden = true;
    else if (k === "ArrowLeft") { lbIndex = (lbIndex + lbList.length - 1) % lbList.length; show(); }
    else if (k === "ArrowRight") { lbIndex = (lbIndex + 1) % lbList.length; show(); }
  };
}
let lbKeys: ((k: string) => void) | null = null;
document.addEventListener("keydown", (e) => {
  if (!$("lightbox").hidden && lbKeys) { lbKeys(e.key); e.stopImmediatePropagation(); e.preventDefault(); }
}, true);

/** Jeu sans image (Teamfight Tactics…) : son icône, au centre de la carte « En cours ». */
function nowIcon(g: Game) {
  const box = h("div", { class: "now-logo icon" }, ic("pad"));
  const put = (p: string | null) => { if (p) box.replaceChildren(img(p)); };
  if (g.logo) put(g.logo);
  else if (g.iconPath) {
    if (icons.has(g.iconPath)) put(icons.get(g.iconPath)!);
    else void invoke<string | null>("games_icon", { path: g.iconPath }).then((p) => { icons.set(g.iconPath, p); put(p); }).catch(() => {});
  }
  return box;
}
// Fiche et autres pages : la barre du haut devient opaque quand on fait défiler.
for (const id of ["detail", "stats", "boost", "settings"]) {
  $(id).addEventListener("scroll", (e) => document.querySelector(".top")!.classList.toggle("solid", (e.target as HTMLElement).scrollTop > 30), { passive: true });
}

// ---------------------------------------------------------------- « À la une »
// Quand tu ne touches à rien, l'affiche passe d'un jeu à l'autre (favoris, puis joués récemment).
function spotlight(): Game[] {
  const pool = visible().filter((g) => g.hero || g.cover || g.titleLogo);
  const out: Game[] = [];
  for (const g of [...pool.filter((x) => x.favorite), ...pool.filter((x) => x.last).sort((a, b) => b.last - a.last)]) {
    if (!out.includes(g)) out.push(g);
    if (out.length >= 6) break;
  }
  return out;
}
function spotDots(id: string) {
  const list = spotlight();
  if (view !== "library" || list.length < 2 || !list.some((g) => g.id === id)) return "";
  return h("div", { class: "spot" },
    ...list.map((g) => h("button", {
      class: `dot-s${g.id === id ? " on" : ""}`,
      title: g.name,
      style: `--ms:${SPOT_MS}ms`,
      onclick: () => select(g.id),
    }, h("i"))));
}
setInterval(() => {
  if (Date.now() - heroAt < SPOT_MS) return;
  if (view !== "library" || heroHover || document.hidden || !$("menu").hidden || ($("q") as HTMLInputElement).value) return;
  if (Date.now() - userPicked < 60000 || $("scroll").scrollTop > 120 || snap.running) return;
  const list = spotlight();
  if (list.length < 2) return;
  const i = list.findIndex((g) => g.id === selected);
  select(list[(i + 1) % list.length].id, false);
}, 400);
$("hero").addEventListener("pointerenter", () => { heroHover = true; $("hero").classList.add("paused"); });
// La souris repart : le compte à rebours reprend du début (la barre aussi).
$("hero").addEventListener("pointerleave", () => {
  heroHover = false;
  $("hero").classList.remove("paused");
  heroAt = Date.now();
  document.querySelectorAll<HTMLElement>(".dot-s.on i").forEach((i) => { i.style.animation = "none"; void i.offsetWidth; i.style.animation = ""; });
});

/** Jeu sans aucune image (Fortnite…) : son icône en filigrane sur l'affiche, comme un logo. */
function decoIcon(root: HTMLElement, g: Game) {
  if (g.hero || g.cover || g.titleLogo || !g.iconPath) return;
  const set = (p: string | null) => { if (p) root.querySelector<HTMLElement>(".h-bg.deco")?.style.setProperty("--logo", `url("${src(p)}")`); };
  if (icons.has(g.iconPath)) set(icons.get(g.iconPath)!);
  else void invoke<string | null>("games_icon", { path: g.iconPath }).then((p) => { icons.set(g.iconPath, p); set(p); }).catch(() => {});
}

// ---------------------------------------------------------------- ta semaine (barre latérale)
async function renderWeek() {
  const st = await invoke<Stats>("games_stats").catch(() => null);
  const box = $("week");
  if (!st) return box.replaceChildren();
  const now = new Date();
  const monday = new Date(now);
  monday.setHours(0, 0, 0, 0);
  monday.setDate(monday.getDate() - ((monday.getDay() + 6) % 7));
  const days = new Array(7).fill(0);
  for (const s of st.sessions) {
    const d = Math.floor((s.start * 1000 - monday.getTime()) / 86400000);
    if (d >= 0 && d < 7) days[d] += s.secs;
  }
  const total = days.reduce((a, b) => a + b, 0);
  const max = Math.max(1800, ...days);
  const today = (now.getDay() + 6) % 7;
  box.replaceChildren(
    h("div", { class: "wk-head" }, h("span", {}, "Cette semaine"), h("b", {}, total ? dur(total, true) : "—")),
    h("div", { class: "wk-bars" }, ...days.map((v, i) => h("div", { class: `wk-d${i === today ? " today" : ""}${i > today ? " later" : ""}`, title: v ? dur(v) : "" },
      h("i", { style: `--v:${v ? Math.max(0.12, v / max) : 0}` }), h("span", {}, "LMMJVSD"[i])))),
  );
}
