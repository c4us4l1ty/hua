// Load the built kernel in Node and assert the core properties against the real C ABI.
import { readFileSync } from 'node:fs';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;
const mem = () => ex.memory.buffer;

let fail = 0;
const ok = (name, cond) => {
  console.log(`${cond ? 'PASS' : 'FAIL'}  ${name}`);
  if (!cond) fail++;
};

ok(`chunk_size = 16`, ex.hua_chunk_size() === 16);
ok(`version = ${ex.hua_version()}`, ex.hua_version() === 1);
ok(`block_count = ${ex.hua_block_count()}`, ex.hua_block_count() === 27);

function newWorld(seed) {
  const w = ex.hua_world_new(seed);
  if (!w) throw new Error('hua_world_new null');
  return w;
}

// Material flags: 1 solid, 2 opaque, 4 blend, 8 liquid, 16 gravity, 32 plant.
{
  const p = ex.hua_alloc(27);
  ex.hua_block_flags(p, 27);
  const flags = new Uint8Array(mem(), p, 27).slice();
  ex.hua_free(p, 27);
  ok('bedrock solid+opaque', (flags[20] & 3) === 3);
  ok('air neither', flags[0] === 0);
  ok('water liquid, not solid', (flags[5] & 8) !== 0 && (flags[5] & 1) === 0);
  ok('glass blend, not opaque', (flags[14] & 4) !== 0 && (flags[14] & 2) === 0);
}

// Determinism: same seed -> same hash of resident world; different seed differs.
let w = newWorld(12345);
const h1 = ex.hua_world_hash(w);
let w2 = newWorld(12345);
const h2 = ex.hua_world_hash(w2);
ok('same seed -> same hash', h1 === h2);
let w3 = newWorld(999);
ok('different seed -> different hash', ex.hua_world_hash(w3) !== h1);
ex.hua_world_free(w2);
ex.hua_world_free(w3);

// Spawn above ground, not inside a solid.
{
  const p = ex.hua_alloc(12);
  ex.hua_spawn(w, p);
  const sp = new Int32Array(mem(), p, 3).slice();
  ex.hua_free(p, 12);
  const h = ex.hua_height(w, sp[0], sp[2]);
  ok(`spawn y=${sp[1]} >= height ${h}`, sp[1] > h);
  const atSpawn = ex.hua_get_block(w, sp[0], sp[1], sp[2]);
  ok('spawn cell is air', atSpawn === 0);
}

// Bedrock floor, air sky.
ok('bedrock at y=0', ex.hua_get_block(w, 0, 0, 0) === 20);
ok('air at y=90', ex.hua_get_block(w, 0, 90, 0) === 0);

// Ensure + mesh a chunk: header sv,si,bv,bi then packed data.
{
  ex.hua_ensure_chunk(w, 0, 2, 0);
  const cap = 1 << 20;
  const p = ex.hua_alloc(cap);
  const need = ex.hua_mesh_chunk(w, 0, 2, 0, p, cap);
  const dv = new DataView(mem(), p, Math.min(need, cap));
  const sv = dv.getUint32(0, true), si = dv.getUint32(4, true);
  const bv = dv.getUint32(8, true), bi = dv.getUint32(12, true);
  ok(`mesh solid verts > 0 (${sv})`, sv > 0);
  ok('mesh solid indices multiple of 3', si % 3 === 0 && si > 0);
  ok(`mesh total size fits cap (${need} <= ${cap})`, need <= cap);
  ok('mesh blend indices multiple of 3', bi % 3 === 0);
  ok('mesh length consistent', need === 16 + sv * 16 + si * 4 + bv * 16 + bi * 4);
  ex.hua_free(p, cap);
}

// Set block + sky light.
ex.hua_set_block(w, 0, 60, 0, 1);
ok('set stone', ex.hua_get_block(w, 0, 60, 0) === 1);
ok(`sky light above terrain = ${ex.hua_get_light(w, 0, 60, 0)}`, ex.hua_get_light(w, 0, 60, 0) === 15);
ex.hua_set_block(w, 0, 60, 0, 0);

// Save/load round trip (seed + deltas into a fresh world).
{
  ex.hua_set_block(w, 5, 50, 5, 11); // planks
  const need = ex.hua_save(w, 0, 0);
  const p = ex.hua_alloc(need);
  ex.hua_save(w, p, need);
  const bytes = new Uint8Array(mem(), p, need).slice();
  ex.hua_free(p, need);
  ok('save magic HUA1', bytes[0] === 0x48 && bytes[1] === 0x55 && bytes[2] === 0x41 && bytes[3] === 0x31);

  const wl = newWorld(12345);
  const lp = ex.hua_alloc(bytes.length);
  new Uint8Array(mem(), lp, bytes.length).set(bytes);
  const loaded = ex.hua_load(wl, lp, bytes.length);
  ex.hua_free(lp, bytes.length);
  ok('load returns 1', loaded === 1);
  ok('load restored placed block', ex.hua_get_block(wl, 5, 50, 5) === 11);
  ex.hua_world_free(wl);
}
ex.hua_world_free(w);

// Ticking a quiet world is stable (hash unchanged).
{
  const wq = newWorld(4242);
  const before = ex.hua_world_hash(wq);
  for (let i = 0; i < 60; i++) ex.hua_tick(wq, 1);
  ok('quiet world stable under tick', ex.hua_world_hash(wq) === before);
  ex.hua_world_free(wq);
}

// Fire: lava ignites planks, fire consumes them.
{
  const wf = newWorld(7);
  const fy = ex.hua_height(wf, 4, 4) + 1;
  ex.hua_set_block(wf, 4, fy, 4, 16); // lava
  ex.hua_set_block(wf, 4, fy + 1, 4, 11); // planks
  ex.hua_set_block(wf, 4, fy + 2, 4, 11);
  ex.hua_world_set_player(wf, 4, 4);
  let burned = false;
  for (let i = 0; i < 240; i++) {
    ex.hua_tick(wf, 1);
    const b = ex.hua_get_block(wf, 4, fy + 1, 4);
    if (b === 0 || b === 17 || b === 25) { burned = true; break; } // air/fire/ash
  }
  ok(`fire spread/consume toward (burned=${burned})`, burned);
  ex.hua_world_free(wf);
}

// Water flows sideways across a built platform.
{
  const ww = newWorld(7);
  const by = 60;
  for (let dx = -3; dx <= 3; dx++)
    for (let dz = -3; dz <= 3; dz++)
      ex.hua_set_block(ww, 8 + dx, by, 8 + dz, 1); // stone platform
  ex.hua_world_set_player(ww, 8, 8);
  ex.hua_set_block(ww, 8, by + 1, 8, 5); // water on the platform
  let spread = false;
  for (let i = 0; i < 120 && !spread; i++) {
    ex.hua_tick(ww, 1);
    for (let dx = -2; dx <= 2 && !spread; dx++)
      for (let dz = -2; dz <= 2 && !spread; dz++)
        if ((dx || dz) && ex.hua_get_block(ww, 8 + dx, by + 1, 8 + dz) === 5) spread = true;
  }
  ok(`water flows (${spread ? 'spread' : 'stayed'})`, spread);
  ex.hua_world_free(ww);
}

console.log(fail === 0 ? '\nKERNEL OK' : `\n${fail} FAILURES`);
process.exit(fail === 0 ? 0 : 1);
