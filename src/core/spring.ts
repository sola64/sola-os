// Physique de ressort (spring) façon iOS, pilotée par requestAnimationFrame.
// La boucle ne tourne QUE pendant une animation : 0 % CPU au repos.

export interface SpringConfig {
  stiffness: number; // raideur (plus haut = plus rapide)
  damping: number; // amortissement (plus bas = plus de rebond)
  mass?: number;
}

const STEP = 1 / 240; // intégration à pas fixe : stable même si une frame saute
const REST_VELOCITY = 0.02;
const REST_DELTA = 0.005;

export class Spring {
  value: number;
  target: number;
  velocity = 0;
  config: SpringConfig;

  constructor(value: number, config: SpringConfig) {
    this.value = value;
    this.target = value;
    this.config = config;
  }

  get settled() {
    return (
      Math.abs(this.velocity) < REST_VELOCITY && Math.abs(this.target - this.value) < REST_DELTA
    );
  }

  step(dt: number) {
    const { stiffness, damping, mass = 1 } = this.config;
    let remaining = dt;
    while (remaining > 0) {
      const h = Math.min(STEP, remaining);
      const force = -stiffness * (this.value - this.target) - damping * this.velocity;
      this.velocity += (force / mass) * h; // Euler semi-implicite
      this.value += this.velocity * h;
      remaining -= h;
    }
    if (this.settled) {
      this.value = this.target;
      this.velocity = 0;
    }
  }
}

/** Groupe de ressorts animés ensemble, avec un callback de rendu par frame. */
export class Animator<K extends string> {
  readonly springs: Record<K, Spring>;
  private raf = 0;
  private last = 0;
  private render: (v: Record<K, number>) => void;

  constructor(
    initial: Record<K, number>,
    config: SpringConfig,
    render: (v: Record<K, number>) => void,
  ) {
    this.render = render;
    this.springs = {} as Record<K, Spring>;
    for (const k in initial) this.springs[k] = new Spring(initial[k], { ...config });
    this.render(this.values());
  }

  values(): Record<K, number> {
    const out = {} as Record<K, number>;
    for (const k in this.springs) out[k] = this.springs[k].value;
    return out;
  }

  /** Change la raideur/l'amortissement (ex. : vitesse du thème). */
  configure(config: SpringConfig, overrides: Partial<Record<K, Partial<SpringConfig>>> = {}) {
    for (const k in this.springs) this.springs[k].config = { ...config, ...overrides[k] };
  }

  to(targets: Partial<Record<K, number>>) {
    for (const k in targets) this.springs[k].target = targets[k] as number;
    this.kick();
  }

  /** Donne une impulsion (vitesse) aux ressorts : rebond « regarde-moi ». */
  nudge(velocities: Partial<Record<K, number>>) {
    for (const k in velocities) this.springs[k].velocity += velocities[k] as number;
    this.kick();
  }

  jump(values: Partial<Record<K, number>>) {
    for (const k in values) {
      const s = this.springs[k];
      s.value = s.target = values[k] as number;
      s.velocity = 0;
    }
    this.render(this.values());
  }

  private kick() {
    if (this.raf) return;
    this.last = performance.now();
    const tick = (now: number) => {
      const dt = Math.min(0.064, (now - this.last) / 1000);
      this.last = now;
      let moving = false;
      for (const k in this.springs) {
        const s = this.springs[k];
        if (!s.settled) {
          s.step(dt);
          moving = true;
        }
      }
      this.render(this.values());
      this.raf = moving ? requestAnimationFrame(tick) : 0;
    };
    this.raf = requestAnimationFrame(tick);
  }
}

/** Convertit la vitesse du thème en paramètres de ressort (temps mis à l'échelle). */
export function themedSpring(
  base: { stiffness: number; damping: number },
  speed: number,
  stiffnessMul = 1,
  dampingMul = 1,
): SpringConfig {
  return {
    stiffness: base.stiffness * stiffnessMul * speed * speed,
    damping: base.damping * dampingMul * speed,
  };
}
