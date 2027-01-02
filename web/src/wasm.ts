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
  /** Replay-only pre-V9 table constructor; normal clients use hua_world_new. */
  hua_world_new_legacy(seed: number): number;
  hua_world_free(w: number): void;
  hua_declare_matter(w: number, ptr: number, len: number): number;
  /** Replay-only narrow legacy-name import; not a Forge authoring method. */
  hua_declare_matter_legacy_names(w: number, ptr: number, len: number): number;
  hua_world_declaration_count(w: number): number;
  hua_world_declaration_source(w: number, index: number, ptr: number, cap: number): number;
  hua_world_block_count(w: number): number;
  hua_world_block_flags(w: number, ptr: number, n: number): void;
  hua_world_material_rows(w: number, out: number, cap: number): number;
  hua_world_material_physics_rows(w: number, out: number, cap: number): number;
  hua_world_set_player(w: number, x: number, z: number): void;
  hua_get_block(w: number, x: number, y: number, z: number): number;
  hua_get_data(w: number, x: number, y: number, z: number): number;
  hua_set_data(w: number, x: number, y: number, z: number, value: number): number;
  hua_get_info_faces(w: number, x: number, y: number, z: number, out: number): number;
  hua_set_info_faces(w: number, x: number, y: number, z: number, input: number, output: number): number;
  hua_get_select_faces(w: number, x: number, y: number, z: number, out: number): number;
  hua_set_select_faces(w: number, x: number, y: number, z: number, faces: number): number;
  hua_get_program_faces(w: number, x: number, y: number, z: number, out: number): number;
  hua_set_program_faces(w: number, x: number, y: number, z: number, faces: number): number;
  hua_get_soil(w: number, x: number, y: number, z: number, out: number): number;
  hua_set_soil(w: number, x: number, y: number, z: number, fertility: number, moisture: number): number;
  hua_vapour_stride(): number;
  hua_vapour_read(w: number, x: number, y: number, z: number, out: number, cap: number): number;
  hua_vapour_total(w: number): bigint;
  hua_vapour_config_stride(): number;
  hua_vapour_config(out: number, cap: number): number;
  hua_weather_stride(): number;
  hua_weather_read(w: number, x: number, y: number, z: number, out: number, cap: number): number;
  hua_weather_total(w: number): bigint;
  hua_water_account(w: number): bigint;
  hua_weather_config_stride(): number;
  hua_weather_config(out: number, cap: number): number;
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

  /** Allocate a non-null WASM buffer, or fail before a caller writes at null. */
  private alloc(n: number): number {
    if (!Number.isSafeInteger(n) || n < 0) throw new Error(`invalid WASM allocation size: ${n}`);
    const ptr = this.ex.hua_alloc(n);
    if (ptr === 0) throw new Error(`WASM allocation failed (${n} bytes)`);
    return ptr;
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
    if (k.events === 0) {
      ex.hua_world_free(k.w);
      k.w = 0;
      throw new Error('WASM event-buffer allocation failed');
    }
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
  /** Register a definition-language row. The return value is the new id, or
   *  a negative ABI error; no row is added on an error. */
  declareMatter(source: string): number {
    const bytes = new TextEncoder().encode(source);
    // Keep a non-null pointer even for empty input: the ABI's null-pointer
    // error (-1) must not hide the validator's invalid-declaration error (-3).
    const cap = Math.max(1, bytes.length);
    const ptr = this.alloc(cap);
    try {
      this.heap.u8.set(bytes, ptr);
      return this.ex.hua_declare_matter(this.w, ptr, bytes.length);
    } finally {
      this.ex.hua_free(ptr, cap);
    }
  }

  declarationCount(): number {
    return this.ex.hua_world_declaration_count(this.w);
  }

  /** Canonical source for one declaration, or null for an invalid index/ABI failure. */
  declarationSource(index: number): string | null {
    const needed = this.ex.hua_world_declaration_source(this.w, index, 0, 0);
    if (needed < 0) return null;
    if (needed === 0) return '';
    const ptr = this.alloc(needed);
    try {
      const written = this.ex.hua_world_declaration_source(this.w, index, ptr, needed);
      if (written !== needed) return null;
      return new TextDecoder().decode(this.heap.u8.subarray(ptr, ptr + needed));
    } finally {
      this.ex.hua_free(ptr, needed);
    }
  }

  declarations(): string[] {
    const out: string[] = [];
    for (let i = 0; i < this.declarationCount(); i++) {
      const source = this.declarationSource(i);
      if (source === null) throw new Error(`could not read declaration ${i}`);
      out.push(source);
    }
    return out;
  }

  blockCount(): number {
    return this.ex.hua_world_block_count(this.w);
  }

  getBlock(x: number, y: number, z: number): number {
    return this.ex.hua_get_block(this.w, x | 0, y | 0, z | 0);
  }

  getData(x: number, y: number, z: number): number {
    return this.ex.hua_get_data(this.w, x | 0, y | 0, z | 0);
  }

  /** Refused for non-information, unresident and invalid-world/cell targets. */
  setData(x: number, y: number, z: number, value: number): boolean {
    return this.ex.hua_set_data(this.w, x | 0, y | 0, z | 0, value & 0xff) === 1;
  }

  /** Independent masks in the kernel's FACINGS bit order. */
  getInfoFaces(x: number, y: number, z: number): [number, number] | null {
    const ptr = this.alloc(2);
    try {
      if (this.ex.hua_get_info_faces(this.w, x | 0, y | 0, z | 0, ptr) !== 1) return null;
      return [this.heap.u8[ptr], this.heap.u8[ptr + 1]];
    } finally {
      this.ex.hua_free(ptr, 2);
    }
  }

  setInfoFaces(x: number, y: number, z: number, input: number, output: number): boolean {
    return this.ex.hua_set_info_faces(this.w, x | 0, y | 0, z | 0, input & 0xff, output & 0xff) === 1;
  }

  /** Control, input A, input B and output as four [x, y, z] vectors. */
  getSelectFaces(x: number, y: number, z: number): [[number, number, number], [number, number, number], [number, number, number], [number, number, number]] | null {
    const ptr = this.alloc(12 * 4);
    try {
      if (this.ex.hua_get_select_faces(this.w, x | 0, y | 0, z | 0, ptr) !== 1) return null;
      const values = this.heap.i32.slice(ptr >>> 2, (ptr >>> 2) + 12);
      return [0, 1, 2, 3].map((role) => [
        values[role * 3], values[role * 3 + 1], values[role * 3 + 2],
      ]) as [[number, number, number], [number, number, number], [number, number, number], [number, number, number]];
    } finally {
      this.ex.hua_free(ptr, 12 * 4);
    }
  }

  setSelectFaces(
    x: number, y: number, z: number,
    faces: [[number, number, number], [number, number, number], [number, number, number], [number, number, number]],
  ): boolean {
    const ptr = this.alloc(12 * 4);
    try {
      const values = new Int32Array(12);
      faces.forEach((face, role) => face.forEach((component, axis) => { values[role * 3 + axis] = component; }));
      this.heap.i32.set(values, ptr >>> 2);
      return this.ex.hua_set_select_faces(this.w, x | 0, y | 0, z | 0, ptr) === 1;
    } finally {
      this.ex.hua_free(ptr, 12 * 4);
    }
  }

  /** PROGRAM uses the same four roles but its own declaration table. */
  getProgramFaces(x: number, y: number, z: number): [[number, number, number], [number, number, number], [number, number, number], [number, number, number]] | null {
    const ptr = this.alloc(12 * 4);
    try {
      if (this.ex.hua_get_program_faces(this.w, x | 0, y | 0, z | 0, ptr) !== 1) return null;
      const values = this.heap.i32.slice(ptr >>> 2, (ptr >>> 2) + 12);
      return [0, 1, 2, 3].map((role) => [
        values[role * 3], values[role * 3 + 1], values[role * 3 + 2],
      ]) as [[number, number, number], [number, number, number], [number, number, number], [number, number, number]];
    } finally {
      this.ex.hua_free(ptr, 12 * 4);
    }
  }

  setProgramFaces(
    x: number, y: number, z: number,
    faces: [[number, number, number], [number, number, number], [number, number, number], [number, number, number]],
  ): boolean {
    const ptr = this.alloc(12 * 4);
    try {
      const values = new Int32Array(12);
      faces.forEach((face, role) => face.forEach((component, axis) => { values[role * 3 + axis] = component; }));
      this.heap.i32.set(values, ptr >>> 2);
      return this.ex.hua_set_program_faces(this.w, x | 0, y | 0, z | 0, ptr) === 1;
    } finally {
      this.ex.hua_free(ptr, 12 * 4);
    }
  }

  getLight(x: number, y: number, z: number): number {
    return this.ex.hua_get_light(this.w, x | 0, y | 0, z | 0);
  }

  getTemp(x: number, y: number, z: number): number {
    return this.ex.hua_get_temp(this.w, x | 0, y | 0, z | 0);
  }

  /** V11 coarse atmospheric mass and declared humidity index at a voxel. */
  vapour(x: number, y: number, z: number): { massGrams: bigint; humidityPermille: number } | null {
    const ptr = this.alloc(2 * 8);
    try {
      if (this.ex.hua_vapour_read(this.w, x | 0, y | 0, z | 0, ptr, 2) !== 2) return null;
      const view = new DataView(this.heap.u8.buffer, ptr, 2 * 8);
      return {
        massGrams: view.getBigUint64(0, true),
        humidityPermille: Number(view.getBigUint64(8, true)),
      };
    } finally {
      this.ex.hua_free(ptr, 2 * 8);
    }
  }

  vapourTotal(): bigint {
    return BigInt.asUintN(64, this.ex.hua_vapour_total(this.w));
  }

  /** The declared wind/rise/period configuration, or null on an ABI refusal. */
  vapourConfig(): number[] | null {
    const stride = this.ex.hua_vapour_config_stride();
    const ptr = this.alloc(stride * 4);
    try {
      if (this.ex.hua_vapour_config(ptr, stride) !== stride) return null;
      return Array.from(this.heap.i32.slice(ptr >>> 2, (ptr >>> 2) + stride));
    } finally {
      this.ex.hua_free(ptr, stride * 4);
    }
  }

  /** V12 cloud/rain state at a voxel. Packets are whole water voxels. */
  weather(x: number, y: number, z: number): {
    phase: number;
    packets: number;
    cloudTicksLeft: number;
    aux: number;
  } | null {
    const ptr = this.alloc(4 * 8);
    try {
      if (this.ex.hua_weather_read(this.w, x | 0, y | 0, z | 0, ptr, 4) !== 4) return null;
      const view = new DataView(this.heap.u8.buffer, ptr, 4 * 8);
      return {
        phase: Number(view.getBigUint64(0, true)),
        packets: Number(view.getBigUint64(8, true)),
        cloudTicksLeft: Number(view.getBigUint64(16, true)),
        aux: Number(view.getBigUint64(24, true)),
      };
    } finally {
      this.ex.hua_free(ptr, 4 * 8);
    }
  }

  weatherTotal(): bigint {
    return BigInt.asUintN(64, this.ex.hua_weather_total(this.w));
  }

  waterAccount(): bigint {
    return BigInt.asUintN(64, this.ex.hua_water_account(this.w));
  }

  weatherConfig(): number[] | null {
    const stride = this.ex.hua_weather_config_stride();
    const ptr = this.alloc(stride * 4);
    try {
      if (this.ex.hua_weather_config(ptr, stride) !== stride) return null;
      return Array.from(this.heap.i32.slice(ptr >>> 2, (ptr >>> 2) + stride));
    } finally {
      this.ex.hua_free(ptr, stride * 4);
    }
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

  /** Full resident-state hash, including the canonical declaration table when present. */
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
    let ptr = 0;
    try {
      ptr = this.alloc(cap);
      let need = this.ex.hua_save(this.w, ptr, cap);
      if (need > cap) {
        this.ex.hua_free(ptr, cap);
        ptr = 0;
        cap = need;
        ptr = this.alloc(cap);
        need = this.ex.hua_save(this.w, ptr, cap);
      }
      // Zero is the kernel's empty/invalid serialization result, not a valid
      // HUA file. A second short result must never be sliced as a valid save.
      if (need === 0 || need > cap) throw new Error(`WASM save failed (required ${need} bytes, capacity ${cap})`);
      return this.heap.u8.slice(ptr, ptr + need);
    } finally {
      if (ptr !== 0) this.ex.hua_free(ptr, cap);
    }
  }

  load(bytes: Uint8Array): boolean {
    if (bytes.length === 0) return false;
    const ptr = this.alloc(bytes.length);
    try {
      this.heap.u8.set(bytes, ptr);
      const ok = this.ex.hua_load(this.w, ptr, bytes.length);
      // The save header carries the seed at byte 4 (see save.rs).
      if (ok) this.seed = new DataView(bytes.buffer, bytes.byteOffset).getUint32(4, true);
      return ok !== 0;
    } finally {
      this.ex.hua_free(ptr, bytes.length);
    }
  }
}
