// Petit nuage : mascotte en pixel-art de la barre des menus (dessin propre à Sola OS).
// Humeurs : flotte et cligne des yeux ; danse avec la musique ; pluie ou neige selon la météo ;
// dort la nuit ; s'inquiète si la batterie est faible ou si le réseau est perdu ; « Bonjour ! » le matin.
// Accessoires de saison (bonnet de Noël, citrouille, chapeau de fête), éclair pendant la charge,
// minuteur (clic droit) et rappels des rendez-vous du calendrier.
import "./mascot.css";

type Mood = "idle" | "music" | "sleep" | "worried" | "sad";
type Fx = "" | "rain" | "snow" | "note" | "zzz" | "bolt" | "confetti";
type Hat = "" | "santa" | "pumpkin" | "party";

/** Accessoire du jour : Noël (1er au 26 décembre), Halloween (25 au 31 octobre), Nouvel An (31 décembre, 1er janvier). */
function hatOf(d: Date): Hat {
  const m = d.getMonth() + 1;
  const day = d.getDate();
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
}

const px = (x: number, y: number, fill: string) => `<rect x="${x}" y="${y}" width="1" height="1" fill="${fill}"/>`;

function svg(mood: Mood, blink: boolean, hat: Hat, look: Look) {
  const W = 17, H = CLOUD.length;
  const top = hat ? 4 : 0; // place pour l'accessoire au-dessus du nuage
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
  const closed = blink || mood === "sleep" || look.petted;
  const dx = closed ? 0 : look.x;
  for (const ex of [5, 11]) {
    if (closed || mood === "worried") rects += px(ex + dx, 5, "var(--m-line)");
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
}

export interface Mascot {
  feed: (next: Partial<MascotInput>) => void;
  /** Minuteur en minutes (0 = annuler). */
  timer: (minutes: number) => void;
  timerRunning: () => boolean;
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
  let input: MascotInput = { playing: false, weatherCode: null, temp: null, battery: null, online: true, events: [], tint: null };
  const look: Look = { x: 0, petted: false, wear: "" };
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
  const say = (text: string, ms = 4500) => {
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
    mood = !input.online ? "sad" : lowBat ? "worried" : night && !input.playing ? "sleep" : input.playing ? "music" : "idle";
    const c = input.weatherCode ?? -1;
    const rain = (c >= 51 && c <= 67) || (c >= 80 && c <= 82) || c >= 95;
    const snow = (c >= 71 && c <= 77) || c === 85 || c === 86;
    hat = hatOf(new Date());
    look.wear = input.temp == null ? "" : input.temp >= 30 ? "sunglasses" : input.temp <= 0 ? "scarf" : "";
    // Pendant la musique, le nuage prend (doucement) la couleur de la pochette.
    if (mood === "music" && input.tint) btn.style.setProperty("--m-fill", `color-mix(in srgb, ${input.tint} 35%, #ffffff)`);
    else btn.style.removeProperty("--m-fill");
    const charging = !!input.battery?.charging;
    setFx(mood === "sleep" ? "zzz" : rain ? "rain" : snow ? "snow" : charging && input.battery!.percent < 100 ? "bolt" : hat === "party" ? "confetti" : mood === "music" ? "note" : "");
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
      say("Bonjour !");
    }
  };
  window.setInterval(() => { hello(); update(); }, 30_000);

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
  };
}
