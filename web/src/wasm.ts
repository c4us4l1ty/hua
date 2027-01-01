// JS↔WASM boundary. One direction only: TS calls Rust; Rust returns scalars,
// writes into a caller-provided buffer, or answers with a pointer into its own
// memory that is valid until the next call. See docs/ENGINE.md §8.

/** Bytes per mesh vertex and per grass tuft; see mesh.rs. */
export const VERTEX_STRIDE = 20;
export const TUFT_STRIDE = 12;

interface Exports {
  memory: WebAssembly.Memory;
  hua_alloc(n: number): number;
  hua_free(p: number, n: number): void;
  hua_world_new(seed: number): number;
  hua_world_set_player(w: number, x: number, z: number): void;
  hua_get_block(w: number, x: number, y: number, z: number): number;
  hua_get_light(w: number, x: number, y: number, z: number): number;
  hua_get_temp(w: number, x: number, y: number, z: number): number;
  hua_tod(w: number): number;
  hua_state_hash(w: number): bigint;
  hua_tick(w: number, n: number): void;
  hua_take_events(w: number, out: number, max: number): number;
  hua_save(w: number, out: number, cap: number): number;
  hua_load(w: number, ptr: number, len: number): number;

  hua_player_state_hash(p: number): bigint;
  hua_player_new(w: number): number;
  hua_player_state(p: number): number;
  hua_player_step(p: number, w: number, keys: number, lookDX: number, lookDY: number, dt: number): number;
  hua_player_unstick(p: number, w: number): void;
  hua_player_respawn(p: number, w: number): void;
  hua_player_toggle_fly(p: number): number;
  hua_player_aim(p: number, w: number): number;
  hua_player_dig(p: number, w: number): number;
  hua_player_place(p: number, w: number, id: number): number;

  hua_view_new(): number;
  hua_view_texture(v: number, seed: number, which: number): number;
  hua_view_far(v: number, w: number): number;
  hua_view_len(v: number): number;
  hua_view_release(v: number): void;
  hua_view_stream(v: number, w: number, x: number, z: number, reach: number): number;
  hua_view_evict(v: number, x: number, z: number, reach: number): number;
  hua_view_frame(
    v: number, p: number, width: number, height: number, tod: number, reach: number, grass: number, forest: number,
  ): number;

  hua_particles_new(seed: number): number;
  hua_particles_burst(ps: number, kind: number, x: number, y: number, z: number, r: number, g: number, b: number): void;
  hua_particles_smoulder(ps: number, w: number, x: number, y: number, z: number): void;
  hua_particles_update(ps: number, dt: number): void;
  hua_particles_count(ps: number): number;
  hua_particles_pos(ps: number): number;
  hua_particles_color(ps: number): number;
  hua_particles_size(ps: number): number;

  hua_synth_noise(seed: number, out: number, n: number): void;
  hua_synth_pluck(seed: number, rate: number, freq: number, out: number, n: number): void;
}

/** Views over the whole of the kernel's memory. */
export interface Heap {
  u8: Uint8Array;
  i32: Int32Array;
  u32: Uint32Array;
  f32: Float32Array;
  f64: Float64Array;
}

const NO_EVENTS = new Int32Array(0);
const MAX_EVENTS = 64;

export class HuaKernel {
  readonly ex: Exports;
  w = 0;
  /** The world's seed. A loaded save brings its own. */
  seed: number;
  private views: Heap | null = null;
  private events = 0;

  private constructor(ex: Exports, seed: number) {
    this.ex = ex;
    this.seed = seed >>> 0;
  }

  static async load(url: string, seed: number): Promise<HuaKernel> {
    const res = await fetch(url);
    if (!res.ok) throw new Error(`fetch ${url}: HTTP ${res.status}`);
    const buf = await res.arrayBuffer();
    const { instance } = await WebAssembly.instantiate(buf, {});
    const ex = instance.exports as unknown as Exports;
    const k = new HuaKernel(ex, seed);
    k.w = ex.hua_world_new(seed);
    if (k.w === 0) throw new Error('hua_world_new returned null');
    k.events = ex.hua_alloc(MAX_EVENTS * 24);
    return k;
  }

  /** Renewed when the memory grows, which detaches the old views: take it anew
   *  after any call that may allocate. */
  get heap(): Heap {
    const b = this.ex.memory.buffer;
    if (this.views?.u8.buffer !== b) {
      this.views = {
        u8: new Uint8Array(b),
        i32: new Int32Array(b),
        u32: new Uint32Array(b),
        f32: new Float32Array(b),
        f64: new Float64Array(b),
      };
    }
    return this.views;
  }

  // ------------------------------------------------------------ world
  getBlock(x: number, y: number, z: number): number {
    return this.ex.hua_get_block(this.w, x | 0, y | 0, z | 0);
  }

  getLight(x: number, y: number, z: number): number {
    return this.ex.hua_get_light(this.w, x | 0, y | 0, z | 0);
  }

  getTemp(x: number, y: number, z: number): number {
    return this.ex.hua_get_temp(this.w, x | 0, y | 0, z | 0);
  }

  /** The world's own time of day (0 midnight .. 1 midnight) — time moves only
   *  when the kernel ticks, so the sun drawn and the sun felt cannot drift apart. */
  tod(): number {
    return this.ex.hua_tod(this.w);
  }

  setPlayer(x: number, z: number): void {
    this.ex.hua_world_set_player(this.w, x | 0, z | 0);
  }

  tick(n: number): void {
    this.ex.hua_tick(this.w, n);
  }

  /** Full resident-state hash (blocks, light, glow, temps, data, seed, tick). */
  stateHash(): bigint {
    return BigInt.asUintN(64, this.ex.hua_state_hash(this.w));
  }

  // ------------------------------------------------------------ witness
  /** Transformations the laws performed near the player since the last call:
   *  [x, y, z, from, to, cause] each. */
  takeEvents(): Int32Array {
    const n = this.ex.hua_take_events(this.w, this.events, MAX_EVENTS);
    if (n === 0) return NO_EVENTS;
    const at = this.events >>> 2;
    return this.heap.i32.slice(at, at + n * 6);
  }

  // ------------------------------------------------------------ persistence
  save(): Uint8Array {
    let cap = 1 << 22;
    let ptr = this.ex.hua_alloc(cap);
    let need = this.ex.hua_save(this.w, ptr, cap);
    if (need > cap) {
      this.ex.hua_free(ptr, cap);
      cap = need;
      ptr = this.ex.hua_alloc(cap);
      need = this.ex.hua_save(this.w, ptr, cap);
    }
    const out = this.heap.u8.slice(ptr, ptr + need);
    this.ex.hua_free(ptr, cap);
    return out;
  }

  load(bytes: Uint8Array): boolean {
    const ptr = this.ex.hua_alloc(bytes.length);
    this.heap.u8.set(bytes, ptr);
    const ok = this.ex.hua_load(this.w, ptr, bytes.length);
    this.ex.hua_free(ptr, bytes.length);
    // The save header carries the seed at byte 4 (see save.rs).
    if (ok) this.seed = new DataView(bytes.buffer, bytes.byteOffset).getUint32(4, true);
    return ok !== 0;
  }
}
