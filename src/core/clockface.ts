// Styles d'horloge partagés par l'écran de verrouillage et le widget du bureau (Réglages › Écran verrouillé).
import "./clockface.css";

export type Face = "rounded" | "classic" | "light" | "serif" | "mono" | "tall" | "weekday";
export const FACES: [Face, string][] = [
  ["rounded", "Arrondie"],
  ["classic", "Classique"],
  ["light", "Fine"],
  ["serif", "Serif"],
  ["mono", "Mono"],
  ["tall", "Haute"],
  ["weekday", "Jour"],
];

const pad = (n: number) => String(n).padStart(2, "0");

/** Remplit `el` avec l'horloge au style `face` (heure, et date pour certains styles). */
export function renderFace(el: HTMLElement, face: Face, now = new Date(), withDate = true) {
  const hm = `${pad(now.getHours())}:${pad(now.getMinutes())}`;
  const day = now.toLocaleDateString("fr-FR", { weekday: "long" });
  const date = now.toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" });
  const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
  el.className = `cf cf-${face}`;
  if (face === "weekday") {
    el.innerHTML = `<div class="cf-day">${day.toUpperCase()}</div>${withDate ? `<div class="cf-date">${date.toUpperCase()}</div>` : ""}<div class="cf-small">· ${hm} ·</div>`;
    return;
  }
  const top = withDate ? `<div class="cf-date">${cap(now.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" }))}</div>` : "";
  el.innerHTML = `${top}<div class="cf-time">${hm}</div>`;
}
