// Aperçu rapide façon macOS (services/quicklook.rs) : Espace ou Échap pour fermer.
import "../styles/base.css";
import "./quicklook.css";
import { invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { initTheme } from "../core/theme";

interface Preview {
  path: string; name: string; folder: boolean; size: number; modified: number; ext: string;
  image: string | null; text: string | null; items: number | null;
}

void initTheme();
const $ = (id: string) => document.getElementById(id)!;
let cur: Preview | null = null;

const size = (b: number) =>
  b >= 1e9 ? `${(b / 1e9).toFixed(1).replace(".", ",")} Go` : b >= 1e6 ? `${(b / 1e6).toFixed(1).replace(".", ",")} Mo` : b >= 1e3 ? `${Math.round(b / 1e3)} Ko` : `${b} octets`;

function show(p: Preview) {
  cur = p;
  $("name").textContent = p.name;
  const view = $("view");
  view.replaceChildren();
  view.className = "";
  if (p.text !== null) {
    view.className = "text";
    const pre = document.createElement("pre");
    pre.textContent = p.text;
    view.append(pre);
  } else if (p.image) {
    view.className = p.folder ? "icon" : "image";
    const img = document.createElement("img");
    img.src = p.image;
    img.draggable = false;
    view.append(img);
  } else {
    view.className = "icon empty";
    view.textContent = "Pas d'aperçu pour ce fichier";
  }
  const date = p.modified ? new Date(p.modified).toLocaleString("fr-FR", { dateStyle: "long", timeStyle: "short" }) : "";
  $("meta").textContent = [p.folder ? `Dossier${p.items !== null ? ` · ${p.items} élément${p.items > 1 ? "s" : ""}` : ""}` : `${p.ext.toUpperCase() || "Fichier"} · ${size(p.size)}`, date && `Modifié le ${date}`].filter(Boolean).join("  ·  ");
  const ql = $("ql");
  ql.classList.remove("in");
  void ql.offsetWidth;
  ql.classList.add("in");
}

const close = () => void invoke("quicklook_hide");
$("close").addEventListener("click", close);
$("open").addEventListener("click", () => {
  if (cur) void invoke("launcher_open", { target: cur.path }).catch(() => {});
  close();
});
document.addEventListener("keydown", (e) => {
  if (e.key === " " || e.key === "Escape") {
    e.preventDefault();
    close();
  } else if (e.key === "Enter" && cur) {
    void invoke("launcher_open", { target: cur.path }).catch(() => {});
    close();
  }
});
document.addEventListener("contextmenu", (e) => e.preventDefault());
void on<Preview>("quicklook://show", show);
void invoke<Preview | null>("quicklook_pending").then((p) => p && show(p)).catch(() => {});
