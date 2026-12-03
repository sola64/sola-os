// Moteur d'activités de l'Island : file de priorités + historique.
//
// Une seule activité est visible à la fois : celle de plus haute priorité
// (à priorité égale, la plus récente). Quand elle expire, la suivante reprend sa place,
// et l'horloge revient quand il n'y a plus rien.

export type ActivityKind = "alert" | "volume" | "call" | "device" | "notification" | "live" | "timer" | "music";

export interface Activity {
  id: string;
  kind: ActivityKind;
  title: string;
  subtitle?: string;
  /** Indication affichée seulement en direct (ex. « Clique pour fermer »), pas dans l'historique. */
  hint?: string;
  icon?: string;
  /** Image (data URL) à la place de l'icône : pochette d'album. */
  image?: string | null;
  accent?: string | null;
  progress?: number | null;
  endsAt?: number | null;
  durationMs?: number | null;
  /** Début (ms) : durée écoulée affichée (appel). */
  startedAt?: number | null;
  /** Ce qu'un clic ouvre : « app:<id> » ou « exe:<nom> ». */
  target?: string | null;
}

export const PRIORITY: Record<ActivityKind, number> = {
  alert: 100,
  volume: 80,
  call: 75,
  device: 70,
  notification: 60,
  live: 50,
  timer: 40,
  music: 20,
};

/** Durée d'affichage par défaut (ms). 0 = jusqu'à la fin explicite (ou l'échéance). */
const DEFAULT_DURATION: Record<ActivityKind, number> = {
  alert: 9000,
  volume: 1600,
  call: 0,
  device: 4500,
  notification: 5000,
  live: 0,
  timer: 0,
  music: 0,
};

/** Activités qui s'affichent en bannière (deux lignes) et vont dans l'historique. */
export const isBanner = (k: ActivityKind) => k === "alert" || k === "notification" || k === "device";

export interface FeedEntry {
  activity: Activity;
  at: number;
}

interface Entry {
  activity: Activity;
  at: number;
  timer: number;
}

export class ActivityQueue {
  private entries = new Map<string, Entry>();
  readonly feed: FeedEntry[] = [];
  private listeners = new Set<() => void>();

  onChange(cb: () => void) {
    this.listeners.add(cb);
  }
  private emit() {
    this.listeners.forEach((l) => l());
  }

  push(a: Activity) {
    if (!(a.kind in PRIORITY)) return;
    const existing = this.entries.get(a.id);
    if (existing) clearTimeout(existing.timer);
    else if (isBanner(a.kind)) {
      this.feed.unshift({ activity: a, at: Date.now() });
      if (this.feed.length > 30) this.feed.length = 30;
    }

    const duration = a.durationMs ?? DEFAULT_DURATION[a.kind];
    const entry: Entry = {
      activity: a,
      // Une mise à jour (même id) garde sa place dans l'ordre d'arrivée.
      at: existing?.at ?? performance.now(),
      timer: duration > 0 ? window.setTimeout(() => this.end(a.id), duration) : 0,
    };
    this.entries.set(a.id, entry);
    this.emit();
  }

  end(id: string) {
    const e = this.entries.get(id);
    if (!e) return;
    clearTimeout(e.timer);
    this.entries.delete(id);
    this.emit();
  }

  clearFeed() {
    this.feed.length = 0;
    this.emit();
  }

  current(): Activity | null {
    let best: Entry | null = null;
    for (const e of this.entries.values()) {
      if (
        !best ||
        PRIORITY[e.activity.kind] > PRIORITY[best.activity.kind] ||
        (PRIORITY[e.activity.kind] === PRIORITY[best.activity.kind] && e.at > best.at)
      ) {
        best = e;
      }
    }
    return best?.activity ?? null;
  }

  all(): Activity[] {
    return [...this.entries.values()].map((e) => e.activity);
  }
}
