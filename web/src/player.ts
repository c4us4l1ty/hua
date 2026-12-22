// First-person controller: AABB voxel collision with substeps, one-block step-up,
// gravity/jump/fly, spawn unstick, and a voxel raycast (Amanatides–Woo DDA).

import { HuaKernel } from './wasm';
import { Vec3 } from './math';

const HALF = 0.3;
const HEIGHT = 1.8;
const EYE = 1.62;
const GRAVITY = 26;
const JUMP = 8.6;
const WALK = 5.2;
const SPRINT = 8.0;
const FLY_SPEED = 11;
const EPS = 0.0001;
const SUBSTEP = 0.05;

export interface Input {
  forward: boolean;
  back: boolean;
  left: boolean;
  right: boolean;
  jump: boolean;
  down: boolean;
  sprint: boolean;
  lookDX: number;
  lookDY: number;
}

export class Player {
  pos: Vec3;
  vel: Vec3 = [0, 0, 0];
  yaw = 0;
  pitch = 0;
  onGround = false;
  fly = false;
  readonly spawnPoint: Vec3;

  constructor(spawn: Vec3) {
    this.spawnPoint = [spawn[0] + 0.5, spawn[1], spawn[2] + 0.5];
    this.pos = [...this.spawnPoint] as Vec3;
  }

  eye(): Vec3 {
    return [this.pos[0], this.pos[1] + EYE, this.pos[2]];
  }

  lookDir(): Vec3 {
    const cp = Math.cos(this.pitch);
    return [Math.sin(this.yaw) * cp, Math.sin(this.pitch), -Math.cos(this.yaw) * cp];
  }

  respawn(k: HuaKernel, solid: Uint8Array): void {
    this.pos = [...this.spawnPoint] as Vec3;
    this.vel = [0, 0, 0];
    this.onGround = false;
    this.ensureFree(k, solid);
  }

  update(k: HuaKernel, solid: Uint8Array, input: Input, dt: number, flags?: Uint8Array): void {
    dt = Math.min(Math.max(dt, 0), 1 / 30);
    if (dt === 0) return;

    // Never stay trapped inside a block (spawn in a tree, a block growing into
    // the player, a restored save, ...). Lift to the nearest free space.
    if (this.collidesAt(k, solid, this.pos)) this.ensureFree(k, solid);

    this.yaw += input.lookDX * 0.0025;
    this.pitch -= input.lookDY * 0.0025;
    const lim = Math.PI / 2 - 0.01;
    this.pitch = Math.max(-lim, Math.min(lim, this.pitch));

    let fx = 0, fz = 0;
    if (input.forward) fz += 1;
    if (input.back) fz -= 1;
    if (input.right) fx += 1;
    if (input.left) fx -= 1;
    const len = Math.hypot(fx, fz) || 1;
    fx /= len; fz /= len;
    const sy = Math.sin(this.yaw), cy = Math.cos(this.yaw);
    // Forward is -Z rotated by yaw.
    const wx = sy * fz + cy * fx;
    const wz = -cy * fz + sy * fx;

    this.onGround = this.probeGround(k, solid);

    // Swimming: liquid (flag bit 8) at feet or waist slows gravity, caps the
    // sink rate, and holding jump strokes upward anywhere in the water.
    let inWater = false;
    if (flags) {
      const fx = Math.floor(this.pos[0]);
      const fz = Math.floor(this.pos[2]);
      const feetId = k.getBlock(fx, Math.floor(this.pos[1] + 0.25), fz);
      const waistId = k.getBlock(fx, Math.floor(this.pos[1] + 0.9), fz);
      inWater =
        (feetId < flags.length && (flags[feetId] & 8) !== 0) ||
        (waistId < flags.length && (flags[waistId] & 8) !== 0);
    }

    if (this.fly) {
      const sp = input.sprint ? FLY_SPEED * 1.8 : FLY_SPEED;
      this.vel[0] = wx * sp;
      this.vel[2] = wz * sp;
      this.vel[1] = (input.jump ? sp : 0) + (input.down ? -sp : 0);
    } else if (inWater) {
      const sp = (input.sprint ? SPRINT : WALK) * 0.55;
      this.vel[0] = wx * sp;
      this.vel[2] = wz * sp;
      this.vel[1] -= GRAVITY * 0.16 * dt;
      if (this.vel[1] < -2.4) this.vel[1] = -2.4;
      if (input.jump) this.vel[1] = 3.4;
    } else {
      const sp = input.sprint ? SPRINT : WALK;
      this.vel[0] = wx * sp;
      this.vel[2] = wz * sp;
      this.vel[1] -= GRAVITY * dt;
      if (this.vel[1] < -42) this.vel[1] = -42;
      if (input.jump && this.onGround) {
        this.vel[1] = JUMP;
      }
    }

    this.moveHorizontal(k, solid, 0, this.vel[0] * dt);
    this.moveHorizontal(k, solid, 2, this.vel[2] * dt);

    const dy = this.vel[1] * dt;
    const movedY = this.moveAxis(k, solid, 1, dy);
    if (!movedY && dy !== 0) {
      if (dy < 0) this.onGround = true;
      this.vel[1] = 0;
    } else {
      this.onGround = dy < 0 ? this.probeGround(k, solid) : this.onGround && dy === 0;
    }

    if (this.pos[1] < -10 || this.pos[1] > 200) {
      this.respawn(k, solid);
    }
  }

  private probeGround(k: HuaKernel, solid: Uint8Array): boolean {
    return this.collidesAt(k, solid, [this.pos[0], this.pos[1] - 0.02, this.pos[2]]);
  }

  /** Lift out of solid geometry; tries straight up, then a small spiral. */
  ensureFree(k: HuaKernel, solid: Uint8Array): void {
    if (!this.collidesAt(k, solid, this.pos)) return;
    const base: Vec3 = [this.pos[0], this.pos[1], this.pos[2]];
    for (let lift = 0.1; lift <= 4.0; lift += 0.1) {
      const cand: Vec3 = [base[0], base[1] + lift, base[2]];
      if (!this.collidesAt(k, solid, cand)) {
        this.pos = cand;
        this.vel[1] = Math.min(this.vel[1], 0);
        return;
      }
    }
    for (let r = 0.5; r <= 2.0; r += 0.5) {
      for (const [dx, dz] of [[r, 0], [-r, 0], [0, r], [0, -r], [r, r], [-r, r], [r, -r], [-r, -r]] as const) {
        const cand: Vec3 = [base[0] + dx, base[1] + 0.5, base[2] + dz];
        if (!this.collidesAt(k, solid, cand)) {
          this.pos = cand;
          this.vel = [0, 0, 0];
          return;
        }
      }
    }
    // Last resort: back to spawn, lifted until free.
    this.pos = [...this.spawnPoint] as Vec3;
    this.vel = [0, 0, 0];
    for (let lift = 0; lift <= 20; lift += 0.5) {
      const cand: Vec3 = [this.pos[0], this.spawnPoint[1] + lift, this.pos[2]];
      if (!this.collidesAt(k, solid, cand)) {
        this.pos = cand;
        return;
      }
    }
  }

  private collidesAt(k: HuaKernel, solid: Uint8Array, p: Vec3): boolean {
    const x0 = Math.floor(p[0] - HALF + EPS);
    const x1 = Math.ceil(p[0] + HALF - EPS) - 1;
    const y0 = Math.floor(p[1] + EPS);
    const y1 = Math.ceil(p[1] + HEIGHT - EPS) - 1;
    const z0 = Math.floor(p[2] - HALF + EPS);
    const z1 = Math.ceil(p[2] + HALF - EPS) - 1;
    for (let y = y0; y <= y1; y++) {
      for (let z = z0; z <= z1; z++) {
        for (let x = x0; x <= x1; x++) {
          const id = k.getBlock(x, y, z);
          if (id < solid.length && (solid[id] & 1)) return true;
        }
      }
    }
    return false;
  }

  /** Axis-separated movement with substeps; returns true if it moved at all. */
  private moveAxis(k: HuaKernel, solid: Uint8Array, axis: 0 | 1 | 2, amount: number): boolean {
    if (amount === 0) return false;
    const steps = Math.max(1, Math.ceil(Math.abs(amount) / SUBSTEP));
    const step = amount / steps;
    let moved = false;
    for (let i = 0; i < steps; i++) {
      const old = this.pos[axis];
      this.pos[axis] = old + step;
      if (this.collidesAt(k, solid, this.pos)) {
        this.pos[axis] = old;
        break;
      }
      moved = true;
    }
    return moved;
  }

  /** Horizontal movement with a one-block step-up assist while grounded. */
  private moveHorizontal(k: HuaKernel, solid: Uint8Array, axis: 0 | 2, amount: number): boolean {
    if (amount === 0) return false;
    if (this.moveAxis(k, solid, axis, amount)) return true;
    if (!this.onGround) return false;

    const raisedY = this.pos[1] + 1.0;
    const save: Vec3 = [...this.pos] as Vec3;
    this.pos[1] = raisedY;
    if (this.collidesAt(k, solid, this.pos)) {
      this.pos = save;
      return false;
    }
    if (!this.moveAxis(k, solid, axis, amount)) {
      this.pos = save;
      return false;
    }
    // Settle back down onto the step when there is support beneath.
    const landedY = this.pos[1] - 1.0;
    const landed: Vec3 = [this.pos[0], landedY, this.pos[2]];
    if (!this.collidesAt(k, solid, landed)) {
      this.pos[1] = landedY;
    }
    return true;
  }
}

export interface RayHit {
  x: number; y: number; z: number;
  nx: number; ny: number; nz: number;
}

/** Voxel raycast. Returns the hit block and the face normal, or null. */
export function raycast(k: HuaKernel, solid: Uint8Array, origin: Vec3, dir: Vec3, maxDist: number): RayHit | null {
  let x = Math.floor(origin[0]);
  let y = Math.floor(origin[1]);
  let z = Math.floor(origin[2]);
  const stepX = dir[0] > 0 ? 1 : -1;
  const stepY = dir[1] > 0 ? 1 : -1;
  const stepZ = dir[2] > 0 ? 1 : -1;
  const tDeltaX = dir[0] !== 0 ? Math.abs(1 / dir[0]) : Infinity;
  const tDeltaY = dir[1] !== 0 ? Math.abs(1 / dir[1]) : Infinity;
  const tDeltaZ = dir[2] !== 0 ? Math.abs(1 / dir[2]) : Infinity;
  const fx = origin[0] - x;
  const fy = origin[1] - y;
  const fz = origin[2] - z;
  let tMaxX = dir[0] !== 0 ? (stepX > 0 ? 1 - fx : fx) * tDeltaX : Infinity;
  let tMaxY = dir[1] !== 0 ? (stepY > 0 ? 1 - fy : fy) * tDeltaY : Infinity;
  let tMaxZ = dir[2] !== 0 ? (stepZ > 0 ? 1 - fz : fz) * tDeltaZ : Infinity;
  let nx = 0, ny = 0, nz = 0;
  let t = 0;
  for (let i = 0; i < 256; i++) {
    const id = k.getBlock(x, y, z);
    if (id !== 0 && id < solid.length && (solid[id] & 1)) {
      return { x, y, z, nx, ny, nz };
    }
    if (tMaxX < tMaxY && tMaxX < tMaxZ) {
      x += stepX; t = tMaxX; tMaxX += tDeltaX; nx = -stepX; ny = 0; nz = 0;
    } else if (tMaxY < tMaxZ) {
      y += stepY; t = tMaxY; tMaxY += tDeltaY; nx = 0; ny = -stepY; nz = 0;
    } else {
      z += stepZ; t = tMaxZ; tMaxZ += tDeltaZ; nx = 0; ny = -stepZ;
    }
    if (t > maxDist) return null;
  }
  return null;
}
