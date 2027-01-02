// V11 evaporation and coarse vapour transport against the real WASM ABI.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;
const mem = () => ex.memory.buffer;
let checks = 0;
const check = (condition, name) => {
  checks++;
  console.log(`${condition ? 'PASS' : 'FAIL'}  ${name}`);
  assert.ok(condition, name);
};
const u64 = (value) => BigInt.asUintN(64, value);

function saveBytes(w) {
  const need = ex.hua_save(w, 0, 0);
  assert.ok(need > 0, 'save size');
  const ptr = ex.hua_alloc(need);
  try {
    assert.equal(ex.hua_save(w, ptr, need), need);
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
function vapour(w, x, y, z) {
  const ptr = ex.hua_alloc(16);
  try {
    if (ex.hua_vapour_read(w, x, y, z, ptr, 2) !== 2) return null;
    const view = new DataView(mem(), ptr, 16);
    return { mass: view.getBigUint64(0, true), humidity: Number(view.getBigUint64(8, true)) };
  } finally {
    ex.hua_free(ptr, 16);
  }
}
function total(w) {
  return u64(ex.hua_vapour_total(w));
}
function weather(w, x, y, z) {
  const ptr = ex.hua_alloc(4 * 8);
  try {
    if (ex.hua_weather_read(w, x, y, z, ptr, 4) !== 4) return null;
    const view = new DataView(mem(), ptr, 4 * 8);
    return {
      phase: Number(view.getBigUint64(0, true)),
      packets: Number(view.getBigUint64(8, true)),
      hold: Number(view.getBigUint64(16, true)),
      aux: Number(view.getBigUint64(24, true)),
    };
  } finally {
    ex.hua_free(ptr, 4 * 8);
  }
}
function weatherTotal(w) {
  return u64(ex.hua_weather_total(w));
}
function waterAccount(w) {
  return u64(ex.hua_water_account(w));
}
function ledger(w) {
  const ptr = ex.hua_alloc(9 * 8);
  try {
    assert.equal(ex.hua_ledger_read(w, ptr, 9), 9);
    return Array.from(new Float64Array(mem(), ptr, 9));
  } finally {
    ex.hua_free(ptr, 9 * 8);
  }
}
function waterMassGrams(w) {
  const stride = ex.hua_material_physics_stride();
  const cap = stride * ex.hua_world_block_count(w);
  const ptr = ex.hua_alloc(cap * 8);
  try {
    assert.equal(ex.hua_world_material_physics_rows(w, ptr, cap), ex.hua_world_block_count(w));
    const rows = new Float64Array(mem(), ptr, cap).slice();
    // WATER is built-in id 5; density is the first SI quantity in each row.
    return BigInt(Math.round(rows[5 * stride] * 1000));
  } finally {
    ex.hua_free(ptr, cap * 8);
  }
}

const pool = [];
for (let dz = 0; dz <= 1; dz++) {
  for (let dx = 0; dx <= 1; dx++) {
    for (let y = 80; y <= 83; y++) pool.push([dx, y, dz]);
  }
}
function countPool(w) {
  return pool.filter(([x, y, z]) => ex.hua_get_block(w, x, y, z) === 5).length;
}
function makePool(seed) {
  const w = ex.hua_world_new(seed);
  assert.ok(w, 'world allocation');
  ex.hua_world_set_player(w, 0, 0);
  for (let cz = -1; cz <= 1; cz++) {
    for (let cx = -1; cx <= 1; cx++) {
      for (let cy = 0; cy < 6; cy++) ex.hua_ensure_chunk(w, cx, cy, cz);
    }
  }
  // A stone well keeps the fixture's water from flowing away. The open top
  // makes each successive layer sky-facing as the layer above evaporates.
  for (let dz = -1; dz <= 2; dz++) {
    for (let dx = -1; dx <= 2; dx++) {
      for (let y = 79; y <= 90; y++) ex.hua_set_block(w, dx, y, dz, 0);
    }
  }
  for (let dz = -1; dz <= 2; dz++) {
    for (let dx = -1; dx <= 2; dx++) {
      ex.hua_set_block(w, dx, 79, dz, 1);
      if (dx === -1 || dx === 2 || dz === -1 || dz === 2) {
        for (let y = 80; y <= 83; y++) ex.hua_set_block(w, dx, y, dz, 1);
      }
    }
  }
  for (const [x, y, z] of pool) {
    ex.hua_set_block(w, x, y, z, 5);
    ex.hua_set_temp(w, x, y, z, 350);
  }
  return w;
}

for (const name of [
  'hua_vapour_stride', 'hua_vapour_read', 'hua_vapour_total',
  'hua_vapour_config_stride', 'hua_vapour_config',
  'hua_weather_stride', 'hua_weather_read', 'hua_weather_total',
  'hua_water_account', 'hua_weather_config_stride', 'hua_weather_config',
]) check(typeof ex[name] === 'function', `${name} export`);
check(ex.hua_vapour_stride() === 2, 'atmospheric read stride');
const configPtr = ex.hua_alloc(12 * 4);
const config = Array.from(new Int32Array((() => {
  assert.equal(ex.hua_vapour_config(configPtr, 12), 12);
  return mem();
})(), configPtr, 12));
ex.hua_free(configPtr, 12 * 4);
check(JSON.stringify(config) === JSON.stringify([8, 1, 0, 0, 0, 1, 0, 64, 32, 240, 20, 100000]),
  'declared wind, rise, periods and provenance calibration');
check(ex.hua_weather_stride() === 4, 'weather read stride');
const weatherConfigPtr = ex.hua_alloc(3 * 4);
const weatherConfig = Array.from(new Int32Array((() => {
  assert.equal(ex.hua_weather_config(weatherConfigPtr, 3), 3);
  return mem();
})(), weatherConfigPtr, 3));
ex.hua_free(weatherConfigPtr, 3 * 4);
check(JSON.stringify(weatherConfig) === JSON.stringify([240, 24, 32]),
  'declared condensation, cloud hold and soil wetting calibration');
const shortPtr = ex.hua_alloc(8);
check(ex.hua_vapour_read(0, 0, 0, 0, shortPtr, 1) === 0, 'short atmospheric read is refused');
ex.hua_free(shortPtr, 8);

const w = makePool(1107);
const mass = waterMassGrams(w);
const initialAccount = waterAccount(w);
const shortWeatherPtr = ex.hua_alloc(3 * 8);
check(ex.hua_weather_read(w, 0, 90, 0, shortWeatherPtr, 3) === 0, 'short weather read is refused');
ex.hua_free(shortWeatherPtr, 3 * 8);
check(weather(w, 0, 90, 0)?.phase === 0, 'ordinary cells have no weather phase');
check(mass > 0n, 'water row supplies a declared density');
check(countPool(w) === 16, 'sealed pool starts with sixteen water voxels');
const openBefore = ledger(w)[6];
ex.hua_tick(w, 240);
const afterEvaporation = total(w);
check(afterEvaporation === mass * 4n, 'first exposed layer transfers exactly four voxel masses');
check(countPool(w) === 12, 'pool loses one exposed layer, not an unrelated block');
check(ledger(w)[6] > openBefore, 'evaporation books an OPEN ledger term');
const beforeAdvection = total(w);
ex.hua_tick(w, 16);
check(total(w) === beforeAdvection, 'wind and rise advection conserve field mass');
const downwind = vapour(w, 8, 88, 0);
check(downwind !== null && downwind.mass > 0n, 'downwind vapour rises into a higher coarse cell');
check(downwind.humidity <= 1000, 'humidity index remains bounded');

const bytes = saveBytes(w);
check(new TextDecoder().decode(bytes.slice(0, 4)) === 'HUA7', 'nonempty vapour state uses HUA7');
const loaded = ex.hua_world_new(999);
check(loadBytes(loaded, bytes), 'HUA7 atmospheric save loads');
check(total(loaded) === total(w), 'HUA7 preserves total vapour mass');
check(vapour(loaded, 8, 88, 0)?.mass === downwind.mass, 'HUA7 preserves the downwind packet');
const tag = new TextEncoder().encode('VAPR');
const at = bytes.findIndex((_, index) => tag.every((byte, offset) => bytes[index + offset] === byte));
check(at >= 0, 'HUA7 contains an atmospheric record');
const malformed = bytes.slice();
malformed.fill(0, at + 16, at + 24);
const beforeRefusal = total(loaded);
const beforeRefusalState = BigInt.asUintN(64, ex.hua_state_hash(loaded));
check(!loadBytes(loaded, malformed), 'zero-mass atmospheric record is refused');
check(total(loaded) === beforeRefusal && BigInt.asUintN(64, ex.hua_state_hash(loaded)) === beforeRefusalState,
  'refused atmospheric load is atomic');

// Continue the same initially warm fixture through a committed day. There
// are no per-tick temperature writes: the kernel chooses the exposed cells
// and performs the transfer under its ordinary heat and flow laws.
ex.hua_tick(w, 2880 - 256);
const remaining = countPool(w);
check(remaining < 16, 'a pool loses mass over a committed day');
check(waterAccount(w) === initialAccount, 'liquid, vapour, cloud and rain conserve the declared water account');
check(total(w) > 0n || weatherTotal(w) > 0n, 'the day ends with accounted atmospheric or cloud water');

// Drive a second real-WASM pool through the first possible condensation pass.
// No weather write API exists: the cloud and rain below are produced by the
// kernel's evaporation, transport, saturation and fall laws.
const cycle = makePool(1108);
const cycleAccount = waterAccount(cycle);
let cloudAt = null;
let rainAt = null;
let sawCloud = false;
let sawRain = false;
let weatherRoundTrip = false;
let quenched = false;
const neighbours = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
for (let t = 0; t < 600 && !quenched; t++) {
  ex.hua_tick(cycle, 1);
  if (t < 460 || weatherTotal(cycle) === 0n) continue;
  if (cloudAt === null) {
    outer: for (let x = 0; x < 32; x++) {
      for (let y = 80; y < 96; y++) {
        for (let z = 0; z < 8; z++) {
          const state = weather(cycle, x, y, z);
          if (state?.phase === 1) {
            cloudAt = [x, y, z];
            sawCloud = true;
            break outer;
          }
          if (state?.phase === 2) {
            rainAt = [x, y, z];
            sawRain = true;
          }
        }
      }
    }
  } else {
    for (let y = 0; y < 96; y++) {
      const state = weather(cycle, cloudAt[0], y, cloudAt[2]);
      if (state?.phase === 2) {
        rainAt = [cloudAt[0], y, cloudAt[2]];
        sawRain = true;
        break;
      }
    }
  }
  if (cloudAt !== null && !weatherRoundTrip) {
    const weatherBytes = saveBytes(cycle);
    const loadedWeather = ex.hua_world_new(999);
    check(loadBytes(loadedWeather, weatherBytes), 'cloud/rain save loads through the real ABI');
    check(weatherTotal(loadedWeather) === weatherTotal(cycle), 'weather packet count survives save/load');
    check(weather(loadedWeather, ...cloudAt)?.phase === 1, 'cloud phase survives save/load');
    weatherRoundTrip = true;
  }
  if (rainAt !== null && !quenched) {
    check(waterAccount(cycle) === cycleAccount, 'the real-WASM cycle conserves its initial water account');
    const [x, y, z] = rainAt;
    const flameAt = neighbours
      .map(([dx, dy, dz]) => [x + dx, y + dy, z + dz])
      .find(([nx, ny, nz]) => ny >= 0 && ny < 96 && ex.hua_get_block(cycle, nx, ny, nz) === 0);
    if (flameAt) {
      const [fx, fy, fz] = flameAt;
      ex.hua_set_block(cycle, fx, fy, fz, 17); // FIRE
      const beforeQuench = waterAccount(cycle);
      ex.hua_tick(cycle, 1);
      check(ex.hua_get_block(cycle, fx, fy, fz) === 0, 'real-WASM rain extinguishes fire');
      check(waterAccount(cycle) === beforeQuench, 'quenching preserves the declared water account');
      quenched = true;
    }
  }
}
check(sawCloud, 'the real-WASM kernel forms a cloud from saturated vapour');
check(sawRain, 'the loaded real-WASM cloud becomes falling rain');
check(weatherRoundTrip, 'cloud state survives a real-WASM save/load');
check(quenched, 'a real-WASM falling packet quenches fire');

console.log(`VAPOUR OK (${checks} checks)`);
