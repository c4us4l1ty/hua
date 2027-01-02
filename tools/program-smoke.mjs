// V10 PROGRAM gate against the actual compiled WASM C ABI.
import { readFileSync } from 'node:fs';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;
const mem = () => ex.memory.buffer;
let fail = 0;
let checks = 0;
const ok = (name, condition) => {
  checks++;
  console.log(`${condition ? 'PASS' : 'FAIL'}  ${name}`);
  if (!condition) fail++;
};
const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const bit = { east: 1, west: 2, up: 4, down: 8, north: 16, south: 32 };
const faceBit = (face) => ({
  '1,0,0': bit.east, '-1,0,0': bit.west,
  '0,1,0': bit.up, '0,-1,0': bit.down,
  '0,0,1': bit.north, '0,0,-1': bit.south,
}[face.join(',')]);
const defaultFaces = [[0, -1, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0]];
const customFaces = [[0, 0, 1], [0, 0, -1], [1, 0, 0], [0, 1, 0]];
const SKY = 80;
const LATCH = 30;
const LAMP = 28;
const AND = '0,0,0,0,0,0,0,1';
const OR = '0,1,1,1,1,1,1,1';
const SELECT_TABLE = '0,1,0,1,0,0,1,1'; // control ? input A : input B
const HOLD = '2,2,2,2,2,2,2,2';
const rows = [
  [false, false, false], [false, false, true], [false, true, false], [false, true, true],
  [true, false, false], [true, false, true], [true, true, false], [true, true, true],
];

function fnv1a64(bytes) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of bytes) {
    hash = BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n);
  }
  return hash;
}
function newWorld(seed) {
  const w = ex.hua_world_new(seed);
  if (!w) throw new Error('hua_world_new returned null');
  // Match the native save fixture: clear generated chunks, then create only
  // the origin's nine columns. A declaration-only HUA4 load is the public
  // reset path; no test-only engine API is needed.
  const header = saveBytes(w).slice(0, 40);
  if (header.length !== 40) throw new Error('could not read world header');
  const clean = new Uint8Array(60);
  clean.set(header);
  clean.set(new TextEncoder().encode('HUA4'), 0);
  const view = new DataView(clean.buffer);
  view.setUint32(36, 0, true); // no chunk records
  view.setUint32(40, 0x80000000, true); // current declaration layout, zero rows
  view.setBigUint64(44, 0n, true);
  view.setBigUint64(52, fnv1a64(clean.slice(60)), true);
  if (!loadBytes(w, clean)) throw new Error('clean HUA4 fixture was refused');
  for (let cz = -1; cz <= 1; cz++) {
    for (let cx = -1; cx <= 1; cx++) ex.hua_ensure_chunk(w, cx, 0, cz);
  }
  ex.hua_world_set_player(w, 0, 0);
  return w;
}
function declare(w, source) {
  const bytes = new TextEncoder().encode(source);
  const cap = Math.max(1, bytes.length);
  const ptr = ex.hua_alloc(cap);
  try {
    new Uint8Array(mem(), ptr, cap).set(bytes);
    return ex.hua_declare_matter(w, ptr, bytes.length);
  } finally {
    ex.hua_free(ptr, cap);
  }
}
function declarationSource(w, index) {
  const needed = ex.hua_world_declaration_source(w, index, 0, 0);
  if (needed < 0) return null;
  const ptr = ex.hua_alloc(Math.max(1, needed));
  try {
    const written = ex.hua_world_declaration_source(w, index, ptr, needed);
    return written === needed
      ? new TextDecoder().decode(new Uint8Array(mem(), ptr, needed)) : null;
  } finally {
    ex.hua_free(ptr, Math.max(1, needed));
  }
}
function getProgramFaces(w, x, y, z) {
  const ptr = ex.hua_alloc(12 * 4);
  try {
    if (ex.hua_get_program_faces(w, x, y, z, ptr) !== 1) return null;
    const values = new Int32Array(mem(), ptr, 12).slice();
    return [0, 1, 2, 3].map((role) => Array.from(values.slice(role * 3, role * 3 + 3)));
  } finally {
    ex.hua_free(ptr, 12 * 4);
  }
}
function setProgramFaces(w, x, y, z, faces) {
  const ptr = ex.hua_alloc(12 * 4);
  try {
    const values = new Int32Array(12);
    faces.forEach((face, role) => face.forEach((value, axis) => { values[role * 3 + axis] = value; }));
    new Int32Array(mem(), ptr, 12).set(values);
    return ex.hua_set_program_faces(w, x, y, z, ptr) === 1;
  } finally {
    ex.hua_free(ptr, 12 * 4);
  }
}
function setInfoFaces(w, x, y, z, input, output) {
  return ex.hua_set_info_faces(w, x, y, z, input, output) === 1;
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
function stateHash(w) {
  return BigInt.asUintN(64, ex.hua_state_hash(w));
}
function alignWorld(w) {
  // This is the native fixture's settle order, including its origin-only
  // residency. Loading reconstructs records and daylight; relighting settles
  // the same resident set before the state hash is compared.
  for (let cz = -1; cz <= 1; cz++) {
    for (let cx = -1; cx <= 1; cx++) ex.hua_ensure_chunk(w, cx, 0, cz);
  }
  for (let cz = -1; cz <= 1; cz++) {
    for (let cx = -1; cx <= 1; cx++) {
      for (let cy = 0; cy < 6; cy++) ex.hua_relight(w, cx, cy, cz);
    }
  }
}

function machine(table, seed, faces = defaultFaces) {
  const w = newWorld(seed);
  const source = `name = process-${seed}\nkind = program\ntable = ${table}\n`;
  const id = declare(w, source);
  if (id < 0) throw new Error(`PROGRAM declaration refused: ${id}`);
  const at = [0, SKY, 0];
  ex.hua_set_block(w, ...at, id);
  if (!setProgramFaces(w, ...at, faces)) throw new Error('PROGRAM face write failed');
  const control = at.map((v, i) => v + faces[0][i]);
  const inputA = at.map((v, i) => v + faces[1][i]);
  const inputB = at.map((v, i) => v + faces[2][i]);
  const lamp = at.map((v, i) => v + faces[3][i]);
  ex.hua_set_block(w, ...lamp, LAMP);
  for (const [sourceAt, face] of [[control, faces[0]], [inputA, faces[1]], [inputB, faces[2]]]) {
    ex.hua_set_block(w, ...sourceAt, LATCH);
    const output = face.map((v) => -v);
    if (!setInfoFaces(w, ...sourceAt, 0, faceBit(output))) throw new Error('source face write failed');
  }
  return { w, id, at, control, inputA, inputB, lamp, faces, source };
}
function drive(m, controlHigh, aHigh, bHigh) {
  ex.hua_set_data(m.w, ...m.control, Number(controlHigh));
  ex.hua_set_data(m.w, ...m.inputA, Number(aHigh));
  ex.hua_set_data(m.w, ...m.inputB, Number(bHigh));
  ex.hua_tick(m.w, 8);
  return [ex.hua_get_data(m.w, ...m.at), ex.hua_get_data(m.w, ...m.lamp)];
}

const and = machine(AND, 12200);
const or = machine(OR, 12201);
const andOutputs = [];
const orOutputs = [];
for (const [control, inputA, inputB] of rows) {
  const a = drive(and, control, inputA, inputB);
  const o = drive(or, control, inputA, inputB);
  andOutputs.push(a[0]);
  orOutputs.push(o[0]);
  const index = (Number(control) << 2) | (Number(inputA) << 1) | Number(inputB);
  const expectedAnd = Number(AND.split(',')[index]);
  const expectedOr = Number(OR.split(',')[index]);
  ok(`AND wiring row ${index}`, equal(a, [expectedAnd, expectedAnd]));
  ok(`OR wiring row ${index}`, equal(o, [expectedOr, expectedOr]));
}
ok('same wiring follows two different declared tables', !equal(andOutputs, orOutputs));

// An asymmetric table pins the actual control/A/B bit ordering; AND and OR
// alone would also pass if two roles were accidentally exchanged.
const selected = machine(SELECT_TABLE, 12206);
for (const [control, inputA, inputB] of rows) {
  const [output, lamp] = drive(selected, control, inputA, inputB);
  const index = (Number(control) << 2) | (Number(inputA) << 1) | Number(inputB);
  const expected = Number(SELECT_TABLE.split(',')[index]);
  ok(`asymmetric PROGRAM row ${index}`, output === expected && lamp === expected);
}

const custom = machine(AND, 12202, customFaces);
for (const [control, inputA, inputB] of rows) {
  const [output, lamp] = drive(custom, control, inputA, inputB);
  const index = (Number(control) << 2) | (Number(inputA) << 1) | Number(inputB);
  const expected = Number(AND.split(',')[index]);
  ok(`custom-face PROGRAM row ${index}`, output === expected && lamp === expected);
}
ok('custom PROGRAM layout round-trips', equal(getProgramFaces(custom.w, ...custom.at), customFaces));

const hold = machine(HOLD, 12203);
ex.hua_set_data(hold.w, ...hold.at, 1);
const holdHigh = drive(hold, false, false, false);
ok('HOLD retains a high output', equal(holdHigh, [1, 1]));
ex.hua_set_data(hold.w, ...hold.at, 0);
const holdLow = drive(hold, false, false, false);
ok('HOLD retains a low output', equal(holdLow, [0, 0]));

// Save a custom-wired, active program and restore its table, layout and output
// through the real HUA6 loader. The quiet fixture below checks the full seal.
const active = drive(custom, true, true, true);
alignWorld(custom.w);
const saved = saveBytes(custom.w);
const restored = newWorld(12202);
ok('PROGRAM HUA6 save loads', loadBytes(restored, saved));
alignWorld(restored);
ok('PROGRAM table survives save/load', declarationSource(restored, 0)?.includes(`table = ${AND}\n`) === true);
ok('PROGRAM custom wiring survives save/load', equal(getProgramFaces(restored, ...custom.at), customFaces));
ok('PROGRAM output survives save/load', ex.hua_get_data(restored, ...custom.at) === active[0]);

// Use a quiet fixture for the full-state hash comparison. Both sides use the
// same clean origin residency and lighting normalization as the native test.
const quietAnd = machine(AND, 12205, customFaces);
const quietOr = machine(OR, 12205, customFaces);
alignWorld(quietAnd.w);
alignWorld(quietOr.w);
const quietHash = stateHash(quietAnd.w);
ok('PROGRAM table changes the sealed state hash', stateHash(quietOr.w) !== quietHash);
const quietSaved = saveBytes(quietAnd.w);
const quietRestored = newWorld(12205);
ok('quiet PROGRAM save loads', loadBytes(quietRestored, quietSaved));
alignWorld(quietRestored);
ok('PROGRAM state hash survives a quiet save/load', stateHash(quietRestored) === quietHash);

const refusal = newWorld(12204);
const refusalId = declare(refusal, `name = refusal-process\nkind = program\ntable = ${AND}\n`);
const refusalAt = [0, SKY, 0];
ex.hua_set_block(refusal, ...refusalAt, refusalId);
const beforeCount = ex.hua_world_declaration_count(refusal);
for (const [label, source] of [
  ['unknown opcode', `name = bad-op\nkind = program\ntable = 0,0,0,0,0,0,0,3\n`],
  ['wrong table length', 'name = bad-length\nkind = program\ntable = 0,1,0\n'],
  ['table on solid', 'name = bad-kind\nkind = solid\ntable = 0,0,0,0,0,0,0,0\n'],
]) {
  ok(`${label} is refused atomically`, declare(refusal, source) === -3
    && ex.hua_world_declaration_count(refusal) === beforeCount);
}
const abiPtr = ex.hua_alloc(12 * 4);
try {
  ex.hua_set_block(refusal, 2, SKY, 0, 35); // built-in SELECT
  ok('PROGRAM ABI refuses non-PROGRAM cells', getProgramFaces(refusal, 2, SKY, 0) === null
    && !setProgramFaces(refusal, 2, SKY, 0, defaultFaces));
  ok('SELECT ABI remains SELECT-only', ex.hua_get_select_faces(refusal, ...refusalAt, abiPtr) === 0
    && ex.hua_get_program_faces(refusal, 2, SKY, 0, abiPtr) === 0);
} finally {
  ex.hua_free(abiPtr, 12 * 4);
}
const oldFaces = getProgramFaces(refusal, ...refusalAt);
ok('duplicate PROGRAM faces are refused atomically', !setProgramFaces(refusal, ...refusalAt,
  [oldFaces[0], oldFaces[0], oldFaces[2], oldFaces[3]])
  && equal(getProgramFaces(refusal, ...refusalAt), oldFaces));
ok('PROGRAM refuses generic two-mask writes', ex.hua_set_info_faces(refusal, ...refusalAt, 63, 63) === 0);
ok('non-information data writes remain refused', ex.hua_set_data(refusal, refusalAt[0] + 1, refusalAt[1], refusalAt[2], 1) === 0);

if (fail) {
  console.error(`PROGRAM SMOKE FAILED (${fail}/${checks})`);
  process.exit(1);
}
console.log(`PROGRAM SMOKE OK (${checks} checks)`);
