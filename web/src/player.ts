// First-person controller: AABB voxel collision, gravity, jump/fly, and a voxel
// raycast (Amanatides–Woo DDA) for break/place.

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

  constructor(spawn: Vec3) {
    this.pos = [spawn[0] + 0.5, spawn[1], spawn[2] + 0.5];
  }

  eye(): Vec3 {
    return [this.pos[0], this.pos[1] + EYE, this.pos[2]];
  }

  lookDir(): Vec3 {
    const cp = Math.cos(this.pitch);
    return [Math.sin(this.yaw) * cp, Math.sin(this.pitch), -Math.cos(this.yaw) * cp];
  }

  update(k: HuaKernel, solid: Uint8Array, input: Input, dt: number): void {
    dt = Math.min(dt, 1 / 30);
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

    if (this.fly) {
      const sp = input.sprint ? FLY_SPEED * 1.8 : FLY_SPEED;
      this.vel[0] = wx * sp;
      this.vel[2] = wz * sp;
      this.vel[1] = (input.jump ? sp : 0) + (input.down ? -sp : 0);
    } else {
      const sp = input.sprint ? SPRINT : WALK;
      this.vel[0] = wx * sp;
      this.vel[2] = wz * sp;
      this.vel[1] -= GRAVITY * dt;
      if (this.vel[1] < -42) this.vel[1] = -42;
      if (input.jump && this.onGround) {
        this.vel[1] = JUMP;
        this.onGround = false;
      }
    }

    // Integrate one axis at a time so collision resolution is simple and stable.
    this.moveAxis(k, solid, 0, this.vel[0] * dt);
    this.moveAxis(k, solid, 2, this.vel[2] * dt);
    const dy = this.vel[1] * dt;
    const oldY = this.pos[1];
    this.moveAxis(k, solid, 1, dy);
    if (this.pos[1] === oldY && dy !== 0) {
      // Blocked vertically.
      if (dy < 0) this.onGround = true;
      this.vel[1] = 0;
    } else if (dy < 0) {
      this.onGround = false;
    }
    if (this.pos[1] < -10) {
      // Safety net: respawn rather than fall out of the world.
      this.pos = [0.5, k.height(0, 0) + 2, 0.5];
      this.vel = [0, 0, 0];
    }
    void HALF;
  }

  private collides(k: HuaKernel, solid: Uint8Array, p: Vec3): boolean {
    const x0 = Math.floor(p[0] - HALF), x1 = Math.floor(p[0] + HALF);
    const y0 = Math.floor(p[1]), y1 = Math.floor(p[1] + HEIGHT);
    const z0 = Math.floor(p[2] - HALF), z1 = Math.floor(p[2] + HALF);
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

  private moveAxis(k: HuaKernel, solid: Uint8Array, axis: 0 | 1 | 2, amount: number): void {
    if (amount === 0) return;
    const p = this.pos;
    const old = p[axis];
    p[axis] = old + amount;
    if (this.collides(k, solid, p)) {
      p[axis] = old;
    }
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
      z += stepZ; t = tMaxZ; tMaxZ += tDeltaZ; nx = 0; ny = 0; nz = -stepZ;
    }
    if (t > maxDist) return null;
  }
  return null;
}
