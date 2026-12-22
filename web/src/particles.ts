// Tiny CPU particle pool for block-break debris, puffs, embers, splashes and
// landing dust. Fixed-size typed arrays, swap-remove compaction, zero allocs
// after construction. Rendering is a single GL POINTS draw in the renderer.

export interface BurstOptions {
  count: number;
  speed: number;
  life: number;
  size: number;
  gravity: number;
  up?: number;
}

const MAX = 2048;

export class Particles {
  readonly positions = new Float32Array(MAX * 3);
  readonly colors = new Float32Array(MAX * 4);
  readonly sizes = new Float32Array(MAX);
  count = 0;

  private vel = new Float32Array(MAX * 3);
  private life = new Float32Array(MAX);
  private maxLife = new Float32Array(MAX);
  private grav = new Float32Array(MAX);
  private baseAlpha = new Float32Array(MAX);

  spawn(x: number, y: number, z: number, r: number, g: number, b: number, o: BurstOptions): void {
    for (let n = 0; n < o.count; n++) {
      if (this.count >= MAX) return;
      const i = this.count++;
      const i3 = i * 3, i4 = i * 4;
      this.positions[i3] = x; this.positions[i3 + 1] = y; this.positions[i3 + 2] = z;
      // Random direction, biased by `up`.
      const th = Math.random() * Math.PI * 2;
      const ph = Math.acos(2 * Math.random() - 1);
      const sp = o.speed * (0.35 + Math.random() * 0.85);
      this.vel[i3] = Math.sin(ph) * Math.cos(th) * sp;
      this.vel[i3 + 1] = Math.cos(ph) * sp + (o.up ?? 0);
      this.vel[i3 + 2] = Math.sin(ph) * Math.sin(th) * sp;
      const shade = 0.75 + Math.random() * 0.45;
      this.colors[i4] = clamp01(r * shade);
      this.colors[i4 + 1] = clamp01(g * shade);
      this.colors[i4 + 2] = clamp01(b * shade);
      this.colors[i4 + 3] = 1;
      this.baseAlpha[i] = 1;
      this.sizes[i] = o.size * (0.6 + Math.random() * 0.9);
      this.life[i] = this.maxLife[i] = o.life * (0.6 + Math.random() * 0.8);
      this.grav[i] = o.gravity;
    }
  }

  breakBurst(x: number, y: number, z: number, rgb: [number, number, number]): void {
    this.spawn(x, y, z, rgb[0], rgb[1], rgb[2], { count: 20, speed: 2.4, life: 0.55, size: 0.075, gravity: -9, up: 1.2 });
  }

  placePuff(x: number, y: number, z: number, rgb: [number, number, number]): void {
    this.spawn(x, y, z, rgb[0], rgb[1], rgb[2], { count: 7, speed: 1.1, life: 0.32, size: 0.055, gravity: -3, up: 0.6 });
  }

  ember(x: number, y: number, z: number): void {
    this.spawn(x, y, z, 1.0, 0.55, 0.16, { count: 1, speed: 0.25, life: 0.8, size: 0.045, gravity: 1.6, up: 0.9 });
  }

  splash(x: number, y: number, z: number): void {
    this.spawn(x, y, z, 0.45, 0.65, 0.85, { count: 14, speed: 1.8, life: 0.45, size: 0.06, gravity: -8, up: 2.0 });
  }

  landDust(x: number, y: number, z: number, rgb: [number, number, number]): void {
    this.spawn(x, y, z, rgb[0], rgb[1], rgb[2], { count: 10, speed: 1.4, life: 0.4, size: 0.07, gravity: -1.5, up: 0.25 });
  }

  update(dt: number): void {
    const drag = Math.max(0, 1 - 1.6 * dt);
    let i = 0;
    while (i < this.count) {
      this.life[i] -= dt;
      if (this.life[i] <= 0) {
        this.kill(i);
        continue;
      }
      const i3 = i * 3, i4 = i * 4;
      this.vel[i3 + 1] += this.grav[i] * dt;
      this.vel[i3] *= drag; this.vel[i3 + 1] *= drag; this.vel[i3 + 2] *= drag;
      this.positions[i3] += this.vel[i3] * dt;
      this.positions[i3 + 1] += this.vel[i3 + 1] * dt;
      this.positions[i3 + 2] += this.vel[i3 + 2] * dt;
      const lf = this.life[i] / this.maxLife[i];
      this.colors[i4 + 3] = this.baseAlpha[i] * Math.min(1, lf / 0.45);
      i++;
    }
  }

  private kill(i: number): void {
    const last = --this.count;
    if (i === last) return;
    const i3 = i * 3, l3 = last * 3, i4 = i * 4, l4 = last * 4;
    for (let k = 0; k < 3; k++) {
      this.positions[i3 + k] = this.positions[l3 + k];
      this.vel[i3 + k] = this.vel[l3 + k];
    }
    for (let k = 0; k < 4; k++) this.colors[i4 + k] = this.colors[l4 + k];
    this.sizes[i] = this.sizes[last];
    this.life[i] = this.life[last];
    this.maxLife[i] = this.maxLife[last];
    this.grav[i] = this.grav[last];
    this.baseAlpha[i] = this.baseAlpha[last];
  }
}

function clamp01(v: number): number {
  return v < 0 ? 0 : v > 1 ? 1 : v;
}
