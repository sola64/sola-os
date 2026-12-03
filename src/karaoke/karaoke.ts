// Karaoké plein écran : paroles synchronisées, la ligne chantée se remplit au rythme du morceau
// (estimé entre le début de la ligne et celui de la suivante, comme dans NotchIsland).
import "../styles/base.css";
import "./karaoke.css";
import { api, EVENTS, on, type MusicState } from "../core/api";
import { initTheme } from "../core/theme";
import { icon } from "../core/icons";
import { currentLine, loadLyrics, positionOf, trackKey, type LoadedLyrics } from "../core/lyrics";

const $ = (id: string) => document.getElementById(id)!;
const linesEl = $("lines");
const emptyEl = $("empty");

let music: MusicState | null = null;
let lyrics: LoadedLyrics | null = null;
let key = "";
let current = -2;
let rows: HTMLElement[] = [];

const close = () => void api.karaokeToggle();
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") close();
});
document.addEventListener("click", close);
document.addEventListener("contextmenu", (e) => e.preventDefault());

function setArt(url: string | null) {
  $("backdrop").style.backgroundImage = url ? `url("${url}")` : "";
  const art = $("art");
  art.style.backgroundImage = url ? `url("${url}")` : "";
  // Pas de pochette : une note de musique plutôt qu'un carré vide.
  art.classList.toggle("no-art", !url);
  art.innerHTML = url
    ? ""
    : icon("note");
}

function renderMeta() {
  $("title").textContent = music?.title ?? "";
  $("artist").textContent = music?.artist ?? "";
}

async function refresh() {
  renderMeta();
  const k = trackKey(music);
  if (k === key) return;
  key = k;
  lyrics = null;
  current = -2;
  rows = [];
  linesEl.replaceChildren();
  emptyEl.textContent = k ? "Recherche des paroles…" : "Lance de la musique pour afficher les paroles";
  if (!k || !music) return;
  const l = await loadLyrics(music);
  if (key !== k) return;
  lyrics = l;
  if (!l) {
    emptyEl.textContent = "Paroles introuvables pour ce morceau";
    return;
  }
  if (l.instrumental) {
    emptyEl.textContent = "♪ Instrumental";
    return;
  }
  emptyEl.textContent = "";
  const texts = l.lines.length ? l.lines.map((x) => x.text) : l.plain;
  rows = texts.map((t) => {
    const d = document.createElement("div");
    d.className = `line${t ? "" : " gap"}`;
    d.textContent = t || "♪";
    return d;
  });
  linesEl.replaceChildren(...rows);
  if (!l.lines.length) {
    // Paroles non synchronisées : affichage simple, centré sur le début.
    rows.forEach((r) => r.classList.add("near"));
    linesEl.style.transform = `translateY(-20vh)`;
  }
}

function frame() {
  requestAnimationFrame(frame);
  if (!lyrics?.lines.length || !music) return;
  const pos = positionOf(music);
  const i = currentLine(lyrics.lines, pos);
  if (i !== current) {
    current = i;
    rows.forEach((r, k) => {
      r.classList.toggle("current", k === i);
      r.classList.toggle("past", k < i);
      r.classList.toggle("near", Math.abs(k - i) <= 2 && k !== i);
      if (k !== i) r.style.removeProperty("--fill");
    });
    const target = rows[Math.max(0, i)];
    if (target) linesEl.style.transform = `translateY(${-(target.offsetTop + target.offsetHeight / 2)}px)`;
  }
  if (i >= 0 && rows[i]) {
    const start = lyrics.lines[i].t;
    const next = lyrics.lines[i + 1]?.t ?? start + 4;
    // La ligne se remplit sur ~90 % de sa durée (on finit avant la suivante).
    const fill = Math.min(1, Math.max(0, (pos - start) / Math.max(0.5, (next - start) * 0.9)));
    rows[i].style.setProperty("--fill", `${(fill * 100).toFixed(1)}%`);
  }
}

async function main() {
  await initTheme();
  await on<MusicState>(EVENTS.music, (m) => {
    music = m;
    void refresh();
  });
  await on<{ dataUrl: string | null }>(EVENTS.musicArt, (a) => setArt(a.dataUrl));
  music = await api.musicState();
  setArt(await api.musicArt());
  await refresh();
  requestAnimationFrame(frame);
}

void main();
