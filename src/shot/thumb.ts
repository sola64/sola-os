// Vignette de la dernière capture (en bas à droite, comme sur Mac) : clic = ouvrir,
// glisser = déposer le fichier dans une appli ; disparaît seule après 5 s (pas pendant le survol).
import "../styles/base.css";
import { invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { initTheme } from "../core/theme";

const style = document.createElement("style");
style.textContent = `
html, body { margin: 0; height: 100%; background: transparent; overflow: hidden; user-select: none; }
.thumb {
  position: absolute; right: 8px; bottom: 8px; width: 220px; height: 150px;
  display: grid; place-items: center; border-radius: 10px; overflow: hidden;
  background: rgba(30, 30, 34, 0.9);
  box-shadow: inset 0 0 0 0.5px rgba(255,255,255,0.25), 0 12px 30px -8px rgba(0,0,0,0.6);
  transform: translateX(260px); transition: transform calc(320ms / var(--sola-speed)) var(--sola-ease-out);
}
.thumb.in { transform: none; }
.thumb img { max-width: 100%; max-height: 100%; display: block; -webkit-user-drag: none; }
`;
document.head.append(style);

const thumb = document.getElementById("thumb")!;
const img = document.getElementById("img") as HTMLImageElement;
let path = "";
let timer = 0;
let down: { x: number; y: number } | null = null;

const away = () => {
  thumb.classList.remove("in");
  window.setTimeout(() => void invoke("shot_hide_thumb"), 330);
};
const arm = () => {
  clearTimeout(timer);
  timer = window.setTimeout(away, 5000);
};

thumb.addEventListener("mouseenter", () => clearTimeout(timer));
thumb.addEventListener("mouseleave", arm);
thumb.addEventListener("mousedown", (e) => {
  if (e.button === 0) down = { x: e.clientX, y: e.clientY };
});
thumb.addEventListener("mousemove", (e) => {
  if (down && Math.hypot(e.clientX - down.x, e.clientY - down.y) > 6) {
    down = null;
    void invoke("shot_drag", { path }).then(away);
  }
});
thumb.addEventListener("mouseup", () => {
  if (!down) return;
  down = null;
  thumb.classList.remove("in");
  void invoke("shot_open", { path });
});
document.addEventListener("contextmenu", (e) => e.preventDefault());

async function main() {
  await initTheme();
  const show = (t: { path: string; image: string }) => {
    path = t.path;
    img.src = t.image;
    thumb.classList.remove("in");
    requestAnimationFrame(() => requestAnimationFrame(() => thumb.classList.add("in")));
    arm();
  };
  await on<{ path: string; image: string }>("shot://thumb", show);
  // Première capture : la page vient d'être créée et a pu manquer la vignette.
  const t = await invoke<{ path: string; image: string } | null>("shot_thumb_pending").catch(() => null);
  if (t) show(t);
}

void main();
