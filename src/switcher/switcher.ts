// Bascule entre applis façon Mac : la logique (ordre, sélection) vit dans Rust ; ici, l'affichage.
import "../styles/base.css";
import "./switcher.css";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { initTheme } from "../core/theme";
import { genericApp } from "../core/icons";

interface SwitchApp { name: string; icon: string | null; hwnd: string; count: number }
interface State { visible: boolean; apps: SwitchApp[]; index: number }

const panel = document.getElementById("panel")!;
const appsEl = document.getElementById("apps")!;
const nameEl = document.getElementById("name")!;
const preview = document.getElementById("preview")!;
let current = 0;
document.getElementById("preview-x")!.addEventListener("click", () => void invoke("switcher_close", { index: current }));
let sig = "";
let shownHwnd = "";

/** Aperçu en direct (dessiné par Windows) de la fenêtre sélectionnée, au-dessus des icônes. */
function showPreview(hwnd: string | null) {
  if (!hwnd) {
    preview.hidden = true;
    if (shownHwnd) void invoke("switcher_preview", { slots: [] });
    shownHwnd = "";
    return;
  }
  preview.hidden = false;
  if (hwnd === shownHwnd) return;
  shownHwnd = hwnd;
  const r = preview.getBoundingClientRect();
  const pad = 18; // marge : la croix ✕ du coin reste hors de l’aperçu (que Windows dessine par-dessus)
  void invoke("switcher_preview", { slots: [{ hwnd, x: r.left + pad, y: r.top + pad, w: r.width - 2 * pad, h: r.height - 2 * pad }] });
}

function render(s: State) {
  if (!s.visible) {
    panel.hidden = true;
    showPreview(null);
    sig = "";
    return;
  }
  // Reconstruire seulement si la liste change (sinon on déplace juste la sélection).
  const next = s.apps.map((a) => a.hwnd + a.icon + a.count).join("|");
  if (next !== sig) {
    sig = next;
    appsEl.replaceChildren(
      ...s.apps.map((a, i) => {
        const el = document.createElement("div");
        el.className = "app";
        el.title = a.name;
        el.addEventListener("click", () => void invoke("switcher_pick", { index: i }));
        // Croix ✕ au survol : fermer la fenêtre (comme l'Alt+Tab de Windows).
        const x = document.createElement("button");
        x.className = "x";
        x.title = "Fermer la fenêtre";
        x.textContent = "✕";
        x.addEventListener("click", (e) => {
          e.stopPropagation();
          void invoke("switcher_close", { index: i });
        });
        el.append(x);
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
  current = s.index;
  if (panel.hidden) {
    panel.hidden = false;
    panel.style.animation = "none";
    void panel.offsetWidth;
    panel.style.animation = "";
  }
  items[s.index]?.scrollIntoView({ inline: "center", block: "nearest" });
  showPreview(s.apps[s.index]?.hwnd ?? null);
}

async function main() {
  await initTheme();
  await on<State>("switcher://state", render);
}

void main();
