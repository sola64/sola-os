// Liquid Glass réutilisable (Island, Dock…), avec la bibliothèque liquidglass (src/vendor/liquidglass, MIT).
//
// liquidglass réfracte le contenu de sa « racine ». Ici, la racine contient :
//   1. un <canvas> invisible où l'on peint ce qu'il y a DERRIÈRE la fenêtre (capture Rust) ;
//   2. une « coque » de verre qui suit exactement la forme de l'élément à vitrer.
// L'élément (Island, barre du Dock) passe par-dessus, avec un fond teinté réglable.
// On ne vitre pas l'élément lui-même : la bibliothèque forcerait overflow: visible.
import { invoke } from "@tauri-apps/api/core";
import { LiquidGlass } from "../vendor/liquidglass/index.js";
import { WINDOW_LABEL } from "./api";

export interface GlassLook {
  blur: number; // 0..1
  refraction: number; // 0..1
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Setup {
  root: HTMLElement; // contient bg + shell
  bg: HTMLCanvasElement;
  shell: HTMLElement;
  host: HTMLElement; // reçoit la classe « glass »
  /** Zone de la fenêtre à capturer (px logiques) ; null = toute la fenêtre. */
  captureRect?: () => Rect | null;
  scale?: number; // résolution de capture (0.5 par défaut)
  extra?: Record<string, number | boolean>; // options liquidglass supplémentaires
  name: string; // pour le journal
}

export function createGlass(s: Setup) {
  const ctx = s.bg.getContext("2d")!;
  const scale = s.scale ?? 0.5;
  let instance: LiquidGlass | null = null;
  let enabled = false;
  let paused = false;
  let starting = false;
  let look: GlassLook = { blur: 0.25, refraction: 0.7 };
  let shape = { w: 0, h: 0, r: 0 };
  let lastConfig = "";
  let timer = 0;
  let frames = 0;
  let still = 0; // images consécutives sans changement derrière la fenêtre
  let lastRect = "";
  let configTimer = 0;
  let lastPush = 0;
  const log = (m: string) => void invoke("debug_log", { message: `glass ${s.name}: ${m}` });

  function pushConfig() {
    const c = JSON.stringify({
      cornerRadius: Math.max(0, shape.r),
      zRadius: Math.max(6, Math.min(shape.h / 2, 30)),
      blurAmount: look.blur,
      refraction: look.refraction,
      chromAberration: 0.04,
      edgeHighlight: 0.14,
      specular: 0.18,
      fresnel: 1,
      saturation: 0.12,
      shadowOpacity: 0,
      ...s.extra,
    });
    if (c !== lastConfig) {
      lastConfig = c;
      s.shell.dataset.config = c;
    }
  }

  async function loop(force = false) {
    clearTimeout(timer);
    if (!enabled) return;
    if (!paused && instance) {
      try {
        const rect = s.captureRect?.() ?? null;
        // La zone capturée a bougé (Dock qui s'élargit…) : on replace le canvas dessus.
        const key = rect ? `${rect.x},${rect.y},${rect.w},${rect.h}` : "";
        if (key !== lastRect) {
          lastRect = key;
          Object.assign(s.bg.style, rect
            ? { left: `${rect.x}px`, top: `${rect.y}px`, width: `${rect.w}px`, height: `${rect.h}px`, inset: "auto" }
            : { inset: "0", width: "100%", height: "100%" });
          force = true;
        }
        const buf = await invoke<ArrayBuffer>("glass_frame", { label: WINDOW_LABEL, scale, force, rect });
        if (buf && buf.byteLength > 8) {
          const dv = new DataView(buf);
          const w = dv.getUint32(0, true);
          const h = dv.getUint32(4, true);
          if (s.bg.width !== w || s.bg.height !== h) {
            s.bg.width = w;
            s.bg.height = h;
          }
          ctx.putImageData(new ImageData(new Uint8ClampedArray(buf, 8, w * h * 4), w, h), 0, 0);
          instance.markChanged(s.bg);
          still = 0;
          if (++frames === 1) log(`première image (${w}×${h})`);
        } else still++;
      } catch {
        /* fenêtre en cours de fermeture */
      }
    }
    // Rien ne bouge derrière depuis ~1 s : on capture moins souvent (≈ 8 fois / s) ; dès qu'un
    // changement arrive, retour à 30 images / s. Économise le processeur quand l'écran est immobile.
    timer = window.setTimeout(() => void loop(), paused ? 400 : still > 30 ? 120 : 33);
  }

  async function start() {
    if (instance || starting) return;
    starting = true;
    try {
      await invoke("glass_exclude", { label: WINDOW_LABEL, on: true });
      s.root.hidden = false;
      s.host.classList.add("glass");
      pushConfig();
      instance = await LiquidGlass.init({ root: s.root, glassElements: [s.shell] });
      log("démarré");
      void loop(true);
    } catch (e) {
      log(`ÉCHEC : ${String(e)}`);
      stop();
    } finally {
      starting = false;
    }
  }

  function stop() {
    clearTimeout(timer);
    instance?.destroy();
    instance = null;
    s.root.hidden = true;
    s.host.classList.remove("glass");
    void invoke("glass_exclude", { label: WINDOW_LABEL, on: false });
  }

  return {
    /** Forme de l'élément vitré, à chaque image d'animation. */
    sync(w: number, h: number, r: number, opacity = 1) {
      if (!enabled) return;
      s.shell.style.width = `${w}px`;
      s.shell.style.height = `${h}px`;
      s.shell.style.opacity = String(opacity);
      // Découpe exacte à chaque image : pendant une animation, l'arrondi du verre (envoyé moins souvent)
      // ne doit jamais dépasser de l'élément, sinon les coins « clignotent ».
      s.shell.style.clipPath = `inset(0 round ${Math.max(0, r)}px)`;
      instance?.wake();
      if (Math.abs(r - shape.r) > 0.5 || Math.abs(h - shape.h) > 2) {
        shape = { w, h, r };
        // Pendant une animation, la forme change à chaque image : renvoyer la config à liquidglass
        // 60×/s relance une partie de son rendu → scintillement. On limite à ~8×/s, et on envoie
        // toujours la forme finale quand l'animation s'arrête.
        const now = performance.now();
        clearTimeout(configTimer);
        if (now - lastPush > 120) {
          lastPush = now;
          pushConfig();
        } else {
          configTimer = window.setTimeout(() => {
            lastPush = performance.now();
            pushConfig();
          }, 120);
        }
      } else shape.w = w;
    },
    set(on: boolean, l?: Partial<GlassLook>) {
      look = { ...look, ...l };
      if (on !== enabled) {
        enabled = on;
        if (on) void start();
        else stop();
      } else if (enabled) pushConfig();
    },
    pause(p: boolean) {
      if (p === paused) return;
      paused = p;
      if (!p) {
        still = 0;
        void loop(true);
      }
    },
  };
}
