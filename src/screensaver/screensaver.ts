// Économiseur d'écran façon macOS : l'heure en grand sur le fond d'écran flouté, et le morceau en cours.
// Affiché et fermé par Sola OS (screensaver.rs) : la page ne fait que le fondu d'entrée et de sortie.
import "../styles/base.css";
import "./screensaver.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { api, EVENTS, on, type MusicState } from "../core/api";
import { icon } from "../core/icons";

const $ = (id: string) => document.getElementById(id)!;
const root = document.documentElement;

const dateFmt = new Intl.DateTimeFormat("fr-FR", { weekday: "long", day: "numeric", month: "long" });
function tick() {
  const d = new Date();
  $("time").textContent = `${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`;
  const s = dateFmt.format(d);
  $("date").textContent = s.charAt(0).toUpperCase() + s.slice(1);
}

function renderMusic(m: MusicState | null) {
  const show = !!m?.hasSession && !!(m.title || m.artist);
  $("np").hidden = !show;
  if (!show || !m) return;
  $("np-title").textContent = m.title || m.appName;
  $("np-artist").textContent = m.artist;
  $("np").classList.toggle("playing", m.playing);
}

function renderArt(url: string | null) {
  const el = $("art");
  el.style.backgroundImage = url ? `url("${url}")` : "";
  el.classList.toggle("no-art", !url);
  el.innerHTML = url ? "" : icon("note");
}

async function main() {
  tick();
  // Cale la mise à jour sur le changement de minute.
  setTimeout(() => {
    tick();
    setInterval(tick, 60_000);
  }, 60_000 - (Date.now() % 60_000) + 50);

  const p = await invoke<string | null>("wallpaper_path").catch(() => null);
  if (p) {
    const url = convertFileSrc(p);
    await new Promise<void>((done) => {
      const img = new Image();
      img.onload = img.onerror = () => done();
      img.src = url;
    });
    $("bg").style.backgroundImage = `url("${url}")`;
  } else root.classList.add("nowp");

  renderMusic(await api.musicState().catch(() => null));
  renderArt(await api.musicArt().catch(() => null));
  await on<MusicState>(EVENTS.music, renderMusic);
  await on<{ dataUrl: string | null }>(EVENTS.musicArt, (a) => renderArt(a.dataUrl));
  await on("screensaver://hide", () => root.classList.remove("on"));

  requestAnimationFrame(() => requestAnimationFrame(() => root.classList.add("on")));
}

void main();
