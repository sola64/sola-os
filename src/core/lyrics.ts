// Paroles synchronisées (format LRC « [01:23.45] ligne ») : partagé par l'Island et le karaoké.
import { api, type MusicState } from "./api";

export interface LyricLine {
  t: number; // secondes
  text: string;
}

export interface LoadedLyrics {
  key: string;
  lines: LyricLine[]; // vide = pas de version synchronisée
  plain: string[];
  instrumental: boolean;
}

const STAMP = /\[(\d{1,3}):(\d{1,2}(?:[.:]\d{1,3})?)\]/g;

export function parseLrc(lrc: string): LyricLine[] {
  const out: LyricLine[] = [];
  for (const raw of lrc.replace(/\r/g, "").split("\n")) {
    const stamps = [...raw.matchAll(STAMP)];
    if (!stamps.length) continue;
    const text = raw.replace(STAMP, "").trim();
    for (const m of stamps) {
      out.push({ t: Number(m[1]) * 60 + Number(m[2].replace(":", ".")), text });
    }
  }
  return out.sort((a, b) => a.t - b.t);
}

/** Index de la ligne en cours (-1 avant la première). */
export function currentLine(lines: LyricLine[], sec: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].t <= sec + 0.15) {
      ans = mid;
      lo = mid + 1;
    } else hi = mid - 1;
  }
  return ans;
}

export function trackKey(m: MusicState | null) {
  return m?.hasSession && (m.title || m.artist) ? `${m.artist}\n${m.title}` : "";
}

/** Charge les paroles du morceau (null si introuvables / réseau indisponible). */
export async function loadLyrics(m: MusicState): Promise<LoadedLyrics | null> {
  const key = trackKey(m);
  if (!key) return null;
  try {
    const l = await api.lyricsFind(m.artist, m.title, m.duration);
    if (!l) return null;
    return {
      key,
      lines: parseLrc(l.synced).filter((x, i, a) => x.text || (a[i + 1] && a[i + 1].t - x.t > 4)),
      plain: l.plain ? l.plain.replace(/\r/g, "").split("\n") : [],
      instrumental: l.instrumental,
    };
  } catch {
    return null;
  }
}

/** Position actuelle (s), extrapolée quand ça joue. */
export function positionOf(m: MusicState | null) {
  if (!m) return 0;
  let p = m.position;
  if (m.playing && m.updatedAt > 0) p += (Date.now() - m.updatedAt) / 1000;
  return m.duration > 0 ? Math.min(p, m.duration) : p;
}
