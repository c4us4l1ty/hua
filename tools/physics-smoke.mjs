// Read-only physics ABI checks against the same release WASM used by the game.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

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
