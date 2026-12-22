// Kernel performance measurement in Node: world creation, chunk generate+mesh,
// simulation ticks, and save/load. GPU frame rate can only be measured in a
// browser; this pins the CPU-side costs the frame budget depends on.
import { readFileSync } from 'node:fs';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;
const mem = () => ex.memory.buffer;
const now = () => performance.now();
const fmt = (ms) => `${ms.toFixed(1)} ms`;

function timed(label, fn) {
  const t0 = now();
  const out = fn();
  const ms = now() - t0;
  console.log(`${label.padEnd(46)} ${fmt(ms)}`);
  return [out, ms];
}

// World creation (seed + spawn neighbourhood generation + lighting).
const [w] = timed('world_new (seed 12345)', () => ex.hua_world_new(12345));

// Generate + mesh a 5x5 column neighbourhood (5x5x6 = 150 chunks), the
// volume a render distance of 2 covers; extrapolate to 5 (11x11x6 = 726).
let meshBytes = 0;
let tris = 0;
const [, tMesh] = timed('ensure+mesh 150 chunks (r=2)', () => {
  const cap = 1 << 20;
  const p = ex.hua_alloc(cap);
  for (let cz = -2; cz <= 2; cz++) {
    for (let cx = -2; cx <= 2; cx++) {
      for (let cy = 0; cy < 6; cy++) {
        ex.hua_ensure_chunk(w, cx, cy, cz);
        const need = ex.hua_mesh_chunk(w, cx, cy, cz, p, cap);
        const dv = new DataView(mem(), p, 16);
        meshBytes += need;
        tris += (dv.getUint32(4, true) + dv.getUint32(12, true)) / 3;
      }
    }
  }
  ex.hua_free(p, cap);
});
console.log(`  -> ${(tris | 0).toLocaleString()} tris in ${(meshBytes / 1024).toFixed(0)} KB; ` +
  `est. ${(tMesh / 150 * 726).toFixed(0)} ms to stream r=5 from cold`);

// Simulation ticks around the player.
ex.hua_world_set_player(w, 0, 0);
timed('tick x600 (sim near player)', () => { for (let i = 0; i < 600; i++) ex.hua_tick(w, 1); });

// Save + load.
const [saveBytes] = timed('save (fresh world)', () => {
  const need = ex.hua_save(w, 0, 0);
  const p = ex.hua_alloc(need);
  ex.hua_save(w, p, need);
  const bytes = new Uint8Array(mem(), p, need).slice();
  ex.hua_free(p, need);
  return bytes;
});
console.log(`  -> save size ${saveBytes.length} B (fresh world: header only, deltas empty)`);
timed('load into new world', () => {
  const w2 = ex.hua_world_new(1);
  const p = ex.hua_alloc(saveBytes.length);
  new Uint8Array(mem(), p, saveBytes.length).set(saveBytes);
  ex.hua_load(w2, p, saveBytes.length);
  ex.hua_free(p, saveBytes.length);
  ex.hua_world_free(w2);
});

// Dirty-chunk remesh cost (the per-edit frame cost): set + relight + mesh x20.
let p = ex.hua_alloc(1 << 20);
timed('set+relight+mesh x20 (one edit)', () => {
  for (let i = 0; i < 20; i++) {
    ex.hua_set_block(w, 3, 55, 3, 1);
    ex.hua_relight(w, 0, 3, 0);
    ex.hua_mesh_chunk(w, 0, 3, 0, p, 1 << 20);
    ex.hua_set_block(w, 3, 55, 3, 0);
  }
});
ex.hua_free(p, 1 << 20);
ex.hua_world_free(w);
console.log('\nPERF OK');
