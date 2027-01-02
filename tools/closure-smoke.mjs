// The closure battery + soak (ENGINE §4, DECISIONS D20) — sophistication rung S3.
//
// Odderon pins its kernel against published physics; Hua pins its sim against
// its own declared material table. Expectations here are *generated* from the
// kernel's table (`hua_material_rows`, the same `Mat` rows the sim reads), then
// driven through the real world (set_block / hua_set_temp / tick / get_block):
//
//   spawn   — a freshly formed cell of every id starts at its row's spawn_k
//   phase   — at (threshold-1, threshold) every melt/boil/freeze row predicts
//             the cell's next id (source_k pinning included in the prediction)
//   inert   — solids whose rows declare no transition never change id, at
//             200 K, 373 K and 2000 K alike
//   source  — rows with source_k > 0 hold exactly that temperature after a tick
//   soak    — a seeded random script of edits (twice) must land on the same
//             world hash, with well-formed events, in-range ids/temperatures,
//             and no bedrock created in the edited volume
//
// If the table and the behaviour drift apart, this fails. Adding a material
// row (or a threshold) extends the battery with no new test code.
import { readFileSync } from 'node:fs';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;
const mem32 = () => new Int32Array(ex.memory.buffer);

let fail = 0;
let cases = 0;
function section(name, fn) {
  const before = cases;
  const bad = [];
  const expect = (cond, msg) => {
    cases++;
    if (!cond) bad.push(msg);
  };
  fn(expect);
  const n = cases - before;
  if (bad.length === 0) {
    console.log(`PASS  ${name} (${n} cases)`);
  } else {
    fail += bad.length;
    console.log(`FAIL  ${name} (${bad.length}/${n})`);
    for (const m of bad) console.log(`  ${m}`);
  }
}

function newWorld(seed) {
  const w = ex.hua_world_new(seed);
  if (!w) throw new Error('hua_world_new null');
  for (let cz = -1; cz <= 1; cz++) for (let cx = -1; cx <= 1; cx++) ex.hua_ensure_chunk(w, cx, 0, cz);
  return w;
}

// ------------------------------------------------------------ the table itself
const F = {
  id: 0, solid: 1, opaque: 2, blend: 3, liquid: 4, kind: 5, flammable: 6, emissive: 7,
  hardness: 8, conductivity: 9, heat_capacity: 10, melt: 11, melt_to: 12, boil: 13,
  boil_to: 14, freeze: 15, freeze_to: 16, source_k: 17, spawn_k: 18, flow_period: 19,
  spread: 20, gravity: 21, plant: 22,
};
const STRIDE = ex.hua_material_stride();
const BUILTIN_ROWS = ex.hua_block_count();
const rowPtr = ex.hua_alloc(BUILTIN_ROWS * STRIDE * 4);
const rowCount = ex.hua_material_rows(rowPtr, BUILTIN_ROWS * STRIDE);
if (rowCount !== BUILTIN_ROWS || STRIDE !== 24) {
  console.log(`FAIL  material table export: rows=${rowCount} stride=${STRIDE}, want ${BUILTIN_ROWS}x24`);
  process.exit(1);
}
const raw = mem32().subarray(rowPtr / 4, rowPtr / 4 + BUILTIN_ROWS * STRIDE);
const ROWS = Array.from({ length: BUILTIN_ROWS }, (_, i) => {
  const r = {};
  for (const [k, off] of Object.entries(F)) r[k] = raw[i * STRIDE + off];
  return r;
});
const AMBIENT = 293; // world.rs AMBIENT_K — spawn_k 0 means ambient
// Declared scene calibration (DECISIONS D35): 1 voxel = 1 m, the valley bowl
// at 1 400 m above the ellipsoid. The vaporisation line rides the water
// Clausius–Clapeyron slope; the fusion line does not. Mirror of thermo.rs
// BOIL_WATER_K (floor kelvin per 100 m band) — the native suite re-derives
// every entry from the live ISA + Clapeyron functions.
const SCENE_ALTITUDE_M = 1400;
const METRES_PER_VOXEL = 1;
const BOIL_WATER_K = [
  373, 372, 372, 372, 371, 371, 371, 370, 370, 370, 369, 369, 369, 368, 368, 368, 367, 367,
  367, 366, 366, 366, 365, 365, 365, 364, 364, 363, 363, 363, 362, 362, 362, 361, 361, 361,
  360, 360, 360, 359, 359, 359, 358, 358, 358, 357, 357, 357, 356, 356, 356,
];
const boilAdjustK = (y) => {
  const alt = SCENE_ALTITUDE_M + y * METRES_PER_VOXEL;
  const band = Math.min(50, Math.max(0, Math.floor(alt / 100)));
  return 373 - BOIL_WATER_K[band];
};
// Cross-check: JS ISA + integrated Clapeyron against the committed table
// (within 1 K everywhere) so the mirror cannot drift silently.
{
  const P0 = 101325, T0 = 288.15, g = 9.80665, R = 287.05, L = -0.0065;
  for (let band = 0; band <= 50; band++) {
    const h = band * 100;
    const T = T0 + L * h;
    const P = P0 * Math.pow(T / T0, -g / (R * L));
    const invT = 1 / 373.15 - (461.5 / 2257000) * Math.log(P / 101325);
    const floorK = Math.floor(1 / invT);
    if (Math.abs(floorK - BOIL_WATER_K[band]) > 1) {
      console.log(`soak mirror mismatch at band ${h} m: JS ${floorK} K vs table ${BOIL_WATER_K[band]} K`);
      process.exit(1);
    }
  }
}

// A stone chamber with one cell in the middle: enclosed so liquids cannot
// spread, gas cannot rise, and only the centre cell's laws are exercised.
const CX = 8, CY = 80, CZ = 8;
function chamber(w, id, temp) {
  for (let dx = -1; dx <= 1; dx++)
    for (let dy = -1; dy <= 1; dy++)
      for (let dz = -1; dz <= 1; dz++) ex.hua_set_block(w, CX + dx, CY + dy, CZ + dz, 1);
  ex.hua_set_block(w, CX, CY, CZ, id);
  ex.hua_set_temp(w, CX, CY, CZ, temp);
  ex.hua_world_set_player(w, CX, CZ);
  ex.hua_tick(w, 1);
  return { id: ex.hua_get_block(w, CX, CY, CZ), temp: ex.hua_get_temp(w, CX, CY, CZ) };
}

// The phase law, declared (DECISIONS D28): a transition fires only when the
// cell has paid its latent bill — the fusion/vaporisation enthalpy for one
// cubic metre — and the cell pins at the plateau until it is paid.
//   - A cell placed AT the threshold with no invested enthalpy cannot flip;
//     its bill starts at zero.
//   - A cell placed PAST the threshold folds the excess enthalpy into its
//     bill on the first tick; with 600 K of overshoot the fold pays a
//     volumetric bill for any row (checked per row below by the fact that
//     the flip then happens, not by modelling the joules here).
//   - Freeze (heat-out) transitions pay the same way with set_temp(0): each
//     call deposits the whole (threshold - 0) overshoot, which pays a
//     volumetric bill in a few pumps.
// The chamber walls sit at 293 K, always colder than a heated plateau cell,
// so heat out of the cell is free; heat in must come from the pump, which is
// set_temp itself (the same way the kernel tests pay their bills).
function probeSetTemp(row, temp, pump) {
  if (pump === 'paid-heat') return temp + 600;
  if (pump === 'paid-cold') return 0;
  return temp;
}
function probe(w, row, temp, pump) {
  // Gas gets a fresh world: steam's stochastic disperse is tick-seeded, and
  // a fresh world pins it to tick 1 every time (deterministic).
  const ww = row.kind === 2 ? newWorld(7) : w;
  const r = chamber(ww, row.id, probeSetTemp(row, temp, pump));
  let got = r.id;
  // Freeze bills (water, lava, steam, snow) and heavy melt bills may not
  // clear in one pump; keep pumping until the flip lands or the bill is spent.
  for (let pump_no = 0; pump_no < 6 && got === row.id; pump_no++) {
    if (pump !== 'paid-cold') break;
    ex.hua_set_temp(ww, CX, CY, CZ, 0);
    ex.hua_world_set_player(ww, CX, CZ);
    ex.hua_tick(ww, 1);
    got = ex.hua_get_block(ww, CX, CY, CZ);
  }
  const id_ = got;
  if (ww !== w) ex.hua_world_free(ww);
  return id_;
}

// --------------------------------------------------------------------- spawn
section('spawn temperatures follow the rows', (expect) => {
  const w = newWorld(99);
  for (const row of ROWS) {
    ex.hua_set_block(w, CX, CY + 2, CZ, 0);
    ex.hua_set_block(w, CX, CY + 2, CZ, row.id);
    const want = row.spawn_k > 0 ? row.spawn_k : AMBIENT;
    const got = ex.hua_get_temp(w, CX, CY + 2, CZ);
    expect(got === want, `id ${row.id}: spawned at ${got}K, row spawn_k predicts ${want}K`);
  }
  ex.hua_world_free(w);
});

// --------------------------------------------------------------------- phase
section('phase transitions follow the rows once their latent bills are paid', (expect) => {
  const w = newWorld(7);
  const check = (row, temp, pump, want, why) => {
    const got = probe(w, row, temp, pump);
    expect(got === want, `id ${row.id} at ${temp}K (${why}): became ${got}, row predicts ${want}`);
  };
  for (const row of ROWS) {
    if (row.melt > 0 && row.melt_to !== 0) {
      check(row, row.melt - 1, 'stay', row.id, 'below melt, unpaid');
      check(row, row.melt, 'paid-heat', row.melt_to, 'melt bill paid');
    }
    if (row.boil > 0 && row.boil_to !== 0) {
      const eff = row.boil - boilAdjustK(CY);
      check(row, eff - 1, 'stay', row.id, 'below vaporisation plateau, unpaid');
      check(row, eff, 'paid-heat', row.boil_to, 'vaporisation bill paid at the altitude-adjusted plateau');
    }
    if (row.freeze > 0 && row.freeze_to !== 0) {
      check(row, row.freeze + 1, 'stay', row.id, 'above freeze, unpaid');
      if (row.source_k > 0) {
        // A row held at source_k by the declared source law never reaches its
        // freeze line — the hold outranks the phase law while the source lives
        // (kernel-smoke holds this the same way). Lava's freeze row is dormant
        // while the flame holds it; declared, not violated.
        check(row, row.freeze, 'stay', row.id, 'source hold outranks freeze, unreachable while held');
      } else {
        check(row, row.freeze, 'paid-cold', row.freeze_to, 'freeze bill paid');
      }
    }
  }
  ex.hua_world_free(w);
});

// --------------------------------------------------------------------- inert
section('inert solids never change id (no row, no transition)', (expect) => {
  const w = newWorld(7);
  const inert = ROWS.filter((r) => r.kind === 0 && !r.gravity && !r.plant && r.melt === 0 && r.boil === 0 && r.freeze === 0);
  for (const row of inert) {
    for (const temp of [200, 373, 2000]) {
      const got = chamber(w, row.id, temp).id;
      expect(got === row.id, `id ${row.id} at ${temp}K: became ${got}, row declares no transition`);
    }
  }
  ex.hua_world_free(w);
});

// -------------------------------------------------------------------- source
section('heat sources hold their source_k', (expect) => {
  const w = newWorld(7);
  for (const row of ROWS.filter((r) => r.source_k > 0)) {
    const got = chamber(w, row.id, AMBIENT);
    expect(got.id === row.id && got.temp === row.source_k,
      `id ${row.id}: after 1 tick temp=${got.temp}K id=${got.id}, row source_k=${row.source_k}K`);
  }
  ex.hua_world_free(w);
});

// ---------------------------------------------------------------------- soak
function mulberry32(a) {
  return function () {
    a |= 0; a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const SOAK_SEED = 20261224;
function soak() {
  const w = newWorld(SOAK_SEED);
  ex.hua_world_set_player(w, 0, 0);
  for (let dx = -6; dx <= 6; dx++)
    for (let dz = -6; dz <= 6; dz++) ex.hua_set_block(w, dx, 80, dz, 1); // built platform

  const evPtr = ex.hua_alloc(256 * 6 * 4);
  let witnessed = 0, evBad = 0;
  const drain = () => {
    const n = ex.hua_take_events(w, evPtr, 256);
    const v = new Int32Array(ex.memory.buffer, evPtr, n * 6);
    for (let i = 0; i < n; i++) {
      witnessed++;
      const x = v[i * 6], y = v[i * 6 + 1], z = v[i * 6 + 2];
      const from = v[i * 6 + 3], to = v[i * 6 + 4], cause = v[i * 6 + 5];
      // V7 adds DECAY/REPRODUCE/THIN causes 9..11, V11 adds
      // EVAPORATE=12, V12 adds CONDENSE=13/RAIN=14, and V13 adds
      // ERODE=15/DEPOSIT=16. The soak fixture deliberately exercises the
      // original 32 material rows; atmospheric mass is not a new block id.
      if (from < 0 || from >= 32 || to < 0 || to >= 32 || cause < 1 || cause > 16 || y < 0 || y >= 96) evBad++;
    }
  };
  const scan = () => {
    let bedrock = 0, badId = 0, minT = Infinity, maxT = -Infinity;
    for (let x = -16; x <= 16; x++)
      for (let z = -16; z <= 16; z++)
        for (let y = 76; y <= 92; y++) {
          const id = ex.hua_get_block(w, x, y, z);
          if (id >= 32) badId++;
          if (id === 20) bedrock++;
          const t = ex.hua_get_temp(w, x, y, z);
          if (t < minT) minT = t;
          if (t > maxT) maxT = t;
        }
    return { bedrock, badId, minT, maxT };
  };

  const before = scan();
  const rng = mulberry32(SOAK_SEED ^ 0x5eed);
  // Keep the pinned soak on its original 32-row scenario. The row-derived
  // battery above covers every built-in row, including SELECT, without
  // silently changing the established soak hash by adding new edit choices.
  const placeIds = ROWS.filter((r) => r.id < 32 && r.id !== 0 && r.id !== 20).map((r) => r.id); // never place bedrock
  for (let i = 0; i < 900; i++) {
    const x = -12 + Math.floor(rng() * 25);
    const z = -12 + Math.floor(rng() * 25);
    const y = 80 + Math.floor(rng() * 11);
    const r = rng();
    if (r < 0.55) ex.hua_set_block(w, x, y, z, placeIds[Math.floor(rng() * placeIds.length)]);
    else if (r < 0.75) ex.hua_set_block(w, x, y, z, 0);
    else if (r < 0.87) ex.hua_set_block(w, x, y, z, 17); // fire
    else ex.hua_set_block(w, x, y, z, rng() < 0.5 ? 5 : 16); // water / lava
    ex.hua_tick(w, 1);
    drain();
  }
  for (let i = 0; i < 300; i++) { ex.hua_tick(w, 1); drain(); }

  const after = scan();
  const hash = BigInt.asUintN(64, BigInt(ex.hua_world_hash(w))).toString(16).padStart(16, '0');
  ex.hua_world_free(w);
  return { hash, before, after, witnessed, evBad };
}

section('seeded soak: reproducible, bounded, no created bedrock', (expect) => {
  const a = soak();
  const b = soak();
  expect(a.hash === b.hash, `soak hashes differ: ${a.hash} vs ${b.hash}`);
  expect(a.after.badId === 0 && b.after.badId === 0, `unknown block ids appeared (a=${a.after.badId}, b=${b.after.badId})`);
  expect(a.before.bedrock === 0 && a.after.bedrock === a.before.bedrock && b.after.bedrock === b.before.bedrock,
    `bedrock in edited volume changed: ${a.before.bedrock} -> ${a.after.bedrock} / ${b.after.bedrock}`);
  expect(a.evBad === 0 && b.evBad === 0, `malformed events seen (a=${a.evBad}, b=${b.evBad})`);
  expect(a.witnessed > 0, 'soak witnessed no transformations — the script exercised nothing');
  for (const [label, s] of [['a', a], ['b', b]]) {
    expect(s.after.minT >= 150 && s.after.maxT <= 1500,
      `soak ${label} temperatures out of bounds: [${s.after.minT}, ${s.after.maxT}]K`);
  }
  console.log(`      soak hash ${a.hash}; witnessed ${a.witnessed} transformations; temps [${a.after.minT}, ${a.after.maxT}]K`);
});

console.log(fail === 0 ? `\nCLOSURE OK (${cases} cases)` : `\n${fail} FAILURES (${cases} cases)`);
process.exit(fail === 0 ? 0 : 1);
