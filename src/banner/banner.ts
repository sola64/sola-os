// Bannières de notification façon macOS, en haut à droite (banner.rs).
import "../styles/base.css";
import "./banner.css";
import { invoke } from "@tauri-apps/api/core";
import { on } from "../core/api";
import { initTheme, motionReduced } from "../core/theme";
import { icon } from "../core/icons";

interface Banner { id: string; app: string; title: string; body: string; image: string | null; target: string | null }

void initTheme();
const stack = document.getElementById("stack")!;
const MAX = 3;
const LIFE = 6000;

let lastH = -1;
function relayout() {
  // Hauteur réelle de la pile (+ marge des ombres) : la fenêtre se cale dessus, ou se cache si vide.
  const h = stack.children.length ? Math.ceil(stack.getBoundingClientRect().height) + 24 : 0;
  if (h !== lastH) {
    lastH = h;
    void invoke("banner_layout", { height: h }).catch(() => {});
  }
}
new ResizeObserver(relayout).observe(stack);

function dismiss(card: HTMLElement, dir: "right" | "up" = "right") {
  if (card.classList.contains("out")) return;
  card.classList.add("out", dir);
  const done = () => {
    card.remove();
    relayout();
  };
  if (motionReduced()) return done();
  card.addEventListener("animationend", done, { once: true });
  window.setTimeout(done, 600);
}

function add(b: Banner) {
  // Même notification remise à jour : on remplace la carte.
  stack.querySelector<HTMLElement>(`[data-id="${CSS.escape(b.id)}"]`)?.remove();
  const card = document.createElement("div");
  card.className = "card";
  card.dataset.id = b.id;
  card.dataset.born = String(Date.now());
  const pic = document.createElement("div");
  pic.className = "pic";
  if (b.image) pic.style.backgroundImage = `url("${b.image}")`;
  else pic.innerHTML = icon("bell");
  const head = document.createElement("div");
  head.className = "head";
  const appName = document.createElement("span");
  appName.className = "app";
  appName.textContent = b.app;
  const when = document.createElement("span");
  when.className = "when";
  when.textContent = "maintenant";
  head.append(appName, when);
  const title = document.createElement("div");
  title.className = "title";
  title.textContent = b.title;
  const text = document.createElement("div");
  text.className = "text";
  text.append(head, title);
  if (b.body) {
    const body = document.createElement("div");
    body.className = "body";
    body.textContent = b.body;
    text.append(body);
  }
  const x = document.createElement("button");
  x.className = "x";
  x.setAttribute("aria-label", "Effacer");
  x.innerHTML = '<svg viewBox="0 0 10 10"><path d="M2.5 2.5l5 5M7.5 2.5l-5 5"/></svg>';
  card.append(pic, text, x);
  stack.prepend(card);
  while (stack.children.length > MAX) dismiss(stack.lastElementChild as HTMLElement, "up");

  // Part seule après quelques secondes, mais jamais pendant le survol.
  let left = LIFE;
  let since = performance.now();
  let timer = window.setTimeout(() => dismiss(card), left);
  card.addEventListener("mouseenter", () => {
    clearTimeout(timer);
    left -= performance.now() - since;
  });
  card.addEventListener("mouseleave", () => {
    since = performance.now();
    timer = window.setTimeout(() => dismiss(card), Math.max(1500, left));
  });

  // Glisser vers la droite : efface. Simple clic : ouvre l'appli.
  let startX = 0;
  let dx = 0;
  let dragging = false;
  card.addEventListener("pointerdown", (e) => {
    if ((e.target as Element).closest(".x")) return;
    startX = e.clientX;
    dx = 0;
    dragging = true;
    card.setPointerCapture(e.pointerId);
    card.classList.add("drag");
  });
  card.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    dx = Math.max(-20, e.clientX - startX);
    card.style.transform = `translateX(${dx}px)`;
    card.style.opacity = String(1 - Math.max(0, dx) / 300);
  });
  const end = () => {
    if (!dragging) return;
    dragging = false;
    card.classList.remove("drag");
    if (dx > 90) {
      card.style.transform = "";
      card.style.opacity = "";
      dismiss(card);
    } else {
      card.style.transform = "";
      card.style.opacity = "";
      if (Math.abs(dx) < 5) {
        if (b.target) void invoke("activity_open", { target: b.target }).catch(() => {});
        dismiss(card, "up");
      }
    }
  };
  card.addEventListener("pointerup", end);
  card.addEventListener("pointercancel", end);
  x.addEventListener("click", () => dismiss(card));
  relayout();
}

// Filet de sécurité : une carte oubliée (survol jamais terminé, minuterie perdue) part quand même.
window.setInterval(() => {
  for (const c of stack.querySelectorAll<HTMLElement>(".card:not(.out)")) {
    if (Date.now() - Number(c.dataset.born) > LIFE + 6000 && !c.matches(":hover")) dismiss(c);
  }
}, 2000);
// Fenêtre cachée par Sola (filet de sécurité côté Rust) : on repart d'une pile vide.
void on("banner://clear", () => {
  stack.replaceChildren();
  lastH = 0;
});

document.addEventListener("contextmenu", (e) => e.preventDefault());
void on<Banner>("banner://push", add);
// Première bannière : envoyée avant que la page soit prête, elle est en attente.
void invoke<Banner[]>("banner_pending").then((list) => list.forEach(add)).catch(() => {});
