// Menu « Déplacer et redimensionner » : affiché par Sola OS (snap.rs) sur le bouton agrandir.
import "../styles/base.css";
import "./snap.css";
import { invoke } from "@tauri-apps/api/core";
import { initTheme } from "../core/theme";

document.querySelectorAll<HTMLButtonElement>("[data-a]").forEach((b) =>
  b.addEventListener("click", () => void invoke("snap_apply", { action: b.dataset.a })),
);
document.addEventListener("contextmenu", (e) => e.preventDefault());

void initTheme();
