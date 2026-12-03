// Bascule entre applis façon Mac : la logique (ordre, sélection) vit dans Rust ; ici, l'affichage.
import "../styles/base.css";
import "./switcher.css";
import { convertFileSrc } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { initTheme } from "../core/theme";
import { genericApp } from "../core/icons";

interface SwitchApp { name: string; icon: string | null; hwnd: string; count: number }
interface State { visible: boolean; apps: SwitchApp[]; index: number }

const panel = document.getElementById("panel")!;
const appsEl = document.getElementById("apps")!;
const nameEl = document.getElementById("name")!;
let sig = "";

function render(s: State) {
  if (!s.visible) {
    panel.hidden = true;
    sig = "";
    return;
  }
  // Reconstruire seulement si la liste change (sinon on déplace juste la sélection).
  const next = s.apps.map((a) => a.hwnd + a.icon + a.count).join("|");
  if (next !== sig) {
    sig = next;
    appsEl.replaceChildren(
      ...s.apps.map((a) => {
        const el = document.createElement("div");
        el.className = "app";
        if (a.icon) {
          const img = document.createElement("img");
          img.src = convertFileSrc(a.icon);
          img.alt = "";
          el.append(img);
        } else {
          const ph = document.createElement("div");
          ph.className = "ph gen";
          ph.innerHTML = genericApp();
          el.append(ph);
        }
        if (a.count > 1) {
          const n = document.createElement("span");
          n.className = "n";
          n.textContent = String(a.count);
          el.append(n);
        }
        return el;
      }),
    );
  }
  const items = [...appsEl.children] as HTMLElement[];
  items.forEach((el, i) => el.classList.toggle("sel", i === s.index));
  nameEl.textContent = s.apps[s.index]?.name ?? "";
  if (panel.hidden) {
    panel.hidden = false;
    panel.style.animation = "none";
    void panel.offsetWidth;
    panel.style.animation = "";
  }
  items[s.index]?.scrollIntoView({ inline: "center", block: "nearest" });
}

async function main() {
  await initTheme();
  await on<State>("switcher://state", render);
}

void main();
