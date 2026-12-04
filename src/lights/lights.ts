// Boutons façon Mac posés sur ceux de la fenêtre active (lights.rs) : couleur de la barre de titre en
// fond, trois pastilles, symboles au survol. Le clic est exécuté par Sola OS sur la vraie fenêtre.
import "./lights.css";
import { invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";

interface Show { bg: string; maximized: boolean }

document.querySelectorAll<HTMLButtonElement>(".l").forEach((b) =>
  b.addEventListener("click", () => void invoke("lights_action", { kind: b.dataset.a })),
);
document.addEventListener("contextmenu", (e) => e.preventDefault());

const apply = (s: Show) => {
  document.body.style.background = s.bg;
  document.body.classList.toggle("maxed", s.maximized);
};
void on<Show>("lights://show", apply);
// Au chargement : la couleur a pu être envoyée avant que la page soit prête.
void invoke<Show | null>("lights_state").then((s) => s && apply(s)).catch(() => {});
