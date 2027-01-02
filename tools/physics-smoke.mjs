// Read-only physics ABI checks against the same release WASM used by the game.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { sandSummary } from './sand-summary.mjs';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;

function f64Reading(byteLength, call) {
  const pointer = ex.hua_alloc(byteLength);
  assert.notEqual(pointer, 0, 'physics output allocation');
  const count = call(pointer);
  const values = new Float64Array(ex.memory.buffer, pointer, byteLength / 8).slice();
  ex.hua_free(pointer, byteLength);
  return { count, values };
}

assert.equal(ex.hua_atmosphere_stride(), 6);
const seaLevel = f64Reading(6 * 8, (pointer) =>
  ex.hua_standard_atmosphere(0, pointer, 6),
);
assert.equal(seaLevel.count, 6);
assert.ok(Math.abs(seaLevel.values[2] - 288.15) < 1e-10);
assert.ok(Math.abs(seaLevel.values[3] - 101325) < 1e-8);
assert.ok(Math.abs(seaLevel.values[4] - 1.225000018) < 2e-8);
const invalidPointer = ex.hua_alloc(6 * 8);
assert.equal(ex.hua_standard_atmosphere(-1, invalidPointer, 6), 0);
ex.hua_free(invalidPointer, 6 * 8);

assert.equal(ex.hua_material_physics_stride(), 12);
const blockCount = ex.hua_block_count();
const materialPointer = ex.hua_alloc(blockCount * 12 * 8);
const materialCount = ex.hua_material_physics_rows(materialPointer, blockCount * 12);
const material = new Float64Array(ex.memory.buffer, materialPointer, blockCount * 12).slice();
ex.hua_free(materialPointer, blockCount * 12 * 8);
assert.equal(materialCount, blockCount);
const approx = (a, b) => Math.abs(a - b) < 1e-9;

// V14/V15 source metadata is a separate read-only ABI; the numeric 12-f64 row
// layout above remains compatible with existing clients.
const sourceStride = ex.hua_material_physics_source_stride();
assert.equal(sourceStride, 384);
const sourcePointer = ex.hua_alloc(blockCount * 4 * sourceStride);
const sourceCount = ex.hua_material_physics_sources(sourcePointer, blockCount * 4 * sourceStride);
assert.equal(sourceCount, blockCount * 4);
const sourceBytes = new Uint8Array(ex.memory.buffer, sourcePointer, blockCount * 4 * sourceStride).slice();
ex.hua_free(sourcePointer, blockCount * 4 * sourceStride);
const decoder = new TextDecoder();
function sourceAt(id, quantity) {
  const start = (id * 4 + quantity) * sourceStride;
  const readField = (offset) => {
    const field = sourceBytes.subarray(start + offset, start + offset + sourceStride / 2);
    const end = field.indexOf(0);
    return decoder.decode(field.subarray(0, end < 0 ? field.length : end));
  };
  return { dataset: readField(0), revision: readField(sourceStride / 2) };
}
for (let id = 0; id < blockCount; id++) {
  for (let quantity = 0; quantity < 4; quantity++) {
    const code = material[id * 12 + quantity * 3 + 2];
    if (code === 1 || code === 2) {
      const source = sourceAt(id, quantity);
      assert.ok(source.dataset.length > 0 && source.revision.length > 0,
        `row ${id} quantity ${quantity} lacks pinned source metadata`);
    }
  }
}

// V14: range-only claims use D54's declared half-range sigma. The sand rows
// are derived across-type summaries of the archived 43-sample dataset; cp is
// additionally derived per sample as volumetric heat capacity / bulk density.
const sand = sandSummary();
const v14 = new Map([
  [1, { values: [2700, 60, 790, 31, 2.5, 1.5], codes: [1, 1, 1] }],
  [2, { values: [1600, 160, 800, 80, 0.30, 0.15], codes: [3, 3, 1] }],
  [4, { values: [sand.density.value, sand.density.sigma, sand.cp.value, sand.cp.sigma,
    sand.conductivity.value, sand.conductivity.sigma], codes: [2, 2, 2] }],
  [19, { values: [1700, 170, 800, 80, 0.30, 0.03], codes: [3, 3, 3] }],
]);
for (const [id, expected] of v14) {
  for (let quantity = 0; quantity < 3; quantity++) {
    const base = id * 12 + quantity * 3;
    assert.ok(approx(material[base], expected.values[quantity * 2]), `row ${id} quantity ${quantity} value`);
    assert.ok(approx(material[base + 1], expected.values[quantity * 2 + 1]), `row ${id} quantity ${quantity} sigma`);
    assert.equal(material[base + 2], expected.codes[quantity], `row ${id} quantity ${quantity} provenance`);
    const source = sourceAt(id, quantity);
    if (expected.codes[quantity] === 3) {
      assert.equal(source.dataset, '', `row ${id} quantity ${quantity} assumed source must be empty`);
      assert.equal(source.revision, '', `row ${id} quantity ${quantity} assumed revision must be empty`);
    } else {
      assert.ok(source.dataset.length > 0 && source.revision.length > 0,
        `row ${id} quantity ${quantity} lacks pinned source metadata`);
    }
  }
  assert.equal(material[id * 12 + 11], 3, `row ${id} emissivity remains Assumed`);
}

// The audit deliberately does not turn basalt into a cobble measurement or
// merge incompatible glass ranges into a precise measurement claim.
const stillAssumed = new Map([
  [12, [2800, 280, 800, 80, 2.0, 0.2]],  // cobble / declared basalt class
  [14, [2500, 250, 840, 84, 1.0, 0.1]],  // glass / declared soda-lime calibration
]);
for (const [id, expected] of stillAssumed) {
  for (let quantity = 0; quantity < 3; quantity++) {
    const base = id * 12 + quantity * 3;
    assert.ok(approx(material[base], expected[quantity * 2]), `row ${id} assumed value`);
    assert.ok(approx(material[base + 1], expected[quantity * 2 + 1]), `row ${id} assumed sigma`);
    assert.equal(material[base + 2], 3, `row ${id} quantity ${quantity} remains Assumed`);
    const source = sourceAt(id, quantity);
    assert.equal(source.dataset, '', `row ${id} assumed quantity must not claim a pinned measurement`);
    assert.equal(source.revision, '');
  }
  assert.equal(material[id * 12 + 11], 3, `row ${id} emissivity remains Assumed`);
}

const water = material.slice(5 * 12, 6 * 12);
// D39: the water row's density, cp and conductivity are DERIVED from the cited
// EOS (CoolProp 8.2.0, default 'Water', 293.15 K / 101 325 Pa); emissivity
// stays an explicit declared assumption.
assert.ok(approx(water[0], 998.2071504679437), 'water density from the cited EOS');
assert.equal(water[2], 2, 'water density is derived (D39)');
assert.ok(approx(water[3], 4184.0509245230505), 'water cp from the cited EOS');
assert.equal(water[5], 2, 'water cp is derived (D39)');
assert.ok(approx(water[6], 0.5980123555234516), 'water conductivity from the cited EOS');
assert.equal(water[8], 2, 'water conductivity is derived (D39)');
assert.equal(water[9], 0.96);
assert.equal(water[11], 3);
const steam = material.slice(18 * 12, 19 * 12);
// D40: the steam row's density, cp and conductivity are DERIVED from the
// cited EOS (CoolProp 8.2.0, default 'Water', at the row's declared 400 K /
// 101 325 Pa spawn point); emissivity stays an explicit declared unknown.
assert.ok(approx(steam[0], 0.5549439034904987), 'steam density from the cited EOS');
assert.equal(steam[2], 2, 'steam density is derived (D40)');
assert.ok(approx(steam[3], 2009.2902478486992), 'steam cp from the cited EOS');
assert.equal(steam[5], 2, 'steam cp is derived (D40)');
assert.ok(approx(steam[6], 0.02683028972628991), 'steam conductivity from the cited EOS');
assert.equal(steam[8], 2, 'steam conductivity is derived (D40)');
assert.ok(Number.isNaN(steam[9]), 'steam emissivity stays unknown, never invented');
assert.equal(steam[11], 4, 'steam emissivity is unknown');
assert.equal(steam[10], Infinity);
const air = material.slice(0, 12);
assert.equal(air[2], 2, 'air density is derived from ISA');
assert.equal(air[11], 4, 'air emissivity is unknown');
assert.ok(Number.isNaN(air[9]));
assert.equal(air[10], Infinity);

// V15: promote only the state-matched ice readings. AIR keeps the ISA
// convention; the generic organic/snow rows remain declared assumptions because
// their candidate sources do not match a unique row state.
const v15 = new Map([
  [0, { values: [1.225000018, 0, 1005, 100, 0.026, 0.005], codes: [2, 3, 3], emissivity: 4 }],
  [6, { values: [500, 50, 1700, 170, 0.15, 0.015], codes: [3, 3, 3], emissivity: 3 }],
  [7, { values: [400, 40, 1500, 150, 0.10, 0.010], codes: [3, 3, 3], emissivity: 3 }],
  [11, { values: [550, 55, 1700, 170, 0.15, 0.015], codes: [3, 3, 3], emissivity: 3 }],
  [15, { values: [916.7218325273816, 0.9167218325273816,
    2096.6953332244573, 41.93390666448915, 2.16, 0.108], codes: [2, 2, 1], emissivity: 3 }],
  [26, { values: [250, 25, 2100, 210, 0.25, 0.025], codes: [3, 3, 3], emissivity: 3 }],
]);
for (const [id, expected] of v15) {
  for (let quantity = 0; quantity < 3; quantity++) {
    const base = id * 12 + quantity * 3;
    assert.ok(approx(material[base], expected.values[quantity * 2]), `V15 row ${id} quantity ${quantity} value`);
    assert.ok(approx(material[base + 1], expected.values[quantity * 2 + 1]), `V15 row ${id} quantity ${quantity} sigma`);
    assert.equal(material[base + 2], expected.codes[quantity], `V15 row ${id} quantity ${quantity} provenance`);
    const source = sourceAt(id, quantity);
    if (expected.codes[quantity] === 3) {
      assert.equal(source.dataset, '', `V15 assumed row ${id} quantity ${quantity} must have an empty source`);
      assert.equal(source.revision, '');
    } else {
      assert.ok(source.dataset.length > 0 && source.revision.length > 0,
        `V15 row ${id} quantity ${quantity} lacks pinned metadata`);
    }
  }
  assert.equal(material[id * 12 + 11], expected.emissivity, `V15 row ${id} emissivity provenance`);
}
assert.ok(sourceAt(15, 0).dataset.includes('IAPWS'), 'ice density is pinned to IAPWS');
assert.ok(sourceAt(15, 1).dataset.includes('IAPWS'), 'ice cp is pinned to IAPWS');
assert.ok(sourceAt(15, 2).dataset.includes('NIST'), 'ice conductivity is pinned to NIST');

for (let id = 0; id < blockCount; id++) {
  assert.notEqual(material[id * 12 + 2], 4, `row ${id} density must not be unknown`);
  assert.notEqual(material[id * 12 + 5], 4, `row ${id} heat capacity must not be unknown`);
  assert.notEqual(material[id * 12 + 8], 4, `row ${id} conductivity must not be unknown`);
}

assert.equal(ex.hua_solar_stride(), 7);
const noon = f64Reading(7 * 8, (pointer) =>
  ex.hua_solar_state(80, 27.7, 0, pointer, 7),
);
assert.equal(noon.count, 7);
assert.ok(noon.values[1] > 0, 'daytime solar elevation');
assert.ok(noon.values[3] > noon.values[4], 'atmosphere attenuates direct irradiance');
assert.ok(noon.values[5] > 0 && noon.values[5] < 1);
assert.ok(noon.values[6] > 0);
const night = f64Reading(7 * 8, (pointer) =>
  ex.hua_solar_state(80, 27.7, 180, pointer, 7),
);
assert.equal(night.count, 7);
assert.ok(night.values[1] < 0, 'night solar elevation');
assert.equal(night.values[4], 0);
assert.equal(night.values[5], 0);
assert.equal(night.values[6], 0);

assert.equal(ex.hua_surface_env_stride(), 6);
const seaEnv = f64Reading(6 * 8, (pointer) =>
  ex.hua_surface_env(45.0, 0.0, 1.0, pointer, 6),
);
assert.equal(seaEnv.count, 6);
assert.ok(Math.abs(seaEnv.values[0] - 9.80665) < 1e-3, 'gravity at sea level, 45 deg');
assert.ok(Math.abs(seaEnv.values[1] - 101325) < 1e-6, 'sea-level pressure');
assert.ok(Math.abs(seaEnv.values[2] - 288.15) < 1e-9, 'sea-level ISA temperature');
assert.ok(Math.abs(seaEnv.values[3] - 373.15) < 1e-9, 'boiling anchors at definition');
assert.ok(Math.abs(seaEnv.values[5] - seaEnv.values[2]) < 1e-9, 'saturated dew point is the air temperature');
const aloftEnv = f64Reading(6 * 8, (pointer) =>
  ex.hua_surface_env(45.0, 3000.0, 0.5, pointer, 6),
);
assert.equal(aloftEnv.count, 6);
assert.ok(aloftEnv.values[1] < seaEnv.values[1], 'pressure falls with altitude');
assert.ok(aloftEnv.values[3] < seaEnv.values[3], 'boiling point falls with altitude');
assert.ok(aloftEnv.values[0] < seaEnv.values[0], 'gravity falls with altitude');
assert.ok(aloftEnv.values[5] < seaEnv.values[5], 'dew point falls with altitude at fixed RH');
const badPointer = ex.hua_alloc(6 * 8);
assert.equal(ex.hua_surface_env(45.0, -1.0, 0.5, badPointer, 6), 0);
assert.equal(ex.hua_surface_env(45.0, 5001.0, 0.5, badPointer, 6), 0, 'above the declared range refuses');
assert.equal(ex.hua_surface_env(45.0, 1000.0, 0.0, badPointer, 6), 0, 'RH 0 is refused, not clamped');
ex.hua_free(badPointer, 6 * 8);

const diffusivity = ex.hua_thermal_diffusivity(0.6, 1000, 4186);
assert.ok(Math.abs(diffusivity - 0.6 / (1000 * 4186)) < 1e-18);
assert.ok(Number.isNaN(ex.hua_thermal_diffusivity(1, 0, 1)));
const q300 = ex.hua_radiative_flux(300, 0, 1);
const q600 = ex.hua_radiative_flux(600, 0, 1);
assert.ok(Math.abs(q600 / q300 - 16) < 1e-12);
assert.ok(Number.isNaN(ex.hua_radiative_flux(-1, 0, 1)));

console.log('PASS  physics ABI: atmosphere, solar, thermal and radiation readings');
