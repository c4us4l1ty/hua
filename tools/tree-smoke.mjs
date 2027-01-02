// V6 seed -> sapling -> complete tree gate against the real WASM kernel.
import { readFileSync } from 'node:fs';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;
const mem = () => ex.memory.buffer;
let fail = 0;
const ok = (name, condition) => {
  console.log(`${condition ? 'PASS' : 'FAIL'}  ${name}`);
  if (!condition) fail++;
};

const SKY = 60;
const ROOT = [0, SKY + 1, 0];
function newWorld(seed = 7) {
  const w = ex.hua_world_new(seed);
  if (!w) throw new Error('hua_world_new null');
  for (let cz = -1; cz <= 1; cz++) for (let cx = -1; cx <= 1; cx++) ex.hua_ensure_chunk(w, cx, 0, cz);
  return w;
}
function clearCrown(w) {
  // A controlled volume, above the platform and below the world ceiling.
  for (let dz = -6; dz <= 6; dz++) for (let dx = -6; dx <= 6; dx++) {
    for (let y = SKY + 1; y <= SKY + 14; y++) ex.hua_set_block(w, dx, y, dz, 0);
  }
  for (let dz = -3; dz <= 3; dz++) for (let dx = -3; dx <= 3; dx++) {
    ex.hua_set_block(w, dx, SKY, dz, 1); // stone prevents tallgrass spread
  }
}
function relight(w) {
  for (let cy = 0; cy < 6; cy++) ex.hua_relight(w, 0, cy, 0);
}
function treeFixture(seed = 7, sterile = false) {
  const w = newWorld(seed);
  ex.hua_world_set_player(w, 0, 0);
  clearCrown(w);
  ex.hua_set_block(w, 0, SKY, 0, sterile ? 1 : 2);
  if (!sterile) ex.hua_set_soil(w, 0, SKY, 0, 255, 255);
  ex.hua_set_block(w, ...ROOT, 22);
  relight(w);
  return w;
}
function treeCells(w) {
  let logs = 0, leaves = 0;
  for (let dz = -6; dz <= 6; dz++) for (let dx = -6; dx <= 6; dx++) {
    for (let y = SKY + 1; y <= SKY + 14; y++) {
      const id = ex.hua_get_block(w, dx, y, dz);
      if (id === 6) logs++;
      if (id === 7) leaves++;
    }
  }
  return { logs, leaves };
}

{
  const a = treeFixture();
  const b = treeFixture();
  ok('V6 fixture has daylight', ex.hua_get_light(a, ...ROOT) >= 8);
  ex.hua_tick(a, 400);
  ex.hua_tick(b, 400);
  const cells = treeCells(a);
  ok(`V6 seed becomes a complete tree (logs=${cells.logs}, leaves=${cells.leaves})`,
    ex.hua_get_block(a, ...ROOT) === 6 && cells.logs > 0 && cells.leaves > 0);
  ok('V6 identical fixtures have identical resident state',
    BigInt.asUintN(64, BigInt(ex.hua_state_hash(a))) === BigInt.asUintN(64, BigInt(ex.hua_state_hash(b))));
  ex.hua_world_free(a);
  ex.hua_world_free(b);
}

{
  const w = treeFixture(7, true);
  ex.hua_tick(w, 400);
  const cells = treeCells(w);
  ok('V6 sterile stone plot stays bare', ex.hua_get_block(w, ...ROOT) === 22 && cells.logs === 0 && cells.leaves === 0);
  ex.hua_world_free(w);
}

{
  // Adult voxels outside the composed arrival may not be placed by worldgen.
  // The distant backdrop has its own presentation-only forest and is not scanned.
  const w = ex.hua_world_new(12345);
  const spawn = ex.hua_alloc(12);
  ex.hua_spawn(w, spawn);
  const [ax, , az] = new Int32Array(mem(), spawn, 3).slice();
  ex.hua_free(spawn, 12);
  let procedural = 0;
  for (const cx of [-8, -4, 4]) for (const cz of [-8, -4, 4]) {
    if (Math.abs(cx * 16 - ax) < 48 && Math.abs(cz * 16 - az) < 48) continue;
    ex.hua_ensure_chunk(w, cx, 0, cz);
    for (let x = cx * 16; x < cx * 16 + 16; x++) {
      for (let z = cz * 16; z < cz * 16 + 16; z++) {
        for (let y = 0; y < 96; y++) {
          const id = ex.hua_get_block(w, x, y, z);
          if (id === 6 || id === 7) procedural++;
        }
      }
    }
  }
  ok(`V6 worldgen places no procedural adult trees (${procedural} tree cells)`, procedural === 0);
  ex.hua_world_free(w);
}

if (fail) process.exit(1);
console.log('TREE OK');
