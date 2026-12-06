// Album sur le bureau (stage.rs) : la pochette du morceau en grand, posée sur le fond d'écran,
// derrière les fenêtres. Rien ne s'affiche tant qu'aucune musique ne joue.
import "../styles/base.css";
import "./album.css";
import { api, on, type MusicState } from "../core/api";
import { initTheme } from "../core/theme";
import { artColor } from "../core/artcolor";

void initTheme();
const $ = (id: string) => document.getElementById(id)!;
let music: MusicState | null = null;
let art: string | null = null;

async function setArt(url: string | null) {
  art = url;
  $("cover").style.backgroundImage = url ? `url("${url}")` : "";
  $("halo").style.backgroundImage = url ? `url("${url}")` : "";
  const c = url ? await artColor(url) : null;
  document.documentElement.style.setProperty("--acc", c ?? "rgba(255,255,255,0.5)");
  render();
}

function render() {
  const on = !!music?.hasSession && !!music.playing && !!art;
  $("album").classList.toggle("on", on);
  if (music) {
    $("title").textContent = music.title;
    $("artist").textContent = music.artist;
  }
}

void on<MusicState>("sola://music", (m) => {
  music = m;
  render();
});
void on<{ dataUrl: string | null }>("sola://music-art", (x) => void setArt(x.dataUrl));
void (async () => {
  music = await api.musicState().catch(() => null);
  await setArt(await api.musicArt().catch(() => null));
})();
