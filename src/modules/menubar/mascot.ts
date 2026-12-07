// Petit nuage : mascotte en pixel-art de la barre des menus (dessin propre à Sola OS).
// Humeurs : flotte et cligne des yeux ; danse avec la musique ; pluie ou neige selon la météo ;
// dort la nuit ; s'inquiète si la batterie est faible ou si le réseau est perdu ; « Bonjour ! » le matin.
// Accessoires de saison (bonnet de Noël, citrouille, chapeau de fête), éclair pendant la charge,
// minuteur (clic droit) et rappels des rendez-vous du calendrier. S'endort quand on s'absente,
// se bouche les oreilles si le son est à fond, manette pendant les jeux, téléphone pendant la recopie de
// l'iPhone, annonce les notifications, éternue, arc-en-ciel après la pluie, avale les fichiers déposés
// (étagère) et gagne des accessoires au fil des jours.
import "./mascot.css";
import { invoke } from "@tauri-apps/api/core";

type Mood = "idle" | "music" | "sleep" | "worried" | "sad";
type Fx = "" | "rain" | "snow" | "note" | "zzz" | "bolt" | "confetti" | "rainbow";
type Extra = "flower" | "bow" | "star" | "crown";
/** Accessoires gagnés au fil des jours d'utilisation. */
const GROWTH: [number, Extra, string][] = [
  [3, "flower", "une fleur"],
  [7, "bow", "un nœud papillon"],
  [14, "star", "une étoile"],
  [30, "crown", "une couronne"],
];
const AGE_KEY = "mascot-age";
type Hat = "" | "santa" | "pumpkin" | "party";

/** Accessoire du jour : Noël (1er au 26 décembre), Halloween (25 au 31 octobre), Nouvel An (31 décembre, 1er janvier). */
function hatOf(d: Date, birthday = ""): Hat {
  const m = d.getMonth() + 1;
  const day = d.getDate();
  if (birthday && birthday === `${String(m).padStart(2, "0")}-${String(day).padStart(2, "0")}`) return "party";
  if ((m === 12 && day === 31) || (m === 1 && day === 1)) return "party";
  if (m === 12 && day <= 26) return "santa";
  if (m === 10 && day >= 25) return "pumpkin";
  return "";
}

// Pixels des accessoires, au-dessus du nuage (lignes -4 à 0) : [x, y, couleur].
const HATS: Record<Exclude<Hat, "">, [number, number, string][]> = {
  santa: [
    ...[5, 6, 7, 8, 9, 10, 11].map((x) => [x, 0, "#ffffff"] as [number, number, string]),
    ...[6, 7, 8, 9, 10].map((x) => [x, -1, "#e0313f"] as [number, number, string]),
    ...[7, 8, 9, 10].map((x) => [x, -2, "#e0313f"] as [number, number, string]),
    [9, -3, "#e0313f"], [10, -3, "#e0313f"], [11, -3, "#b8202d"],
    [12, -2, "#ffffff"], [12, -3, "#ffffff"], [13, -2, "#ffffff"],
  ],
  pumpkin: [
    [8, -3, "#3f8f2e"], [9, -4, "#3f8f2e"],
    ...[6, 7, 8, 9, 10].map((x) => [x, -2, "#f28a1c"] as [number, number, string]),
    ...[5, 6, 7, 8, 9, 10, 11].map((x) => [x, -1, x === 8 ? "#c96a0e" : "#f28a1c"] as [number, number, string]),
    ...[6, 7, 8, 9, 10].map((x) => [x, 0, "#c96a0e"] as [number, number, string]),
  ],
  party: [
    [8, -4, "#ffd23f"],
    [8, -3, "#3fa7ff"],
    [7, -2, "#ff5fa2"], [8, -2, "#3fa7ff"], [9, -2, "#ff5fa2"],
    [6, -1, "#3fa7ff"], [7, -1, "#ff5fa2"], [8, -1, "#3fa7ff"], [9, -1, "#ff5fa2"], [10, -1, "#3fa7ff"],
    ...[5, 6, 7, 8, 9, 10, 11].map((x) => [x, 0, "#ffd23f"] as [number, number, string]),
  ],
};

// 17 × 10 pixels : « # » contour, « o » nuage, « e » yeux (remplacés selon l'humeur), « b » joues.
const CLOUD = [
  "......#####......",
  "....##ooooo##....",
  "..##ooooooooo##..",
  ".#ooooooooooooo#.",
  "#ooooeoooooeoooo#",
  "#ooooeoooooeoooo#",
  "#oobboooooooobbo#",
  "#ooooooommoooooo#",
  ".#ooooooooooooo#.",
  "..#############..",
];

interface Look {
  /** Regard : -1 à gauche, 0 au centre, 1 à droite (suit la souris). */
  x: number;
  /** Caressé (survol) : yeux fermés de plaisir, joues roses. */
  petted: boolean;
  /** Accessoire selon la température. */
  wear: "" | "sunglasses" | "scarf";
  /** Son à fond : il se bouche les oreilles. */
  ears: boolean;
  /** Jeu en plein écran : manette. */
  game: boolean;
  /** Recopie de l'iPhone : petit téléphone. */
  phone: boolean;
  extras: Extra[];
  /** Moment de la journée : café le matin, yeux mi-clos le soir. */
  day: "" | "morning" | "evening";
  /** Clin d'œil (œil droit fermé). */
  wink: boolean;
}

export interface MascotConfig {
  notifs: boolean;
  songs: boolean;
  sneeze: boolean;
  idle: boolean;
  daypart: boolean;
  size: string;
  color: string;
  /** « MM-JJ », ou vide. */
  birthday: string;
}

const COLORS: Record<string, string> = {
  white: "#f4f7ff",
  pink: "#ffe1ea",
  blue: "#dbe9ff",
  mint: "#dcf7ea",
  lavender: "#e9e1ff",
  accent: "color-mix(in srgb, var(--sola-accent) 32%, #ffffff)",
};

const px = (x: number, y: number, fill: string) => `<rect x="${x}" y="${y}" width="1" height="1" fill="${fill}"/>`;

function svg(mood: Mood, blink: boolean, hat: Hat, look: Look) {
  const W = 17, H = CLOUD.length;
  const crown = look.extras.includes("crown") && !hat;
  const top = hat || crown ? 4 : 0; // place pour l'accessoire au-dessus du nuage
  let rects = "";
  CLOUD.forEach((row, y) => {
    [...row].forEach((c, x) => {
      let fill = "";
      if (c === "#") fill = "var(--m-line)";
      else if (c === "o" || c === "e") fill = "var(--m-fill)";
      else if (c === "b") fill = mood === "sleep" ? "var(--m-fill)" : look.petted ? "#ff8fab" : "var(--m-cheek)";
      else if (c === "m") {
        // Bouche : sourire (cachée quand il est triste ou inquiet, voir plus bas).
        fill = mood === "sad" || mood === "worried" ? "var(--m-fill)" : "var(--m-line)";
      }
      if (fill) rects += px(x, y, fill);
    });
  });
  // Yeux : ouverts (et qui regardent vers la souris), fermés (clignement, sommeil, caresse) ou inquiets.
  const closed = blink || mood === "sleep" || look.petted || look.ears;
  const dx = closed ? 0 : look.x;
  for (const ex of [5, 11]) {
    if (look.wink && ex === 11 && !closed) {
      rects += px(ex + dx, 5, "var(--m-line)") + px(ex + dx - 1, 5, "var(--m-line)");
      continue;
    }
    if (!closed && mood !== "worried" && look.day === "evening") rects += px(ex + dx, 5, "var(--m-line)") + `<rect x="${ex + dx}" y="4" width="1" height="1" fill="var(--m-line)" fill-opacity="0.35"/>`;
    else if (closed || mood === "worried") rects += px(ex + dx, 5, "var(--m-line)");
    else rects += px(ex + dx, 4, "var(--m-line)") + px(ex + dx, 5, "var(--m-line)");
  }
  // Bouche triste : petit arc inversé.
  if (mood === "sad" || mood === "worried") rects += px(6, 8, "var(--m-line)") + px(7, 7, "var(--m-line)") + px(8, 7, "var(--m-line)") + px(9, 7, "var(--m-line)") + px(10, 8, "var(--m-line)");
  // Lunettes de soleil (chaud) ou écharpe (froid).
  if (look.wear === "sunglasses" && mood !== "sleep") {
    for (const x of [4, 5, 6, 10, 11, 12]) rects += px(x, 4, "#15151c") + px(x, 5, "#15151c");
    rects += px(7, 4, "#15151c") + px(8, 4, "#15151c") + px(9, 4, "#15151c") + px(5, 4, "#5b6b8c") + px(11, 4, "#5b6b8c");
  } else if (look.wear === "scarf") {
    for (let x = 2; x <= 14; x++) rects += px(x, 8, x % 3 === 0 ? "#b8202d" : "#e0313f");
    rects += px(11, 9, "#e0313f") + px(12, 9, "#b8202d");
  }
  // Mains sur les oreilles.
  if (look.ears) rects += px(0, 3, "var(--m-fill)") + px(0, 4, "var(--m-fill)") + px(16, 3, "var(--m-fill)") + px(16, 4, "var(--m-fill)") + px(1, 2, "var(--m-line)") + px(15, 2, "var(--m-line)");
  // Téléphone (recopie de l'iPhone), à droite.
  if (look.phone) {
    for (let y = 4; y <= 8; y++) rects += px(13, y, "#15151c") + px(15, y, "#15151c");
    rects += px(14, 4, "#15151c") + px(14, 8, "#15151c") + px(14, 5, "#4fa3ff") + px(14, 6, "#7cc0ff") + px(14, 7, "#4fa3ff");
  }
  // Manette (jeu en plein écran), sous le sourire.
  if (look.game) {
    for (let x = 5; x <= 11; x++) rects += px(x, 8, "#3a3f4b");
    rects += px(5, 9, "#3a3f4b") + px(6, 9, "#3a3f4b") + px(10, 9, "#3a3f4b") + px(11, 9, "#3a3f4b") + px(6, 8, "#c9d2e6") + px(10, 8, "#ff5f6d") + px(9, 8, "#5fe08a");
  }
  // Accessoires gagnés au fil des jours.
  if (look.extras.includes("flower")) rects += px(2, 1, "#ffd23f") + px(1, 1, "#ff8fab") + px(3, 1, "#ff8fab") + px(2, 0, "#ff8fab") + px(2, 2, "#ff8fab");
  if (look.extras.includes("bow") && look.wear !== "scarf" && !look.game) rects += px(7, 8, "#e0313f") + px(8, 8, "#8a1520") + px(9, 8, "#e0313f");
  if (look.extras.includes("star")) rects += px(15, 1, "#ffd23f") + px(15, 0, "#fff3b0") + px(14, 1, "#fff3b0") + px(16, 1, "#fff3b0") + px(15, 2, "#fff3b0");
  if (crown) {
    for (let x = 6; x <= 10; x++) rects += px(x, 0, "#f5c518");
    rects += px(6, -1, "#f5c518") + px(8, -1, "#f5c518") + px(10, -1, "#f5c518") + px(6, -2, "#f5c518") + px(8, -2, "#f5c518") + px(10, -2, "#f5c518") + px(8, 0, "#e0313f");
  }
  if (hat) for (const [x, y, c] of HATS[hat]) rects += px(x, y, c);
  return `<svg viewBox="0 ${-top} ${W} ${H + top}" shape-rendering="crispEdges">${rects}</svg>`;
}

export interface MascotInput {
  playing: boolean;
  weatherCode: number | null;
  temp: number | null;
  battery: { percent: number; charging: boolean } | null;
  online: boolean;
  events: { title: string; start: number; allDay: boolean }[];
  /** Couleur de la pochette du morceau en cours (le nuage s'en teinte pendant la musique). */
  tint: string | null;
  volume: { level: number; muted: boolean } | null;
  /** Recopie de l'iPhone en cours. */
  iphone: boolean;
  /** Mode Concentration : il ne parle pas des notifications. */
  focus: boolean;
  /** Batteries des casques, manettes, souris… (0 à 100). */
  accessories: { name: string; level: number }[];
  /** Jour ou nuit, selon la météo du lieu (lever et coucher du soleil). */
  isDay: boolean | null;
}

export interface Mascot {
  feed: (next: Partial<MascotInput>) => void;
  /** Minuteur en minutes (0 = annuler). */
  timer: (minutes: number) => void;
  timerRunning: () => boolean;
  /** Réglages de Petit nuage (Réglages › Barre des menus). */
  config: (c: Partial<MascotConfig>) => void;
  /** Nouveau morceau. */
  song: (title: string, artist: string) => void;
  /** Nouvelle notification (il l'annonce, sauf pendant un jeu ou en mode Concentration). */
  notify: (app: string, title: string) => void;
  /** Un fichier glisse au-dessus de lui (il ouvre grand la bouche). */
  dropHover: (on: boolean) => void;
  /** Fichiers déposés sur lui et rangés sur l'étagère. */
  swallowed: (n: number) => void;
  /** Nombre de jours passés ensemble. */
  age: () => number;
  /** Le PC va s'éteindre, redémarrer, se mettre en veille ou fermer la session : il dit au revoir. */
  goodbye: (kind: string) => void;
  /** Quelque chose vient d'être copié (texte, lien ou image). */
  copied: (kind: string) => void;
  /** Un téléchargement vient de se terminer. */
  downloaded: (name: string) => void;
}

const TIMER_KEY = "mascot-timer-end";

/** Petit carillon (trois notes) à la fin du minuteur. */
function chime() {
  try {
    const ctx = new AudioContext();
    [784, 988, 1175].forEach((f, i) => {
      const o = ctx.createOscillator();
      const g = ctx.createGain();
      o.type = "sine";
      o.frequency.value = f;
      const t = ctx.currentTime + i * 0.18;
      g.gain.setValueAtTime(0.0001, t);
      g.gain.exponentialRampToValueAtTime(0.18, t + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, t + 0.6);
      o.connect(g).connect(ctx.destination);
      o.start(t);
      o.stop(t + 0.65);
    });
    window.setTimeout(() => void ctx.close(), 1500);
  } catch {
    /* pas de son */
  }
}

export function initMascot(btn: HTMLElement): Mascot {
  const cloud = btn.querySelector<HTMLElement>("#m-cloud")!;
  const fx = btn.querySelector<HTMLElement>("#m-fx")!;
  const bubble = btn.querySelector<HTMLElement>("#m-bubble")!;
  const timerEl = document.createElement("span");
  timerEl.className = "m-timer";
  btn.append(timerEl);
  let input: MascotInput = { playing: false, weatherCode: null, temp: null, battery: null, online: true, events: [], tint: null, volume: null, iphone: false, focus: false, accessories: [], isDay: null };
  let wasDay: boolean | null = null;
  let lastCopySay = 0;
  // Ciel : la lune la nuit, le soleil qui se lève au matin.
  const skyEl = document.createElement("span");
  skyEl.className = "m-sky";
  const lowAcc = new Set<string>();
  let typedBefore = -1;
  let fastFor = 0;
  let lastClap = 0;
  // Saison (météorologique) : petits pétales, soleil, feuilles ou flocons autour de lui.
  const seasonEl = document.createElement("span");
  seasonEl.className = "m-season";
  seasonEl.innerHTML = "<i></i><i></i><i></i>";
  btn.append(seasonEl, skyEl);
  const look: Look = { x: 0, petted: false, wear: "", ears: false, game: false, phone: false, extras: [], day: "", wink: false };
  let cfg: MascotConfig = { notifs: true, songs: true, sneeze: true, idle: true, daypart: true, size: "m", color: "white", birthday: "" };
  let lastSong = "";
  let angryUntil = 0;
  const clicks: number[] = [];
  let idleSleep = false;
  let wasLoud = false;
  let wasMuted: boolean | null = null;
  let wasIphone = false;
  let wasRain: boolean | null = null;
  let rainbowUntil = 0;
  // Âge : jours (différents) où Sola a tourné.
  const ageState: { days: number; last: string } = (() => {
    try {
      return JSON.parse(localStorage.getItem(AGE_KEY) || "") as { days: number; last: string };
    } catch {
      return { days: 0, last: "" };
    }
  })();
  let lookTimer = 0;
  let hat: Hat = hatOf(new Date());
  let wasCharging: boolean | null = null;
  let saidFull = false;
  const announced = new Set<string>();
  let timerEnd = Number(localStorage.getItem(TIMER_KEY)) || 0;
  let tick = 0;
  let mood: Mood = "idle";
  let blink = false;
  let bubbleTimer = 0;
  let warnedBattery = false;
  let warnedNet = false;

  const draw = () => {
    cloud.innerHTML = svg(mood, blink, hat, look);
    btn.dataset.mood = mood;
    btn.classList.toggle("hat", !!hat);
  };
  const gameOn = () => document.documentElement.classList.contains("game-paused");
  const say = (text: string, ms = 4500) => {
    if (gameOn()) return; // jamais pendant un jeu
    bubble.textContent = text;
    btn.classList.add("talk");
    clearTimeout(bubbleTimer);
    bubbleTimer = window.setTimeout(() => btn.classList.remove("talk"), ms);
  };
  const setFx = (f: Fx) => {
    if (fx.dataset.fx === f) return;
    fx.dataset.fx = f;
    fx.innerHTML =
      f === "rain" || f === "snow" ? "<i></i><i></i><i></i>"
      : f === "confetti" ? "<i></i><i></i><i></i><i></i><i></i>"
      : f === "bolt" ? '<svg viewBox="0 0 5 8" shape-rendering="crispEdges"><path d="M2 0h3L3 3h2L1 8l1-4H0z" fill="#ffd23f"/></svg>'
      : f === "rainbow" ? '<svg viewBox="0 0 9 5" shape-rendering="crispEdges"><path d="M2 0h5v1H2zM1 1h1v1H1zM7 1h1v1H7zM0 2h1v3H0zM8 2h1v3H8z" fill="#ff5f6d"/><path d="M2 1h5v1H2zM1 2h1v3H1zM7 2h1v3H7z" fill="#ffd23f"/><path d="M2 2h5v1H2zM2 3h1v2H2zM6 3h1v2H6z" fill="#4fa3ff"/></svg>'
      : f === "note" ? "♪" : f === "zzz" ? "z" : "";
  };
  const jump = () => {
    btn.classList.remove("jump");
    void btn.offsetWidth;
    btn.classList.add("jump");
  };

  const update = () => {
    const h = new Date().getHours();
    const night = h >= 23 || h < 6;
    const lowBat = !!input.battery && !input.battery.charging && input.battery.percent <= 20;
    mood = !input.online ? "sad" : lowBat ? "worried" : (night || idleSleep) && !input.playing ? "sleep" : input.playing ? "music" : "idle";
    const loud = !!input.volume && !input.volume.muted && input.volume.level >= 0.95;
    look.ears = loud && mood !== "sleep";
    look.game = gameOn();
    look.phone = input.iphone;
    look.extras = GROWTH.filter(([d]) => ageState.days >= d).map(([, e]) => e);
    const c = input.weatherCode ?? -1;
    const rain = (c >= 51 && c <= 67) || (c >= 80 && c <= 82) || c >= 95;
    const snow = (c >= 71 && c <= 77) || c === 85 || c === 86;
    const nowD = new Date();
    hat = hatOf(nowD, cfg.birthday);
    const hr = nowD.getHours();
    look.day = !cfg.daypart ? "" : hr >= 6 && hr < 10 ? "morning" : hr >= 20 && hr < 23 ? "evening" : "";
    btn.dataset.day = cfg.daypart && hr >= 14 && hr < 18 ? "pm" : look.day;
    btn.dataset.size = cfg.size;
    const mo = nowD.getMonth() + 1;
    // Lever et coucher du soleil (jour/nuit du lieu de la météo).
    if (input.isDay != null) {
      if (wasDay === false && input.isDay) {
        skyEl.dataset.sky = "sunrise";
        jump();
        say("Le soleil se lève !", 4000);
        window.setTimeout(() => {
          if (skyEl.dataset.sky === "sunrise") skyEl.dataset.sky = "";
        }, 60_000);
      } else if (wasDay === true && !input.isDay) {
        skyEl.dataset.sky = "moonrise";
        say("La lune se lève… bonne soirée !", 4000);
      } else if (!input.isDay && skyEl.dataset.sky !== "moonrise") skyEl.dataset.sky = "moon";
      else if (input.isDay && skyEl.dataset.sky !== "sunrise") skyEl.dataset.sky = "";
      btn.classList.toggle("night", !input.isDay);
      wasDay = input.isDay;
    }
    seasonEl.dataset.season = mo <= 2 || mo === 12 ? "winter" : mo <= 5 ? "spring" : mo <= 8 ? "summer" : "autumn";
    // Batteries des accessoires : une fois sous 10 %, de nouveau après une recharge (au-dessus de 20 %).
    for (const a of input.accessories) {
      if (a.level <= 10 && !lowAcc.has(a.name)) {
        lowAcc.add(a.name);
        jump();
        say(`${a.name.length > 22 ? `${a.name.slice(0, 21)}…` : a.name} : ${a.level} % !`, 6000);
      } else if (a.level > 20) lowAcc.delete(a.name);
    }
    // Anniversaire : une fois dans la journée.
    if (hatOf(nowD) !== "party" && hat === "party" && localStorage.getItem("mascot-bday") !== nowD.toDateString()) {
      localStorage.setItem("mascot-bday", nowD.toDateString());
      jump();
      window.setTimeout(() => say("Joyeux anniversaire !", 8000), 600);
    }
    look.wear = input.temp == null ? "" : input.temp >= 30 ? "sunglasses" : input.temp <= 0 ? "scarf" : "";
    // Pendant la musique, le nuage prend (doucement) la couleur de la pochette.
    if (angryUntil > Date.now()) btn.style.setProperty("--m-fill", "#ff9a9a");
    else if (mood === "music" && input.tint) btn.style.setProperty("--m-fill", `color-mix(in srgb, ${input.tint} 35%, #ffffff)`);
    else if (mood !== "sad" && cfg.color !== "white" && COLORS[cfg.color]) btn.style.setProperty("--m-fill", COLORS[cfg.color]);
    else btn.style.removeProperty("--m-fill");
    const charging = !!input.battery?.charging;
    // Arc-en-ciel pendant une minute et demie quand la pluie s'arrête.
    if (wasRain && !rain && !snow) {
      rainbowUntil = Date.now() + 90_000;
      say("Oh, un arc-en-ciel !");
    }
    wasRain = rain;
    setFx(mood === "sleep" ? "zzz" : rain ? "rain" : snow ? "snow" : rainbowUntil > Date.now() ? "rainbow" : charging && input.battery!.percent < 100 ? "bolt" : hat === "party" ? "confetti" : mood === "music" ? "note" : "");
    draw();
    // Charge : merci au branchement, joie quand c'est plein.
    if (input.battery) {
      if (wasCharging === false && charging) say("Miam, de l'énergie !", 3000);
      if (charging && input.battery.percent >= 100 && !saidFull) {
        saidFull = true;
        jump();
        say("Batterie pleine !");
      }
      if (!charging) saidFull = false;
      wasCharging = charging;
    }
    // Rendez-vous : 10 min avant, puis au début.
    const now = Date.now();
    for (const e of input.events) {
      if (e.allDay) continue;
      const key = `${e.start}|${e.title}`;
      const t = e.title.length > 26 ? `${e.title.slice(0, 25)}…` : e.title;
      const left = e.start - now;
      if (left > 0 && left <= 10 * 60_000 && !announced.has(key + "|10")) {
        announced.add(key + "|10");
        jump();
        say(`${t} dans ${Math.max(1, Math.round(left / 60_000))} min !`, 8000);
      } else if (left <= 0 && left > -2 * 60_000 && !announced.has(key + "|0")) {
        announced.add(key + "|0");
        announced.add(key + "|10");
        jump();
        say(`C'est l'heure : ${t}`, 8000);
      }
    }
    // Volume : trop fort, ou coupé.
    if (loud && !wasLoud) say("Trop fort !", 3000);
    wasLoud = loud;
    if (input.volume) {
      if (wasMuted === false && input.volume.muted) say("Chut…", 2500);
      wasMuted = input.volume.muted;
    }
    // Recopie de l'iPhone.
    if (input.iphone && !wasIphone) {
      jump();
      say("Coucou l'iPhone !", 3000);
    }
    wasIphone = input.iphone;
    if (lowBat && !warnedBattery) say(`Batterie à ${input.battery!.percent} % !`);
    warnedBattery = lowBat;
    if (!input.online && !warnedNet) say("Plus de réseau…");
    warnedNet = !input.online;
  };

  // Clignement des yeux, de temps en temps.
  window.setInterval(() => {
    if (mood === "sleep" || Math.random() > 0.35) return;
    blink = true;
    draw();
    window.setTimeout(() => { blink = false; draw(); }, 140);
  }, 3000);
  // « Bonjour ! » le matin : la première fois de la journée après 6 h.
  const hello = () => {
    const now = new Date();
    const day = now.toDateString();
    if (now.getHours() >= 6 && now.getHours() < 12 && localStorage.getItem("mascot-hello") !== day) {
      localStorage.setItem("mascot-hello", day);
      say(cfg.daypart && now.getHours() < 10 ? "Bonjour… il me faut un café" : "Bonjour !");
    }
  };
  window.setInterval(() => { hello(); grow(); update(); }, 30_000);

  // Il grandit : un jour de plus chaque nouveau jour où Sola tourne ; accessoire gagné aux paliers.
  const grow = () => {
    const today = new Date().toDateString();
    if (ageState.last === today) return;
    ageState.days += 1;
    ageState.last = today;
    localStorage.setItem(AGE_KEY, JSON.stringify(ageState));
    const won = GROWTH.find(([d]) => d === ageState.days);
    if (won) {
      jump();
      window.setTimeout(() => say(`${ageState.days} jours ensemble : ${won[2]} pour moi !`, 6000), 1500);
    }
  };
  grow();

  // S'endort après 10 min sans clavier ni souris ; se réveille en sursaut au retour.
  window.setInterval(async () => {
    const idle = await invoke<number>("idle_seconds").catch(() => 0);
    if (!cfg.idle) {
      if (idleSleep) {
        idleSleep = false;
        update();
      }
      return;
    }
    if (!idleSleep && idle >= 600) {
      say("Ouaaah…", 2500);
      window.setTimeout(() => {
        idleSleep = true;
        update();
      }, 2500);
    } else if (idleSleep && idle < 20) {
      idleSleep = false;
      update();
      jump();
      say("Oh ! Te revoilà !", 3000);
    }
  }, 15_000);

  // Il applaudit quand tu tapes vite (plus de 6 touches par seconde pendant 6 s), et transpire si ça dure.
  window.setInterval(async () => {
    const n = await invoke<number>("keys_typed").catch(() => -1);
    if (n < 0) return;
    const rate = typedBefore < 0 ? 0 : (n - typedBefore) / 2;
    typedBefore = n;
    fastFor = rate >= 6 ? fastFor + 2 : 0;
    btn.classList.toggle("sweat", fastFor >= 40);
    if (fastFor === 6 && Date.now() - lastClap > 10 * 60_000) {
      lastClap = Date.now();
      btn.classList.remove("clap");
      void btn.offsetWidth;
      btn.classList.add("clap");
      say("Tu tapes vite !", 3000);
    }
  }, 2000);

  // Retour de veille : l'horloge a sauté de plusieurs minutes d'un coup.
  let beat = Date.now();
  window.setInterval(() => {
    const now = Date.now();
    if (now - beat > 3 * 60_000) {
      jump();
      say("Re-bonjour !", 3000);
    }
    beat = now;
  }, 10_000);

  // Atchoum ! de temps en temps (entre 25 et 45 min), sauf quand il dort.
  const sneeze = () => {
    window.setTimeout(() => {
      if (mood !== "sleep" && cfg.sneeze) {
        btn.classList.remove("sneeze");
        void btn.offsetWidth;
        btn.classList.add("sneeze");
        say("Atchoum !", 2000);
      }
      sneeze();
    }, (25 + Math.random() * 20) * 60_000);
  };
  sneeze();

  // Mode jeu : la classe « game-paused » change sur la page.
  new MutationObserver(() => {
    if (look.game !== gameOn()) update();
  }).observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });

  // Le regard suit la souris quand elle passe dans la barre ; il revient au centre ensuite.
  document.addEventListener("mousemove", (e) => {
    if (look.petted) return;
    const r = cloud.getBoundingClientRect();
    const d = e.clientX - (r.left + r.width / 2);
    const x = d < -24 ? -1 : d > 24 ? 1 : 0;
    clearTimeout(lookTimer);
    lookTimer = window.setTimeout(() => {
      look.x = 0;
      draw();
    }, 1800);
    if (x !== look.x) {
      look.x = x;
      draw();
    }
  });
  // Survol : il se laisse caresser (yeux fermés, joues roses, petit cœur).
  btn.addEventListener("mouseenter", () => {
    look.petted = true;
    look.x = 0;
    btn.classList.add("petted");
    draw();
  });
  btn.addEventListener("mouseleave", () => {
    look.petted = false;
    btn.classList.remove("petted");
    draw();
  });

  // Minuteur : temps restant à côté du nuage, carillon et bulle à la fin.
  const renderTimer = () => {
    const left = timerEnd - Date.now();
    if (!timerEnd) {
      timerEl.textContent = "";
      btn.classList.remove("timing");
      return;
    }
    if (left <= 0) {
      timerEnd = 0;
      localStorage.removeItem(TIMER_KEY);
      clearInterval(tick);
      renderTimer();
      chime();
      jump();
      window.setTimeout(jump, 700);
      say("C'est l'heure ! Le minuteur est fini", 10_000);
      return;
    }
    const s = Math.ceil(left / 1000);
    timerEl.textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
    btn.classList.add("timing");
  };
  const startTick = () => {
    clearInterval(tick);
    renderTimer();
    if (timerEnd) tick = window.setInterval(renderTimer, 1000);
  };
  const timer = (minutes: number) => {
    timerEnd = minutes > 0 ? Date.now() + minutes * 60_000 : 0;
    if (timerEnd) localStorage.setItem(TIMER_KEY, String(timerEnd));
    else localStorage.removeItem(TIMER_KEY);
    startTick();
    if (minutes > 0) {
      jump();
      say(`C'est parti pour ${minutes} min !`, 3000);
    }
  };
  startTick();

  btn.addEventListener("click", (e) => {
    e.stopPropagation();
    // Mini-jeu caché : 10 clics en moins de 4 secondes, il se fâche et rebondit partout.
    const nowMs = Date.now();
    clicks.push(nowMs);
    while (clicks.length && nowMs - clicks[0] > 4000) clicks.shift();
    if (clicks.length >= 10 && angryUntil < nowMs) {
      clicks.length = 0;
      angryUntil = nowMs + 4200;
      btn.classList.add("angry");
      update();
      say("Grrr ! Arrête de me taper !", 4000);
      window.setTimeout(() => {
        btn.classList.remove("angry");
        update();
        say("Bon… je te pardonne.", 3000);
      }, 4200);
      return;
    }
    if (angryUntil > nowMs) return;
    btn.classList.remove("jump");
    void btn.offsetWidth;
    btn.classList.add("jump");
    const c = input.weatherCode ?? -1;
    const t = input.temp != null ? `${Math.round(input.temp)}° dehors` : "Coucou !";
    const what = c < 0 ? "" : c === 0 ? ", grand soleil" : c <= 3 ? ", quelques nuages" : c >= 95 ? ", orage" : c >= 71 && c <= 86 ? ", il neige" : c >= 51 ? ", il pleut" : ", brumeux";
    say(input.temp != null ? t + what : t, 3500);
  });

  update();
  hello();
  return {
    feed: (next: Partial<MascotInput>) => {
      input = { ...input, ...next };
      update();
    },
    timer,
    timerRunning: () => timerEnd > Date.now(),
    config: (c: Partial<MascotConfig>) => {
      cfg = { ...cfg, ...c };
      update();
    },
    song: (title: string, artist: string) => {
      const key = `${title}|${artist}`;
      if (!title || key === lastSong) return;
      const first = lastSong === "";
      lastSong = key;
      if (first || !cfg.songs || input.focus || mood === "sleep") return;
      const t = `${title}${artist ? ` – ${artist}` : ""}`;
      say(`♪ ${t.length > 40 ? `${t.slice(0, 39)}…` : t}`, 5000);
    },
    notify: (app: string, title: string) => {
      if (!cfg.notifs || input.focus || mood === "sleep") return;
      const t = title.length > 30 ? `${title.slice(0, 29)}…` : title;
      jump();
      say(t ? `${app} : ${t}` : app, 5000);
    },
    dropHover: (on: boolean) => btn.classList.toggle("hungry", on),
    swallowed: (n: number) => {
      btn.classList.remove("hungry", "gulp");
      void btn.offsetWidth;
      btn.classList.add("gulp");
      say(n > 1 ? `Miam ! ${n} fichiers sur l'étagère` : n === 1 ? "Miam ! Rangé sur l'étagère" : "Déjà sur l'étagère", 3500);
    },
    age: () => ageState.days,
    goodbye: (kind: string) => {
      btn.classList.remove("wave");
      void btn.offsetWidth;
      btn.classList.add("wave");
      const bye: Record<string, string> = { sleep: "Bonne nuit !", restart: "À tout de suite !", logout: "Au revoir !" };
      bubble.textContent = bye[kind] ?? "À bientôt !";
      btn.classList.add("talk"); // même pendant un jeu : c'est le dernier mot
    },
    copied: (kind: string) => {
      look.wink = true;
      draw();
      window.setTimeout(() => {
        look.wink = false;
        draw();
      }, 650);
      // La bulle, pas plus d'une fois toutes les 30 s (on copie souvent).
      if (Date.now() - lastCopySay > 30_000) {
        lastCopySay = Date.now();
        say(kind === "image" ? "Image copiée !" : "Copié !", 1800);
      }
    },
    downloaded: (name: string) => {
      jump();
      say(`Téléchargé : ${name.length > 28 ? `${name.slice(0, 27)}…` : name}`, 4500);
    },
  };
}
