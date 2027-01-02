// Load the built kernel in Node and assert the core properties against the real C ABI.
import { readFileSync } from 'node:fs';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;
const u64 = (v) => BigInt.asUintN(64, v);
const mem = () => ex.memory.buffer;

let fail = 0;
const ok = (name, cond) => {
  console.log(`${cond ? 'PASS' : 'FAIL'}  ${name}`);
  if (!cond) fail++;
};

ok(`chunk_size = 16`, ex.hua_chunk_size() === 16);
ok(`version = ${ex.hua_version()}`, ex.hua_version() === 1);
ok(`block_count = ${ex.hua_block_count()}`, ex.hua_block_count() === 36);
ok('golden export present (hua_golden_hash)', typeof ex.hua_golden_hash === 'function');
ok('closure exports present (hua_material_rows/hua_set_temp)',
  typeof ex.hua_material_rows === 'function' && typeof ex.hua_set_temp === 'function' && ex.hua_material_stride() === 24);
ok('scroll exports present (hua_state_hash/hua_player_state_hash)',
  typeof ex.hua_state_hash === 'function' && typeof ex.hua_player_state_hash === 'function');
ok('declaration export present (hua_declare_matter)', typeof ex.hua_declare_matter === 'function');
ok('world material exports present',
  typeof ex.hua_world_block_count === 'function' && typeof ex.hua_world_material_rows === 'function' &&
  typeof ex.hua_world_material_physics_rows === 'function' && typeof ex.hua_world_block_flags === 'function');

// Fixtures build around the origin, which need not be near where the player
// arrives, so its columns are made resident. Platforms stand at SKY, above any
// hill or tree there.
const SKY = 80;
function newWorld(seed) {
  const w = ex.hua_world_new(seed);
  if (!w) throw new Error('hua_world_new null');
  for (let cz = -1; cz <= 1; cz++) for (let cx = -1; cx <= 1; cx++) ex.hua_ensure_chunk(w, cx, 0, cz);
  return w;
}
function platform(w, x, z, y, id = 1, r = 3) {
  for (let dx = -r; dx <= r; dx++) for (let dz = -r; dz <= r; dz++) ex.hua_set_block(w, x + dx, y, z + dz, id);
}
function declare(w, source) {
  const bytes = new TextEncoder().encode(source);
  const p = ex.hua_alloc(bytes.length);
  new Uint8Array(mem(), p, bytes.length).set(bytes);
  const id = ex.hua_declare_matter(w, p, bytes.length);
  ex.hua_free(p, bytes.length);
  return id;
}
function saveBytes(w) {
  const need = ex.hua_save(w, 0, 0);
  const p = ex.hua_alloc(need);
  ex.hua_save(w, p, need);
  const bytes = new Uint8Array(mem(), p, need).slice();
  ex.hua_free(p, need);
  return bytes;
}
function loadBytes(w, bytes) {
  const p = ex.hua_alloc(bytes.length);
  new Uint8Array(mem(), p, bytes.length).set(bytes);
  const done = ex.hua_load(w, p, bytes.length);
  ex.hua_free(p, bytes.length);
  return done;
}
function findBytes(bytes, needle) {
  outer: for (let i = 0; i + needle.length <= bytes.length; i++) {
    for (let j = 0; j < needle.length; j++) if (bytes[i + j] !== needle[j]) continue outer;
    return i;
  }
  return -1;
}
// World::new makes the arrival columns resident; newWorld also makes the origin
// columns resident. Re-establish that exact set after a load before comparing
// the resident-set-dependent full-state hash.
function alignWorld(w) {
  const columns = new Set();
  for (let cz = -1; cz <= 1; cz++) for (let cx = -1; cx <= 1; cx++) columns.add(`${cx},${cz}`);
  const p = ex.hua_alloc(12);
  ex.hua_spawn(w, p);
  const spawn = new Int32Array(mem(), p, 3).slice();
  ex.hua_free(p, 12);
  const ax = Math.floor(spawn[0] / 16), az = Math.floor(spawn[2] / 16);
  for (let cz = -1; cz <= 1; cz++) for (let cx = -1; cx <= 1; cx++) columns.add(`${ax + cx},${az + cz}`);
  for (const column of columns) {
    const [cx, cz] = column.split(',').map(Number);
    for (let cy = 0; cy < 6; cy++) ex.hua_ensure_chunk(w, cx, cy, cz);
  }
  // Settle in the same order on both sides of the round trip.
  for (const column of columns) {
    const [cx, cz] = column.split(',').map(Number);
    for (let cy = 0; cy < 6; cy++) ex.hua_relight(w, cx, cy, cz);
  }
}
// Mesh layout (mesh.rs): 24-byte header, 20-byte vertices, 12-byte grass tufts.
function horizonValues(dv, offset) {
  const a = dv.getUint8(offset + 16), b = dv.getUint8(offset + 17);
  return [a & 15, a >> 4, b & 15, b >> 4].map((v) => v * 2 / 15);
}
function meshOf(w, cx, cy, cz) {
  const cap = ex.hua_mesh_chunk(w, cx, cy, cz, 0, 0);
  const p = ex.hua_alloc(cap);
  ex.hua_mesh_chunk(w, cx, cy, cz, p, cap);
  const bytes = new Uint8Array(mem(), p, cap).slice();
  ex.hua_free(p, cap);
  const dv = new DataView(bytes.buffer);
  const [sv, si, bv, bi, surfaces, tufts] = [0, 4, 8, 12, 16, 20].map((o) => dv.getUint32(o, true));
  return { dv, sv, si, bv, bi, surfaces, tufts, length: cap };
}

// Material flags: 1 solid, 2 opaque, 4 blend, 8 liquid, 16 gravity, 32 plant.
{
  const flagCount = ex.hua_block_count();
  const p = ex.hua_alloc(flagCount);
  ex.hua_block_flags(p, flagCount);
  const flags = new Uint8Array(mem(), p, flagCount).slice();
  ex.hua_free(p, flagCount);
  ok('bedrock solid+opaque', (flags[20] & 3) === 3);
  ok('air neither', flags[0] === 0);
  ok('water liquid, not solid', (flags[5] & 8) !== 0 && (flags[5] & 1) === 0);
  ok('glass blend, not opaque', (flags[14] & 4) !== 0 && (flags[14] & 2) === 0);
  ok('SELECT is exported as a solid information row', flagCount === 36 && (flags[35] & 1) !== 0 && (flags[35] & 2) === 0);
}

// Negative signed lengths must not become huge unsigned slice lengths.
{
  const p = ex.hua_alloc(64);
  new Uint8Array(mem(), p, 64).fill(0xa5);
  ex.hua_block_flags(p, -1);
  const bytes = new Uint8Array(mem(), p, 64).slice();
  ex.hua_free(p, 64);
  ok('negative flag-buffer length writes nothing', bytes.every((b) => b === 0xa5));
}

// Declaration is a real world-table operation, not a parser-only fixture.
{
  const wd = newWorld(12345);
  const source = 'name = abi-solid\nkind = solid\nsolid = true\nopaque = true\nhardness = 90\n';
  const id = declare(wd, source);
  ok(`declared id = ${id}`, id === 36);
  ex.hua_set_block(wd, 0, SKY, 0, id);
  ok('declared row can be placed and read back', ex.hua_get_block(wd, 0, SKY, 0) === id);
  ok('world block count includes declaration', ex.hua_world_block_count(wd) === 37);
  const rowPtr = ex.hua_alloc(37 * 24 * 4);
  const rowCount = ex.hua_world_material_rows(wd, rowPtr, 37 * 24 * 4);
  const rows = new Int32Array(mem(), rowPtr, rowCount * 24).slice();
  ex.hua_free(rowPtr, 37 * 24 * 4);
  ok('world material rows include declared row', rowCount === 37 && rows[36 * 24] === 36 && rows[36 * 24 + 1] === 1);
  const physicsPtr = ex.hua_alloc(37 * 12 * 8);
  const physicsCount = ex.hua_world_material_physics_rows(wd, physicsPtr, 37 * 12 * 8);
  const physics = new Float64Array(mem(), physicsPtr, physicsCount * 12).slice();
  ex.hua_free(physicsPtr, 37 * 12 * 8);
  ok('declared SI readings stay Unknown', physicsCount === 37 && Number.isNaN(physics[36 * 12]) && physics[36 * 12 + 2] === 4);
  ok('duplicate declaration refused', declare(wd, source) === -4);
  ok('built-in declaration name refused', declare(wd, 'name = stone\nkind = solid\n') === -4);
  ok('bad declaration refused', declare(wd, 'name = bad\nkind = plasma\n') === -3);

  // Canonical declaration reads are the client's source of truth. Querying a
  // short buffer must report the required size without writing a prefix.
  const canonical = 'name = abi-solid\nkind = solid\nsolid = true\nopaque = true\nhardness = 90\n'
    + 'conductivity = 0\nheat_capacity = 128\nemissive = 0\nflammable = 0\n';
  const canonicalBytes = new TextEncoder().encode(canonical);
  ok('world declaration count excludes built-ins', ex.hua_world_declaration_count(wd) === 1);
  const needed = ex.hua_world_declaration_source(wd, 0, 0, 0);
  ok('declaration source size query', needed === canonicalBytes.length);
  const shortPtr = ex.hua_alloc(4);
  new Uint8Array(mem(), shortPtr, 4).fill(0xa5);
  const shortResult = ex.hua_world_declaration_source(wd, 0, shortPtr, 4);
  const shortBytes = new Uint8Array(mem(), shortPtr, 4).slice();
  ex.hua_free(shortPtr, 4);
  ok('short declaration buffer writes nothing', shortResult === needed && shortBytes.every((b) => b === 0xa5));
  const sourcePtr = ex.hua_alloc(needed);
  const written = ex.hua_world_declaration_source(wd, 0, sourcePtr, needed);
  const actualSource = new TextDecoder().decode(new Uint8Array(mem(), sourcePtr, needed).slice());
  ex.hua_free(sourcePtr, needed);
  ok('canonical declaration source round-trip', written === needed && actualSource === canonical);
  ok('invalid declaration index refused', ex.hua_world_declaration_source(wd, 99, 0, 0) === -1);

  alignWorld(wd);
  const sealedHash = u64(ex.hua_state_hash(wd));
  const sealed = saveBytes(wd);
  ok('declared save uses HUA4', String.fromCharCode(...sealed.slice(0, 4)) === 'HUA4');
  const restored = newWorld(12345);
  ok('declared save loads', loadBytes(restored, sealed) === 1);
  alignWorld(restored);
  ok('declared cell and table survive load', ex.hua_get_block(restored, 0, SKY, 0) === id
    && ex.hua_world_block_count(restored) === 37);
  ok('declared save/load preserves full state hash', u64(ex.hua_state_hash(restored)) === sealedHash);
  const tampered = sealed.slice();
  const at = findBytes(tampered, new TextEncoder().encode('hardness = 90'));
  ok('declaration fixture is present', at >= 0);
  if (at >= 0) tampered[at + 'hardness = 90'.length - 1] = '1'.charCodeAt(0);
  const beforeCount = ex.hua_world_block_count(restored);
  ok('tampered declaration is refused atomically', loadBytes(restored, tampered) === 0
    && ex.hua_world_block_count(restored) === beforeCount
    && ex.hua_get_block(restored, 0, SKY, 0) === id);
  ex.hua_world_free(restored);
  ex.hua_world_free(wd);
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

// Mesh the chunk holding the ground at the origin.
{
  const m = meshOf(w, 0, ex.hua_height(w, 0, 0) >> 4, 0);
  ok(`mesh solid verts > 0 (${m.sv})`, m.sv > 0);
  ok('mesh solid indices multiple of 3', m.si % 3 === 0 && m.si > 0);
  ok('mesh blend indices multiple of 3', m.bi % 3 === 0);
  ok('mesh length consistent', m.length === 24 + m.sv * 20 + m.si * 4 + m.bv * 20 + m.bi * 4 + m.tufts * 12);
  ok('mesh surface indices are a whole prefix', m.surfaces % 3 === 0 && m.surfaces <= m.si);
}

// Set block + sky light.
ex.hua_set_block(w, 0, SKY, 0, 1);
ok('set stone', ex.hua_get_block(w, 0, SKY, 0) === 1);
ok(`sky light above terrain = ${ex.hua_get_light(w, 0, SKY, 0)}`, ex.hua_get_light(w, 0, SKY, 0) === 15);
ex.hua_set_block(w, 0, SKY, 0, 0);

// Save/load round trip (seed + deltas into a fresh world).
{
  ex.hua_set_block(w, 5, 50, 5, 11); // planks
  ex.hua_set_temp(w, 5, 50, 5, 900); // HUA3 deliberately does not serialise temperature
  const need = ex.hua_save(w, 0, 0);
  const p = ex.hua_alloc(need);
  ex.hua_save(w, p, need);
  const bytes = new Uint8Array(mem(), p, need).slice();
  ex.hua_free(p, need);
  ok('save magic HUA3', String.fromCharCode(...bytes.slice(0, 4)) === 'HUA3');

  const wl = newWorld(12345);
  const lp = ex.hua_alloc(bytes.length);
  new Uint8Array(mem(), lp, bytes.length).set(bytes);
  const loaded = ex.hua_load(wl, lp, bytes.length);
  ex.hua_free(lp, bytes.length);
  ok('load returns 1', loaded === 1);
  ok('load restored placed block', ex.hua_get_block(wl, 5, 50, 5) === 11);
  ok('HUA3 load keeps its documented temperature reset', ex.hua_get_temp(wl, 5, 50, 5) === 293);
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
  platform(ww, 8, 8, by);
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

// Heat diffusion: a stone block above lava gains temperature.
{
  const wh = newWorld(7);
  const by = ex.hua_height(wh, 8, 8) + 8; // open air, so the ground plays no part
  for (let x = 5; x <= 11; x++)
    for (let z = 5; z <= 11; z++) for (let y = by - 2; y <= by + 2; y++) ex.hua_set_block(wh, x, y, z, 0);
  ex.hua_set_block(wh, 8, by - 1, 8, 1); // stone pedestal
  ex.hua_set_block(wh, 8, by, 8, 16); // lava
  ex.hua_set_block(wh, 8, by + 1, 8, 1); // stone above the lava
  ex.hua_world_set_player(wh, 8, 8);
  const t0 = ex.hua_get_temp(wh, 8, by + 1, 8);
  for (let i = 0; i < 40; i++) ex.hua_tick(wh, 1);
  const t1 = ex.hua_get_temp(wh, 8, by + 1, 8);
  ok(`heat diffuses (stone ${t0}K -> ${t1}K)`, t1 > t0 + 80);
  ex.hua_world_free(wh);
}

// Heat capacity (D19): beside identical lava, stone out-warms water. Water's
// conductivity is higher (80 vs 60) but its thermal mass (255 vs 128) wins —
// under conductivity-only heat this ordering was reversed. A stone separator
// keeps the water from meeting the lava (which would flash it to steam);
// glass walls keep it from flowing away.
{
  function warmed(kind) {
    const w = newWorld(7);
    const by = ex.hua_height(w, 8, 8) + 8;
    for (let x = 5; x <= 11; x++)
      for (let z = 5; z <= 11; z++) for (let y = by - 3; y <= by + 3; y++) ex.hua_set_block(w, x, y, z, 0);
    ex.hua_set_block(w, 8, by - 1, 8, 1); // stone pedestal
    ex.hua_set_block(w, 8, by, 8, 16); // lava
    ex.hua_set_block(w, 8, by + 1, 8, 1); // stone separator
    if (kind === 5) {
      ex.hua_set_block(w, 7, by + 2, 8, 14);
      ex.hua_set_block(w, 9, by + 2, 8, 14);
      ex.hua_set_block(w, 8, by + 2, 7, 14);
      ex.hua_set_block(w, 8, by + 2, 9, 14);
    }
    ex.hua_set_block(w, 8, by + 2, 8, kind);
    ex.hua_world_set_player(w, 8, 8);
    for (let i = 0; i < 120; i++) ex.hua_tick(w, 1);
    const t = ex.hua_get_temp(w, 8, by + 2, 8);
    ex.hua_world_free(w);
    return t;
  }
  const tStone = warmed(1);
  const tWater = warmed(5);
  ok(`heat capacity: stone (${tStone}K) out-warms water (${tWater}K) beside lava`, tStone > tWater + 20 && tWater > 313);
}

// Melt is a row, not a special case (D19): glass (melt 0 = never) stays
// glass beside lava where ice (melt 274) melts away.
{
  const w = newWorld(7);
  const by = ex.hua_height(w, 8, 8) + 1;
  ex.hua_set_block(w, 8, by - 1, 8, 1);
  ex.hua_set_block(w, 9, by - 1, 8, 1);
  ex.hua_set_block(w, 8, by, 8, 14); // glass
  ex.hua_set_block(w, 9, by, 8, 16); // lava
  ex.hua_world_set_player(w, 8, 8);
  for (let i = 0; i < 120; i++) ex.hua_tick(w, 1);
  ok('glass beside lava never melts (its row says melt = 0)', ex.hua_get_block(w, 8, by, 8) === 14);
  ex.hua_world_free(w);
}

// Phase change: ice beside lava melts.
{
  const wp = newWorld(7);
  const by = ex.hua_height(wp, 8, 8) + 1;
  ex.hua_set_block(wp, 8, by - 1, 8, 1);
  ex.hua_set_block(wp, 9, by - 1, 8, 1);
  ex.hua_set_block(wp, 8, by, 8, 15); // ice
  ex.hua_set_block(wp, 9, by, 8, 16); // lava
  ex.hua_world_set_player(wp, 8, 8);
  let melted = false;
  for (let i = 0; i < 80 && !melted; i++) {
    ex.hua_tick(wp, 1);
    const b = ex.hua_get_block(wp, 8, by, 8);
    if (b === 5 || b === 18) melted = true; // water or steam
  }
  ok(`ice melts next to lava (${melted ? 'melted' : 'stayed ice'})`, melted);
  ex.hua_world_free(wp);
}

// Plant growth: a seed on soil in daylight grows; a floating seed never does.
{
  const wg = newWorld(7);
  const fy = ex.hua_height(wg, 4, 4) + 1;
  ex.hua_set_block(wg, 4, fy, 4, 2); // dirt soil
  ex.hua_set_block(wg, 4, fy + 1, 4, 22); // seed
  ex.hua_world_set_player(wg, 4, 4);
  let grew = false;
  for (let i = 0; i < 200 && !grew; i++) {
    ex.hua_tick(wg, 1);
    const b = ex.hua_get_block(wg, 4, fy + 1, 4);
    if (b === 23 || b === 24 || b === 21) grew = true; // plant1/plant2/tallgrass
  }
  ok(`seed on soil grows (${grew ? 'grew' : 'stayed seed'})`, grew);
  ex.hua_world_free(wg);

  const wn = newWorld(7);
  const ny = ex.hua_height(wn, 4, 4) + 1;
  ex.hua_set_block(wn, 4, ny + 4, 4, 22); // seed floating in air, no soil/water adjacent
  ex.hua_world_set_player(wn, 4, 4);
  for (let i = 0; i < 120; i++) ex.hua_tick(wn, 1);
  ok('seed without soil/water does not grow', ex.hua_get_block(wn, 4, ny + 4, 4) === 22);
  ex.hua_world_free(wn);
}

// V5 soil is explicit ABI state and persists through the soil-aware save.
{
  const ws = newWorld(7);
  const sy = 60;
  ex.hua_set_block(ws, 5, sy, 5, 2); // dirt
  ok('V5 soil ABI writes fertility and moisture', ex.hua_set_soil(ws, 5, sy, 5, 201, 77) === 1);
  const soil = ex.hua_alloc(2);
  ok('V5 soil ABI reads back', ex.hua_get_soil(ws, 5, sy, 5, soil) === 1
    && new Uint8Array(mem(), soil, 2)[0] === 201 && new Uint8Array(mem(), soil, 2)[1] === 77);
  ex.hua_free(soil, 2);
  const bytes = saveBytes(ws);
  ok('changed soil uses HUA5', String.fromCharCode(...bytes.slice(0, 4)) === 'HUA5');
  const wl = newWorld(7);
  ok('HUA5 soil save loads', loadBytes(wl, bytes) === 1);
  const restored = ex.hua_alloc(2);
  ex.hua_get_soil(wl, 5, sy, 5, restored);
  ok('HUA5 restores exact soil state', new Uint8Array(mem(), restored, 2)[0] === 201
    && new Uint8Array(mem(), restored, 2)[1] === 77);
  ex.hua_free(restored, 2);
  ex.hua_world_free(ws);
  ex.hua_world_free(wl);
}

// Nothing from nothing: a cell that moved must not undergo its old contents' laws,
// and a flame cannot heat anything past its own temperature.
{
  const floor = () => {
    const wf = newWorld(12345);
    ex.hua_world_set_player(wf, 0, 0);
    for (let z = -8; z <= 8; z++) for (let x = -8; x <= 8; x++) ex.hua_set_block(wf, x, 70, z, 14);
    return wf;
  };
  const count = (wf, id) => {
    let n = 0;
    for (let y = 60; y < 96; y++) for (let z = -16; z <= 16; z++) for (let x = -16; x <= 16; x++) if (ex.hua_get_block(wf, x, y, z) === id) n++;
    return n;
  };
  const ws = floor();
  for (let z = -5; z < 5; z++) for (let x = -5; x < 5; x++) ex.hua_set_block(ws, x, 72, z, 18);
  for (let i = 0; i < 60; i++) ex.hua_tick(ws, 1);
  const water = count(ws, 5) + count(ws, 18);
  ok(`100 steam never becomes more than 100 water (${water})`, water <= 100);
  ex.hua_world_free(ws);

  const wf = floor();
  ex.hua_set_block(wf, 0, 71, 0, 1);
  ex.hua_set_block(wf, 0, 72, 0, 17);
  for (let i = 0; i < 30; i++) ex.hua_tick(wf, 1);
  ok('a flame cannot melt stone', ex.hua_get_block(wf, 0, 71, 0) === 1);
  ex.hua_world_free(wf);
}

// Land is drawn smooth, but a block set by hand keeps its shape, and a save remembers.
{
  // Width along x of each of the two dirt blocks in chunk (0, 4, 0).
  const widths = (wm) => {
    const { dv, sv } = meshOf(wm, 0, 4, 0);
    const xs = [[], []];
    for (let i = 0; i < sv; i++) {
      const o = 24 + i * 20;
      if (dv.getUint8(o + 11) !== 2) continue;
      const x = dv.getInt16(o, true) / 1024;
      xs[x < 7 ? 0 : 1].push(x);
    }
    return xs.map((v) => (v.length ? Math.max(...v) - Math.min(...v) : 0));
  };
  const wm = newWorld(12345);
  ex.hua_place_block(wm, 3, 70, 3, 2);
  ex.hua_set_block(wm, 11, 70, 3, 2);
  const [hand, land] = widths(wm);
  ok(`a placed block keeps its width (${hand.toFixed(2)}), land is rounded (${land.toFixed(2)})`, hand > 0.8 && land < 0.5);

  const need = ex.hua_save(wm, 0, 0);
  const p = ex.hua_alloc(need);
  ex.hua_save(wm, p, need);
  const wl = newWorld(12345);
  ex.hua_load(wl, p, need);
  ex.hua_free(p, need);
  ok('loaded blocks keep their ids', ex.hua_get_block(wl, 3, 70, 3) === 2 && ex.hua_get_block(wl, 11, 70, 3) === 2);
  ok('a save remembers which were placed', Math.abs(widths(wl)[0] - hand) < 0.01);
  ex.hua_world_free(wm);
  ex.hua_world_free(wl);
}

// Digging by hand must leave a hole that can be seen: full depth, soil walls.
{
  console.log('digging');
  // A turf-topped slab in open air; the cell at (5,70,5) is emptied.
  const slab = () => {
    const w = newWorld(12345);
    for (let x = 1; x <= 9; x++) for (let z = 1; z <= 9; z++) {
      ex.hua_set_block(w, x, 69, z, 2);
      ex.hua_set_block(w, x, 70, z, 3);
    }
    return w;
  };
  const hole = (w) => {
    const { dv, sv } = meshOf(w, 0, 4, 0);
    let rim = -1e9, floor = 1e9;
    const walls = new Set();
    for (let i = 0; i < sv; i++) {
      const o = 24 + i * 20;
      const [x, y, z] = [0, 2, 4].map((k) => dv.getInt16(o + k, true) / 1024);
      if (Math.max(Math.abs(x - 5.5), Math.abs(z - 5.5)) > 0.55 || y < 5.9 || y > 7.1) continue;
      rim = Math.max(rim, y);
      floor = Math.min(floor, y);
      if (dv.getInt8(o + 9) === 0) walls.add(dv.getUint8(o + 11));
    }
    return { depth: rim - floor, walls: [...walls] };
  };
  const dug = slab();
  ex.hua_place_block(dug, 5, 70, 5, 0);
  const raw = slab();
  ex.hua_set_block(raw, 5, 70, 5, 0);
  const [a, b] = [hole(dug), hole(raw)];
  ok(`a dug block leaves a deep hole (${a.depth.toFixed(2)}), unshaped land only dimples (${b.depth.toFixed(2)})`, a.depth > 0.8 && b.depth < 0.6);
  ok('sod cut by digging shows soil on every wall', a.walls.length === 1 && a.walls[0] === 2);

  const need = ex.hua_save(dug, 0, 0);
  const p = ex.hua_alloc(need);
  ex.hua_save(dug, p, need);
  const back = newWorld(12345);
  ex.hua_load(back, p, need);
  ex.hua_free(p, need);
  ok('a save remembers the hole', Math.abs(hole(back).depth - a.depth) < 0.01);
  for (const w of [dug, raw, back]) ex.hua_world_free(w);
}

// Sun shadows: a wall towards sunrise (-x) raises only that horizon, and taking
// it down puts it back. Every chunk that could see the change is remeshed.
{
  const ws = newWorld(12345);
  platform(ws, 8, 8, SKY, 11, 4);
  const horizons = () => {
    const { dv, sv } = meshOf(ws, 0, 5, 0);
    for (let i = 0; i < sv; i++) {
      const o = 24 + i * 20;
      const [x, y, z] = [0, 2, 4].map((k) => dv.getInt16(o + k, true) / 1024);
      if (x === 8 && y === 1 && z === 8 && dv.getInt8(o + 9) > 0) return horizonValues(dv, o);
    }
    return null;
  };
  const open = horizons();
  for (let y = 1; y <= 6; y++) for (let z = 7; z <= 12; z++) ex.hua_set_block(ws, 4, SKY + y, z, 11);
  const walled = horizons();
  ok(`a wall to the west raises only the west horizon (${open} -> ${walled})`,
    !!open && !!walled && walled[3] > open[3] + 0.5
      && walled.slice(0, 3).every((v, i) => v === open[i]));
  ex.hua_clear_dirty(ws, 0, 5, 0);
  for (let y = 1; y <= 6; y++) for (let z = 7; z <= 12; z++) ex.hua_set_block(ws, 4, SKY + y, z, 0);
  ok('unshading marks the chunk for remeshing', ex.hua_chunk_dirty(ws, 0, 5, 0) === 1);
  ok('and the morning returns', String(horizons()) === String(open));
  ex.hua_world_free(ws);
}

// The far land: built from the seed alone, self-consistent.
{
  const far = (seed) => {
    const w = newWorld(seed);
    const n = ex.hua_far_mesh(w, 0, 0);
    const p = ex.hua_alloc(n);
    ex.hua_far_mesh(w, p, n);
    const bytes = new Uint8Array(mem(), p, n).slice();
    ex.hua_free(p, n);
    ex.hua_world_free(w);
    return bytes;
  };
  const a = far(12345);
  const dv = new DataView(a.buffer);
  const [tiles, verts, indices, trees] = [0, 4, 8, 12].map((o) => dv.getUint32(o, true));
  ok(`far land: ${tiles} tiles, ${indices / 3} tris, ${trees} trees`, tiles > 256 && trees > 1000);
  ok('far land length consistent', a.length === 16 + tiles * 44 + verts * 16 + indices * 4 + trees * 12);
  let inside = true;
  const at = 16 + tiles * 44 + verts * 16;
  for (let i = 0; i < indices; i++) if (dv.getUint32(at + i * 4, true) >= verts) inside = false;
  ok('far land indices in range', inside);
  ok('far land is deterministic', Buffer.compare(Buffer.from(a), Buffer.from(far(12345))) === 0);
}

// The player (player.rs): walking, falling, stepping up, the hand.
{
  const wp = newWorld(12345);
  for (let dz = -12; dz <= 12; dz++) for (let dx = -3; dx <= 3; dx++) ex.hua_set_block(wp, dx, SKY, dz, 1);
  const p = ex.hua_player_new(wp);
  const state = () => [...new Float64Array(mem(), ex.hua_player_state(p), 10)];
  const step = (keys) => [...new Int32Array(mem(), ex.hua_player_step(p, wp, keys, 0, 0, 1 / 60), 3)];
  ex.hua_player_set(p, 0.5, SKY + 4, 8.5, 0, 0, 0);
  let landings = 0;
  for (let i = 0; i < 90; i++) landings += step(0)[0] & 1;
  ok(`falls and lands once (${landings}) on the ground`, landings === 1 && state()[1] < SKY + 1.01 && state()[8] === 1);

  ex.hua_player_set(p, 0.5, SKY + 4, 8.5, 0, 0, 0);
  step(0);
  const freeFall = state();
  ok(`one free-fall step uses standard gravity (${freeFall[4].toFixed(6)} m/s)`,
    Math.abs(freeFall[4] + 9.80665 / 60) < 1e-6);

  ex.hua_player_set(p, 0.5, SKY + 1, 8.5, 0, 0, 0);
  let jumpTop = SKY + 1;
  step(16);
  for (let i = 0; i < 90; i++) {
    jumpTop = Math.max(jumpTop, state()[1]);
    step(0);
  }
  ok(`gravity-derived jump reaches its declared height (${(jumpTop - SKY - 1).toFixed(2)} m)`,
    jumpTop > SKY + 2.0 && jumpTop < SKY + 2.6);

  ex.hua_player_set(p, 0.5, SKY + 1, 8.5, 0, 0, 0);
  ex.hua_set_block(wp, 0, SKY + 1, 4, 1);
  let footsteps = 0, top = 0;
  for (let i = 0; i < 90; i++) { footsteps += (step(1)[0] >> 1) & 1; top = Math.max(top, state()[1]); }
  const z = state()[2];
  ok(`walks ${(8.5 - z).toFixed(1)} m north in 1.5 s, up a one-block step, heard ${footsteps} times`,
    Math.abs(8.5 - z - 7.8) < 0.3 && top > SKY + 1.9 && footsteps >= 3);
  ex.hua_player_set(p, 0.5, SKY + 1, 8.5, 0, -1.2, 0);
  const aim = () => { const at = ex.hua_player_aim(p, wp); return at ? [...new Int32Array(mem(), at, 6)] : null; };
  const hit = aim();
  const dug = [...new Int32Array(mem(), ex.hua_player_dig(p, wp), 4)];
  ok(`digs what it aims at (${dug})`, hit && dug[3] === 1 && ex.hua_get_block(wp, dug[0], dug[1], dug[2]) === 0 && hit[4] === 1);
  ex.hua_player_set(p, 0.5, SKY + 1, 8.5, 0, -0.8, 0); // past the hole, at sound ground
  const set = [...new Int32Array(mem(), ex.hua_player_place(p, wp, 8), 4)];
  ok('sets matter against the face aimed at', set[3] === 8 && ex.hua_get_block(wp, set[0], set[1], set[2]) === 8);
  ex.hua_player_set(p, 0.5, SKY + 1, 8.5, 0, -1.5, 0);
  ok('never sets matter inside itself', ex.hua_player_place(p, wp, 8) === 0);
  ex.hua_world_free(wp);
}

// What the camera sees (view.rs): streaming, the frame, eviction.
{
  const wv = newWorld(12345);
  const v = ex.hua_view_new();
  const p = ex.hua_player_new(wv);
  const [x, , z] = new Float64Array(mem(), ex.hua_player_state(p), 3);
  let meshed = 0, sound = true;
  for (let at; (at = ex.hua_view_stream(v, wv, x, z, 2)); meshed++) {
    const [, , , , mesh, len] = new Uint32Array(mem(), at, 6);
    const dv = new DataView(mem(), mesh, len);
    const [sv, si, bv, bi, , nt] = [0, 4, 8, 12, 16, 20].map((o) => dv.getUint32(o, true));
    sound &&= len === 24 + (sv + bv) * 20 + (si + bi) * 4 + nt * 12;
  }
  ok(`streams ${meshed} chunks in reach, each a sound mesh`, meshed === 5 * 5 * 6 && sound);
  ok('then has nothing left to do', ex.hua_view_stream(v, wv, x, z, 2) === 0);
  ok('the far land builds', ex.hua_view_far(v, wv) !== 0 && ex.hua_view_len(v) > 1000);
  ex.hua_view_release(v);
  const frame = (tod) => {
    const at = ex.hua_view_frame(v, p, 960, 540, tod, 2, 48, 1);
    const u = new Uint32Array(mem(), at), f = new Float32Array(mem(), at);
    return { u, f };
  };
  const { u, f } = frame(0.32);
  const [n, land, trees] = [u[73], u[74], u[75]];
  const eye = [f[32], f[33], f[34]];
  let product = 0;
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) {
    let s = 0;
    for (let k = 0; k < 4; k++) s += f[k * 4 + r] * f[16 + c * 4 + k];
    product = Math.max(product, Math.abs(s - (r === c ? 1 : 0)));
  }
  ok(`the camera's matrix has its inverse (${product.toExponential(0)})`, product < 1e-3);
  const distance = (slot) => {
    const column = Math.floor(slot / 6), at = [column % 16 - 8, slot % 6, Math.floor(column / 16) - 8];
    return at.reduce((s, c, i) => s + (c * 16 + 8 - eye[i]) ** 2, 0);
  };
  const order = Array.from({ length: n }, (_, i) => distance(u[76 + i * 6]));
  ok(`draws ${n} chunks nearest first, ${land} runs of far land, ${trees} of trees`,
    n > 20 && land > 0 && trees > 0 && order.every((d, i) => i === 0 || d >= order[i - 1]));
  const lit = [0.02, 0.26, 0.5, 0.74].map((t) => { const g = frame(t).f; return [g[41], Math.hypot(g[42], g[43], g[44])]; });
  ok('night at midnight, day at noon, the light always a direction',
    lit[0][0] > 0.99 && lit[2][0] < 0.01 && lit.every(([, len]) => Math.abs(len - 1) < 1e-5));

  const checkSolarFrame = (tod) => {
    const hourAngle = (tod - 0.5) * 360;
    const ptr = ex.hua_alloc(7 * 8);
    ex.hua_solar_state(80, 27.7, hourAngle, ptr, 7);
    const reading = new Float64Array(mem(), ptr, 7).slice();
    ex.hua_free(ptr, 7 * 8);
    const g = frame(tod).f;
    const az = reading[2] * Math.PI / 180, el = reading[1] * Math.PI / 180;
    const expected = [Math.sin(az) * Math.cos(el), Math.sin(el), -Math.cos(az) * Math.cos(el)];
    const directionError = Math.max(...expected.map((v, i) => Math.abs(v - g[42 + i])));
    const expectedSector = ((reading[2] % 360) + 360) % 360 / 90;
    ok(`frame ${tod} uses the scene solar direction and azimuth sector`,
      directionError < 2e-6 && Math.abs(g[70] - expectedSector) < 2e-5);
  };
  checkSolarFrame(0.32);
  checkSolarFrame(0.5);

  const gone = new Uint32Array(mem(), ex.hua_view_evict(v, x + 200, z, 2));
  ok(`leaving the valley drops every chunk (${gone[0]})`, gone[0] === meshed);
  ex.hua_world_free(wv);
}

// Particles, paintings and sounds.
{
  const ps = ex.hua_particles_new(1);
  ex.hua_particles_burst(ps, 0, 0, 0, 0, 1, 1, 1);
  ok('a break throws 20 motes', ex.hua_particles_count(ps) === 20);
  for (let i = 0; i < 200; i++) ex.hua_particles_burst(ps, 0, 0, 0, 0, 1, 1, 1);
  ok('the pool is bounded', ex.hua_particles_count(ps) === 2048);
  for (let i = 0; i < 90; i++) ex.hua_particles_update(ps, 1 / 60);
  ok('and they die', ex.hua_particles_count(ps) === 0);

  const v = ex.hua_view_new();
  const paint = (seed, which) => {
    const at = ex.hua_view_texture(v, seed, which);
    return Buffer.from(new Uint8Array(mem(), at, ex.hua_view_len(v))); // a copy
  };
  const [grain, sprites, cloud] = [0, 1, 2].map((w) => paint(12345, w));
  const size = (t) => [t.readUInt32LE(0), t.readUInt32LE(4)];
  ok(`paints grain ${size(grain)}, sprites ${size(sprites)}, cloud ${size(cloud)}`,
    String([size(grain), size(sprites), size(cloud)]) === '256,1,512,6,256,1' &&
    sprites.length === 8 + [512, 256, 128, 64, 32, 16].reduce((n, s) => n + s * s * 4, 0));
  ok('paintings follow the seed', paint(12345, 1).equals(sprites) && !paint(999, 1).equals(sprites));

  const n = 48000, ptr = ex.hua_alloc(n * 4);
  ex.hua_synth_noise(1, ptr, n);
  const noise = new Float32Array(mem(), ptr, n).slice();
  ok('noise fills [-1, 1]', Math.max(...noise) > 0.99 && Math.min(...noise) < -0.99 && noise.every((s) => Math.abs(s) <= 1));
  ex.hua_synth_pluck(1, n, 440, ptr, n);
  const string = new Float32Array(mem(), ptr, n);
  const loud = (from) => Math.sqrt(string.slice(from, from + 4800).reduce((s, x) => s + x * x, 0) / 4800);
  ok(`a plucked string rings and fades (${loud(0).toFixed(2)} -> ${loud(n - 4800).toFixed(4)})`,
    loud(0) > 0.05 && loud(n - 4800) < loud(0) / 4);
  ex.hua_free(ptr, n * 4);
}

// Only the ground round the player is woken each tick, so whatever has a clock
// of its own must keep itself awake.
{
  const lava = [0, 1, 2].map((phase) => {
    const w = newWorld(12345);
    ex.hua_world_set_player(w, 100, 100);
    ex.hua_tick(w, phase); // lava moves every third tick
    ex.hua_set_block(w, 0, SKY + 10, 0, 16);
    ex.hua_tick(w, 60);
    const at = ex.hua_get_block(w, 0, SKY + 10, 0);
    ex.hua_world_free(w);
    return at;
  });
  ok(`lava let go in mid-air falls, however far the player (${lava})`, lava.every((id) => id !== 16));

  const w = newWorld(12345);
  ex.hua_world_set_player(w, 100, 100);
  platform(w, 0, 0, SKY, 2);
  ex.hua_set_block(w, 0, SKY + 1, 0, 22);
  ex.hua_tick(w, 400);
  ok('a seed grows into a tree with nobody near', ex.hua_get_block(w, 0, SKY + 1, 0) === 6);
  // Mature wood does not fall when its soil is dug. Put a sapling back to
  // pin the pre-existing support rule without confusing it with a tree trunk.
  ex.hua_set_block(w, 0, SKY + 1, 0, 21);
  ex.hua_set_block(w, 0, SKY, 0, 0);
  ex.hua_tick(w, 2);
  ok('a sapling goes with the ground dug from under it', ex.hua_get_block(w, 0, SKY + 1, 0) === 0);
  ex.hua_world_free(w);
}

// Saves: what was in motion stays in motion, and a damaged one changes nothing.
{
  const saved = (w) => {
    const need = ex.hua_save(w, 0, 0);
    const p = ex.hua_alloc(need);
    ex.hua_save(w, p, need);
    const bytes = new Uint8Array(mem(), p, need).slice();
    ex.hua_free(p, need);
    return bytes;
  };
  const load = (w, bytes) => {
    const p = ex.hua_alloc(bytes.length);
    new Uint8Array(mem(), p, bytes.length).set(bytes);
    const done = ex.hua_load(w, p, bytes.length);
    ex.hua_free(p, bytes.length);
    return done;
  };
  const a = newWorld(12345);
  platform(a, 0, 0, SKY);
  ex.hua_set_block(a, 2, SKY + 1, 0, 17); // fire on bare stone burns out
  ex.hua_set_block(a, -2, SKY + 6, 0, 4); // sand over the platform falls
  const b = newWorld(12345);
  load(b, saved(a));
  ex.hua_tick(b, 120);
  ok('a fire saved alight burns out, and sand saved falling lands',
    ex.hua_get_block(b, 2, SKY + 1, 0) !== 17 && ex.hua_get_block(b, -2, SKY + 1, 0) === 4);

  const good = saved(a);
  // Sparse deltas: a platform is dozens of changed cells, not whole chunks.
  ok(`a built platform saves its deltas, not whole chunks (${good.length} bytes)`, good.length < 1000);
  const tiny = newWorld(777);
  ex.hua_set_block(tiny, 5, 50, 5, 11);
  const tinyBytes = saved(tiny);
  ok(`one placed block saves sparse (${tinyBytes.length} bytes; dense wrote 8244)`, tinyBytes.length < 128);
  ex.hua_world_free(tiny);

  // The first record, sparse or dense: corrupt one cell id to unknown matter.
  const firstCellAt = (buf) => {
    const dv = new DataView(buf.buffer, buf.byteOffset);
    return dv.getInt32(40, true) === 0x53415250 ? 40 + 18 + 2 : 40 + 12;
  };
  const strange = good.slice();
  strange[firstCellAt(good)] = 200;
  ex.hua_set_block(b, 1, SKY + 2, 1, 14);
  ok('a save cut short or of unknown matter is refused, and the world left alone',
    load(b, good.slice(0, -1)) === 0 && load(b, strange) === 0 && ex.hua_get_block(b, 1, SKY + 2, 1) === 14);
  const noSpawn = good.slice();
  new DataView(noSpawn.buffer, noSpawn.byteOffset).setInt32(28, 2000000000, true); // spawn y
  const farPlayer = good.slice();
  new DataView(farPlayer.buffer, farPlayer.byteOffset).setInt32(16, 1000000, true); // player x
  ok('a save whose spawn or player lies outside the world is refused, and the world left alone',
    load(b, noSpawn) === 0 && load(b, farPlayer) === 0 && ex.hua_get_block(b, 1, SKY + 2, 1) === 14);
  ex.hua_set_block(b, 1, SKY + 2, 1, 999);
  ok('setting matter of no known kind is refused, and the cell left alone',
    ex.hua_get_block(b, 1, SKY + 2, 1) === 14);

  // A record naming a place outside the world is skipped; the rest loads.
  const bogus = good.slice();
  const bogusDv = new DataView(bogus.buffer, bogus.byteOffset);
  bogusDv.setInt32(bogusDv.getInt32(40, true) === 0x53415250 ? 52 : 48, 9999, true);
  const elsewhere = newWorld(12345);
  ok('a torn record from outside the world is skipped, the rest loads', load(elsewhere, bogus) === 1);
  ex.hua_world_free(elsewhere);

  // A dense save in the old shape — whole chunks — still loads.
  const denseSrc = newWorld(4242);
  const dense = new Uint8Array(40 + 12 + 4096 * 2);
  dense.set(saved(denseSrc).subarray(0, 40)); // a header worth keeping
  ex.hua_world_free(denseSrc);
  const ddv = new DataView(dense.buffer);
  ddv.setInt32(36, 1, true);
  ddv.setInt32(40, 0, true); ddv.setInt32(44, 3, true); ddv.setInt32(48, 0, true); // chunk (0,3,0)
  ddv.setUint16(40 + 12 + 597 * 2, 11 | 0x8000, true); // (5,50,5), placed by hand
  const denseBack = newWorld(1);
  ok('a dense save written before sparse deltas still loads',
    load(denseBack, dense) === 1 && ex.hua_get_block(denseBack, 5, 50, 5) === 11);
  ex.hua_world_free(denseBack);
  ex.hua_world_free(a);
  ex.hua_world_free(b);
}

// Moving matter carries nothing of what was there before, and none leaves the world.
{
  const w = newWorld(12345);
  platform(w, 0, 0, SKY, 1, 9);
  ex.hua_set_block(w, 0, SKY + 1, 0, 5);
  ex.hua_tick(w, 6);
  let at;
  for (let x = -9; x <= 9; x++) for (let z = -9; z <= 9; z++) {
    if (ex.hua_get_block(w, x, SKY + 1, z) === 5) at = [x, z];
    ex.hua_set_block(w, x, SKY + 1, z, 0);
  }
  ex.hua_set_block(w, at[0], SKY + 1, at[1], 5);
  ex.hua_tick(w, 1);
  ok('new water where old water lay still moves', ex.hua_get_block(w, at[0], SKY + 1, at[1]) !== 5);
  ex.hua_world_free(w);

  const we = ex.hua_world_new(5);
  for (let cz = -1; cz <= 1; cz++) for (let cx = -8; cx <= -7; cx++) ex.hua_ensure_chunk(we, cx, 0, cz);
  ex.hua_world_set_player(we, -126, 0);
  for (let x = -128; x <= -122; x++) for (let z = -4; z <= 4; z++) ex.hua_set_block(we, x, SKY, z, 1);
  for (let z = -1; z <= 1; z++) ex.hua_set_block(we, -128, SKY + 1, z, 5);
  ex.hua_tick(we, 40);
  let water = 0;
  for (let x = -128; x <= -120; x++) for (let z = -5; z <= 5; z++) for (let y = SKY + 1; y < SKY + 4; y++) water += ex.hua_get_block(we, x, y, z) === 5;
  ok(`water at the edge of the world stays in it (3 -> ${water})`, water === 3);
  ex.hua_world_free(we);
}

// Heat leaves lava alike on every side; steam lasts long enough to rise.
{
  const w = newWorld(7);
  const by = ex.hua_height(w, 0, 0) + 8; // open air, near the player
  for (let x = -3; x <= 3; x++) for (let y = -3; y <= 3; y++) for (let z = -3; z <= 3; z++) ex.hua_set_block(w, x, by + y, z, 1);
  ex.hua_set_block(w, 0, by, 0, 16);
  ex.hua_world_set_player(w, 0, 0);
  ex.hua_tick(w, 40);
  const beside = [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]].map(([x, y, z]) => ex.hua_get_temp(w, x, by + y, z));
  ok(`lava warms every side alike (${beside})`, Math.min(...beside) > 400 && Math.max(...beside) - Math.min(...beside) <= 4);
  ex.hua_world_free(w);

  const ws = newWorld(12345);
  platform(ws, 0, 0, SKY);
  ex.hua_set_block(ws, 0, SKY + 1, 0, 18);
  ex.hua_tick(ws, 8);
  let high = 0;
  for (let y = SKY + 1; y < 96; y++) for (let x = -9; x <= 9; x++) for (let z = -9; z <= 9; z++) if (ex.hua_get_block(ws, x, y, z) === 18) high = y - SKY;
  ok(`steam is still steam after 8 ticks, and has risen (${high} up)`, high > 2);
  ex.hua_world_free(ws);
}

// Light does not stop at the edge of a chunk (x = 16 here).
{
  const light = (w, x) => {
    ex.hua_relight(w, x >> 4, (SKY + 1) >> 4, 0);
    return ex.hua_get_light(w, x, SKY + 1, 4);
  };
  const roofed = (to) => {
    const w = newWorld(12345);
    for (let x = -4; x <= to; x++) for (let z = -4; z <= 12; z++) { ex.hua_set_block(w, x, SKY, z, 1); ex.hua_set_block(w, x, SKY + 4, z, 1); }
    return w;
  };
  const dark = roofed(28);
  ex.hua_set_block(dark, 15, SKY + 1, 4, 16);
  const [west, east] = [-1, 1].map((side) => [1, 2, 3, 4, 5].map((d) => light(dark, 15 + side * d)));
  ok(`lava lights both sides of a chunk edge alike (${west} | ${east})`, String(west) === String(east) && east[4] > 0);
  const porch = roofed(15);
  const under = [light(porch, 15), light(porch, 14)];
  ok(`daylight spills in from the next chunk (${under})`, String(under) === '14,13');
  ex.hua_world_free(dark);
  ex.hua_world_free(porch);
}

// The hand: bedrock holds, and nothing is set beyond the world.
{
  const w = newWorld(12345);
  const p = ex.hua_player_new(w);
  for (let y = 1; y <= 3; y++) ex.hua_set_block(w, 0, y, 0, 0); // a shaft to the floor of the world
  ex.hua_player_set(p, 0.5, 1, 0.5, 0, -1.5, 0);
  ok('bedrock cannot be dug', ex.hua_player_dig(p, w) === 0 && ex.hua_get_block(w, 0, 0, 0) === 20);
  ex.hua_set_block(w, 0, 95, 0, 1); // the highest cell there is
  ex.hua_player_set(p, 0.5, 97, 0.5, 0, -1.5, 1);
  ok('nothing is set above the top of the world', ex.hua_player_aim(p, w) !== 0 && ex.hua_player_place(p, w, 8) === 0);
  ex.hua_world_free(w);
}

// A flame is three cards: a billboard and two fixed crossed planes.
{
  const w = newWorld(12345);
  platform(w, 0, 0, SKY);
  const before = meshOf(w, 0, SKY >> 4, 0);
  ex.hua_set_block(w, 0, SKY + 1, 0, 17);
  const after = meshOf(w, 0, SKY >> 4, 0);
  ok('a flame has extent from the side (three cards)',
    (after.si - after.surfaces) - (before.si - before.surfaces) === 30);
  ex.hua_world_free(w);
}

console.log(fail === 0 ? '\nKERNEL OK' : `\n${fail} FAILURES`);
process.exit(fail === 0 ? 0 : 1);
