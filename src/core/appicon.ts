// Icônes d'applis harmonisées (carré arrondi, comme sur Mac) : version préparée par Sola OS (iconshape.rs).
import { convertFileSrc, invoke } from "@tauri-apps/api/core";


const shapedCache = new Map<string, string>();

/** Affiche l'icône `path` dans `img` (src) ou `el` (fond), en version harmonisée si le réglage est actif. */
export function setAppIcon(el: HTMLElement, path: string, asBackground = false) {
  const show = (p: string) => {
    const url = convertFileSrc(p);
    if (asBackground) el.style.backgroundImage = `url("${url}")`;
    else (el as HTMLImageElement).src = url;
  };
  const known = shapedCache.get(path);
  if (known) return show(known);
  show(path);
  void invoke<string>("icon_present", { path })
    .then((p) => {
      if (!p) return;
      shapedCache.set(path, p);
      if (p !== path) show(p);
    })
    .catch(() => {});
}

/** À appeler quand le réglage change : les icônes seront redemandées. */
export function resetAppIcons() {
  shapedCache.clear();
}
