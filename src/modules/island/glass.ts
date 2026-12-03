// Liquid Glass de l'Island : branchement de la mécanique commune (core/glass.ts).
import { createGlass } from "../../core/glass";

export interface GlassOptions {
  glass: boolean;
  captureVisible: boolean;
  glassBlur: number;
  glassRefraction: number;
}

const g = createGlass({
  name: "island",
  root: document.getElementById("glass-root")!,
  bg: document.getElementById("glass-bg") as HTMLCanvasElement,
  shell: document.getElementById("glass-shell")!,
  host: document.getElementById("island")!,
});

/** Appelé à chaque image des ressorts de l'Island. */
export function syncGlass(w: number, h: number, r: number, opacity: number) {
  g.sync(w, h, r, opacity);
}

export function applyGlassOptions(o: Partial<GlassOptions>) {
  // Visible en capture / stream : pas de verre (il exige d'exclure la fenêtre des captures).
  g.set(!!o.glass && !o.captureVisible, { blur: o.glassBlur, refraction: o.glassRefraction });
}

/** Island effacée (plein écran) : plus besoin de capturer. */
export function pauseGlass(p: boolean) {
  g.pause(p);
}
