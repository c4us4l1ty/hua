// V9 SELECT/MUX gate against the actual compiled WASM C ABI.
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
const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b);

const SELECT = 35;
const LATCH = 30;
const LAMP = 28;
const SKY = 80;
const bit = { east: 1, west: 2, up: 4, down: 8 };
const defaultFaces = [[0, -1, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0]];

function newWorld(seed) {
  const w = ex.hua_world_new(seed);
  if (!w) throw new Error('hua_world_new returned null');
  for (let cz = -1; cz <= 1; cz++) {
    for (let cx = -1; cx <= 1; cx++) ex.hua_ensure_chunk(w, cx, 0, cz);
  }
  return w;
}
function getSelectFaces(w, x, y, z) {
  const ptr = ex.hua_alloc(12 * 4);
  try {
    if (ex.hua_get_select_faces(w, x, y, z, ptr) !== 1) return null;
    const values = new Int32Array(mem(), ptr, 12).slice();
    return [0, 1, 2, 3].map((role) => Array.from(values.slice(role * 3, role * 3 + 3)));
  } finally {
    ex.hua_free(ptr, 12 * 4);
  }
}
function setSelectFaces(w, x, y, z, faces) {
  const ptr = ex.hua_alloc(12 * 4);
  try {
    const values = new Int32Array(12);
    faces.forEach((face, role) => face.forEach((value, axis) => { values[role * 3 + axis] = value; }));
    new Int32Array(mem(), ptr, 12).set(values);
    return ex.hua_set_select_faces(w, x, y, z, ptr) === 1;
  } finally {
    ex.hua_free(ptr, 12 * 4);
  }
}
function getInfoFaces(w, x, y, z) {
  const ptr = ex.hua_alloc(2);
  try {
    if (ex.hua_get_info_faces(w, x, y, z, ptr) !== 1) return null;
    return Array.from(new Uint8Array(mem(), ptr, 2));
  } finally {
    ex.hua_free(ptr, 2);
  }
}
function saveBytes(w) {
  const need = ex.hua_save(w, 0, 0);
  if (need <= 0) throw new Error(`save size ${need}`);
  const ptr = ex.hua_alloc(need);
  try {
    if (ex.hua_save(w, ptr, need) !== need) throw new Error('save write failed');
    return new Uint8Array(mem(), ptr, need).slice();
  } finally {
    ex.hua_free(ptr, need);
  }
}
function loadBytes(w, bytes) {
  const ptr = ex.hua_alloc(bytes.length);
  try {
    new Uint8Array(mem(), ptr, bytes.length).set(bytes);
    return ex.hua_load(w, ptr, bytes.length) === 1;
  } finally {
    ex.hua_free(ptr, bytes.length);
  }
}

ok('SELECT is built-in id 35', ex.hua_block_count() === 36);
const w = newWorld(12109);
ex.hua_set_block(w, 0, SKY, 0, SELECT);
ok('default SELECT has four distinct named faces', equal(getSelectFaces(w, 0, SKY, 0), defaultFaces));
ok('SELECT derives input union and output mask', equal(getInfoFaces(w, 0, SKY, 0), [bit.down | bit.east | bit.west, bit.up]));
ok('SELECT refuses ambiguous two-mask writes', ex.hua_set_info_faces(w, 0, SKY, 0, 63, 63) === 0);
ok('refused mask write preserves the layout', equal(getSelectFaces(w, 0, SKY, 0), defaultFaces));

const custom = [[0, 0, -1], [0, 0, 1], [1, 0, 0], [-1, 0, 0]];
ok('custom four-face layout writes through ABI', setSelectFaces(w, 0, SKY, 0, custom));
ok('custom layout round-trips through ABI', equal(getSelectFaces(w, 0, SKY, 0), custom));
ok('duplicate faces are refused atomically', !setSelectFaces(w, 0, SKY, 0, [custom[0], custom[0], custom[2], custom[3]]));
ok('refused duplicate layout preserves old faces', equal(getSelectFaces(w, 0, SKY, 0), custom));
ok('non-axis faces are refused', !setSelectFaces(w, 0, SKY, 0, [[1, 1, 0], custom[1], custom[2], custom[3]]));
ex.hua_set_block(w, 1, SKY, 0, 1);
ok('non-SELECT cells have no SELECT layout', getSelectFaces(w, 1, SKY, 0) === null);
ok('null face output pointers are refused', ex.hua_get_info_faces(w, 0, SKY, 0, 0) === 0
  && ex.hua_get_select_faces(w, 0, SKY, 0, 0) === 0);
ok('null SELECT layout input pointer is refused', ex.hua_set_select_faces(w, 0, SKY, 0, 0) === 0);
ok('out-of-range mask writes are refused atomically', ex.hua_set_info_faces(w, 0, SKY, 0, 64, 0) === 0
  && equal(getSelectFaces(w, 0, SKY, 0), custom));
ok('non-SELECT four-face writes are refused atomically', !setSelectFaces(w, 1, SKY, 0, custom)
  && ex.hua_get_block(w, 1, SKY, 0) === 1 && getSelectFaces(w, 1, SKY, 0) === null);
ok('invalid data writes are refused atomically',
  ex.hua_set_data(w, 1, SKY, 0, 1) === 0
  && ex.hua_set_data(w, 0, -1, 0, 1) === 0
  && ex.hua_set_data(w, 1000, SKY, 1000, 1) === 0
  && ex.hua_set_data(0, 0, SKY, 0, 1) === 0
  && ex.hua_get_data(w, 1, SKY, 0) === 0);

// Restore the canonical layout and build a real pulse-train machine. Closed-
// input latches are deterministic manually pulsed sources; their output masks
// point only at SELECT, so no feedback or environmental source is involved.
ok('canonical layout restored', setSelectFaces(w, 0, SKY, 0, defaultFaces));
const select = [0, SKY, 0];
const control = [0, SKY - 1, 0];
const inputA = [1, SKY, 0];
const inputB = [-1, SKY, 0];
const lamp = [0, SKY + 1, 0];
ex.hua_set_block(w, ...lamp, LAMP);
for (const [at, output] of [[control, bit.up], [inputA, bit.west], [inputB, bit.east]]) {
  ex.hua_set_block(w, ...at, LATCH);
  ok(`directed pulse source at ${at.join(',')}`, ex.hua_set_info_faces(w, ...at, 0, output) === 1);
}
ex.hua_tick(w, 8);
ok('quiet machine starts dark', ex.hua_get_data(w, ...lamp) === 0);

const rows = [
  [false, false, false], [false, false, true], [false, true, false], [false, true, true],
  [true, false, false], [true, false, true], [true, true, false], [true, true, true],
];
for (const [controlHigh, aHigh, bHigh] of rows) {
  ex.hua_set_data(w, ...control, Number(controlHigh));
  ex.hua_set_data(w, ...inputA, Number(aHigh));
  ex.hua_set_data(w, ...inputB, Number(bHigh));
  ex.hua_tick(w, 8);
  const expected = Number(controlHigh ? bHigh : aHigh);
  ok(`WASM truth table control=${Number(controlHigh)} A=${Number(aHigh)} B=${Number(bHigh)}`,
    ex.hua_get_data(w, ...select) === expected && ex.hua_get_data(w, ...lamp) === expected);
}

const bytes = saveBytes(w);
ok('SELECT auxiliary layout uses HUA6 persistence', new TextDecoder().decode(bytes.slice(0, 4)) === 'HUA6');
const restored = newWorld(999);
ok('SELECT layout and pulse state survive save/load', loadBytes(restored, bytes)
  && equal(getSelectFaces(restored, ...select), defaultFaces)
  && ex.hua_get_data(restored, ...select) === 1
  && ex.hua_get_data(restored, ...lamp) === 1);

if (fail) {
  console.error(`SELECT SMOKE FAILED (${fail})`);
  process.exit(1);
}
console.log('SELECT SMOKE OK');
