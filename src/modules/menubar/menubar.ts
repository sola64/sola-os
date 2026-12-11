// Barre des menus façon macOS + Centre de contrôle.
import "../../styles/base.css";
import "./menubar.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { api, EVENTS, on, onModuleOptions, WINDOW_LABEL, type MusicState } from "../../core/api";
import { initMascot } from "./mascot";
import { artColor } from "../../core/artcolor";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { dur, initTheme } from "../../core/theme";
import { hydrateIcons, icon } from "../../core/icons";
import { describe } from "../island/panels";
import type { CalendarEvent, DevicesState, Weather } from "../../core/api";

hydrateIcons();

interface Options { opacity: number; showDate: boolean; showSeconds: boolean; showBatteryPercent: boolean; showWeather?: boolean; mascot?: boolean; showNextEvent?: boolean; showTrayApps?: boolean; mascotNotifs?: boolean; mascotSongs?: boolean; mascotSneeze?: boolean; mascotIdle?: boolean; mascotDaypart?: boolean; mascotSize?: string; mascotColor?: string; mascotBirthday?: string }
interface Active { name: string; exe: string; hwnd: string }
interface Status {
  battery: { percent: number; charging: boolean; saver: boolean } | null;
  net: { kind: "wifi" | "ethernet" | "none"; name: string; bars: number };
  wifi: boolean | null;
  bluetooth: boolean | null;
  dark: boolean;
  dnd: boolean;
  focus?: string;
}
interface Volume { level: number; muted: boolean }

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const bar = $("bar");
const menu = $("menu");
const cc = $("cc");
const nc = $("nc");

let opts: Options = { opacity: 0.55, showDate: true, showSeconds: false, showBatteryPercent: true };
let active: Active = { name: "Bureau", exe: "", hwnd: "" };
let status: Status | null = null;
let volume: Volume = { level: 0.5, muted: false };
let music: MusicState | null = null;
let openKind: string | null = null;
let night: boolean | null = null;

// ---------------------------------------------------------------- icônes

const WIFI = (bars: number) =>
  icon(bars >= 4 ? "wifi-high" : bars === 3 ? "wifi-medium" : bars === 2 ? "wifi-low" : "wifi-none");
const ETHERNET = icon("ethernet");
const NO_NET = icon("wifi-slash");
const SPEAKER = (v: Volume) =>
  icon(v.muted || v.level === 0 ? "speaker-x" : v.level < 0.34 ? "speaker-none" : v.level < 0.67 ? "speaker-low" : "speaker-high");
const PLAY = icon("play");
const PAUSE = icon("pause");
const NOTE = icon("note");

// ---------------------------------------------------------------- zones cliquables

function sendRects() {
  const rects = [{ x: 0, y: 0, w: window.innerWidth, h: 28 }];
  for (const el of [menu, sub, cc, nc]) {
    if (el.hidden) continue;
    const r = el.getBoundingClientRect();
    rects.push({ x: r.left - 4, y: r.top - 4, w: r.width + 8, h: r.height + 8 });
  }
  void invoke("menubar_set_rects", { label: WINDOW_LABEL, rects });
}

// La fenêtre ne fait que la hauteur de la barre ; elle s'agrandit seulement pendant qu'un menu est ouvert.
const BAR_H = 28;
const OPEN_H = 620;
let winH = BAR_H;
async function setWinHeight(h: number) {
  if (h === winH) return;
  winH = h;
  await invoke("menubar_set_height", { label: WINDOW_LABEL, height: h }).catch(() => {});
}

// Fermeture en fondu (comme sur Mac) : l'état est fermé tout de suite, les panneaux s'effacent
// puis la fenêtre reprend la hauteur de la barre. Une réouverture pendant le fondu l'annule.
let closeGen = 0;
function closeAll() {
  const shown = [menu, sub, cc, nc].filter((e) => !e.hidden);
  const ms = dur(170);
  const gen = ++closeGen;
  openKind = null;
  document.querySelectorAll(".item.open").forEach((e) => e.classList.remove("open"));
  if (!shown.length || ms === 0) {
    void setWinHeight(BAR_H);
    hidePanels();
    return;
  }
  for (const e of shown) e.classList.add("closing");
  window.setTimeout(() => {
    if (gen !== closeGen) return;
    void setWinHeight(BAR_H);
    hidePanels();
  }, ms);
}

/** Cache menus et panneaux sans changer la hauteur de la fenêtre. */
function hidePanels() {
  closeGen++;
  for (const e of [menu, sub, cc, nc]) e.classList.remove("closing");
  menu.hidden = true;
  sub.hidden = true;
  cc.hidden = true;
  if (detail) closeDetail();
  nc.hidden = true;
  openKind = null;
  openAnchor = null;
  document.querySelectorAll(".item.open").forEach((e) => e.classList.remove("open"));
  sendRects();
}

// Comme sur Mac : dès qu'un menu ou un panneau est ouvert, survoler un autre élément de la barre
// l'ouvre à sa place (sans recliquer). Les éléments qui ouvrent le même panneau (météo et heure →
// Centre de notifications ; son et musique → Centre de contrôle) ne le referment pas.
let openAnchor: HTMLElement | null = null;
const PANEL_OF: Record<string, string> = { clock: "nc", wx: "nc", ev: "nc", "cc-btn": "cc", vol: "cc", music: "cc", "focus-ind": "cc" };
document.getElementById("bar")!.addEventListener("mouseover", (e) => {
  const it = (e.target as Element).closest<HTMLElement>(".item");
  if (!it || !openKind || it === openAnchor || it.hidden || it.classList.contains("upd")) return;
  if (it.classList.contains("am") && openKind.startsWith("am-")) return; // déjà géré entre menus d'appli
  if (PANEL_OF[it.id] && PANEL_OF[it.id] === openKind) return;
  it.click();
});

// ---------------------------------------------------------------- menus

type Item =
  | { label: string; kbd?: string; run?: () => void; off?: boolean; checked?: boolean; children?: Item[] }
  | "sep"
  | { head: string };

// Sous-menu (ouvert au survol d'un élément « › », comme sur Mac).
const sub = document.createElement("div");
sub.className = "menu sub";
sub.hidden = true;
document.body.append(sub);

/** Remplit un menu ; une colonne de coches à gauche s'il y en a au moins une. */
function fillMenu(box: HTMLElement, items: Item[], level: number) {
  box.classList.remove("tray-grid");
  const hasCk = items.some((it) => typeof it === "object" && "label" in it && it.checked !== undefined);
  box.classList.toggle("has-ck", hasCk);
  box.replaceChildren(
    ...items.map((it) => {
      const d = document.createElement("div");
      if (it === "sep") d.className = "ms";
      else if ("head" in it) {
        d.className = "mh";
        d.textContent = it.head;
      } else {
        d.className = `mi${it.off ? " off" : ""}${it.children?.length ? " parent" : ""}`;
        if (hasCk) {
          const ck = document.createElement("i");
          ck.className = "ck";
          ck.textContent = it.checked ? "✓" : "";
          d.append(ck);
        }
        const s = document.createElement("span");
        s.textContent = it.label;
        d.append(s);
        if (it.children?.length) {
          const a = document.createElement("kbd");
          a.className = "arrow";
          a.textContent = "›";
          d.append(a);
        } else if (it.kbd) {
          const k = document.createElement("kbd");
          k.textContent = it.kbd;
          d.append(k);
        }
        d.addEventListener("mouseenter", () => {
          moveHl(box, d);
          if (level > 0) return;
          if (it.children?.length) openSub(d, it.children);
          else {
            sub.hidden = true;
            menu.querySelectorAll(".mi.sub-open").forEach((e) => e.classList.remove("sub-open"));
          }
        });
        d.addEventListener("click", () => {
          if (it.children?.length) return;
          // Comme sur Mac : l'élément choisi clignote, puis le menu s'efface.
          box.classList.add("picked");
          d.classList.add("flash");
          closeAll();
          it.run?.();
        });
      }
      return d;
    }),
  );
  box.classList.remove("picked");
  const hl = document.createElement("div");
  hl.className = "hl";
  box.prepend(hl);
  box.onmouseleave = () => hl.classList.remove("on");
}

/** Surbrillance unique qui glisse d'un élément à l'autre. */
function moveHl(box: HTMLElement, item: HTMLElement) {
  const hl = box.querySelector<HTMLElement>(":scope > .hl");
  if (!hl) return;
  const first = !hl.classList.contains("on");
  if (first) hl.style.transition = "none";
  hl.style.transform = `translateY(${item.offsetTop}px)`;
  hl.style.height = `${item.offsetHeight}px`;
  hl.style.left = `${item.offsetLeft}px`;
  hl.style.width = `${item.offsetWidth}px`;
  hl.classList.toggle("on", !item.classList.contains("off"));
  if (first) {
    void hl.offsetWidth;
    hl.style.transition = "";
  }
}

function openSub(anchor: HTMLElement, items: Item[]) {
  menu.querySelectorAll(".mi.sub-open").forEach((e) => e.classList.remove("sub-open"));
  anchor.classList.add("sub-open");
  fillMenu(sub, items, 1);
  sub.hidden = false;
  const r = anchor.getBoundingClientRect();
  const left = r.right + 2 + sub.offsetWidth > window.innerWidth ? r.left - sub.offsetWidth - 2 : r.right + 2;
  sub.style.left = `${left}px`;
  sub.style.top = `${Math.max(30, Math.min(r.top - 5, window.innerHeight - sub.offsetHeight - 8))}px`;
  sendRects();
}

async function openMenu(kind: string, anchor: HTMLElement, items: Item[]) {
  if (openKind === kind) return closeAll();
  // Survol d'un titre à l'autre : on garde la fenêtre agrandie (pas de clignotement).
  hidePanels();
  await setWinHeight(OPEN_H);
  openKind = kind;
  openAnchor = anchor;
  anchor.classList.add("open");
  fillMenu(menu, items, 0);
  menu.hidden = false;
  const r = anchor.getBoundingClientRect();
  menu.style.left = `${Math.min(r.left, window.innerWidth - menu.offsetWidth - 6)}px`;
  sendRects();
}

const open = (target: string) => void invoke("launcher_open", { target }).catch(() => {});

function confirmPower(action: string, question: string) {
  if (!confirm(question)) return;
  // Petit nuage dit au revoir, puis on y va.
  if (opts.mascot !== false) {
    mascot.goodbye(action);
    window.setTimeout(() => void invoke("power_action", { action }), 1600);
  } else void invoke("power_action", { action });
}

$("logo").addEventListener("click", (e) =>
  openMenu("logo", e.currentTarget as HTMLElement, [
    { label: "À propos de Sola OS", run: () => void invoke("open_settings_page", { page: "about" }) },
    { label: "À propos de ce PC", run: () => void invoke("about_open") },
    { label: "Sola Launcher (jeux)", run: () => void invoke("games_open") },
    "sep",
    { label: "Réglages de Sola OS…", run: () => void api.openSettings() },
    { label: "Paramètres Windows…", kbd: "⊞ I", run: () => open("ms-settings:") },
    { label: "Microsoft Store…", run: () => open("ms-windows-store:") },
    "sep",
    { label: "Forcer à quitter…", kbd: "Ctrl ⇧ Échap", run: () => open("taskmgr.exe") },
    "sep",
    { label: "Suspendre l'activité", run: () => confirmPower("sleep", "Mettre le PC en veille ?") },
    { label: "Redémarrer…", run: () => confirmPower("restart", "Redémarrer le PC maintenant ? Les documents non enregistrés seront perdus.") },
    { label: "Éteindre…", run: () => confirmPower("shutdown", "Éteindre le PC maintenant ? Les documents non enregistrés seront perdus.") },
    "sep",
    { label: "Verrouiller l'écran", run: () => void invoke("power_action", { action: "lock" }) },
    { label: "Fermer la session…", run: () => confirmPower("logout", "Fermer la session ? Les applis ouvertes seront fermées.") },
  ]),
);

$("app").addEventListener("click", (e) => {
  const has = !!active.hwnd;
  const act = (a: string) => () => void invoke("menubar_app_action", { action: a }).catch(() => {});
  openMenu("app", e.currentTarget as HTMLElement, [
    { head: active.name },
    { label: `Masquer ${active.name}`, run: act("hide"), off: !has },
    { label: "Fermer la fenêtre", kbd: "Alt F4", run: act("close"), off: !has },
    { label: `Quitter ${active.name}`, run: act("quit"), off: !active.exe },
    "sep",
    { label: "Afficher dans l'Explorateur", run: act("reveal"), off: !active.exe },
    "sep",
    { label: "Afficher le bureau", kbd: "⊞ D", run: () => void invoke("shell_action", { name: "desktop" }) },
  ]);
});

// Menus Réseau et Batterie détaillés (comme sur Mac) : ouverts tout de suite, complétés par les
// mesures (une seconde) ; le débit se met à jour tant que le menu est ouvert.
interface NetDetails { down: number; up: number; ip: string }
interface BatteryDetails { minutesLeft: number | null; plugged: boolean; apps: { name: string; cpu: number }[] }

const rate = (bps: number) =>
  bps >= 1_000_000 ? `${(bps / 1_000_000).toFixed(1).replace(".", ",")} Mo/s` : bps >= 1000 ? `${Math.round(bps / 1000)} Ko/s` : `${bps} o/s`;

function netItems(d: NetDetails | null): Item[] {
  const n = status?.net;
  const on = !!n && n.kind !== "none";
  return [
    { head: n?.kind === "wifi" ? "Wi-Fi" : n?.kind === "ethernet" ? "Ethernet" : "Réseau" },
    { label: on ? `Connecté : ${n!.name || "réseau"}` : "Pas de connexion", off: true },
    ...(on ? ([
      { label: d?.ip ? `Adresse IP : ${d.ip}` : "Adresse IP : …", off: true },
      { label: d ? `↓ ${rate(d.down)}   ↑ ${rate(d.up)}` : "Débit : mesure…", off: true },
    ] as Item[]) : []),
    "sep",
    ...(n?.kind === "wifi" ? ([{ label: "Réseaux Wi-Fi…", run: () => { void toggleCC().then(() => openDetail("wifi")); } }] as Item[]) : []),
    { label: "Réglages réseau…", run: () => open("ms-settings:network") },
  ];
}

let netLoop = 0;
$("net").addEventListener("click", async (e) => {
  await openMenu("net", e.currentTarget as HTMLElement, netItems(null));
  // Une seule boucle de mesure à la fois (menu refermé puis rouvert vite : l'ancienne s'arrête).
  const mine = ++netLoop;
  while (openKind === "net" && netLoop === mine) {
    const d = await invoke<NetDetails>("net_details").catch(() => null);
    if (openKind !== "net" || netLoop !== mine) break;
    fillMenu(menu, netItems(d), 0);
    sendRects();
  }
});

function batteryItems(d: BatteryDetails | null): Item[] {
  const b = status?.battery;
  const left = d?.minutesLeft != null ? `${Math.floor(d.minutesLeft / 60)} h ${String(d.minutesLeft % 60).padStart(2, "0")} restantes` : null;
  const source = d ? (d.plugged ? (b?.charging ? "Source : secteur (en charge)" : "Source : secteur") : "Source : batterie") : null;
  const apps: Item[] = !d
    ? [{ label: "Mesure…", off: true }]
    : d.apps.length
      ? d.apps.map((a) => ({ label: a.name, kbd: `${Math.round(a.cpu)} %`, off: true }))
      : [{ label: "Aucune appli ne consomme beaucoup", off: true }];
  return [
    { head: "Batterie" },
    { label: b ? `${b.percent} %${b.saver ? " · économie d'énergie" : ""}` : "—", off: true },
    ...(left ? ([{ label: left, off: true }] as Item[]) : []),
    ...(source ? ([{ label: source, off: true }] as Item[]) : []),
    "sep",
    { head: "Applis utilisant beaucoup d'énergie" },
    ...apps,
    "sep",
    { label: "Réglages de la batterie…", run: () => open("ms-settings:batterysaver") },
  ];
}

$("battery").addEventListener("click", async (e) => {
  await openMenu("battery", e.currentTarget as HTMLElement, batteryItems(null));
  const d = await invoke<BatteryDetails>("battery_details").catch(() => null);
  if (openKind !== "battery") return;
  fillMenu(menu, batteryItems(d), 0);
  sendRects();
});

// ---------------------------------------------------------------- mise à jour de Sola OS

let updateVersion: string | null = null;
let updateLater = false;
function renderUpdate() {
  $("upd").hidden = !updateVersion || updateLater;
}
$("upd").addEventListener("click", (e) =>
  openMenu("upd", e.currentTarget as HTMLElement, [
    { head: `Sola OS ${updateVersion ?? ""} est disponible` },
    {
      label: "Installer et redémarrer",
      run: () => {
        const b = $("upd");
        b.querySelector("span")!.textContent = "Installation…";
        b.setAttribute("disabled", "");
        void invoke("update_install").catch(() => {
          b.querySelector("span")!.textContent = "Mettre à jour";
          b.removeAttribute("disabled");
        });
      },
    },
    { label: "Plus tard", run: () => { updateLater = true; renderUpdate(); } },
  ]),
);

$("vol").addEventListener("click", () => toggleCC());
$("cc-btn").addEventListener("click", () => toggleCC());
$("clock").addEventListener("click", () => void toggleNC());
$("nc-win").addEventListener("click", () => {
  closeAll();
  void invoke("shell_action", { name: "notifications" });
});
$("nc-clear").addEventListener("click", () => {
  notifs = [];
  renderNC();
  void invoke("notif_center_remove", { id: null });
});
$("music").addEventListener("click", () => toggleCC());

// Clic ailleurs (la fenêtre perd le focus) ou Échap : on referme.
window.addEventListener("blur", () => closeAll());
document.addEventListener("keydown", (e) => { if (e.key === "Escape") closeAll(); });
document.addEventListener("contextmenu", (e) => e.preventDefault());

// ---------------------------------------------------------------- Centre de notifications

interface CenterItem { id: number; app: string; title: string; body: string; at: number; image: string | null; appId?: string }
let notifs: CenterItem[] = [];
let lastNotifId = -1;

async function toggleNC() {
  if (openKind === "nc") return closeAll();
  hidePanels();
  // Panneau sur toute la hauteur de l'écran, collé à droite (comme sur Mac).
  await setWinHeight(Math.max(OPEN_H, window.screen.height));
  openKind = "nc";
  openAnchor = $("clock");
  $("clock").classList.add("open");
  nc.hidden = false;
  renderNC();
  sendRects();
  notifs = await invoke<CenterItem[]>("notif_center_list").catch(() => notifs);
  renderNC();
  void renderNCWidgets();
}

const timeAgo = (at: number) => {
  const m = Math.round((Date.now() - at) / 60000);
  if (m < 1) return "maintenant";
  if (m < 60) return `il y a ${m} min`;
  const h = Math.round(m / 60);
  if (h < 24) return `il y a ${h} h`;
  return new Date(at).toLocaleDateString("fr-FR", { day: "numeric", month: "short" });
};

const ncExpanded = new Set<string>();
let ncSwiped = false;

/** Glisser une notification sur le côté l'efface (toute la pile si elle est repliée). */
function swipeToClear(card: HTMLElement, ids: () => number[]) {
  let start: { x: number; y: number; id: number } | null = null;
  let dx = 0;
  card.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || (e.target as Element).closest("button")) return;
    start = { x: e.clientX, y: e.clientY, id: e.pointerId };
    dx = 0;
  });
  card.addEventListener("pointermove", (e) => {
    if (!start || e.pointerId !== start.id) return;
    dx = e.clientX - start.x;
    if (Math.abs(dx) < 6 || Math.abs(dx) < Math.abs(e.clientY - start.y)) return;
    card.setPointerCapture(e.pointerId);
    card.classList.add("swiping");
    card.style.transform = `translateX(${dx}px)`;
    card.style.opacity = String(Math.max(0.2, 1 - Math.abs(dx) / 260));
  });
  const end = () => {
    if (!start) return;
    start = null;
    card.classList.remove("swiping");
    if (Math.abs(dx) > 90) {
      ncSwiped = true;
      setTimeout(() => (ncSwiped = false), 0);
      const gone = ids();
      card.style.transform = `translateX(${dx > 0 ? 420 : -420}px)`;
      card.style.opacity = "0";
      setTimeout(() => {
        notifs = notifs.filter((o) => !gone.includes(o.id));
        renderNC();
        for (const id of gone) void invoke("notif_center_remove", { id });
      }, dur(200));
    } else {
      if (Math.abs(dx) > 6) {
        ncSwiped = true;
        setTimeout(() => (ncSwiped = false), 0);
      }
      card.style.transform = "";
      card.style.opacity = "";
    }
  };
  card.addEventListener("pointerup", end);
  card.addEventListener("pointercancel", end);
}

function renderNC() {
  if (nc.hidden) return;
  const list = $("nc-list");
  $("nc-clear").hidden = notifs.length === 0;
  if (!notifs.length) {
    list.innerHTML = `<div class="nc-empty">${icon("bell")}<span>Aucune notification</span></div>`;
    sendRects();
    return;
  }
  // Regroupées par appli, la plus récente en premier (comme sur Mac).
  const groups = new Map<string, CenterItem[]>();
  for (const n of notifs) groups.set(n.app, [...(groups.get(n.app) ?? []), n]);
  list.replaceChildren(
    ...[...groups.entries()].map(([app, items]) => {
      const g = document.createElement("div");
      g.className = "nc-group";
      const head = document.createElement("div");
      head.className = "nc-app";
      head.textContent = app;
      if (items.length > 1) {
        const c = document.createElement("span");
        c.textContent = String(items.length);
        head.append(c);
      }
      g.append(head);
      // Comme sur Mac : plusieurs notifications d'une appli forment une pile (la plus récente devant,
      // le bord des autres derrière) ; un clic la déplie, « Afficher moins » la replie.
      const stacked = items.length > 1 && !ncExpanded.has(app);
      g.classList.toggle("stacked", stacked);
      if (items.length > 1 && !stacked) {
        const less = document.createElement("button");
        less.className = "nc-less";
        less.textContent = "Afficher moins";
        less.addEventListener("click", (e) => {
          e.stopPropagation();
          ncExpanded.delete(app);
          renderNC();
        });
        head.append(less);
      }
      for (const n of items.slice(0, stacked ? 1 : 6)) {
        const card = document.createElement("div");
        card.className = "nc-card";
        if (stacked) {
          card.classList.add("can-open");
          card.addEventListener("click", (e) => {
            if ((e.target as Element).closest("button") || ncSwiped) return;
            ncExpanded.add(app);
            renderNC();
          });
        } else if (n.appId) {
          // Un clic sur la notification ouvre l'appli qui l'a envoyée.
          card.classList.add("can-open");
          card.addEventListener("click", (e) => {
            if ((e.target as Element).closest("button") || ncSwiped) return;
            closeAll();
            void invoke("activity_open", { target: `app:${n.appId}` });
          });
        }
        swipeToClear(card, () => (stacked ? items : [n]).map((o) => o.id));
        const ic = document.createElement("span");
        ic.className = "nc-ico";
        if (n.image) ic.style.backgroundImage = `url("${n.image}")`;
        else ic.innerHTML = icon("bell");
        const tx = document.createElement("div");
        tx.className = "nc-text";
        const top = document.createElement("div");
        top.className = "nc-top";
        const b = document.createElement("b");
        b.textContent = n.title;
        const time = document.createElement("time");
        time.textContent = timeAgo(n.at);
        top.append(b, time);
        const body = document.createElement("p");
        body.textContent = n.body;
        tx.append(top);
        if (n.body) tx.append(body);
        const x = document.createElement("button");
        x.className = "nc-x";
        x.title = "Effacer";
        x.innerHTML = icon("plus");
        x.addEventListener("click", (e) => {
          e.stopPropagation();
          notifs = notifs.filter((o) => o.id !== n.id);
          renderNC();
          void invoke("notif_center_remove", { id: n.id });
        });
        card.append(ic, tx, x);
        g.append(card);
      }
      if (stacked) {
        // Bords des notifications cachées derrière (deux au plus).
        for (let k = 1; k <= Math.min(2, items.length - 1); k++) {
          const edge = document.createElement("div");
          edge.className = `nc-edge e${k}`;
          g.append(edge);
        }
      }
      return g;
    }),
  );
  sendRects();
}

async function renderNCWidgets() {
  const [w, evs] = await Promise.all([
    api.weatherState().catch(() => null as Weather | null),
    api.calendarEvents().catch(() => [] as CalendarEvent[]),
  ]);
  const wx = $("nc-wx");
  wx.hidden = !w;
  if (w) {
    const d = describe(w.code, w.isDay);
    const today = w.days[0];
    wx.innerHTML = `<div class="wx-top"><div><small></small><b>${Math.round(w.temperature)}°</b></div><span class="wx-ico">${d.svg}</span></div><small class="wx-sub"></small>`;
    wx.querySelector(".wx-top small")!.textContent = w.place.split(",")[0];
    // Libellé et températures sur deux lignes (textes à nous : pas de contenu extérieur).
    wx.querySelector(".wx-sub")!.innerHTML = `${d.label}${today ? `<br>Max. ${Math.round(today.max)}° Min. ${Math.round(today.min)}°` : ""}`;
  }
  const cal = $("nc-cal");
  const now = new Date();
  const head = `<div class="cal-head"><small>${now.toLocaleDateString("fr-FR", { weekday: "long" })}</small><b>${now.getDate()}</b></div>`;
  const upcoming = evs.filter((e) => e.end > Date.now()).slice(0, 3);
  cal.innerHTML = head + '<div class="cal-list"></div>';
  const cl = cal.querySelector(".cal-list")!;
  if (!upcoming.length) {
    cl.innerHTML = '<small class="cal-none">Rien de prévu</small>';
  } else {
    for (const e of upcoming) {
      const row = document.createElement("div");
      row.className = "cal-ev";
      const s = new Date(e.start);
      const when = e.allDay ? "Journée" : s.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
      row.innerHTML = '<i></i><span></span><time></time>';
      row.querySelector("span")!.textContent = e.title;
      row.querySelector("time")!.textContent = when;
      cl.append(row);
    }
  }
  sendRects();
}

// ---------------------------------------------------------------- Centre de contrôle

let brightTimer = 0;
let volTimer = 0;

async function toggleCC() {
  if (openKind === "cc") return closeAll();
  hidePanels();
  await setWinHeight(OPEN_H);
  openKind = "cc";
  openAnchor = $("cc-btn");
  $("cc-btn").classList.add("open");
  cc.hidden = false;
  cc.style.left = `${window.innerWidth - cc.offsetWidth - 8}px`;
  renderCC();
  sendRects();
  // Luminosité (lent à lire : jusqu'à 1 s) puis état frais.
  const b = await invoke<number | null>("brightness_get").catch(() => null);
  $("bright-tile").hidden = b == null;
  if (b != null) setRange($("bright") as HTMLInputElement, b);
  status = await invoke<Status>("status_get");
  night = await invoke<boolean | null>("night_light_get").catch(() => null);
  iphone = await invoke<IphoneState>("iphone_get").catch(() => null);
  renderStatus();
  renderCC();
  sendRects();
}

function setRange(i: HTMLInputElement, v: number) {
  i.value = String(Math.round(v));
  i.style.setProperty("--v", `${v}%`);
}

function setToggle(id: string, on: boolean | null, sub: string) {
  const el = $(id);
  el.classList.toggle("on", !!on);
  el.classList.toggle("na", on == null);
  const s = el.querySelector("small");
  if (s) s.textContent = sub;
}

function renderCC() {
  if (cc.hidden) return;
  const s = status;
  const wifiSub = s?.wifi == null ? "Indisponible" : !s.wifi ? "Désactivé" : s.net.kind === "wifi" ? s.net.name || "Connecté" : "Non connecté";
  setToggle("t-wifi", s?.wifi ?? null, wifiSub);
  setToggle("t-bt", s?.bluetooth ?? null, s?.bluetooth == null ? "Indisponible" : s.bluetooth ? "Activé" : "Désactivé");
  const fm = FOCUS_MODES.find((m) => m.id === s?.focus);
  setToggle("t-dnd", !!fm, fm ? fm.name : "Désactivé");
  $("focus-ico").innerHTML = icon(fm?.icon ?? "moon-fill");
  setToggle("t-dark", s?.dark ?? true, "");
  setToggle("t-night", night, "");
  renderIphoneTile();
  if (detail) renderDetail();
  const vi = $("volume") as HTMLInputElement;
  if (document.activeElement !== vi) setRange(vi, volume.muted ? 0 : volume.level * 100);
  $("mute").innerHTML = SPEAKER(volume);
  renderNowPlaying();
}

function renderNowPlaying() {
  const has = !!music?.hasSession && !!(music.title || music.artist);
  $("np").hidden = !has;
  if (!has || !music) return;
  $("np-title").textContent = music.title || music.appName;
  $("np-artist").textContent = music.artist;
  $("np-play").innerHTML = music.playing ? PAUSE : PLAY;
}

async function toggleRadio(kind: "wifi" | "bluetooth") {
  const cur = kind === "wifi" ? status?.wifi : status?.bluetooth;
  if (cur == null) return;
  try {
    await invoke("radio_set", { kind, on: !cur });
    if (status) (kind === "wifi" ? (status.wifi = !cur) : (status.bluetooth = !cur));
    renderCC();
  } catch (e) {
    alert(String(e));
  }
}

// Comme sur Mac : l'icône allume / éteint, le reste de la ligne ouvre la liste.
$("t-wifi").addEventListener("click", (e) => ((e.target as Element).closest("i") ? void toggleRadio("wifi") : openDetail("wifi")));
$("t-bt").addEventListener("click", (e) => ((e.target as Element).closest("i") ? void toggleRadio("bluetooth") : openDetail("bluetooth")));
$("t-night").addEventListener("click", async () => {
  if (night == null) {
    closeAll();
    return void invoke("launcher_open", { target: "ms-settings:nightlight" });
  }
  night = !night;
  renderCC();
  try {
    await invoke("night_light_set", { on: night });
  } catch {
    // Format inconnu sur ce PC : les Paramètres de Windows prennent le relais.
    night = !night;
    renderCC();
    closeAll();
    void invoke("launcher_open", { target: "ms-settings:nightlight" });
  }
});

// Recopie de l'iPhone : Sola devient un récepteur AirPlay (comme une Apple TV).
interface IphoneState { on: boolean; client: string | null; name: string }
let iphone: IphoneState | null = null;
$("t-iphone").addEventListener("click", async () => {
  const want = !iphone?.on;
  try {
    await invoke("iphone_set", { on: want });
    iphone = await invoke<IphoneState>("iphone_get");
  } catch (e) {
    alert(String(e));
  }
  renderCC();
});
// Pendant la recopie : bouton à la couleur d'accent qui pulse doucement, avec le nom de l'iPhone,
// et petit téléphone dans la barre des menus (un clic arrête la recopie), comme sur Mac.
function renderIphoneTile() {
  const live = !!(iphone?.on && iphone.client);
  setToggle("t-iphone", iphone?.on ?? false, !iphone?.on ? "Désactivée" : live ? "Recopie en cours" : `Prêt : « ${iphone.name} »`);
  const t = $("t-iphone");
  t.classList.toggle("live", live);
  t.querySelector("b")!.textContent = live ? iphone!.client! : "Recopie de l'iPhone";
}
function renderIphoneInd() {
  const ind = $("iphone-ind");
  const live = !!(iphone?.on && iphone.client);
  ind.hidden = !live;
  if (live) ind.title = `Recopie de « ${iphone!.client} » — clic pour arrêter`;
}
$("iphone-ind").addEventListener("click", () => void invoke("iphone_disconnect"));
void invoke<IphoneState>("iphone_get")
  .then((s) => {
    iphone = s;
    renderIphoneInd();
  })
  .catch(() => {});
void on<IphoneState>("iphone://state", (s) => {
  iphone = s;
  mascotSync();
  renderIphoneInd();
  renderCC();
});

// ---------------------------------------------------------------- détail Wi-Fi / Bluetooth

interface WifiNet { ssid: string; bars: number; secured: boolean; connected: boolean }
interface Paired { name: string; connected: boolean; icon: string }
interface Battery { name: string; level: number }

let detail: "wifi" | "bluetooth" | "focus" | null = null;
let nets: WifiNet[] = [];
let paired: Paired[] = [];
let batteries: Battery[] = [];
let scanning = false;
let busy = ""; // réseau en cours de connexion
let askPass = ""; // réseau qui attend son mot de passe
let detailErr = "";

function openDetail(kind: "wifi" | "bluetooth" | "focus") {
  const tile = $(kind === "wifi" ? "t-wifi" : kind === "bluetooth" ? "t-bt" : "t-dnd").getBoundingClientRect();
  const before = cc.offsetHeight;
  detail = kind;
  askPass = busy = detailErr = "";
  cc.classList.add("detail-open");
  $("cc-detail").hidden = false;
  renderDetail();
  // Comme sur Mac : le détail « sort » de la tuile cliquée, et le panneau change de taille en douceur.
  const ms = dur(320);
  if (ms) {
    const d = $("cc-detail").getBoundingClientRect();
    const inset = `inset(${Math.max(0, tile.top - d.top)}px ${Math.max(0, d.right - tile.right)}px ${Math.max(0, d.bottom - tile.bottom)}px ${Math.max(0, tile.left - d.left)}px round 12px)`;
    $("cc-detail").animate(
      [{ clipPath: inset, opacity: 0.4 }, { clipPath: "inset(0px 0px 0px 0px round 0px)", opacity: 1 }],
      { duration: ms, easing: "cubic-bezier(0.3, 1.1, 0.4, 1)" },
    );
    resizeCC(before, ms);
  }
  sendRects();
  void loadDetail();
}

function closeDetail() {
  const before = cc.offsetHeight;
  detail = null;
  cc.classList.remove("detail-open");
  $("cc-detail").hidden = true;
  const ms = cc.hidden || cc.classList.contains("closing") ? 0 : dur(280);
  if (ms) {
    for (const el of cc.children) {
      if ((el as HTMLElement).id !== "cc-detail") {
        (el as HTMLElement).animate([{ opacity: 0, transform: "scale(0.97)" }, { opacity: 1, transform: "none" }], { duration: ms, easing: "cubic-bezier(0.22, 1, 0.36, 1)" });
      }
    }
    resizeCC(before, ms);
  }
  sendRects();
}
$("dt-back").addEventListener("click", closeDetail);

let ccResize: Animation | null = null;

/** Anime la hauteur du Centre de contrôle de `from` vers sa hauteur actuelle. */
function resizeCC(from: number, ms: number) {
  // Une animation de taille encore en cours fausserait la mesure : on repart de la hauteur affichée.
  ccResize?.cancel();
  const to = cc.offsetHeight;
  if (Math.abs(to - from) < 2) return;
  cc.style.overflow = "hidden";
  const anim = cc.animate([{ height: `${from}px` }, { height: `${to}px` }], { duration: ms, easing: "cubic-bezier(0.3, 1.05, 0.4, 1)" });
  ccResize = anim;
  anim.finished.catch(() => {}).finally(() => {
    if (ccResize !== anim) return; // remplacée par une autre
    ccResize = null;
    cc.style.overflow = "";
    sendRects();
  });
}

async function loadDetail() {
  if (detail === "focus") return;
  if (detail === "wifi") {
    if (status?.wifi === false) return;
    // Liste déjà connue tout de suite, puis nouvelle recherche (quelques secondes).
    nets = await invoke<WifiNet[]>("wifi_list", { scan: false }).catch(() => nets);
    renderDetail();
    scanning = true;
    renderDetail();
    try {
      nets = await invoke<WifiNet[]>("wifi_list", { scan: true });
      detailErr = "";
    } catch (e) {
      detailErr = String(e);
    }
    scanning = false;
  } else if (detail === "bluetooth") {
    scanning = true;
    renderDetail();
    batteries = (await api.devicesState().catch(() => null))?.batteries ?? batteries;
    paired = await invoke<Paired[]>("bt_paired").catch(() => paired);
    scanning = false;
  }
  if (detail) {
    const before = cc.offsetHeight;
    renderDetail();
    const ms = dur(240);
    if (ms) resizeCC(before, ms);
  }
  sendRects();
}

function row(cls: string, ico: string, name: string, end: string, onClick?: () => void) {
  const b = document.createElement("button");
  b.className = `dt-row ${cls}`;
  b.innerHTML = `<i>${ico}</i><span></span><em>${end}</em>`;
  b.querySelector("span")!.textContent = name;
  if (onClick) b.addEventListener("click", onClick);
  return b;
}

function renderDetail() {
  if (!detail) return;
  if (detail === "focus") return renderFocusDetail();
  const wifi = detail === "wifi";
  const on = wifi ? status?.wifi : status?.bluetooth;
  $("dt-title").textContent = wifi ? "Wi-Fi" : "Bluetooth";
  const sw = $("dt-switch");
  sw.setAttribute("aria-checked", String(!!on));
  sw.toggleAttribute("disabled", on == null);
  $("dt-foot").textContent = wifi ? "Réglages Wi-Fi…" : "Réglages Bluetooth…";
  const list = $("dt-list");
  // Ne pas perdre la saisie du mot de passe quand la liste se redessine (musique, état…).
  const typed = list.querySelector<HTMLInputElement>(".dt-pass input");
  const kept = typed ? { value: typed.value, focused: document.activeElement === typed } : null;
  list.replaceChildren();
  const sec = $("dt-sec");
  if (!on) {
    sec.textContent = "";
    sec.hidden = true;
    return sendRects();
  }
  sec.hidden = false;
  sec.innerHTML = `<span>${wifi ? "Réseaux" : "Appareils"}</span>${scanning ? '<span class="spin"></span>' : ""}`;
  if (wifi) {
    if (!nets.length && !scanning) list.append(Object.assign(document.createElement("p"), { className: "dt-empty", textContent: detailErr || "Aucun réseau trouvé" }));
    for (const n of nets) {
      const end = n.ssid === busy ? '<span class="spin"></span>' : n.secured ? icon("padlock") : "";
      list.append(row(n.connected ? "on" : "", WIFI(n.bars || 1), n.ssid, end, () => void joinWifi(n)));
      if (askPass === n.ssid) list.append(passRow(n, kept));
    }
  } else {
    if (!paired.length && !scanning) list.append(Object.assign(document.createElement("p"), { className: "dt-empty", textContent: "Aucun appareil jumelé" }));
    for (const d of paired) {
      const bat = batteries.find((x) => x.name === d.name);
      const end = d.connected ? (bat ? `${bat.level} %` : "Connecté") : "";
      list.append(row(d.connected ? "on" : "", icon(d.icon || "bluetooth"), d.name, end, () => {
        closeAll();
        void invoke("launcher_open", { target: "ms-settings:bluetooth" });
      }));
    }
  }
  sendRects();
}

function passRow(n: WifiNet, kept: { value: string; focused: boolean } | null) {
  const box = document.createElement("form");
  box.className = "dt-pass";
  box.innerHTML = `<input type="password" placeholder="Mot de passe" autocomplete="off" /><button type="submit">Rejoindre</button>`;
  const input = box.querySelector("input")!;
  box.addEventListener("submit", (e) => {
    e.preventDefault();
    if (input.value) void joinWifi(n, input.value);
  });
  if (kept) input.value = kept.value;
  if (!kept || kept.focused) requestAnimationFrame(() => input.focus());
  if (detailErr) {
    const p = document.createElement("p");
    p.className = "dt-err";
    p.textContent = detailErr;
    box.append(p);
  }
  return box;
}

async function joinWifi(n: WifiNet, password?: string) {
  if (n.connected) {
    // Comme sur Mac : un clic sur le réseau déjà connecté ne fait rien.
    return;
  }
  busy = n.ssid;
  detailErr = "";
  renderDetail();
  try {
    const r = await invoke<string>("wifi_connect", { ssid: n.ssid, password: password ?? null });
    if (r === "password") {
      if (password) detailErr = "Mot de passe incorrect";
      askPass = n.ssid;
    } else {
      askPass = "";
      nets = nets.map((x) => ({ ...x, connected: x.ssid === n.ssid }));
      status = await invoke<Status>("status_get").catch(() => status);
      renderStatus();
    }
  } catch (e) {
    detailErr = String(e);
    askPass = n.secured ? n.ssid : "";
  }
  busy = "";
  renderCC();
}

function renderFocusDetail() {
  $("dt-title").textContent = "Concentration";
  const sw = $("dt-switch");
  sw.setAttribute("aria-checked", String(!!status?.focus));
  sw.removeAttribute("disabled");
  $("dt-foot").textContent = "Réglages de Concentration…";
  const sec = $("dt-sec");
  sec.hidden = false;
  sec.innerHTML = "<span>Modes</span>";
  const list = $("dt-list");
  list.replaceChildren(
    ...FOCUS_MODES.map((m) => {
      const r = row(status?.focus === m.id ? "on" : "", icon(m.icon), m.name, "", () => setFocus(status?.focus === m.id ? "" : m.id));
      const small = document.createElement("small");
      small.className = "dt-sub";
      small.textContent = m.sub;
      r.querySelector("span")!.append(small);
      return r;
    }),
  );
  sendRects();
}

$("dt-switch").addEventListener("click", async () => {
  if (!detail) return;
  if (detail === "focus") return setFocus(status?.focus ? "" : lastFocus);
  await toggleRadio(detail);
  void loadDetail();
});
$("dt-foot").addEventListener("click", () => {
  if (detail === "focus") {
    closeAll();
    return void invoke("open_settings_page", { page: "general" });
  }
  const target = detail === "wifi" ? "ms-settings:network-wifi" : "ms-settings:bluetooth";
  closeAll();
  void invoke("launcher_open", { target });
});
$("t-quick").addEventListener("click", () => { closeAll(); void invoke("shell_action", { name: "quick" }); });
// ---------------------------------------------------------------- modes Concentration

const FOCUS_MODES = [
  { id: "dnd", name: "Ne pas déranger", icon: "moon-fill", sub: "Aucune notification" },
  { id: "work", name: "Travail", icon: "focus-work", sub: "Seulement les applis de travail" },
  { id: "game", name: "Jeu", icon: "focus-game", sub: "Seulement Discord" },
  { id: "sleep", name: "Sommeil", icon: "focus-sleep", sub: "Aucune notification" },
];
let lastFocus = localStorage.getItem("sola-last-focus") || "dnd";

function setFocus(mode: string) {
  if (mode) {
    lastFocus = mode;
    localStorage.setItem("sola-last-focus", mode);
  }
  if (status) {
    status.focus = mode;
    status.dnd = !!mode;
  }
  renderFocusInd();
  renderCC();
  void invoke("focus_set", { mode });
}

function renderFocusInd() {
  const fm = FOCUS_MODES.find((m) => m.id === status?.focus);
  const ind = $("focus-ind");
  ind.hidden = !fm;
  if (fm) {
    ind.innerHTML = icon(fm.icon);
    ind.title = `Concentration : ${fm.name}`;
  }
}

$("t-dnd").addEventListener("click", (e) => {
  if ((e.target as Element).closest("i")) setFocus(status?.focus ? "" : lastFocus);
  else openDetail("focus");
});
$("focus-ind").addEventListener("click", async () => {
  await toggleCC();
  if (openKind === "cc") openDetail("focus");
});
$("t-dark").addEventListener("click", () => {
  const on = !status?.dark;
  if (status) status.dark = on;
  renderCC();
  void invoke("dark_set", { on });
});
($("bright") as HTMLInputElement).addEventListener("input", (e) => {
  const i = e.target as HTMLInputElement;
  i.style.setProperty("--v", `${i.value}%`);
  clearTimeout(brightTimer);
  brightTimer = window.setTimeout(() => void invoke("brightness_set", { value: Number(i.value) }), 120);
});
($("volume") as HTMLInputElement).addEventListener("input", (e) => {
  const i = e.target as HTMLInputElement;
  i.style.setProperty("--v", `${i.value}%`);
  volume = { level: Number(i.value) / 100, muted: false };
  $("mute").innerHTML = SPEAKER(volume);
  $("vol").innerHTML = SPEAKER(volume);
  clearTimeout(volTimer);
  volTimer = window.setTimeout(() => void invoke("volume_set", { level: volume.level }), 40);
});
$("mute").addEventListener("click", () => void api.volumeToggleMute());
document.querySelectorAll<HTMLButtonElement>("[data-mc]").forEach((b) =>
  b.addEventListener("click", () => void api.musicControl(b.dataset.mc as "prev" | "toggle" | "next")),
);

// ---------------------------------------------------------------- teinte du fond d'écran
// Comme sur Mac, la barre prend la couleur du fond d'écran : on place le fond d'écran flouté
// derrière elle (calé comme à l'écran, mode « remplir »), sous un voile sombre.
async function loadWallpaper() {
  const p = await invoke<string | null>("wallpaper_path").catch(() => null);
  if (!p) return;
  const url = convertFileSrc(p);
  const img = new Image();
  img.onload = () => {
    const sw = window.screen.width;
    const sh = window.screen.height;
    const k = Math.max(sw / img.naturalWidth, sh / img.naturalHeight);
    const bw = img.naturalWidth * k;
    const bh = img.naturalHeight * k;
    const s = document.documentElement.style;
    s.setProperty("--wp", `url("${url}")`);
    s.setProperty("--bw", `${bw}px`);
    s.setProperty("--bh", `${bh}px`);
    s.setProperty("--bx", `${(sw - bw) / 2}px`);
    s.setProperty("--by", `${(sh - bh) / 2}px`);
    document.documentElement.classList.add("haswp");
  };
  img.src = url;
}

// ---------------------------------------------------------------- barre : contenu

function renderActive() {
  $("app").textContent = active.name || "Bureau";
  void refreshAppMenus();
}

// ---------------------------------------------------------------- menus de l'appli (Fichier, Édition…)

interface MenuEntry { label: string; kbd: string; id: number; sep: boolean; disabled: boolean; checked: boolean; children: MenuEntry[] }
let appMenus: { kind: string; titles: string[] } = { kind: "", titles: [] };
let menusFor = "";

async function refreshAppMenus() {
  const hwnd = active.hwnd;
  if (hwnd === menusFor) return;
  menusFor = hwnd;
  const m = hwnd
    ? await invoke<{ kind: string; titles: string[] }>("appmenu_list", { hwnd }).catch(() => ({ kind: "", titles: [] }))
    : { kind: "", titles: [] };
  if (menusFor !== hwnd) return; // l'appli a changé entre-temps
  appMenus = m;
  const box = $("appmenus");
  box.replaceChildren(
    ...m.titles.map((title, i) => {
      const b = document.createElement("button");
      b.className = "item am";
      b.textContent = title;
      b.addEventListener("click", () => void openAppMenu(i, b));
      // Comme sur Mac : un menu ouvert, survoler un autre titre l'ouvre à sa place.
      b.addEventListener("mouseenter", () => {
        if (openKind?.startsWith("am-") && openKind !== `am-${i}`) void openAppMenu(i, b);
      });
      return b;
    }),
  );
}

function toItems(entries: MenuEntry[], hwnd: string): Item[] {
  const out: Item[] = [];
  for (const e of entries) {
    if (e.sep) out.push("sep");
    else if (e.children.length) {
      out.push({ label: e.label, off: e.disabled, children: toItems(e.children, hwnd) });
    } else {
      out.push({
        label: e.label,
        kbd: e.kbd || undefined,
        off: e.disabled,
        checked: e.checked,
        run: () => void invoke("appmenu_run", { hwnd, id: e.id }),
      });
    }
  }
  return out;
}

async function openAppMenu(i: number, anchor: HTMLElement) {
  const hwnd = active.hwnd;
  const title = appMenus.titles[i];
  if (appMenus.kind === "uia") {
    // Menus modernes : l'appli revient au premier plan et ouvre son propre menu.
    closeAll();
    void invoke("appmenu_open", { hwnd, title });
    return;
  }
  if (openKind === `am-${i}`) return closeAll();
  const entries = await invoke<MenuEntry[]>("appmenu_sub", { hwnd, index: i }).catch(() => [] as MenuEntry[]);
  const items = toItems(entries, hwnd);
  await openMenu(`am-${i}`, anchor, items.length ? items : [{ label: "Menu vide", off: true }]);
}

function renderStatus() {
  mascotSync();
  renderFocusInd();
  const s = status;
  const netEl = $("net");
  if (s) {
    netEl.innerHTML = s.net.kind === "wifi" ? WIFI(s.net.bars) : s.net.kind === "ethernet" ? ETHERNET : NO_NET;
    netEl.title = s.net.kind === "none" ? "Pas de connexion" : s.net.name;
    const b = s.battery;
    const be = $("battery");
    be.hidden = !b;
    if (b) {
      const cls = `batt${b.charging ? " charging" : b.percent <= 15 ? " low" : ""}`;
      be.innerHTML = `${opts.showBatteryPercent ? `<span>${b.percent} %</span>` : ""}<span class="${cls}"><i style="right:${2 + (20 * (100 - b.percent)) / 100}px"></i></span>`;
    }
  }
  renderCC();
}

function renderVolume() {
  mascotSync();
  $("vol").innerHTML = SPEAKER(volume);
  renderCC();
}

let islandHasMusic = false;

function renderMusicItem() {
  mascotSync();
  const el = $("music");
  const show = !!music?.playing && !!(music.title || music.artist) && !islandHasMusic;
  el.hidden = !show;
  if (show && music) {
    const t = document.createElement("span");
    t.textContent = music.artist ? `${music.title} · ${music.artist}` : music.title;
    el.innerHTML = NOTE;
    el.append(t);
  }
  renderNowPlaying();
  sendRects();
}

const DAYS = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
const MONTHS = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
const pad = (n: number) => String(n).padStart(2, "0");

/** Pochette du lecteur (ou une note de musique quand il n'y en a pas). */
function setArt(url: string | null) {
  void (url ? artColor(url) : Promise.resolve(null)).then((tint) => mascot.feed({ tint })).catch(() => {});
  const el = $("np-art");
  el.style.backgroundImage = url ? `url('${url}')` : "none";
  el.classList.toggle("empty", !url);
  el.innerHTML = url ? "" : NOTE;
}

function renderClock() {
  const d = new Date();
  let t = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  if (opts.showSeconds) t += `:${pad(d.getSeconds())}`;
  $("clock").textContent = opts.showDate ? `${DAYS[d.getDay()]} ${d.getDate()} ${MONTHS[d.getMonth()]}  ${t}` : t;
}

// Petit nuage (mascotte) : nourri par la musique, la météo, la batterie et le réseau.
const mascot = initMascot($("mascot"));
// Fichiers glissés sur Petit nuage : il les « avale » et les range sur l'étagère.
void getCurrentWebview()
  .onDragDropEvent((e) => {
    const p = e.payload;
    const over = (pos: { x: number; y: number }) => {
      const r = $("mascot").getBoundingClientRect();
      const x = pos.x / window.devicePixelRatio;
      const y = pos.y / window.devicePixelRatio;
      return !$("mascot").hidden && x >= r.left - 6 && x <= r.right + 6 && y >= r.top - 6 && y <= r.bottom + 6;
    };
    if (p.type === "over") mascot.dropHover(over(p.position));
    else if (p.type === "leave") mascot.dropHover(false);
    else if (p.type === "drop") {
      if (over(p.position) && p.paths.length) void invoke<number>("shelf_add", { paths: p.paths }).then((n) => mascot.swallowed(n)).catch(() => mascot.dropHover(false));
      else mascot.dropHover(false);
    }
  })
  .catch(() => {});
// Clic droit : le minuteur (comme un petit Pomodoro).
$("mascot").addEventListener("contextmenu", (e) => {
  e.preventDefault();
  e.stopPropagation();
  const running = mascot.timerRunning();
  void openMenu("mascot", $("mascot"), [
    { head: `Petit nuage · ${mascot.age()} jour${mascot.age() > 1 ? "s" : ""} ensemble` },
    "sep",
    { head: "Minuteur" },
    ...[5, 15, 25].map((m) => ({ label: `${m} minutes`, run: () => mascot.timer(m) })),
    "sep",
    { label: "Arrêter le minuteur", off: !running, run: () => mascot.timer(0) },
  ]);
});
function mascotSync() {
  // Appelée tôt au démarrage : certaines valeurs (météo…) ne sont pas encore déclarées.
  try {
    mascotSync2();
  } catch {
    /* pas encore prêt */
  }
}
function mascotSync2() {
  $("mascot").hidden = opts.mascot === false;
  mascot.config({
    notifs: opts.mascotNotifs !== false,
    songs: opts.mascotSongs !== false,
    sneeze: opts.mascotSneeze !== false,
    idle: opts.mascotIdle !== false,
    daypart: opts.mascotDaypart !== false,
    size: opts.mascotSize ?? "m",
    color: opts.mascotColor ?? "white",
    birthday: opts.mascotBirthday ?? "",
  });
  mascot.feed({
    playing: !!music?.playing,
    weatherCode: barWeather?.code ?? null,
    temp: barWeather?.temperature ?? null,
    battery: status?.battery ? { percent: status.battery.percent, charging: status.battery.charging } : null,
    online: !status || status.net.kind !== "none",
    events: barEvents,
    volume,
    iphone: !!(iphone?.on && iphone.client),
    focus: !!status?.focus,
    accessories: batteries.map((b) => ({ name: b.name, level: b.level })),
    isDay: barWeather ? barWeather.isDay : null,
  });
}

function applyOptions(o: Partial<Options>) {
  opts = { ...opts, ...o };
  mascotSync();
  document.documentElement.style.setProperty("--mb-opacity", String(opts.opacity));
  renderClock();
  renderStatus();
  renderWxEv();
  void refreshTray();
  renderSysIcons();
}

// ---------------------------------------------------------------- applis en arrière-plan

interface TrayApp { name: string; path: string; icon: string | null }
const MAX_TRAY = 6;
let traySig = "";

async function refreshTray() {
  const box = $("tray");
  const list = opts.showTrayApps === false ? [] : await invoke<TrayApp[]>("tray_apps").catch(() => [] as TrayApp[]);
  const sig = list.map((a) => a.path + a.icon).join("|");
  if (sig === traySig) return;
  traySig = sig;
  box.replaceChildren(
    ...list.slice(0, MAX_TRAY).map((a, i) => {
      const b = document.createElement("button");
      b.className = "item tray-app";
      b.title = a.name;
      if (a.icon) {
        const img = document.createElement("img");
        img.src = convertFileSrc(a.icon);
        img.alt = "";
        b.append(img);
      } else b.textContent = a.name.slice(0, 1);
      // Sa vraie icône de la zone de notification, si on la connaît : mêmes clics que sur la barre des tâches.
      const real = () => sysIcons.find((s) => s.exe.toLowerCase() === a.path.toLowerCase());
      b.addEventListener("click", () => {
        const s = real();
        if (s) sysClick(s.id, "left");
        else void invoke("tray_open", { path: a.path });
      });
      b.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        const s = real();
        if (s && !e.shiftKey) return sysClick(s.id, "right");
        void openMenu(`tray-${i}`, b, [
          { head: a.name },
          { label: "Ouvrir", run: () => void invoke("tray_open", { path: a.path }) },
          "sep",
          { label: "Forcer à quitter…", run: () => { if (confirm(`Forcer ${a.name} à quitter ?`)) void invoke("tray_quit", { path: a.path }).then(refreshTray); } },
        ]);
      });
      return b;
    }),
  );
  sendRects();
}
setInterval(() => void refreshTray(), 10_000);

// ---------------------------------------------------------------- icônes cachées (flèche de Windows)

interface SysIcon { id: string; name: string; tip: string; exe: string; icon: string | null }
let sysIcons: SysIcon[] = [];
const trayMore = $("tray-more");

function renderSysIcons() {
  trayMore.hidden = opts.showTrayApps === false || sysIcons.length === 0;
  if (openKind !== "tray-more") return;
  if (trayMore.hidden) return closeAll();
  // Panneau ouvert : mêmes icônes → mise à jour sur place (un clic en cours n'est pas perdu).
  const cells = [...menu.querySelectorAll<HTMLElement>(".tg-cell")];
  if (cells.length !== sysIcons.length || cells.some((c, i) => c.dataset.id !== sysIcons[i].id)) return fillSysPanel();
  cells.forEach((c, i) => {
    const s = sysIcons[i];
    c.title = s.tip || s.name;
    c.querySelector("span")!.textContent = s.name;
    const img = c.querySelector("img");
    if (img && s.icon && img.src !== s.icon) img.src = s.icon;
  });
}

/** Clic transmis à l'appli une fois le panneau refermé (son menu s'ouvre là où est la souris). */
function sysClick(id: string, button: "left" | "right") {
  closeAll();
  window.setTimeout(() => void invoke("systray_click", { id, button }), dur(170) + 40);
}

function fillSysPanel() {
  menu.classList.remove("has-ck", "picked");
  menu.classList.add("tray-grid");
  menu.replaceChildren(
    Object.assign(document.createElement("div"), { className: "mh", textContent: "Icônes cachées" }),
    grid(),
    Object.assign(document.createElement("div"), { className: "tg-hint", textContent: "Clic : ouvrir · Clic droit : menu de l'appli" }),
  );
}
/** Grille des icônes, dans l'ordre où elles sont apparues. */
function grid() {
  const g = document.createElement("div");
  g.className = "tg-grid";
  g.append(
    ...sysIcons.map((s) => {
      const b = document.createElement("button");
      b.className = "tg-cell";
      b.dataset.id = s.id;
      b.title = s.tip || s.name;
      const i = document.createElement("i");
      if (s.icon) i.append(Object.assign(document.createElement("img"), { src: s.icon, alt: "" }));
      else i.textContent = s.name.slice(0, 1);
      const t = document.createElement("span");
      t.textContent = s.name;
      b.append(i, t);
      b.addEventListener("click", () => sysClick(s.id, "left"));
      b.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        sysClick(s.id, "right");
      });
      return b;
    }),
  );
  return g;
}

trayMore.addEventListener("click", async () => {
  if (openKind === "tray-more") return closeAll();
  hidePanels();
  await setWinHeight(OPEN_H);
  openKind = "tray-more";
  openAnchor = trayMore;
  trayMore.classList.add("open");
  fillSysPanel();
  menu.hidden = false;
  const r = trayMore.getBoundingClientRect();
  menu.style.left = `${Math.max(6, Math.min(r.left + r.width / 2 - menu.offsetWidth / 2, window.innerWidth - menu.offsetWidth - 6))}px`;
  sendRects();
});

async function initSysIcons() {
  sysIcons = await invoke<SysIcon[]>("systray_list").catch(() => [] as SysIcon[]);
  renderSysIcons();
  await on<SysIcon[]>("sola://systray", (l) => {
    sysIcons = l;
    renderSysIcons();
  });
}

// ---------------------------------------------------------------- météo et prochain rendez-vous

let barWeather: Weather | null = null;
let barEvents: CalendarEvent[] = [];

function renderWxEv() {
  mascotSync();
  const wx = $("wx");
  const showWx = opts.showWeather !== false && !!barWeather;
  wx.hidden = !showWx;
  if (showWx && barWeather) {
    const d = describe(barWeather.code, barWeather.isDay);
    wx.innerHTML = `<span class="wx-i">${d.svg}</span><span></span>`;
    wx.querySelector("span:last-child")!.textContent = `${Math.round(barWeather.temperature)}°`;
    wx.title = `${barWeather.place.split(",")[0]} · ${d.label}`;
  }
  const ev = $("ev");
  const now = Date.now();
  // Prochain rendez-vous (pas les journées entières) : en cours, ou qui commence dans moins de 2 h.
  const next = opts.showNextEvent === false ? undefined : barEvents.find((e) => !e.allDay && e.end > now && e.start - now < 2 * 3600_000);
  ev.hidden = !next;
  if (next) {
    const mins = Math.round((next.start - now) / 60_000);
    const when = next.start <= now ? "Maintenant" : mins < 60 ? `Dans ${Math.max(1, mins)} min` : `À ${new Date(next.start).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" })}`;
    const title = next.title.length > 24 ? `${next.title.slice(0, 23)}…` : next.title;
    ev.replaceChildren(Object.assign(document.createElement("i"), { className: "ev-dot" }), Object.assign(document.createElement("span"), { textContent: `${title} · ${when}` }));
    ev.title = next.location ? `${next.title} — ${next.location}` : next.title;
  }
}

async function initWxEv() {
  // D'abord écouter, puis lire l'état (aucune mise à jour perdue au démarrage).
  await on<Weather | null>(EVENTS.weather, (w) => { barWeather = w; renderWxEv(); });
  await on<CalendarEvent[]>(EVENTS.calendar, (e) => { barEvents = e; renderWxEv(); });
  barWeather = await api.weatherState().catch(() => null);
  barEvents = await api.calendarEvents().catch(() => []);
  renderWxEv();
  setInterval(renderWxEv, 30_000); // « Dans 15 min » reste juste
  $("wx").addEventListener("click", () => void toggleNC());
  $("ev").addEventListener("click", () => void toggleNC());
}

// ---------------------------------------------------------------- démarrage

// Masquage intelligent : la barre glisse vers le haut quand une fenêtre agrandie passe dessous
// (et que Windows n'a pas laissé la place) ; elle revient quand la souris touche le haut de l'écran.
void on<boolean>("menubar://covered", (c) => {
  document.body.classList.toggle("covered", c);
  if (c) closeAll();
});

// Langue du clavier de l'appli au premier plan (si plusieurs sont installées) ; un clic : la suivante.
// Boutons Rechercher / Vue des tâches : seulement s'ils sont affichés sur la barre des tâches de Windows.
async function initKeyboard() {
  const kb = $("kb");
  const refresh = async () => {
    const k = await invoke<{ code: string; name: string; several: boolean }>("keyboard_get").catch(() => null);
    kb.hidden = !k?.several;
    if (k && kb.textContent !== k.code) {
      kb.textContent = k.code;
      kb.title = `${k.name} (clic : langue suivante)`;
    }
  };
  kb.addEventListener("click", async () => {
    await invoke("keyboard_next").catch(() => {});
    window.setTimeout(() => void refresh(), 150);
  });
  void refresh();
  window.setInterval(() => void refresh(), 1500);
  const tb = await invoke<{ search: boolean; taskview: boolean }>("taskbar_buttons").catch(() => ({ search: false, taskview: false }));
  $("tb-search").hidden = !tb.search;
  $("tb-taskview").hidden = !tb.taskview;
  $("tb-search").addEventListener("click", () => void invoke("shell_action", { name: "search" }));
  $("tb-taskview").addEventListener("click", () => void invoke("shell_action", { name: "taskview" }));
}
void initKeyboard();

async function main() {
  await initTheme();
  applyOptions(await api.moduleOptions<Options>("menubar"));
  await onModuleOptions<Options>("menubar", applyOptions);
  void initWxEv();
  void initSysIcons();

  await on<string>("sola://download-done", (name) => mascot.downloaded(name));
  // Copie : clin d'œil de Petit nuage (seul l'instant de la copie compte, jamais son contenu).
  let lastClipAt = (await api.clipboardList().catch(() => []))[0]?.at ?? 0;
  await on<{ kind: string; at: number }[]>(EVENTS.clipboard, (items) => {
    const top = items[0];
    if (top && top.at > lastClipAt) {
      lastClipAt = top.at;
      if (opts.mascot !== false) mascot.copied(top.kind);
    }
  });
  // Batteries des casques, manettes… : Petit nuage prévient quand elles sont presque vides.
  await on<DevicesState>(EVENTS.devices, (d) => {
    batteries = d.batteries;
    mascotSync();
  });
  batteries = (await api.devicesState().catch(() => null))?.batteries ?? batteries;
  mascotSync();
  await on<CenterItem[]>("sola://notif-center", (l) => {
    // Nouvelles notifications : Petit nuage les annonce (la première liste sert de point de départ).
    const top = l.reduce((m, n) => Math.max(m, n.id), 0);
    if (lastNotifId >= 0) {
      const fresh = l.filter((n) => n.id > lastNotifId).sort((a, b) => b.id - a.id)[0];
      if (fresh) mascot.notify(fresh.app, fresh.title);
    }
    lastNotifId = Math.max(lastNotifId, top);
    notifs = l;
    renderNC();
  });
  void loadWallpaper();
  updateVersion = await invoke<string | null>("update_available").catch(() => null);
  renderUpdate();
  await on<string>("sola://update-available", (v) => {
    updateVersion = v;
    renderUpdate();
  });
  active = await invoke<Active>("menubar_active");
  renderActive();
  await on<Active>("menubar://active", (a) => { active = a; renderActive(); });

  status = await invoke<Status>("status_get");
  renderStatus();
  await on<Status>("sola://status", (s) => { status = s; renderStatus(); });

  await on<Volume>(EVENTS.volume, (v) => { volume = v; renderVolume(); });
  volume = await invoke<Volume>("volume_get");
  renderVolume();

  // Écouter avant de lire : une pochette envoyée pendant le démarrage n'est plus perdue.
  await on<MusicState>(EVENTS.music, (m) => {
    music = m;
    if (m.playing) mascot.song(m.title, m.artist);
    renderMusicItem();
  });
  await on<{ dataUrl: string | null }>(EVENTS.musicArt, (x) => setArt(x.dataUrl));
  music = await api.musicState();
  const art = await api.musicArt();
  setArt(art);
  renderMusicItem();

  renderClock();
  // Aligné sur la seconde pour que l'heure change pile au bon moment.
  window.setTimeout(() => { renderClock(); setInterval(renderClock, 1000); }, 1000 - (Date.now() % 1000));
  window.addEventListener("resize", sendRects);
  sendRects();
  void bar;
}

void main();

// ---------------------------------------------------------------- place de l'Island (encoche)
// Comme sur un Mac à encoche : ce qui finirait sous l'Island est masqué. À droite, d'abord les applis
// en arrière-plan, puis le rendez-vous, la météo, la musique ; à gauche, les derniers menus de l'appli.
const ISLAND_HALF = 215; // demi-largeur réservée au centre (Island la plus large en activité)
let fitQueued = false;
let islandOn = true;
async function refreshIslandOn() {
  const snap = await api.snapshot().catch(() => null);
  const isl = snap?.modules.find((m) => m.id === "island");
  islandOn = !!isl && isl.enabled; // masquée au profit de NotchIsland : il y a quand même une encoche au centre
  // L'Island collée à la barre affiche déjà le morceau en cours : pas de doublon à droite.
  const io = (isl?.options ?? {}) as { attachToMenubar?: boolean; engine?: string };
  islandHasMusic = islandOn && io.attachToMenubar !== false && io.engine !== "notchisland";
  if (music) renderMusicItem();
  queueFit();
}
void refreshIslandOn();
void on(EVENTS.config, () => void refreshIslandOn());

function fitAroundIsland() {
  fitQueued = false;
  const cx = window.innerWidth / 2;
  if (!islandOn) {
    // Pas d'Island : rien à éviter au centre.
    document.querySelectorAll(".no-room").forEach((e) => e.classList.remove("no-room"));
    return;
  }
  const limitRight = cx + ISLAND_HALF;
  const limitLeft = cx - ISLAND_HALF;
  const right = $("right");
  const candidates: HTMLElement[] = [$("tb-search"), $("tb-taskview"), $("kb"), ...right.querySelectorAll<HTMLElement>(".tray-app"), $("ev"), $("wx"), $("music")];
  candidates.forEach((el) => el.classList.remove("no-room"));
  for (const el of candidates) {
    if (right.getBoundingClientRect().left >= limitRight) break;
    if (!el.hidden) el.classList.add("no-room");
  }
  const menus = [...$("appmenus").children] as HTMLElement[];
  menus.forEach((el) => el.classList.remove("no-room"));
  for (let i = menus.length - 1; i >= 0; i--) {
    const last = menus.filter((m) => !m.classList.contains("no-room")).pop();
    if (!last || last.getBoundingClientRect().right <= limitLeft) break;
    menus[i].classList.add("no-room");
  }
}
function queueFit() {
  if (fitQueued) return;
  fitQueued = true;
  requestAnimationFrame(fitAroundIsland);
}
new MutationObserver(queueFit).observe($("bar"), { childList: true, subtree: true, attributes: true, attributeFilter: ["hidden"] });
window.addEventListener("resize", queueFit);
queueFit();
