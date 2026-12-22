// JS↔WASM boundary. One direction only: TS calls Rust, Rust returns scalars or
// writes into a caller-provided buffer. See docs/ENGINE.md §8.

export interface MeshData {
  solidVerts: Uint8Array;
  solidIndices: Uint32Array;
  blendVerts: Uint8Array;
  blendIndices: Uint32Array;
}

interface Exports {
  memory: WebAssembly.Memory;
  hua_version(): number;
  hua_alloc(n: number): number;
  hua_free(p: number, n: number): void;
  hua_chunk_size(): number;
  hua_world_height(): number;
  hua_world_chunks_x(): number;
  hua_world_chunks_z(): number;
  hua_world_chunks_y(): number;
  hua_block_count(): number;
  hua_block_colors(ptr: number, n: number): void;
  hua_block_tiles(ptr: number, n: number): void;
  hua_block_emissive(ptr: number, n: number): void;
  hua_block_flags(ptr: number, n: number): void;
  hua_world_new(seed: number): number;
  hua_world_free(w: number): void;
  hua_world_set_player(w: number, x: number, z: number): void;
  hua_spawn(w: number, out: number): void;
  hua_height(w: number, x: number, z: number): number;
  hua_get_block(w: number, x: number, y: number, z: number): number;
  hua_set_block(w: number, x: number, y: number, z: number, id: number): number;
  hua_get_light(w: number, x: number, y: number, z: number): number;
  hua_get_temp(w: number, x: number, y: number, z: number): number;
  hua_ensure_chunk(w: number, cx: number, cy: number, cz: number): void;
  hua_relight(w: number, cx: number, cy: number, cz: number): void;
  hua_chunk_dirty(w: number, cx: number, cy: number, cz: number): number;
  hua_clear_dirty(w: number, cx: number, cy: number, cz: number): void;
  hua_tick(w: number, n: number): void;
  hua_mesh_chunk(w: number, cx: number, cy: number, cz: number, out: number, cap: number): number;
  hua_save(w: number, out: number, cap: number): number;
  hua_load(w: number, ptr: number, len: number): number;
  hua_world_hash(w: number): number;
}

export class HuaKernel {
  readonly ex: Exports;
  w = 0;
  readonly seed: number;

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
    return k;
  }

  get memory(): WebAssembly.Memory {
    return this.ex.memory;
  }

  // ------------------------------------------------------------ materials
  /** RGB triplets per block id. */
  blockColors(): Uint8Array {
    const n = this.ex.hua_block_count();
    const p = this.ex.hua_alloc(n * 3);
    this.ex.hua_block_colors(p, n);
    const out = new Uint8Array(this.memory.buffer, p, n * 3).slice();
    this.ex.hua_free(p, n * 3);
    return out;
  }

  /** (top, side, bottom) tile index per block id. */
  blockTiles(): Uint8Array {
    const n = this.ex.hua_block_count();
    const p = this.ex.hua_alloc(n * 3);
    this.ex.hua_block_tiles(p, n);
    const out = new Uint8Array(this.memory.buffer, p, n * 3).slice();
    this.ex.hua_free(p, n * 3);
    return out;
  }

  blockEmissive(): Uint8Array {
    const n = this.ex.hua_block_count();
    const p = this.ex.hua_alloc(n);
    this.ex.hua_block_emissive(p, n);
    const out = new Uint8Array(this.memory.buffer, p, n).slice();
    this.ex.hua_free(p, n);
    return out;
  }

  /** 1 solid, 2 opaque, 4 blend, 8 liquid, 16 gravity, 32 plant. */
  blockFlags(): Uint8Array {
    const n = this.ex.hua_block_count();
    const p = this.ex.hua_alloc(n);
    this.ex.hua_block_flags(p, n);
    const out = new Uint8Array(this.memory.buffer, p, n).slice();
    this.ex.hua_free(p, n);
    return out;
  }

  // ------------------------------------------------------------ world
  spawn(): [number, number, number] {
    const p = this.ex.hua_alloc(12);
    this.ex.hua_spawn(this.w, p);
    const v = new Int32Array(this.memory.buffer, p, 3);
    const out: [number, number, number] = [v[0], v[1], v[2]];
    this.ex.hua_free(p, 12);
    return out;
  }

  height(x: number, z: number): number {
    return this.ex.hua_height(this.w, x | 0, z | 0);
  }

  getBlock(x: number, y: number, z: number): number {
    return this.ex.hua_get_block(this.w, x | 0, y | 0, z | 0);
  }

  setBlock(x: number, y: number, z: number, id: number): number {
    return this.ex.hua_set_block(this.w, x | 0, y | 0, z | 0, id | 0);
  }

  getLight(x: number, y: number, z: number): number {
    return this.ex.hua_get_light(this.w, x | 0, y | 0, z | 0);
  }

  getTemp(x: number, y: number, z: number): number {
    return this.ex.hua_get_temp(this.w, x | 0, y | 0, z | 0);
  }

  ensureChunk(cx: number, cy: number, cz: number): void {
    this.ex.hua_ensure_chunk(this.w, cx | 0, cy | 0, cz | 0);
  }

  relight(cx: number, cy: number, cz: number): void {
    this.ex.hua_relight(this.w, cx | 0, cy | 0, cz | 0);
  }

  isDirty(cx: number, cy: number, cz: number): boolean {
    return this.ex.hua_chunk_dirty(this.w, cx | 0, cy | 0, cz | 0) !== 0;
  }

  clearDirty(cx: number, cy: number, cz: number): void {
    this.ex.hua_clear_dirty(this.w, cx | 0, cy | 0, cz | 0);
  }

  setPlayer(x: number, z: number): void {
    this.ex.hua_world_set_player(this.w, x | 0, z | 0);
  }

  tick(n: number): void {
    this.ex.hua_tick(this.w, n);
  }

  hash(): number {
    return this.ex.hua_world_hash(this.w);
  }

  // ------------------------------------------------------------ meshing
  meshChunk(cx: number, cy: number, cz: number): MeshData | null {
    const cap0 = 1 << 20;
    let ptr = this.ex.hua_alloc(cap0);
    let need = this.ex.hua_mesh_chunk(this.w, cx, cy, cz, ptr, cap0);
    if (need === 0) {
      this.ex.hua_free(ptr, cap0);
      return null;
    }
    if (need > cap0) {
      this.ex.hua_free(ptr, cap0);
      ptr = this.ex.hua_alloc(need);
      this.ex.hua_mesh_chunk(this.w, cx, cy, cz, ptr, need);
    }
    // Create the view immediately: a later alloc may grow (and detach) memory.
    const bytes = new Uint8Array(this.memory.buffer, ptr, need).slice();
    this.ex.hua_free(ptr, need > cap0 ? need : cap0);

    const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const sv = dv.getUint32(0, true);
    const si = dv.getUint32(4, true);
    const bv = dv.getUint32(8, true);
    const bi = dv.getUint32(12, true);
    let off = 16;
    const solidVerts = bytes.subarray(off, off + sv * 16);
    off += sv * 16;
    const solidIndices = new Uint32Array(bytes.buffer, bytes.byteOffset + off, si).slice();
    off += si * 4;
    const blendVerts = bytes.subarray(off, off + bv * 16);
    off += bv * 16;
    const blendIndices = new Uint32Array(bytes.buffer, bytes.byteOffset + off, bi).slice();
    return { solidVerts, solidIndices, blendVerts, blendIndices };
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
    const out = new Uint8Array(this.memory.buffer, ptr, need).slice();
    this.ex.hua_free(ptr, cap);
    return out;
  }

  load(bytes: Uint8Array): boolean {
    const ptr = this.ex.hua_alloc(bytes.length);
    new Uint8Array(this.memory.buffer, ptr, bytes.length).set(bytes);
    const ok = this.ex.hua_load(this.w, ptr, bytes.length);
    this.ex.hua_free(ptr, bytes.length);
    return ok !== 0;
  }
}
