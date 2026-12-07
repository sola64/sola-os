// Petit nuage : mascotte en pixel-art de la barre des menus (dessin propre à Sola OS).
// Humeurs : flotte et cligne des yeux ; danse avec la musique ; pluie ou neige selon la météo ;
// dort la nuit ; s'inquiète si la batterie est faible ou si le réseau est perdu ; « Bonjour ! » le matin.
import "./mascot.css";

type Mood = "idle" | "music" | "sleep" | "worried" | "sad";
type Fx = "" | "rain" | "snow" | "note" | "zzz";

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

function svg(mood: Mood, blink: boolean) {
  const W = 17, H = CLOUD.length;
  let rects = "";
  CLOUD.forEach((row, y) => {
    [...row].forEach((c, x) => {
      let fill = "";
      if (c === "#") fill = "var(--m-line)";
      else if (c === "o") fill = "var(--m-fill)";
      else if (c === "b") fill = mood === "sleep" ? "var(--m-fill)" : "var(--m-cheek)";
      else if (c === "e") {
        // Yeux : ouverts, fermés (clignement, sommeil) ou inquiets.
        const closed = blink || mood === "sleep";
        fill = closed ? (y === 5 ? "var(--m-line)" : "var(--m-fill)") : "var(--m-line)";
        if (mood === "worried" && y === 4) fill = "var(--m-fill)";
      } else if (c === "m") {
        // Bouche : sourire, petite bouche ouverte (musique), triste.
        fill = mood === "sad" || mood === "worried" ? "var(--m-fill)" : "var(--m-line)";
      }
      if (fill) rects += `<rect x="${x}" y="${y}" width="1" height="1" fill="${fill}"/>`;
    });
  });
  // Bouche triste : petit arc inversé.
  if (mood === "sad" || mood === "worried") rects += `<rect x="6" y="8" width="1" height="1" fill="var(--m-line)"/><rect x="7" y="7" width="3" height="1" fill="var(--m-line)"/><rect x="10" y="8" width="1" height="1" fill="var(--m-line)"/>`;
  return `<svg viewBox="0 0 ${W} ${H}" shape-rendering="crispEdges">${rects}</svg>`;
}

export interface MascotInput {
  playing: boolean;
  weatherCode: number | null;
  temp: number | null;
  battery: { percent: number; charging: boolean } | null;
  online: boolean;
}

export function initMascot(btn: HTMLElement) {
  const cloud = btn.querySelector<HTMLElement>("#m-cloud")!;
  const fx = btn.querySelector<HTMLElement>("#m-fx")!;
  const bubble = btn.querySelector<HTMLElement>("#m-bubble")!;
  let input: MascotInput = { playing: false, weatherCode: null, temp: null, battery: null, online: true };
  let mood: Mood = "idle";
  let blink = false;
  let bubbleTimer = 0;
  let warnedBattery = false;
  let warnedNet = false;

  const draw = () => {
    cloud.innerHTML = svg(mood, blink);
    btn.dataset.mood = mood;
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
    fx.innerHTML = f === "rain" || f === "snow" ? "<i></i><i></i><i></i>" : f === "note" ? "♪" : f === "zzz" ? "z" : "";
  };

  const update = () => {
    const h = new Date().getHours();
    const night = h >= 23 || h < 6;
    const lowBat = !!input.battery && !input.battery.charging && input.battery.percent <= 20;
    mood = !input.online ? "sad" : lowBat ? "worried" : night && !input.playing ? "sleep" : input.playing ? "music" : "idle";
    const c = input.weatherCode ?? -1;
    const rain = (c >= 51 && c <= 67) || (c >= 80 && c <= 82) || c >= 95;
    const snow = (c >= 71 && c <= 77) || c === 85 || c === 86;
    setFx(mood === "sleep" ? "zzz" : rain ? "rain" : snow ? "snow" : mood === "music" ? "note" : "");
    draw();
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
  window.setInterval(() => { hello(); update(); }, 60_000);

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
  return (next: Partial<MascotInput>) => {
    input = { ...input, ...next };
    update();
  };
}
