// Hua kernel — everything that computes, compiled to wasm32-unknown-unknown: the
// world and its laws, meshes, light and saves, the player, the camera and what it
// sees, particles, textures and sounds. TypeScript only drives the browser.
//
// The JS boundary is a flat C ABI: TypeScript calls Rust, Rust returns scalars,
// writes into a caller-provided buffer, or hands back a pointer into its own
// memory that is valid until the next call. No callbacks, no external crates.

mod blocks;
pub mod declare;
mod far;
/// The golden-scenario gate (ENGINE §4). Public so the native example in
/// `examples/golden.rs` runs the identical code the wasm export below runs;
/// the game itself never calls it.
pub mod golden;
/// The conservation account: what the laws moved, and what they declared.
/// Public so `examples/ledger.rs` runs the same code the wasm export does.
pub mod ledger;
mod mesh;
mod noise;
mod paint;
mod particles;
/// Provenance-aware physical readings and reference models. Arithmetic thermal
/// helpers feed the deterministic heat solver; solar/atmosphere/display models
/// remain presentation or tool-facing readings with explicit approximations.
pub mod physics;
mod player;
mod save;
mod shade;
mod sim;
mod sky;
mod synth;
mod thermo;
mod view;
mod world;

use blocks::BUILTIN_MATS;
use particles::Particles;
use player::Player;
use std::alloc::{alloc, dealloc, Layout};
use std::slice;
use view::{Detail, View};
use world::{slot_of, World, CHUNK, WCY, WCX, WCZ, WORLD_H};

const VERSION: i32 = 1;

// ------------------------------------------------------------ memory

#[no_mangle]
pub extern "C" fn hua_alloc(n: usize) -> *mut u8 {
    let n = n.max(1);
    let layout = match Layout::from_size_align(n, 16) {
        Ok(l) => l,
        Err(_) => return std::ptr::null_mut(),
    };
    unsafe { alloc(layout) }
}

#[no_mangle]
pub extern "C" fn hua_free(p: *mut u8, n: usize) {
    if p.is_null() {
        return;
    }
    let n = n.max(1);
    if let Ok(layout) = Layout::from_size_align(n, 16) {
        unsafe { dealloc(p, layout) };
    }
}

#[no_mangle]
pub extern "C" fn hua_version() -> i32 {
    VERSION
}

#[no_mangle]
pub extern "C" fn hua_chunk_size() -> i32 {
    CHUNK
}

#[no_mangle]
pub extern "C" fn hua_world_height() -> i32 {
    WORLD_H
}

#[no_mangle]
pub extern "C" fn hua_world_chunks_x() -> i32 {
    WCX
}

#[no_mangle]
pub extern "C" fn hua_world_chunks_z() -> i32 {
    WCZ
}

#[no_mangle]
pub extern "C" fn hua_world_chunks_y() -> i32 {
    WCY
}

// ------------------------------------------------------------ material table

fn flag_byte(m: &blocks::Mat) -> u8 {
    let mut f = 0u8;
    if m.solid {
        f |= 1;
    }
    if m.opaque {
        f |= 2;
    }
    if m.blend {
        f |= 4;
    }
    if m.liquid {
        f |= 8;
    }
    if m.gravity {
        f |= 16;
    }
    if m.plant {
        f |= 32;
    }
    f
}

fn write_flags(mats: &[blocks::Mat], out: &mut [u8]) {
    for (i, m) in mats.iter().enumerate().take(out.len()) {
        out[i] = flag_byte(m);
    }
}

fn material_row(i: usize, m: &blocks::Mat) -> [i32; 24] {
    [
        i as i32,
        m.solid as i32,
        m.opaque as i32,
        m.blend as i32,
        m.liquid as i32,
        m.kind as i32,
        m.flammable as i32,
        m.emissive as i32,
        m.hardness as i32,
        m.conductivity as i32,
        m.heat_capacity as i32,
        m.melt as i32,
        m.melt_to as i32,
        m.boil as i32,
        m.boil_to as i32,
        m.freeze as i32,
        m.freeze_to as i32,
        m.source_k as i32,
        m.spawn_k as i32,
        m.flow_period as i32,
        m.spread as i32,
        m.gravity as i32,
        m.plant as i32,
        0,
    ]
}

fn write_material_rows(mats: &[blocks::Mat], out: &mut [i32]) {
    for (i, m) in mats.iter().enumerate().take(out.len() / 24) {
        out[i * 24..(i + 1) * 24].copy_from_slice(&material_row(i, m));
    }
}

fn physics_quantities(physical: &blocks::PhysicalMat) -> [physics::Quantity; 4] {
    [
        physical.density_kg_m3,
        physical.specific_heat_j_kg_k,
        physical.thermal_conductivity_w_m_k,
        physical.emissivity,
    ]
}

fn physics_row(physical: blocks::PhysicalMat) -> [f64; 12] {
    let quantities = physics_quantities(&physical);
    let mut row = [0.0; 12];
    for (j, quantity) in quantities.iter().enumerate() {
        let code = match quantity.prov() {
            physics::Prov::Defined => 0.0,
            physics::Prov::Measured { .. } => 1.0,
            physics::Prov::Derived { .. } => 2.0,
            physics::Prov::Assumed { .. } => 3.0,
            physics::Prov::Unknown => 4.0,
        };
        row[j * 3] = quantity.value();
        row[j * 3 + 1] = quantity.sigma();
        row[j * 3 + 2] = code;
    }
    row
}

fn write_physics_rows(mats: &[blocks::Mat], out: &mut [f64]) {
    for (i, m) in mats.iter().enumerate().take(out.len() / 12) {
        out[i * 12..(i + 1) * 12].copy_from_slice(&physics_row(m.physical));
    }
}

const PHYSICS_SOURCE_FIELD_BYTES: usize = 192;
const PHYSICS_SOURCE_SLOT_BYTES: usize = PHYSICS_SOURCE_FIELD_BYTES * 2;

/// Number of bytes in one built-in material/quantity source slot. Each slot is
/// a zero-padded dataset field followed by a zero-padded revision field. Slots
/// are ordered by material id, then density/cp/conductivity/emissivity.
#[no_mangle]
pub extern "C" fn hua_material_physics_source_stride() -> i32 {
    PHYSICS_SOURCE_SLOT_BYTES as i32
}

/// Write source slots for any material slice. The buffer length, rather than
/// an ABI-specific row count, determines how many complete slots are available.
/// Existing partial-write behavior is intentional: slots before an oversize
/// source remain written, the offending slot is zeroed, and later slots are
/// untouched.
fn write_physics_sources(mats: &[blocks::Mat], bytes: &mut [u8]) -> i32 {
    let n = (bytes.len() / PHYSICS_SOURCE_SLOT_BYTES).min(mats.len() * 4);
    let bytes = &mut bytes[..n * PHYSICS_SOURCE_SLOT_BYTES];
    for slot in 0..n {
        let row = slot / 4;
        let quantities = physics_quantities(&mats[row].physical);
        let quantity = quantities[slot % 4];
        // Provenance describes the claim; source metadata is orthogonal. In
        // particular, a sourced Defined quantity must not be dropped merely
        // because it is not a measurement or a derived value.
        let source = quantity.source();
        let dst = &mut bytes[slot * PHYSICS_SOURCE_SLOT_BYTES..(slot + 1) * PHYSICS_SOURCE_SLOT_BYTES];
        dst.fill(0);
        if let Some(source) = source {
            if source.dataset.len() > PHYSICS_SOURCE_FIELD_BYTES
                || source.revision.len() > PHYSICS_SOURCE_FIELD_BYTES
            {
                return -1;
            }
            dst[..source.dataset.len()].copy_from_slice(source.dataset.as_bytes());
            let revision = PHYSICS_SOURCE_FIELD_BYTES;
            dst[revision..revision + source.revision.len()].copy_from_slice(source.revision.as_bytes());
        }
    }
    n as i32
}

/// Read-only pinned source metadata for the built-in material table. Returns
/// the number of quantity slots written, zero for an invalid buffer, or -1 if
/// a source does not fit the fixed-width fields. Assumed, Unknown and Defined
/// quantities have empty slots unless they explicitly carry a Source.
#[no_mangle]
pub extern "C" fn hua_material_physics_sources(out: *mut u8, cap: i32) -> i32 {
    if out.is_null() || cap <= 0 {
        return 0;
    }
    let n = ((cap as usize) / PHYSICS_SOURCE_SLOT_BYTES).min(blocks::BLOCK_COUNT * 4);
    let bytes = unsafe { std::slice::from_raw_parts_mut(out, n * PHYSICS_SOURCE_SLOT_BYTES) };
    write_physics_sources(&BUILTIN_MATS, bytes)
}

#[cfg(test)]
mod physics_source_tests {
    use super::*;

    fn row_with_density(dataset: &'static str, revision: &'static str) -> blocks::Mat {
        let mut row = blocks::BUILTIN_MATS[0];
        row.physical = blocks::PhysicalMat::unknown();
        row.physical.density_kg_m3 = physics::Quantity::defined_with_source(
            1.0,
            "kg m^-3",
            Some(physics::Source { dataset, revision }),
        )
        .unwrap();
        row
    }

    #[test]
    fn source_writer_honours_defined_sources_and_exact_width() {
        let row = row_with_density("defined-dataset", "rev-1");
        let mats = [row];
        let mut short = vec![0xaa; PHYSICS_SOURCE_SLOT_BYTES - 1];
        assert_eq!(write_physics_sources(&mats, &mut short), 0);
        assert!(short.iter().all(|&byte| byte == 0xaa));

        let mut exact = vec![0xaa; PHYSICS_SOURCE_SLOT_BYTES];
        assert_eq!(write_physics_sources(&mats, &mut exact), 1);
        let dataset = b"defined-dataset";
        assert_eq!(&exact[..dataset.len()], dataset);
        assert!(exact[dataset.len()..PHYSICS_SOURCE_FIELD_BYTES].iter().all(|&byte| byte == 0));
        assert_eq!(&exact[PHYSICS_SOURCE_FIELD_BYTES..PHYSICS_SOURCE_FIELD_BYTES + 5], b"rev-1");
        assert!(exact[PHYSICS_SOURCE_FIELD_BYTES + 5..].iter().all(|&byte| byte == 0));

        let mut unsourced = row;
        unsourced.physical.density_kg_m3 = physics::Quantity::defined(2.0, "kg m^-3").unwrap();
        let mut empty = vec![0xaa; PHYSICS_SOURCE_SLOT_BYTES];
        assert_eq!(write_physics_sources(&[unsourced], &mut empty), 1);
        assert!(empty.iter().all(|&byte| byte == 0));

        let dataset: &'static str = Box::leak("d".repeat(PHYSICS_SOURCE_FIELD_BYTES).into_boxed_str());
        let revision: &'static str = Box::leak("r".repeat(PHYSICS_SOURCE_FIELD_BYTES).into_boxed_str());
        let full_row = row_with_density(dataset, revision);
        let mut full_fields = vec![0xaa; PHYSICS_SOURCE_SLOT_BYTES];
        assert_eq!(write_physics_sources(&[full_row], &mut full_fields), 1);
        assert_eq!(&full_fields[..PHYSICS_SOURCE_FIELD_BYTES], dataset.as_bytes());
        assert_eq!(&full_fields[PHYSICS_SOURCE_FIELD_BYTES..], revision.as_bytes());
    }

    #[test]
    fn source_writer_preserves_partial_write_contract_on_oversize_source() {
        let oversized: &'static str =
            Box::leak("x".repeat(PHYSICS_SOURCE_FIELD_BYTES + 1).into_boxed_str());
        let good = row_with_density("good", "r1");
        let bad = row_with_density(oversized, "r2");
        let mats = [good, bad];
        let mut bytes = vec![0xaa; PHYSICS_SOURCE_SLOT_BYTES * 8];
        assert_eq!(write_physics_sources(&mats, &mut bytes), -1);
        assert_eq!(&bytes[..4], b"good");
        assert!(bytes[PHYSICS_SOURCE_SLOT_BYTES * 4..PHYSICS_SOURCE_SLOT_BYTES * 5]
            .iter()
            .all(|&byte| byte == 0));
        assert!(bytes[PHYSICS_SOURCE_SLOT_BYTES * 5..]
            .iter()
            .all(|&byte| byte == 0xaa));
    }

    #[test]
    fn source_abi_refuses_invalid_or_short_buffers_without_writing() {
        assert_eq!(hua_material_physics_sources(std::ptr::null_mut(), PHYSICS_SOURCE_SLOT_BYTES as i32), 0);
        let mut byte = 0xaa;
        assert_eq!(hua_material_physics_sources(&mut byte, 0), 0);
        assert_eq!(hua_material_physics_sources(&mut byte, -1), 0);
        assert_eq!(byte, 0xaa);
        let mut short = [0xaa; PHYSICS_SOURCE_SLOT_BYTES - 1];
        assert_eq!(hua_material_physics_sources(short.as_mut_ptr(), short.len() as i32), 0);
        assert!(short.iter().all(|&byte| byte == 0xaa));
    }
}

/// Number of built-in block ids. Use `hua_world_block_count` for a world's
/// table, which also includes its declared rows.
#[no_mangle]
pub extern "C" fn hua_block_count() -> i32 {
    blocks::BLOCK_COUNT as i32
}

/// Number of material rows in one world, including declared rows.
#[no_mangle]
pub extern "C" fn hua_world_block_count(w: *const World) -> i32 {
    unsafe { w.as_ref() }.map_or(0, |w| w.mats.len() as i32)
}

/// One flag byte per built-in block: 1 solid, 2 opaque, 4 blend, 8 liquid,
/// 16 gravity, 32 plant. The world-scoped variant below includes declarations.
#[no_mangle]
pub extern "C" fn hua_block_flags(ptr: *mut u8, n: i32) {
    if ptr.is_null() || n <= 0 {
        return;
    }
    let n = (n as usize).min(blocks::BLOCK_COUNT);
    unsafe {
        write_flags(&BUILTIN_MATS, slice::from_raw_parts_mut(ptr, n));
    }
}

/// One flag byte per row in a world's material table.
#[no_mangle]
pub extern "C" fn hua_world_block_flags(w: *const World, ptr: *mut u8, n: i32) {
    let Some(w) = (unsafe { w.as_ref() }) else { return };
    if ptr.is_null() || n <= 0 {
        return;
    }
    let n = (n as usize).min(w.mats.len());
    unsafe {
        write_flags(&w.mats, slice::from_raw_parts_mut(ptr, n));
    }
}

/// i32 entries per row written by `hua_material_rows` and
/// `hua_world_material_rows`.
#[no_mangle]
pub extern "C" fn hua_material_stride() -> i32 {
    24
}

/// Tool-facing copy of the built-in material table (DECISIONS D20): writes up
/// to `cap / 24` rows of 24 i32 into `out`, in block-id order, and returns the
/// row count written. Layout: id, solid, opaque, blend, liquid, kind,
/// flammable, emissive, hardness, conductivity, heat_capacity, melt,
/// melt_to, boil, boil_to, freeze, freeze_to, source_k, spawn_k,
/// flow_period, spread, gravity, plant, reserved(0). The game never calls
/// this legacy built-in-only export (names/colours live in the client);
/// `tools/closure-smoke.mjs` derives its expectations from it so the battery
/// and the table cannot drift apart. Use `hua_world_material_rows` for a
/// world's declared rows too.
#[no_mangle]
pub extern "C" fn hua_material_rows(out: *mut i32, cap: i32) -> i32 {
    if out.is_null() || cap <= 0 {
        return 0;
    }
    let n = ((cap as usize) / 24).min(blocks::BLOCK_COUNT);
    let rows = unsafe { slice::from_raw_parts_mut(out, n * 24) };
    write_material_rows(&BUILTIN_MATS, rows);
    n as i32
}

/// Copy a world's complete material table, including declared rows, using the
/// same 24-i32 layout as `hua_material_rows`.
#[no_mangle]
pub extern "C" fn hua_world_material_rows(w: *const World, out: *mut i32, cap: i32) -> i32 {
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    if out.is_null() || cap <= 0 {
        return 0;
    }
    let n = ((cap as usize) / 24).min(w.mats.len());
    let rows = unsafe { slice::from_raw_parts_mut(out, n * 24) };
    write_material_rows(&w.mats, rows);
    n as i32
}

/// Number of f64 values per row written by `hua_material_physics_rows` and
/// `hua_world_material_physics_rows`.
/// Each of the four SI properties has value, sigma, and provenance code.
#[no_mangle]
pub extern "C" fn hua_material_physics_stride() -> i32 {
    12
}

/// Tool-facing SI material readings for the built-in table. Row layout is four
/// groups of `(value, sigma, provenance)` for density, specific heat, thermal
/// conductivity and emissivity. Provenance codes are 0 defined, 1 measured,
/// 2 derived, 3 assumed, 4 unknown. Unknown values are NaN with infinite sigma.
/// The existing 24-i32 gameplay row is unchanged. This export is read-only;
/// the heat solver reads the same `Mat::physical` values directly. Use the
/// world-scoped variant for declarations.
#[no_mangle]
pub extern "C" fn hua_material_physics_rows(out: *mut f64, cap: i32) -> i32 {
    if out.is_null() || cap <= 0 {
        return 0;
    }
    let n = ((cap as usize) / 12).min(blocks::BLOCK_COUNT);
    let rows = unsafe { slice::from_raw_parts_mut(out, n * 12) };
    write_physics_rows(&BUILTIN_MATS, rows);
    n as i32
}

/// Copy a world's SI material readings, including declared rows. Declared
/// rows therefore report `Unknown` (NaN value, infinite sigma, code 4), never
/// an invented physical value.
#[no_mangle]
pub extern "C" fn hua_world_material_physics_rows(w: *const World, out: *mut f64, cap: i32) -> i32 {
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    if out.is_null() || cap <= 0 {
        return 0;
    }
    let n = ((cap as usize) / 12).min(w.mats.len());
    let rows = unsafe { slice::from_raw_parts_mut(out, n * 12) };
    write_physics_rows(&w.mats, rows);
    n as i32
}

// ------------------------------------------------------------ physical readings

/// Number of f64 values written by `hua_standard_atmosphere`.
#[no_mangle]
pub extern "C" fn hua_atmosphere_stride() -> i32 {
    6
}

/// Tool-facing ISA-1976 reading. Writes geometric altitude, geopotential
/// altitude, temperature (K), pressure (Pa), density (kg/m^3), and speed of
/// sound (m/s). Returns zero for an invalid altitude or a short output buffer.
/// This is a standard reference atmosphere, not local weather.
#[no_mangle]
pub extern "C" fn hua_standard_atmosphere(
    altitude_m: f64,
    out: *mut f64,
    cap: i32,
) -> i32 {
    if out.is_null() || cap < 6 {
        return 0;
    }
    let Some(state) = physics::standard_atmosphere(altitude_m) else {
        return 0;
    };
    let values = [
        state.geometric_altitude_m,
        state.geopotential_altitude_m,
        state.temperature.value(),
        state.pressure.value(),
        state.density.value(),
        state.speed_of_sound.value(),
    ];
    unsafe {
        slice::from_raw_parts_mut(out, 6).copy_from_slice(&values);
    }
    6
}

/// Number of f64 values written by `hua_surface_env`.
#[no_mangle]
pub extern "C" fn hua_surface_env_stride() -> i32 {
    6
}

/// Tool-facing surface-environment reading at a place and altitude.
/// Inputs: geodetic latitude (degrees), geometric altitude above the ellipsoid
/// (metre), relative humidity (fraction, 0..1]. Writes gravity (m/s^2), ISA
/// pressure (Pa), ISA temperature (K), water boiling point (K, at that
/// pressure), Magnus saturation pressure at the ISA temperature (Pa) and dew
/// point (K, at that temperature and RH). Declared over 0..=5 000 m; returns
/// zero outside that or on non-finite input. A reference reading, not local
/// weather; no Hua law consumes it yet.
#[no_mangle]
pub extern "C" fn hua_surface_env(
    latitude_deg: f64,
    altitude_m: f64,
    relative_humidity: f64,
    out: *mut f64,
    cap: i32,
) -> i32 {
    if out.is_null() || cap < 6 {
        return 0;
    }
    let Some(env) = physics::surface_environment(latitude_deg, altitude_m, relative_humidity)
    else {
        return 0;
    };
    let values = [
        env.gravity_ms2,
        env.pressure_pa,
        env.temperature_k,
        env.boiling_point_k,
        env.humidity_saturation_pressure_pa,
        env.dew_point_k,
    ];
    if values.iter().any(|v| !v.is_finite()) {
        return 0;
    }
    unsafe {
        slice::from_raw_parts_mut(out, 6).copy_from_slice(&values);
    }
    6
}

/// Number of f64 values written by `hua_solar_state`.
#[no_mangle]
pub extern "C" fn hua_solar_stride() -> i32 {
    7
}

/// Tool-facing solar reading for a day of year, latitude and hour angle.
/// Writes declination, elevation, azimuth (degrees), extraterrestrial and
/// clear-sky surface irradiance (W/m^2), transmittance, and display intensity
/// scale. The last three values carry the declared clear-sky/exposure
/// approximations; they are not measurements of local weather.
#[no_mangle]
pub extern "C" fn hua_solar_state(
    day_of_year: f64,
    latitude_deg: f64,
    hour_angle_deg: f64,
    out: *mut f64,
    cap: i32,
) -> i32 {
    if out.is_null() || cap < 7 {
        return 0;
    }
    let declination = physics::solar_declination_deg(day_of_year);
    let elevation = physics::solar_elevation_deg(latitude_deg, declination, hour_angle_deg);
    let values = [
        declination,
        elevation,
        physics::solar_azimuth_deg(latitude_deg, declination, hour_angle_deg),
        physics::extraterrestrial_irradiance_w_m2(elevation),
        physics::surface_irradiance_w_m2(elevation),
        physics::atmospheric_transmission(elevation),
        physics::sun_intensity_scale(elevation),
    ];
    if values.iter().any(|v| !v.is_finite()) {
        return 0;
    }
    unsafe {
        slice::from_raw_parts_mut(out, 7).copy_from_slice(&values);
    }
    7
}

/// Thermal diffusivity in m^2/s, or NaN for invalid material inputs.
#[no_mangle]
pub extern "C" fn hua_thermal_diffusivity(
    k_w_m_k: f64,
    density_kg_m3: f64,
    cp_j_kg_k: f64,
) -> f64 {
    physics::thermal_diffusivity(k_w_m_k, density_kg_m3, cp_j_kg_k)
}

/// Net radiative flux in W/m^2, or NaN for invalid physical inputs.
#[no_mangle]
pub extern "C" fn hua_radiative_flux(t_k: f64, t_surr_k: f64, emissivity: f64) -> f64 {
    physics::radiative_flux_w_m2(t_k, t_surr_k, emissivity)
}

// ------------------------------------------------------------ world lifecycle

#[no_mangle]
pub extern "C" fn hua_world_new(seed: u32) -> *mut World {
    let w = Box::new(World::new(seed as u64));
    Box::into_raw(w)
}

/// Replay-only constructor for an unmarked pre-V9 HUS2 declaration table.
/// Normal game and tool worlds use `hua_world_new` and the current 36 rows.
#[no_mangle]
pub extern "C" fn hua_world_new_legacy(seed: u32) -> *mut World {
    let w = Box::new(World::new_legacy(seed as u64));
    Box::into_raw(w)
}

#[no_mangle]
pub extern "C" fn hua_world_free(w: *mut World) {
    if !w.is_null() {
        unsafe { drop(Box::from_raw(w)) };
    }
}

/// Validate and register one definition-language declaration in this world.
/// Returns the new block id (>= the built-in count) on success. Negative
/// values are errors: -1 null world/pointer, -2 invalid UTF-8, -3 invalid
/// declaration, -4 duplicate name, -5 full byte-id table. No row is appended
/// on any error. The source buffer is borrowed only for this call.
#[no_mangle]
pub extern "C" fn hua_declare_matter(w: *mut World, ptr: *const u8, len: usize) -> i32 {
    if ptr.is_null() {
        return -1;
    }
    let w = match unsafe { w.as_mut() } {
        Some(w) => w,
        None => return -1,
    };
    let source = match std::str::from_utf8(unsafe { slice::from_raw_parts(ptr, len) }) {
        Ok(source) => source,
        Err(_) => return -2,
    };
    match w.declare_matter(source) {
        Ok(id) => id as i32,
        Err(declare::DeclareError::DuplicateName(_)) => -4,
        Err(declare::DeclareError::TableFull) => -5,
        Err(_) => -3,
    }
}

/// Replay-only import of a declaration carrying the narrow legacy
/// `select`/`mux` name exception. The current table and current id space are
/// retained; ordinary Forge authoring continues to use `hua_declare_matter`.
#[no_mangle]
pub extern "C" fn hua_declare_matter_legacy_names(
    w: *mut World,
    ptr: *const u8,
    len: usize,
) -> i32 {
    if ptr.is_null() {
        return -1;
    }
    let w = match unsafe { w.as_mut() } {
        Some(w) => w,
        None => return -1,
    };
    let source = match std::str::from_utf8(unsafe { slice::from_raw_parts(ptr, len) }) {
        Ok(source) => source,
        Err(_) => return -2,
    };
    match w.declare_matter_legacy_names(source) {
        Ok(id) => id as i32,
        Err(declare::DeclareError::DuplicateName(_)) => -4,
        Err(declare::DeclareError::TableFull) => -5,
        Err(_) => -3,
    }
}

/// Number of canonical declaration rows in this world. Declared rows occupy
/// ids `BLOCK_COUNT..BLOCK_COUNT + count`; the built-in table is not included.
#[no_mangle]
pub extern "C" fn hua_world_declaration_count(w: *const World) -> i32 {
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    w.declarations.len() as i32
}

/// Copy one canonical declaration source into `ptr`, returning its UTF-8 byte
/// length. A null/short buffer writes nothing and returns the required length;
/// a negative return means an invalid world or declaration index. The source
/// is the same canonical form used by HUA4 and `World::state_hash`, so a client
/// can rebuild its display metadata without maintaining a second declaration
/// parser or trusting author formatting.
#[no_mangle]
pub extern "C" fn hua_world_declaration_source(
    w: *const World,
    index: i32,
    ptr: *mut u8,
    cap: i32,
) -> i32 {
    let Some(w) = (unsafe { w.as_ref() }) else { return -1 };
    if index < 0 || index as usize >= w.declarations.len() {
        return -1;
    }
    let source = w.declarations[index as usize].canonical_source();
    let len = source.len();
    if len > i32::MAX as usize {
        return -1;
    }
    if ptr.is_null() || cap <= 0 || (cap as usize) < len {
        return len as i32;
    }
    unsafe {
        slice::from_raw_parts_mut(ptr, len).copy_from_slice(source.as_bytes());
    }
    len as i32
}

#[no_mangle]
pub extern "C" fn hua_world_set_player(w: *mut World, x: i32, z: i32) {
    if let Some(w) = unsafe { w.as_mut() } {
        w.set_player(x, z);
    }
}

#[no_mangle]
pub extern "C" fn hua_spawn(w: *mut World, out: *mut i32) {
    if let Some(w) = unsafe { w.as_ref() } {
        if !out.is_null() {
            unsafe {
                *out = w.spawn.0;
                *out.add(1) = w.spawn.1;
                *out.add(2) = w.spawn.2;
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn hua_height(w: *mut World, x: i32, z: i32) -> i32 {
    match unsafe { w.as_ref() } {
        Some(w) => w.height_at(x, z),
        None => 0,
    }
}

// ------------------------------------------------------------ accessors

#[no_mangle]
pub extern "C" fn hua_get_block(w: *mut World, x: i32, y: i32, z: i32) -> u16 {
    match unsafe { w.as_ref() } {
        Some(w) => w.get_block(x, y, z),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_set_block(w: *mut World, x: i32, y: i32, z: i32, id: u16) -> u16 {
    match unsafe { w.as_mut() } {
        Some(w) => w.set_block(x, y, z, id),
        None => 0,
    }
}

/// Read the row-interpreted information `data` byte. This is tool-facing state
/// access, not a general block editor: block writes remain the only way to
/// change matter ids.
#[no_mangle]
pub extern "C" fn hua_get_data(w: *mut World, x: i32, y: i32, z: i32) -> u8 {
    match unsafe { w.as_ref() } {
        Some(w) => w.get_data(x, y, z),
        None => 0,
    }
}

/// Set an information cell's `data` byte and wake its neighbourhood. The
/// caller must use the meaning declared for the row; this does not alter the
/// block id or auxiliary layout.
#[no_mangle]
pub extern "C" fn hua_set_data(w: *mut World, x: i32, y: i32, z: i32, value: u8) -> i32 {
    let Some(w) = (unsafe { w.as_mut() }) else { return 0 };
    // get_block returns AIR for an unresident cell (and BEDROCK below the
    // world), so this also rejects invalid coordinates without a write.
    let id = w.get_block(x, y, z);
    if !blocks::is_information_kind(w.mat(id).kind) {
        return 0;
    }
    w.set_data(x, y, z, value);
    w.enqueue(x, y, z);
    for (nx, ny, nz) in crate::world::neighbors6(x, y, z) {
        w.enqueue(nx, ny, nz);
    }
    1
}

/// Read the independent input/output masks of an information row. Two bytes
/// are written in `FACINGS` bit order. SELECT returns its derived union/output
/// masks; use `hua_get_select_faces` when the four roles are needed.
#[no_mangle]
pub extern "C" fn hua_get_info_faces(w: *mut World, x: i32, y: i32, z: i32, out: *mut u8) -> i32 {
    if out.is_null() {
        return 0;
    }
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    let id = w.get_block(x, y, z);
    if !blocks::is_information_kind(w.mat(id).kind) {
        return 0;
    }
    let (input, output) = w.info_masks(x, y, z);
    unsafe {
        *out = input;
        *out.add(1) = output;
    }
    1
}

/// Set independent input/output masks on a non-SELECT information row. SELECT
/// deliberately refuses this ambiguous operation; its four named faces have
/// their own ABI below. Returns 1 on an accepted write and 0 on refusal.
#[no_mangle]
pub extern "C" fn hua_set_info_faces(
    w: *mut World,
    x: i32,
    y: i32,
    z: i32,
    input: u8,
    output: u8,
) -> i32 {
    match unsafe { w.as_mut() } {
        Some(w) => i32::from(w.set_info_faces(x, y, z, input, output)),
        None => 0,
    }
}

/// Read a SELECT layout as twelve i32 values: control, input A, input B and
/// output, each an x/y/z vector. Returns 1 only for a resident SELECT with a
/// valid layout; malformed and non-SELECT cells return 0 and write nothing.
#[no_mangle]
pub extern "C" fn hua_get_select_faces(
    w: *mut World,
    x: i32,
    y: i32,
    z: i32,
    out: *mut i32,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    let Some(faces) = w.select_faces(x, y, z) else { return 0 };
    for (role, face) in faces.iter().enumerate() {
        for axis in 0..3 {
            unsafe { *out.add(role * 3 + axis) = face[axis] };
        }
    }
    1
}

/// Set all four SELECT faces atomically from twelve i32 values in the same
/// control/A/B/output order as `hua_get_select_faces`. Duplicate, non-axis and
/// malformed layouts are refused without changing the old layout.
#[no_mangle]
pub extern "C" fn hua_set_select_faces(
    w: *mut World,
    x: i32,
    y: i32,
    z: i32,
    faces: *const i32,
) -> i32 {
    if faces.is_null() {
        return 0;
    }
    let Some(w) = (unsafe { w.as_mut() }) else { return 0 };
    let mut layout = [[0; 3]; 4];
    for (role, face) in layout.iter_mut().enumerate() {
        for axis in 0..3 {
            face[axis] = unsafe { *faces.add(role * 3 + axis) };
        }
    }
    i32::from(w.set_select_faces(x, y, z, layout))
}

/// Read a PROGRAM layout as twelve i32 values in control/A/B/output order.
/// Returns 1 only for a resident PROGRAM with a valid layout; other cells and
/// malformed layouts return 0 and write nothing.
#[no_mangle]
pub extern "C" fn hua_get_program_faces(
    w: *mut World,
    x: i32,
    y: i32,
    z: i32,
    out: *mut i32,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    let Some(faces) = w.program_faces(x, y, z) else { return 0 };
    for (role, face) in faces.iter().enumerate() {
        for axis in 0..3 {
            unsafe { *out.add(role * 3 + axis) = face[axis] };
        }
    }
    1
}

/// Set all four PROGRAM faces atomically from twelve i32 values in
/// control/A/B/output order. Duplicate, non-axis and malformed layouts are
/// refused without changing the old layout.
#[no_mangle]
pub extern "C" fn hua_set_program_faces(
    w: *mut World,
    x: i32,
    y: i32,
    z: i32,
    faces: *const i32,
) -> i32 {
    if faces.is_null() {
        return 0;
    }
    let Some(w) = (unsafe { w.as_mut() }) else { return 0 };
    let mut layout = [[0i32; 3]; 4];
    for role in 0..4 {
        for axis in 0..3 {
            layout[role][axis] = unsafe { *faces.add(role * 3 + axis) };
        }
    }
    i32::from(w.set_program_faces(x, y, z, layout))
}

/// `hua_set_block` for the player's own hand, placing or digging (id 0):
/// natural matter keeps its cut edges.
#[no_mangle]
pub extern "C" fn hua_place_block(w: *mut World, x: i32, y: i32, z: i32, id: u16) -> u16 {
    match unsafe { w.as_mut() } {
        Some(w) => w.place_block(x, y, z, id),
        None => 0,
    }
}

/// Tool-facing V5 soil read: writes fertility then moisture into two bytes.
/// Non-soil and non-resident cells read as zero, as `World::get_soil` does.
#[no_mangle]
pub extern "C" fn hua_get_soil(w: *mut World, x: i32, y: i32, z: i32, out: *mut u8) -> i32 {
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    if out.is_null() {
        return 0;
    }
    let (fertility, moisture) = w.get_soil(x, y, z);
    unsafe {
        *out = fertility;
        *out.add(1) = moisture;
    }
    1
}

/// Tool-facing V5 soil write. Returns 1 only for a resident DIRT/GRASS cell;
/// it never reinterprets or writes the cell's `data` byte.
#[no_mangle]
pub extern "C" fn hua_set_soil(w: *mut World, x: i32, y: i32, z: i32, fertility: u8, moisture: u8) -> i32 {
    match unsafe { w.as_mut() } {
        Some(w) => i32::from(w.set_soil(x, y, z, fertility, moisture)),
        None => 0,
    }
}

/// V11 atmospheric read stride: `[mass_g, humidity_permille]` as exact u64
/// entries. The humidity value is the declared coarse index, not an EOS RH.
#[no_mangle]
pub extern "C" fn hua_vapour_stride() -> i32 {
    2
}

#[no_mangle]
pub extern "C" fn hua_vapour_read(
    w: *const World,
    x: i32,
    y: i32,
    z: i32,
    out: *mut u64,
    cap: i32,
) -> i32 {
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    if out.is_null() || cap < 2 {
        return 0;
    }
    let row = [
        w.vapour_at(x, y, z),
        u64::from(w.vapour_humidity_permille(x, y, z)),
    ];
    unsafe { std::ptr::copy_nonoverlapping(row.as_ptr(), out, 2) };
    2
}

/// Total water mass in the sparse atmospheric field, in grams.
#[no_mangle]
pub extern "C" fn hua_vapour_total(w: *const World) -> u64 {
    unsafe { w.as_ref() }.map_or(0, World::vapour_total_g)
}

/// Read-only V11 calibration vector: cell size, wind xyz, rise xyz, advection
/// period, rise period, evaporation period, minimum warm delta K, and the
/// declared humidity-index denominator. All values are Assumed game settings.
#[no_mangle]
pub extern "C" fn hua_vapour_config_stride() -> i32 {
    12
}

#[no_mangle]
pub extern "C" fn hua_vapour_config(out: *mut i32, cap: i32) -> i32 {
    if out.is_null() || cap < 12 {
        return 0;
    }
    let row = [
        crate::world::VAPOUR_CELL,
        crate::world::VAPOUR_WIND[0],
        crate::world::VAPOUR_WIND[1],
        crate::world::VAPOUR_WIND[2],
        crate::world::VAPOUR_RISE[0],
        crate::world::VAPOUR_RISE[1],
        crate::world::VAPOUR_RISE[2],
        crate::world::VAPOUR_ADVECT_TICKS as i32,
        crate::world::VAPOUR_RISE_TICKS as i32,
        crate::world::EVAPORATION_PERIOD_TICKS as i32,
        crate::world::EVAPORATION_MIN_WARM_K as i32,
        crate::world::VAPOUR_SATURATION_G as i32,
    ];
    unsafe { std::ptr::copy_nonoverlapping(row.as_ptr(), out, row.len()) };
    row.len() as i32
}

/// V12 weather read stride: `[phase, packets, cloud_ticks_left, raw_aux]` as
/// exact u64 entries. Phase 1 is cloud, 2 is rain, and 0 is ordinary matter.
#[no_mangle]
pub extern "C" fn hua_weather_stride() -> i32 {
    4
}

#[no_mangle]
pub extern "C" fn hua_weather_read(
    w: *const World,
    x: i32,
    y: i32,
    z: i32,
    out: *mut u64,
    cap: i32,
) -> i32 {
    let Some(w) = (unsafe { w.as_ref() }) else { return 0 };
    if out.is_null() || cap < 4 {
        return 0;
    }
    let phase = w.weather_at(x, y, z);
    let packets = u64::from(phase != 0);
    let hold = if phase == crate::world::WEATHER_CLOUD {
        u64::from(w.get_data(x, y, z))
    } else {
        0
    };
    let row = [u64::from(phase), packets, hold, u64::from(w.get_aux(x, y, z))];
    unsafe { std::ptr::copy_nonoverlapping(row.as_ptr(), out, row.len()) };
    row.len() as i32
}

/// Total whole water-voxel packets held by V12 cloud/rain cells.
#[no_mangle]
pub extern "C" fn hua_weather_total(w: *const World) -> u64 {
    unsafe { w.as_ref() }.map_or(0, World::weather_total_packets)
}

/// Combined declared water account in grams: resident liquid WATER + coarse
/// vapour + whole V12 cloud/rain packets. Soil moisture is not a mass unit.
#[no_mangle]
pub extern "C" fn hua_water_account(w: *const World) -> u64 {
    unsafe { w.as_ref() }.map_or(0, World::water_account_g)
}

/// Read-only V12 calibration vector: condensation period, cloud hold ticks,
/// and the non-mass soil-moisture increment on rain impact.
#[no_mangle]
pub extern "C" fn hua_weather_config_stride() -> i32 {
    3
}

#[no_mangle]
pub extern "C" fn hua_weather_config(out: *mut i32, cap: i32) -> i32 {
    if out.is_null() || cap < 3 {
        return 0;
    }
    let row = [
        crate::world::CONDENSATION_PERIOD_TICKS as i32,
        i32::from(crate::world::CLOUD_HOLD_TICKS),
        i32::from(crate::world::RAIN_SOIL_MOISTURE),
    ];
    unsafe { std::ptr::copy_nonoverlapping(row.as_ptr(), out, row.len()) };
    row.len() as i32
}

#[no_mangle]
pub extern "C" fn hua_get_light(w: *mut World, x: i32, y: i32, z: i32) -> u8 {
    match unsafe { w.as_ref() } {
        Some(w) => w.get_light(x, y, z),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_get_temp(w: *mut World, x: i32, y: i32, z: i32) -> i32 {
    match unsafe { w.as_ref() } {
        Some(w) => w.get_temp(x, y, z) as i32,
        None => 0,
    }
}

/// Tool-facing temperature write (DECISIONS D20): sets a resident cell's
/// temperature so `tools/closure-smoke.mjs` can probe phase thresholds
/// exactly. The game never calls this (no wrapped export in `web/`); a cell
/// in an unresident chunk is silently untouched, as with `set_temp` itself.
#[no_mangle]
pub extern "C" fn hua_set_temp(w: *mut World, x: i32, y: i32, z: i32, t: i32) -> i32 {
    match unsafe { w.as_mut() } {
        Some(w) => {
            w.set_temp(x, y, z, t.clamp(i16::MIN as i32, i16::MAX as i32) as i16);
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_ensure_chunk(w: *mut World, cx: i32, cy: i32, cz: i32) {
    if let Some(w) = unsafe { w.as_mut() } {
        w.ensure_chunk(cx, cy, cz);
    }
}

#[no_mangle]
pub extern "C" fn hua_relight(w: *mut World, cx: i32, cy: i32, cz: i32) {
    if let Some(w) = unsafe { w.as_mut() } {
        w.relight(cx, cy, cz);
    }
}

#[no_mangle]
pub extern "C" fn hua_chunk_dirty(w: *mut World, cx: i32, cy: i32, cz: i32) -> i32 {
    match unsafe { w.as_ref() } {
        Some(w) => match slot_of(cx, cy, cz) {
            Some(s) => w.dirty[s] as i32,
            None => 0,
        },
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_clear_dirty(w: *mut World, cx: i32, cy: i32, cz: i32) {
    if let Some(w) = unsafe { w.as_mut() } {
        if let Some(s) = slot_of(cx, cy, cz) {
            w.dirty[s] = false;
        }
    }
}

#[no_mangle]
pub extern "C" fn hua_tick(w: *mut World, n: u32) {
    if let Some(w) = unsafe { w.as_mut() } {
        for _ in 0..n {
            w.step();
        }
    }
}

/// The world's time of day, derived from its own tick counter — the sun the
/// laws absorb is the same sun the renderer draws. 0 midnight .. 1 midnight.
#[no_mangle]
pub extern "C" fn hua_tod(w: *const World) -> f64 {
    match unsafe { w.as_ref() } {
        Some(w) => crate::world::scene_tod(w.tick),
        None => f64::NAN,
    }
}

/// Drain witnessed transformations into `out` as 6 i32 each
/// (x, y, z, from, to, cause). Returns how many were written.
#[no_mangle]
pub extern "C" fn hua_take_events(w: *mut World, out: *mut i32, max: u32) -> u32 {
    let w = match unsafe { w.as_mut() } {
        Some(w) => w,
        None => return 0,
    };
    if out.is_null() {
        return 0;
    }
    let n = w.events.len().min(max as usize);
    let out = unsafe { slice::from_raw_parts_mut(out, n * 6) };
    for (row, e) in out.chunks_exact_mut(6).zip(w.events.drain(..n)) {
        row.copy_from_slice(&[e.x, e.y, e.z, e.from as i32, e.to as i32, e.cause as i32]);
    }
    n as u32
}

// ------------------------------------------------------------ meshing

/// Mesh a chunk into `out`. Returns the required byte count. If `cap` is smaller,
/// only `cap` bytes are written and the caller should retry with a larger buffer.
#[no_mangle]
pub extern "C" fn hua_mesh_chunk(w: *mut World, cx: i32, cy: i32, cz: i32, out: *mut u8, cap: usize) -> usize {
    let w = match unsafe { w.as_mut() } {
        Some(w) => w,
        None => return 0,
    };
    w.ensure_chunk(cx, cy, cz);
    w.settle_light(cx, cy, cz);
    let data = mesh::mesh_chunk(w, cx, cy, cz);
    let n = data.len();
    if !out.is_null() {
        let m = n.min(cap);
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), out, m);
        }
    }
    n
}

/// Build the far field (see far.rs) into `out`. Returns the required byte count;
/// only `cap` bytes are written if it is more, and the caller retries.
#[no_mangle]
pub extern "C" fn hua_far_mesh(w: *mut World, out: *mut u8, cap: usize) -> usize {
    let w = match unsafe { w.as_ref() } {
        Some(w) => w,
        None => return 0,
    };
    let data = far::far_mesh(w);
    let n = data.len();
    if !out.is_null() {
        let m = n.min(cap);
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), out, m) };
    }
    n
}

// ------------------------------------------------------------ persistence

#[no_mangle]
pub extern "C" fn hua_save(w: *mut World, out: *mut u8, cap: usize) -> usize {
    let w = match unsafe { w.as_mut() } {
        Some(w) => w,
        None => return 0,
    };
    let data = w.save();
    let n = data.len();
    if !out.is_null() {
        let m = n.min(cap);
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), out, m) };
    }
    n
}

#[no_mangle]
pub extern "C" fn hua_load(w: *mut World, ptr: *const u8, len: usize) -> i32 {
    let w = match unsafe { w.as_mut() } {
        Some(w) => w,
        None => return 0,
    };
    if ptr.is_null() {
        return 0;
    }
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    if w.load(bytes) {
        1
    } else {
        0
    }
}

/// A deterministic hash of the resident world (for save/load verification).
#[no_mangle]
pub extern "C" fn hua_world_hash(w: *mut World) -> u64 {
    let w = match unsafe { w.as_ref() } {
        Some(w) => w,
        None => return 0,
    };
    let mut h: u64 = 0xcbf29ce484222325;
    for c in w.chunks.iter().flatten() {
        for i in 0..world::CHUNK_VOL {
            h ^= c.blocks[i] as u64;
            h = h.wrapping_mul(0x100000001b3);
            h ^= c.soil_fertility[i] as u64;
            h = h.wrapping_mul(0x100000001b3);
            h ^= c.soil_moisture[i] as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    w.fold_vapour(&mut h);
    h
}

/// Tool-facing full-state hash (DECISIONS D21 and V3): folds every resident
/// chunk's blocks, skylight, glow, integer temperature, fractional heat
/// residual, per-id data, V5 soil fertility/moisture and hand-shaped bits, plus
/// seed and tick; then folds the canonical declared material table when
/// declarations exist. It remains
/// resident-set dependent by design, like `hua_world_hash`, so a transformation
/// scroll records the stream calls that produced the residency. The game calls
/// it only when exporting a scroll; `tools/replay-smoke.mjs` verifies against
/// it. The implementation lives on `World` so native save/load tests and this
/// ABI export cannot drift apart.
#[no_mangle]
pub extern "C" fn hua_state_hash(w: *mut World) -> u64 {
    match unsafe { w.as_ref() } {
        Some(w) => w.state_hash(),
        None => 0,
    }
}

/// The golden-scenario hash (ENGINE §4, DECISIONS D18): `seed` → hash over
/// one scripted worldgen+sim scenario, computed by this kernel on this
/// target. Tool-facing (`tools/golden.mjs` compares native vs wasm vs the
/// committed `tools/golden.txt`); the game never calls it. Additive exports
/// do not bump `VERSION`.
#[no_mangle]
pub extern "C" fn hua_golden_hash(seed: u32) -> u64 {
    golden::scenario_hash(seed as u64)
}

// ------------------------------------------------------------ conservation books

/// Number of f64 values written by `hua_ledger_read`.
#[no_mangle]
pub extern "C" fn hua_ledger_stride() -> i32 {
    9
}

/// Tool-facing conservation reading. Row layout is `[net, absorbed, released,
/// open, entropy, faces, open terms, refusals, chemical]`. Counts are f64; they are exact
/// below 2^53, well beyond a live world's run length. The closed ENERGY book
/// (`net`) is zero for conduction and carries the combustion transfers (D32),
/// so the closure invariant is `net + chemical == 0`. `open` carries terms the
/// laws declare as not conserved (sources, radiated light, numerical clamps)
/// each under a cause name.
/// Read-only and additive; the game never calls it.
#[no_mangle]
pub extern "C" fn hua_ledger_read(w: *const World, out: *mut f64, cap: i32) -> i32 {
    let w = match unsafe { w.as_ref() } {
        Some(w) => w,
        None => return 0,
    };
    if out.is_null() || cap < 9 {
        return 0;
    }
    let row = unsafe { slice::from_raw_parts_mut(out, 9) };
    let l = &w.ledger;
    row.copy_from_slice(&[
        l.net_j(),
        l.absorbed_j(),
        l.released_j(),
        l.open_j(),
        l.entropy_j_k(),
        l.faces as f64,
        l.open_terms as f64,
        l.refusals as f64,
        l.chemical_j(),
    ]);
    9
}

/// A deterministic digest of the conservation account, for cross-target gates.
#[no_mangle]
pub extern "C" fn hua_ledger_digest(w: *const World) -> u64 {
    unsafe { w.as_ref() }.map_or(0, |w| w.ledger.digest())
}

/// Tool-facing conservation reading for the golden scenario (seed → 600 scripted
/// ticks). Runs the same `golden::scenario_world` the hash gate runs, so the tool
/// never has to restate the scenario. The game never calls this; `examples/ledger.rs`
/// is the native side. Row layout is `hua_ledger_read`'s.
#[no_mangle]
pub extern "C" fn hua_golden_ledger_read(seed: u32, out: *mut f64, cap: i32) -> i32 {
    if out.is_null() || cap < 9 {
        return 0;
    }
    let ledger = golden::ledger_receipt(seed as u64);
    let row = unsafe { slice::from_raw_parts_mut(out, 9) };
    row.copy_from_slice(&[
        ledger.net_j(),
        ledger.absorbed_j(),
        ledger.released_j(),
        ledger.open_j(),
        ledger.entropy_j_k(),
        ledger.faces as f64,
        ledger.open_terms as f64,
        ledger.refusals as f64,
        ledger.chemical_j(),
    ]);
    9
}

/// A deterministic digest of the golden scenario's conservation account.
#[no_mangle]
pub extern "C" fn hua_golden_ledger_digest(seed: u32) -> u64 {
    golden::ledger_receipt(seed as u64).digest()
}

// ------------------------------------------------------------ player

#[no_mangle]
pub extern "C" fn hua_player_new(w: *mut World) -> *mut Player {
    match unsafe { w.as_ref() } {
        Some(w) => Box::into_raw(Box::new(Player::new(w))),
        None => std::ptr::null_mut(),
    }
}

/// [x, y, z, vx, vy, vz, yaw, pitch, on ground, flying] as f64.
#[no_mangle]
pub extern "C" fn hua_player_state(p: *mut Player) -> *const f64 {
    let Some(p) = (unsafe { p.as_mut() }) else { return std::ptr::null() };
    let flags = [p.on_ground as u8 as f64, p.fly as u8 as f64];
    p.out_state[..3].copy_from_slice(&p.pos);
    p.out_state[3..6].copy_from_slice(&p.vel);
    p.out_state[6..8].copy_from_slice(&[p.yaw, p.pitch]);
    p.out_state[8..].copy_from_slice(&flags);
    p.out_state.as_ptr()
}

/// Tool-facing player fold (DECISIONS D21): see `Player::state_hash`.
#[no_mangle]
pub extern "C" fn hua_player_state_hash(p: *mut Player) -> u64 {
    match unsafe { p.as_ref() } {
        Some(p) => p.state_hash(),
        None => 0,
    }
}

/// Put the player somewhere, at rest.
#[no_mangle]
pub extern "C" fn hua_player_set(p: *mut Player, x: f64, y: f64, z: f64, yaw: f64, pitch: f64, fly: i32) {
    if let Some(p) = unsafe { p.as_mut() } {
        p.pos = [x, y, z];
        p.vel = [0.0; 3];
        (p.yaw, p.pitch, p.fly) = (yaw, pitch, fly != 0);
    }
}

/// Move one frame. `keys` are bits (player.rs). Returns [events, block landed
/// on, block stepped on].
#[no_mangle]
pub extern "C" fn hua_player_step(
    p: *mut Player, w: *mut World, keys: u32, look_dx: f64, look_dy: f64, dt: f64,
) -> *const i32 {
    let (Some(p), Some(w)) = (unsafe { p.as_mut() }, unsafe { w.as_ref() }) else { return std::ptr::null() };
    p.step(w, keys, look_dx, look_dy, dt);
    p.out.as_ptr()
}

#[no_mangle]
pub extern "C" fn hua_player_unstick(p: *mut Player, w: *mut World) {
    if let (Some(p), Some(w)) = (unsafe { p.as_mut() }, unsafe { w.as_ref() }) {
        p.unstick(w);
    }
}

#[no_mangle]
pub extern "C" fn hua_player_respawn(p: *mut Player, w: *mut World) {
    if let (Some(p), Some(w)) = (unsafe { p.as_mut() }, unsafe { w.as_ref() }) {
        p.respawn(w);
    }
}

/// Switch flight on or off; returns whether now flying.
#[no_mangle]
pub extern "C" fn hua_player_toggle_fly(p: *mut Player) -> i32 {
    let Some(p) = (unsafe { p.as_mut() }) else { return 0 };
    p.fly = !p.fly;
    if p.fly {
        p.vel[1] = 0.0;
    }
    p.fly as i32
}

/// Answer with [x, y, z, a, b, c] for the client, or null.
fn answer(p: &mut Player, hit: Option<([i32; 3], [i32; 3])>) -> *const i32 {
    match hit {
        Some((at, rest)) => {
            p.out[..3].copy_from_slice(&at);
            p.out[3..].copy_from_slice(&rest);
            p.out.as_ptr()
        }
        None => std::ptr::null(),
    }
}

/// The cell aimed at and the face it was entered by: [x, y, z, nx, ny, nz].
#[no_mangle]
pub extern "C" fn hua_player_aim(p: *mut Player, w: *mut World) -> *const i32 {
    let (Some(p), Some(w)) = (unsafe { p.as_mut() }, unsafe { w.as_ref() }) else { return std::ptr::null() };
    let hit = p.aim(w);
    answer(p, hit)
}

/// Break what is aimed at: [x, y, z, what was there], or null.
#[no_mangle]
pub extern "C" fn hua_player_dig(p: *mut Player, w: *mut World) -> *const i32 {
    let (Some(p), Some(w)) = (unsafe { p.as_mut() }, unsafe { w.as_mut() }) else { return std::ptr::null() };
    let done = p.dig(w).map(|(at, id)| (at, [id as i32, 0, 0]));
    answer(p, done)
}

/// Set `id` against the face aimed at: [x, y, z, id], or null.
#[no_mangle]
pub extern "C" fn hua_player_place(p: *mut Player, w: *mut World, id: u16) -> *const i32 {
    let (Some(p), Some(w)) = (unsafe { p.as_mut() }, unsafe { w.as_mut() }) else { return std::ptr::null() };
    let done = p.place(w, id).map(|(at, id)| (at, [id as i32, 0, 0]));
    answer(p, done)
}

// ------------------------------------------------------------ view

#[no_mangle]
pub extern "C" fn hua_view_new() -> *mut View {
    Box::into_raw(Box::new(View::new()))
}

/// Mesh the next chunk needed within `reach`. Returns [slot, origin x, y, z,
/// mesh pointer, mesh length], or null when nothing is left to do.
#[no_mangle]
pub extern "C" fn hua_view_stream(v: *mut View, w: *mut World, x: f64, z: f64, reach: i32) -> *const u32 {
    let (Some(v), Some(w)) = (unsafe { v.as_mut() }, unsafe { w.as_mut() }) else { return std::ptr::null() };
    if v.stream(w, x, z, reach) {
        v.streamed.as_ptr()
    } else {
        std::ptr::null()
    }
}

/// Drop chunks out of reach: [count, slots...].
#[no_mangle]
pub extern "C" fn hua_view_evict(v: *mut View, x: f64, z: f64, reach: i32) -> *const u32 {
    let Some(v) = (unsafe { v.as_mut() }) else { return std::ptr::null() };
    v.evict(x, z, reach);
    v.evicted.as_ptr()
}

/// Paint a texture (paint.rs): 0 grain, 1 sprites, 2 cloud. Read `hua_view_len`
/// bytes and release once uploaded.
#[no_mangle]
pub extern "C" fn hua_view_texture(v: *mut View, seed: u32, which: u32) -> *const u8 {
    let Some(v) = (unsafe { v.as_mut() }) else { return std::ptr::null() };
    v.paint(seed, which);
    v.asset.as_ptr()
}

/// Build the far land (far.rs gives its layout); release it once uploaded.
#[no_mangle]
pub extern "C" fn hua_view_far(v: *mut View, w: *mut World) -> *const u8 {
    let (Some(v), Some(w)) = (unsafe { v.as_mut() }, unsafe { w.as_ref() }) else { return std::ptr::null() };
    v.build_far(w);
    v.asset.as_ptr()
}

#[no_mangle]
pub extern "C" fn hua_view_len(v: *const View) -> usize {
    unsafe { v.as_ref() }.map_or(0, |v| v.asset.len())
}

#[no_mangle]
pub extern "C" fn hua_view_release(v: *mut View) {
    if let Some(v) = unsafe { v.as_mut() } {
        v.asset = Vec::new();
    }
}

/// Describe the next frame (view.rs gives the layout). `forest` is the far
/// forest's share in permille (0..1000; see view.rs `Detail`).
#[no_mangle]
pub extern "C" fn hua_view_frame(
    v: *mut View, p: *const Player, width: f64, height: f64, tod: f64, reach: i32, grass: f64, forest: i32,
) -> *const u32 {
    let (Some(v), Some(p)) = (unsafe { v.as_mut() }, unsafe { p.as_ref() }) else { return std::ptr::null() };
    let forest = (forest.clamp(0, 1000) as f64) / 1000.0;
    v.frame(p, width, height, tod, &Detail { reach, grass, forest });
    v.frame.as_ptr()
}

// ------------------------------------------------------------ particles

#[no_mangle]
pub extern "C" fn hua_particles_new(seed: u32) -> *mut Particles {
    Box::into_raw(Box::new(Particles::new(seed as u64)))
}

#[no_mangle]
pub extern "C" fn hua_particles_burst(
    ps: *mut Particles, kind: u32, x: f32, y: f32, z: f32, r: f32, g: f32, b: f32,
) {
    if let Some(ps) = unsafe { ps.as_mut() } {
        ps.burst(kind, [x, y, z], [r, g, b]);
    }
}

#[no_mangle]
pub extern "C" fn hua_particles_smoulder(ps: *mut Particles, w: *mut World, x: i32, y: i32, z: i32) {
    if let (Some(ps), Some(w)) = (unsafe { ps.as_mut() }, unsafe { w.as_ref() }) {
        ps.smoulder(w, [x, y, z]);
    }
}

#[no_mangle]
pub extern "C" fn hua_particles_update(ps: *mut Particles, dt: f32) {
    if let Some(ps) = unsafe { ps.as_mut() } {
        ps.update(dt);
    }
}

#[no_mangle]
pub extern "C" fn hua_particles_count(ps: *const Particles) -> u32 {
    unsafe { ps.as_ref() }.map_or(0, |p| p.count as u32)
}

/// Positions (xyz), colours (rgba) and sizes, each `particles::MAX` long.
#[no_mangle]
pub extern "C" fn hua_particles_pos(ps: *const Particles) -> *const f32 {
    unsafe { ps.as_ref() }.map_or(std::ptr::null(), |p| p.pos.as_ptr())
}

#[no_mangle]
pub extern "C" fn hua_particles_color(ps: *const Particles) -> *const f32 {
    unsafe { ps.as_ref() }.map_or(std::ptr::null(), |p| p.color.as_ptr())
}

#[no_mangle]
pub extern "C" fn hua_particles_size(ps: *const Particles) -> *const f32 {
    unsafe { ps.as_ref() }.map_or(std::ptr::null(), |p| p.size.as_ptr())
}

// ------------------------------------------------------------ sound

#[no_mangle]
pub extern "C" fn hua_synth_noise(seed: u32, out: *mut f32, n: usize) {
    if !out.is_null() {
        synth::noise(seed as u64, unsafe { slice::from_raw_parts_mut(out, n) });
    }
}

#[no_mangle]
pub extern "C" fn hua_synth_pluck(seed: u32, rate: f32, freq: f32, out: *mut f32, n: usize) {
    if !out.is_null() {
        synth::pluck(seed as u64, rate, freq, unsafe { slice::from_raw_parts_mut(out, n) });
    }
}
