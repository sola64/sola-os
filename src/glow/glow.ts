// Beat Glow (stage.rs) : une lueur sur le pourtour de l'écran, qui bat avec les basses de la musique,
// aux couleurs de la pochette. La fenêtre se cache dès que rien ne joue ou pendant un jeu en plein écran.
import "./glow.css";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, on, type MusicState } from "../core/api";
import { artColor } from "../core/artcolor";

const el = document.getElementById("glow")!;
const label = getCurrentWindow().label;
let playing = false;
let game = false;
let shown = false;
let level = 0;

function sync() {
  const want = playing && !game;
  if (want === shown) return;
  shown = want;
  void invoke("glow_visible", { on: want }).catch(() => {});
  void invoke("visualizer_set", { label, active: want }).catch(() => {});
  if (!want) el.style.setProperty("--k", "0");
}

void on<number[]>("sola://spectrum", (bands) => {
  if (!shown) return;
  // Basses (premières bandes) : c'est le « battement ».
  const bass = (bands[0] + bands[1] + bands[2] + bands[3]) / (4 * 255);
  level = bass > level ? bass : level * 0.86 + bass * 0.14;
  el.style.setProperty("--k", level.toFixed(3));
});
void on<MusicState>("sola://music", (m) => {
  playing = !!m.hasSession && m.playing;
  sync();
});
void on<boolean>("sola://game", (g) => {
  game = g;
  sync();
});
async function color(url: string | null) {
  const c = url ? await artColor(url) : null;
  document.documentElement.style.setProperty("--c", c ?? "var(--sola-accent, #0a84ff)");
}
void on<{ dataUrl: string | null }>("sola://music-art", (x) => void color(x.dataUrl));
void (async () => {
  const m = await api.musicState().catch(() => null);
  playing = !!m?.hasSession && !!m.playing;
  game = await invoke<boolean>("game_active").catch(() => false);
  await color(await api.musicArt().catch(() => null));
  sync();
})();
