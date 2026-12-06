// Écran de verrouillage Sola (lockscreen.rs) : un rideau façon macOS. Le glisser vers le haut passe la
// main au vrai verrouillage de Windows (PIN, Windows Hello) : Sola OS ne voit jamais de mot de passe.
import "../styles/base.css";
import "./lock.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { api, on, type MusicState } from "../core/api";
import { initTheme } from "../core/theme";
import { renderFace, type Face } from "../core/clockface";

interface Stage { lockClock: Face; lockGlass: "liquid" | "frosted" | "dark"; lockOpacity: number; lockSize: number }
let stage: Stage = { lockClock: "rounded", lockGlass: "liquid", lockOpacity: 1, lockSize: 1 };
let music: MusicState | null = null;

void initTheme();
const $ = (id: string) => document.getElementById(id)!;
const screen = $("screen");
let primary = true;
let leaving = false;

function tick() {
  renderFace($("clock"), stage.lockClock);
  progress();
}

// Réglages : style d'horloge, verre, opacité et taille du lecteur (Réglages › Écran verrouillé).
function applyStage(s: Stage) {
  stage = s;
  const np = $("np");
  np.dataset.glass = s.lockGlass;
  np.style.setProperty("--np-op", String(s.lockOpacity));
  np.style.setProperty("--np-k", String(s.lockSize));
  tick();
}
void invoke<Stage>("stage_get").then(applyStage).catch(() => {});
void on<Stage>("sola://stage", applyStage);

const fmt = (t: number) => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, "0")}`;
function progress() {
  if (!music?.hasSession || !(music.duration > 0)) {
    $("np").classList.add("no-prog");
    return;
  }
  $("np").classList.remove("no-prog");
  let p = music.position;
  if (music.playing && music.updatedAt > 0) p += (Date.now() - music.updatedAt) / 1000;
  p = Math.min(p, music.duration);
  $("np-el").textContent = fmt(p);
  $("np-tot").textContent = fmt(music.duration);
  $("np-fill").style.transform = `scaleX(${p / music.duration})`;
}
tick();
setInterval(tick, 1000);

async function wallpaper() {
  const p = await invoke<string | null>("wallpaper_path").catch(() => null);
  if (p) $("bg").style.backgroundImage = `url("${convertFileSrc(p)}")`;
}

async function user() {
  const info = await invoke<{ user: string }>("pc_info").catch(() => null);
  const name = info?.user || "Utilisateur";
  $("user").textContent = name;
  $("avatar").textContent = name.slice(0, 1).toUpperCase();
}

// Musique en cours (écran principal) : comme le widget de l'écran verrouillé du Mac.
async function showMusic(m?: MusicState) {
  music = m ?? (await api.musicState().catch(() => null));
  const np = $("np");
  np.hidden = !primary || !music?.hasSession || !music.title;
  if (np.hidden || !music) return;
  $("np-title").textContent = music.title;
  $("np-artist").textContent = music.artist;
  $("np-icon").setAttribute("d", music.playing ? "M5.5 4h3v12h-3zM11.5 4h3v12h-3z" : "M6 4l10 6-10 6z");
  const art = await api.musicArt().catch(() => null);
  $("art").style.backgroundImage = art ? `url("${art}")` : "";
  progress();
}
$("np-play").addEventListener("click", () => void api.musicControl("toggle"));
$("np-prev").addEventListener("click", () => void api.musicControl("prev"));
$("np-next").addEventListener("click", () => void api.musicControl("next"));
void on<MusicState>("sola://music", (m) => void showMusic(m));

function leave() {
  if (leaving) return;
  leaving = true;
  screen.classList.add("leave");
  document.body.classList.add("leaving");
  window.setTimeout(() => void invoke("lock_unlock"), 280);
}

// Glisser vers le haut (souris ou tactile), ou n'importe quelle touche.
let startY = 0;
let dy = 0;
let dragging = false;
document.addEventListener("pointerdown", (e) => {
  if ((e.target as Element).closest(".np")) return;
  dragging = true;
  startY = e.clientY;
  dy = 0;
  screen.classList.add("drag");
});
document.addEventListener("pointermove", (e) => {
  if (!dragging) return;
  dy = Math.min(0, e.clientY - startY);
  screen.style.transform = `translateY(${dy * 0.6}px)`;
  screen.style.opacity = String(1 + dy / 600);
});
document.addEventListener("pointerup", () => {
  if (!dragging) return;
  dragging = false;
  screen.classList.remove("drag");
  if (dy < -110 || Math.abs(dy) < 4) {
    screen.style.transform = "";
    screen.style.opacity = "";
    leave();
  } else {
    screen.style.transform = "";
    screen.style.opacity = "";
  }
});
document.addEventListener("keydown", (e) => {
  e.preventDefault();
  leave();
});
document.addEventListener("contextmenu", (e) => e.preventDefault());

void on<boolean>("lock://show", (isPrimary) => {
  primary = isPrimary;
  leaving = false;
  screen.classList.remove("leave");
  document.body.classList.remove("leaving");
  document.body.classList.toggle("secondary", !primary);
  screen.classList.remove("in");
  void screen.offsetWidth;
  screen.classList.add("in");
  void wallpaper();
  void showMusic();
  tick();
});
void wallpaper();
void user();
void showMusic();
