// The particle pool lives in the kernel (particles.rs); this asks for bursts in
// the matter's colours and hands the renderer the arrays to draw.

import { HuaKernel } from './wasm';

type Rgb = [number, number, number];

export class Particles {
  private readonly handle: number;
  /** Where positions (3 floats each), colours (4) and sizes (1) start in the
   *  kernel's memory, in floats. */
  readonly posAt: number;
  readonly colorAt: number;
  readonly sizeAt: number;

  constructor(private k: HuaKernel) {
    const { ex } = k;
    this.handle = ex.hua_particles_new(k.seed);
    this.posAt = ex.hua_particles_pos(this.handle) >>> 2;
    this.colorAt = ex.hua_particles_color(this.handle) >>> 2;
    this.sizeAt = ex.hua_particles_size(this.handle) >>> 2;
  }

  get count(): number {
    return this.k.ex.hua_particles_count(this.handle);
  }

  breakBurst(x: number, y: number, z: number, rgb: Rgb): void {
    this.burst(0, x, y, z, rgb);
  }

  placePuff(x: number, y: number, z: number, rgb: Rgb): void {
    this.burst(1, x, y, z, rgb);
  }

  splash(x: number, y: number, z: number): void {
    this.burst(2, x, y, z, [0.45, 0.65, 0.85]);
  }

  landDust(x: number, y: number, z: number, rgb: Rgb): void {
    this.burst(3, x, y, z, rgb);
  }

  /** Fire and molten stone throw the odd ember while looked at. */
  smoulder(x: number, y: number, z: number): void {
    this.k.ex.hua_particles_smoulder(this.handle, this.k.w, x, y, z);
  }

  update(dt: number): void {
    this.k.ex.hua_particles_update(this.handle, dt);
  }

  private burst(kind: number, x: number, y: number, z: number, [r, g, b]: Rgb): void {
    this.k.ex.hua_particles_burst(this.handle, kind, x, y, z, r, g, b);
  }
}
