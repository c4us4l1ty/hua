// The player lives in the kernel (player.rs): body, hand and gaze. This packs the
// keys held into it and reads back where it is.

import { HuaKernel } from './wasm';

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

/** What a step did, as bits (player.rs). */
export const LANDED = 1;
export const FOOTSTEP = 2;
export const SPLASH = 4;

/** The cell aimed at, and the face the ray entered it by. */
export interface RayHit {
  x: number; y: number; z: number;
  nx: number; ny: number; nz: number;
}

/** A cell the hand changed, and the matter concerned. */
export interface Edit {
  x: number; y: number; z: number;
  id: number;
}

export class Player {
  readonly handle: number;
  readonly pos: [number, number, number] = [0, 0, 0];
  onGround = false;
  fly = false;
  /** The matter landed on and stepped on in the last step. */
  landedOn = 0;
  steppedOn = 0;
  /**
   * The input of the latest step, as the kernel received it. The scroll
   * recorder reads this instead of re-deriving it from live input state,
   * so what is recorded is exactly what was stepped.
   */
  lastStep = { keys: 0, lookDX: 0, lookDY: 0, dt: 0 };

  constructor(private k: HuaKernel) {
    this.handle = k.ex.hua_player_new(k.w);
    this.sync();
  }

  /** Move one frame; returns what happened (LANDED, FOOTSTEP, SPLASH). */
  step(input: Input, dt: number): number {
    const keys =
      (input.forward ? 1 : 0) | (input.back ? 2 : 0) | (input.left ? 4 : 0) | (input.right ? 8 : 0) |
      (input.jump ? 16 : 0) | (input.down ? 32 : 0) | (input.sprint ? 64 : 0);
    this.lastStep = { keys, lookDX: input.lookDX, lookDY: input.lookDY, dt };
    const at = this.k.ex.hua_player_step(this.handle, this.k.w, keys, input.lookDX, input.lookDY, dt) >>> 2;
    const { i32 } = this.k.heap;
    const events = i32[at];
    this.landedOn = i32[at + 1];
    this.steppedOn = i32[at + 2];
    this.sync();
    return events;
  }

  /** The player fold (DECISIONS D21), for sealing a transformation scroll. */
  stateHash(): bigint {
    return BigInt.asUintN(64, this.k.ex.hua_player_state_hash(this.handle));
  }

  unstick(): void {
    this.k.ex.hua_player_unstick(this.handle, this.k.w);
    this.sync();
  }

  respawn(): void {
    this.k.ex.hua_player_respawn(this.handle, this.k.w);
    this.sync();
  }

  /** Returns whether now flying. */
  toggleFly(): boolean {
    this.k.ex.hua_player_toggle_fly(this.handle);
    this.sync();
    return this.fly;
  }

  aim(): RayHit | null {
    const at = this.k.ex.hua_player_aim(this.handle, this.k.w) >>> 2;
    if (!at) return null;
    const v = this.k.heap.i32;
    return { x: v[at], y: v[at + 1], z: v[at + 2], nx: v[at + 3], ny: v[at + 4], nz: v[at + 5] };
  }

  /** Break what is aimed at. */
  dig(): Edit | null {
    return this.edit(this.k.ex.hua_player_dig(this.handle, this.k.w));
  }

  /** Set `id` against the face aimed at. */
  place(id: number): Edit | null {
    return this.edit(this.k.ex.hua_player_place(this.handle, this.k.w, id));
  }

  private edit(ptr: number): Edit | null {
    if (!ptr) return null;
    const at = ptr >>> 2;
    const v = this.k.heap.i32;
    return { x: v[at], y: v[at + 1], z: v[at + 2], id: v[at + 3] };
  }

  private sync(): void {
    const at = this.k.ex.hua_player_state(this.handle) >>> 3;
    const v = this.k.heap.f64;
    this.pos[0] = v[at];
    this.pos[1] = v[at + 1];
    this.pos[2] = v[at + 2];
    this.onGround = v[at + 8] !== 0;
    this.fly = v[at + 9] !== 0;
  }
}
