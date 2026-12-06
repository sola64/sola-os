// Couleur dominante (vive) d'une pochette : accent de la musique (Island, album, lueur).

/** Couleur dominante (vive) de la pochette, pour l'accent de la musique. */
export function artColor(src: string): Promise<string | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const c = document.createElement("canvas");
        c.width = c.height = 24;
        const ctx = c.getContext("2d", { willReadFrequently: true })!;
        ctx.drawImage(img, 0, 0, 24, 24);
        const d = ctx.getImageData(0, 0, 24, 24).data;
        let r = 0, g = 0, b = 0, w = 0;
        for (let i = 0; i < d.length; i += 4) {
          const max = Math.max(d[i], d[i + 1], d[i + 2]);
          const min = Math.min(d[i], d[i + 1], d[i + 2]);
          const sat = max === 0 ? 0 : (max - min) / max;
          const weight = sat * sat * (max / 255) + 0.01; // privilégie les couleurs vives
          r += d[i] * weight; g += d[i + 1] * weight; b += d[i + 2] * weight; w += weight;
        }
        // Passage en HSL : pochette quasi grise → couleur du thème ; sinon teinte de la
        // pochette, avec une saturation et une luminosité garanties (lisible sur fond sombre).
        const [R, G, B] = [r / w / 255, g / w / 255, b / w / 255];
        const max = Math.max(R, G, B);
        const min = Math.min(R, G, B);
        const l = (max + min) / 2;
        const dlt = max - min;
        const s = dlt === 0 ? 0 : dlt / (1 - Math.abs(2 * l - 1));
        if (s < 0.12) return resolve(null);
        let hue = 0;
        if (dlt !== 0) {
          if (max === R) hue = ((G - B) / dlt) % 6;
          else if (max === G) hue = (B - R) / dlt + 2;
          else hue = (R - G) / dlt + 4;
        }
        hue = Math.round(((hue * 60) + 360) % 360);
        const sat = Math.round(Math.min(0.9, Math.max(0.55, s)) * 100);
        const lum = Math.round(Math.min(0.72, Math.max(0.58, l)) * 100);
        resolve(`hsl(${hue} ${sat}% ${lum}%)`);
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = src;
  });
}
