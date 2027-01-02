// World state: a bounded voxel grid, deterministic worldgen, and lighting.
//
// The world is a fixed-size grid of chunk slots. Chunks are generated lazily from
// (seed, chunk coord) and cached; nothing about generation depends on visit order.

use crate::blocks::*;
use crate::noise::*;
use crate::sim::Event;

pub const CHUNK: i32 = 16;
pub const CHUNK_VOL: usize = (CHUNK * CHUNK * CHUNK) as usize;
pub const WCY: i32 = 6; // chunk layers vertically
pub const WCX: i32 = 16; // chunk columns in x
pub const WCZ: i32 = 16; // chunk columns in z
pub const WORLD_H: i32 = WCY * CHUNK; // 96
/// Metres per voxel, declared: 1. A voxel is a metre — consistent with the
/// declared 1.25 m playable jump (gravity-derived) and the ~2 m player.
pub const METRES_PER_VOXEL: f64 = 1.0;
/// The scene's absolute altitude, metres above the ellipsoid, declared:
/// 1400 — the Kathmandu-valley floor. The scene is already a declared
/// calibration, not a measured place (27.7 N latitude, day 80, hazy low-sun
/// valley with a snow range — see sky.rs and ART-DIRECTION): at 27.7 N the
/// valley bowl sits ~1.4 km up, every surrounding ridge higher. Altitude in
/// the world (1 m per voxel) moves absolute altitude within one 100 m band
/// from the floor to the crest, so the integer saturation temperature is
/// 368 K here, not 373 K. Declared, not measured; the ISA + Clapeyron
/// reading is tool-side honesty in physics.rs.
pub const SCENE_ALTITUDE_M: f64 = 1400.0;
pub const SEA: i32 = 34;
pub const AMBIENT_K: i16 = 293;
/// Time of day the scene starts at: 0 = midnight, 1 = midnight. Declared —
/// the composed first view is a dawn (D15); the client reads the same value
/// via `hua_tod` so the sun it draws and the sun the laws feel agree.
pub const START_TOD: f64 = 0.32;
/// Ticks in one in-game day: 240 s at 12 ticks per second, the client's
/// DAY_SECONDS calibration. The kernel owns the clock by deriving it from
/// its own tick counter — time as an argument, never a query (R2).
pub const DAY_LENGTH_TICKS: u64 = 2880;

// V11/V12 atmospheric model. These are declared game calibrations, not measured
// weather: the field is a coarse 8 m overlay, and evaporation transfers one
// whole voxel of water at a time. The water row still supplies density and
// latent heat; the wind, periods and saturation index are explicitly Assumed.
pub const VAPOUR_CELL: i32 = 8;
pub const VAPOUR_WIND: [i32; 3] = [1, 0, 0]; // +x, one coarse cell per period
pub const VAPOUR_RISE: [i32; 3] = [0, 1, 0];
pub const VAPOUR_ADVECT_TICKS: u64 = 64;
pub const VAPOUR_RISE_TICKS: u64 = 32;
pub const EVAPORATION_PERIOD_TICKS: u64 = 240;
pub const EVAPORATION_MIN_WARM_K: i16 = 20;
/// A declared humidity index denominator, not a physical saturation pressure.
pub const VAPOUR_SATURATION_G: u64 = 100_000;
/// Bounded sparse state: advection never allocates an unbounded weather map.
pub const MAX_VAPOUR_CELLS: usize = 1024;
pub const MAX_VAPOUR_TOTAL_G: u64 = 1_000_000_000_000;
pub type VapourKey = (i32, i32, i32);

// V12 clouds and rain reuse the steam card and its auxiliary word. A marked
// steam cell carries exactly one whole water-voxel packet; unmarked steam keeps
// the legacy V11 law. The two values are deliberately not material ids: the
// legacy 35-row declaration boundary and HUA7 layout remain unchanged.
pub const CONDENSATION_PERIOD_TICKS: u64 = 240;
pub const CLOUD_HOLD_TICKS: u8 = 24;
/// Growth-water index added on soil impact; not a physical mass unit.
pub const RAIN_SOIL_MOISTURE: u8 = 32;
pub const CLOUD_AUX: u16 = 0x8001;
pub const RAIN_AUX: u16 = 0x4001;
pub const WEATHER_AUX_MASK: u16 = 0xc000;
pub const WEATHER_CLOUD: u8 = 1;
pub const WEATHER_RAIN: u8 = 2;

// V13 sediment transport is a declared game calibration, not a measured
// shear law. Water below this pressure index can entrain one whole granular
// cell; weaker flow leaves the cell in place to settle under ordinary gravity.
pub const SEDIMENT_SHEAR_THRESHOLD: u8 = 3;

/// Decode the only two valid V12 weather values. Other auxiliary values on a
/// steam cell are not weather and are rejected by the save boundary.
#[inline]
pub fn weather_phase(aux: u16) -> u8 {
    match aux {
        CLOUD_AUX => WEATHER_CLOUD,
        RAIN_AUX => WEATHER_RAIN,
        _ => 0,
    }
}

#[inline]
pub fn valid_weather_aux(aux: u16) -> bool {
    weather_phase(aux) != 0 || aux & WEATHER_AUX_MASK == 0
}

/// Map a voxel to its coarse atmospheric cell. The origin is aligned to
/// `VAPOUR_CELL`; negative coordinates use Euclidean division just like chunks.
pub fn vapour_key(x: i32, y: i32, z: i32) -> Option<VapourKey> {
    if y < 0 || y >= WORLD_H {
        return None;
    }
    let key = (
        x.div_euclid(VAPOUR_CELL) * VAPOUR_CELL,
        y.div_euclid(VAPOUR_CELL) * VAPOUR_CELL,
        z.div_euclid(VAPOUR_CELL) * VAPOUR_CELL,
    );
    valid_vapour_key(key).then_some(key)
}

/// Whether a key is aligned and inside the finite world. Advection uses this
/// directly because its destination is already a coarse key.
pub fn valid_vapour_key(key: VapourKey) -> bool {
    let (x, y, z) = key;
    let min_x = -(WCX * CHUNK / 2);
    let min_z = -(WCZ * CHUNK / 2);
    x >= min_x
        && x < WCX * CHUNK / 2
        && z >= min_z
        && z < WCZ * CHUNK / 2
        && y >= 0
        && y < WORLD_H
        && x % VAPOUR_CELL == 0
        && y % VAPOUR_CELL == 0
        && z % VAPOUR_CELL == 0
}

/// The scene's time of day from the world's tick counter. Deterministic by
/// construction; the client reads this instead of keeping its own clock.
pub fn scene_tod(tick: u64) -> f64 {
    (START_TOD + tick as f64 / DAY_LENGTH_TICKS as f64).rem_euclid(1.0)
}
pub const SIM_RADIUS: i32 = 2; // chunks around the player that simulate

const HALF_X: i32 = WCX / 2;
const HALF_Z: i32 = WCZ / 2;

#[inline]
pub fn lidx(lx: usize, ly: usize, lz: usize) -> usize {
    lx + lz * 16 + ly * 256
}

#[derive(Clone)]
pub struct Chunk {
    pub blocks: Vec<u16>,
    /// Skylight 0..15.
    pub light: Vec<u8>,
    /// Light cast by fire and lava 0..15, kept apart so it can stay warm at night.
    pub glow: Vec<u8>,
    pub temp: Vec<i16>,
    /// Fractional kelvin retained by the heat solver. The public temperature
    /// remains `temp`; this is transient state and is not part of HUA3 saves.
    pub temp_residual: Vec<f64>,
    /// Joules invested so far toward the pending transition at a pinned
    /// plateau (melt/boil/freeze). Enthalpy bookkeeping, not a temperature;
    /// transient state and not part of HUA3 saves, like `temp_residual`.
    pub latent: Vec<f64>,
    /// Joules remaining in a fire cell's declared fuel store. Transient
    /// state and not part of HUA3 saves, like `temp_residual` and `latent`.
    pub fuel: Vec<f64>,
    pub data: Vec<u8>,
    /// V7/V8 auxiliary state, interpreted according to the current row:
    /// information rows pack independent input/output face masks; organic rows
    /// pack decay and reproduction ages. Zero means the legacy/default state.
    /// Keeping this separate prevents silent sharing of the plant/data byte.
    pub aux: Vec<u16>,
    /// V5 soil state is deliberately separate from `data`: plant growth,
    /// dew, liquid pressure and information rows all give `data` its own
    /// declared meaning. Fertility is a relative 0..255 index; moisture is
    /// 0..255 growth-water units. Both are meaningful only on DIRT/GRASS.
    pub soil_fertility: Vec<u8>,
    pub soil_moisture: Vec<u8>,
    /// One bit per cell: matter set down by hand, which keeps a true edge.
    pub shaped: [u64; CHUNK_VOL / 64],
    /// The cells that give light (fire and lava), so none need searching for.
    pub emitters: Vec<u16>,
}

impl Chunk {
    pub fn new() -> Self {
        Chunk {
            blocks: vec![0; CHUNK_VOL],
            light: vec![0; CHUNK_VOL],
            glow: vec![0; CHUNK_VOL],
            temp: vec![AMBIENT_K; CHUNK_VOL],
            temp_residual: vec![0.0; CHUNK_VOL],
            latent: vec![0.0; CHUNK_VOL],
            fuel: vec![0.0; CHUNK_VOL],
            data: vec![0; CHUNK_VOL],
            aux: vec![0; CHUNK_VOL],
            soil_fertility: vec![0; CHUNK_VOL],
            soil_moisture: vec![0; CHUNK_VOL],
            shaped: [0; CHUNK_VOL / 64],
            emitters: Vec::new(),
        }
    }

    /// Call after writing `blocks` directly.
    pub fn find_emitters(&mut self, mats: &[Mat]) {
        let lit = |&(i, &id): &(usize, &u16)| crate::blocks::row_glow(mats, id, self.data[i]) > 0;
        self.emitters = self.blocks.iter().enumerate().filter(lit).map(|(i, _)| i as u16).collect();
    }
}

/// A chunk exactly as the seed grows it: the reference a save diffs a
/// modified chunk against. Kept per modified chunk from its first save on.
pub struct Pristine {
    pub blocks: Box<[u16; CHUNK_VOL]>,
    pub data: Box<[u8; CHUNK_VOL]>,
}

/// The deterministic soil laid down with a newly generated or hand-written
/// soil cell. Fertility and moisture are game-scale indices, not claimed
/// measurements. Every natural soil cell starts fertile and moist; stone and
/// every other row have no soil state and therefore cannot support growth.
pub fn default_soil(seed: u64, x: i32, y: i32, z: i32, id: u16) -> (u8, u8) {
    if id != DIRT && id != GRASS {
        return (0, 0);
    }
    let roll = hash3(seed ^ 0x5011_5011, x, y, z);
    let fertility = 128 + (roll & 0x7f) as u8; // 128..=255
    let moisture = 64 + ((roll >> 8) & 0x7f) as u8; // 64..=191
    (fertility, moisture)
}

/// A tree the land grows: where its trunk stands and how tall it is.
#[derive(Clone, Copy)]
pub struct Tree {
    pub ground: i32,
    pub height: i32,
    pub broad: bool,
}

pub struct World {
    pub seed: u64,
    /// The material table this world obeys: the built-in rows plus any rows
    /// declared in this world (V1/V2). Every lookup goes through here.
    pub mats: Vec<Mat>,
    /// Validated source rows for ids `BLOCK_COUNT..mats.len()`. Kept beside
    /// the behavior table so V3 can persist and hash the declarations without
    /// putting owned strings into the `Copy` Mat rows.
    pub declarations: Vec<crate::declare::Declared>,
    /// Replay-only pre-V9 table mode. A legacy world has 35 built-in rows and
    /// declares its first row at id 35; normal worlds always have 36.
    pub(crate) legacy_layout: bool,
    pub tick: u64,
    pub chunks: Vec<Option<Chunk>>,
    pub dirty: Vec<bool>,
    /// Chunks whose light must be recomputed before it is drawn.
    pub stale: Vec<bool>,
    /// Chunks of which only the light has changed: redrawn when there is time.
    pub relit: Vec<bool>,
    pub modified: Vec<bool>,
    /// Each modified chunk's pristine form, filled at the first save that
    /// diffs it. Generation is seed-true, so this never goes stale until a
    /// load reseeds the world (which clears it).
    pub pristine: Vec<Option<Box<Pristine>>>,
    pub moved: Vec<u32>,
    pub px: i32,
    pub pz: i32,
    pub spawn: (i32, i32, i32),
    /// The column the player arrives in, and the meadow's height there; both
    /// follow from the seed.
    pub arrival: (i32, i32),
    pub knoll: f32,
    /// Per column, one above its highest shade-casting cell (see `shade.rs`).
    pub shade: Vec<u8>,
    /// Cells that may change next tick (event-driven, not a full-grid tick).
    pub queued: std::collections::BTreeSet<(i32, i32, i32)>,
    /// Resident organic cells with a declared V7 life-cycle period, partitioned
    /// by their deterministic 16-tick phase. This derived index is rebuilt from
    /// block rows after a load; it is not an independent source of matter.
    pub organic_epochs: [std::collections::BTreeSet<(i32, i32, i32)>; 16],
    /// Information-cell writes decided this tick, committed together at its
    /// end (synchronous evaluation: every reader sees the start-of-tick state).
    pub pending_info: Vec<(i32, i32, i32, u8)>,
    /// Cells whose temperature is above ambient.
    pub hot: std::collections::BTreeSet<(i32, i32, i32)>,
    /// V11 sparse coarse vapour field, in grams of water. Keys are aligned
    /// `VapourKey` origins; the field is atmospheric state, not extra blocks.
    /// It is persisted only when nonempty, so legacy state hashes and saves
    /// remain unchanged until evaporation actually occurs.
    pub vapour: std::collections::BTreeMap<VapourKey, u64>,
    /// Transformations witnessed near the player, waiting for the client.
    pub events: Vec<Event>,
    /// The conservation account: every joule the laws moved, and every term they
    /// declared as not conserved. Observation only — it never gates a transition,
    /// so it cannot perturb the world (ENGINE §7).
    pub ledger: crate::ledger::Ledger,
}

/// The index of a chunk within the world, or None outside it.
#[inline]
pub fn slot_of(cx: i32, cy: i32, cz: i32) -> Option<usize> {
    if cx < -HALF_X || cx >= HALF_X || cz < -HALF_Z || cz >= HALF_Z || cy < 0 || cy >= WCY {
        return None;
    }
    let lx = (cx + HALF_X) as usize;
    let lz = (cz + HALF_Z) as usize;
    let ly = cy as usize;
    Some((lz * WCX as usize + lx) * WCY as usize + ly)
}

impl World {
    /// The material row for `id`. Unknown ids read as AIR; `set_block` refuses
    /// to store them, so a cell never holds an id outside `self.mats`.
    /// Validate and append one declaration atomically. A bad source, a
    /// duplicate name, or a full byte-id table leaves both vectors untouched.
    /// A replay-only legacy world retains the pre-V9 name and kind rules.
    pub fn declare_matter(&mut self, source: &str) -> Result<u16, crate::declare::DeclareError> {
        let legacy_layout = self.legacy_layout;
        self.declare_matter_impl(source, legacy_layout, legacy_layout)
    }

    /// Import a declaration carrying the narrow legacy `select`/`mux` name
    /// exception. This is for replay of marked HUS2 records and migrated saves,
    /// never for the Forge's normal authoring path.
    pub fn declare_matter_legacy_names(
        &mut self,
        source: &str,
    ) -> Result<u16, crate::declare::DeclareError> {
        self.declare_matter_impl(source, self.legacy_layout, true)
    }

    fn declare_matter_impl(
        &mut self,
        source: &str,
        legacy_layout: bool,
        allow_legacy_names: bool,
    ) -> Result<u16, crate::declare::DeclareError> {
        let declared = crate::declare::declare(source)?;
        // SELECT and its mux alias did not exist in the declaration language
        // before V9. Current marked imports may canonicalize that alias, but an
        // unmarked legacy replay must not acquire it retroactively.
        if legacy_layout && matches!(declared.kind, KIND_SELECT | KIND_PROGRAM) {
            return Err(crate::declare::DeclareError::UnknownKind(
                if declared.kind == KIND_SELECT { "select/mux" } else { "program" }.into(),
            ));
        }
        let legacy_name = matches!(declared.name.as_str(), "select" | "mux");
        if ((!legacy_name || !allow_legacy_names)
            && crate::declare::is_builtin_name(&declared.name))
            || self.declarations.iter().any(|old| old.name == declared.name)
        {
            return Err(crate::declare::DeclareError::DuplicateName(declared.name));
        }
        if self.mats.len() >= crate::blocks::MAX_MATERIALS {
            return Err(crate::declare::DeclareError::TableFull);
        }
        let id = self.mats.len() as u16;
        let row = declared.to_mat();
        self.mats.push(row);
        self.declarations.push(declared);
        Ok(id)
    }

    #[inline]
    pub fn mat(&self, id: u16) -> Mat {
        *crate::blocks::mat(&self.mats, id)
    }

    /// Exact whole-voxel mass in grams from a row's declared SI density. The
    /// same packet rule is used by evaporation, cloud and rain accounting.
    pub fn voxel_mass_g(&self, id: u16) -> Option<u64> {
        let density = self.mat(id).physical.density_kg_m3.value();
        if !density.is_finite() || density <= 0.0 {
            return None;
        }
        let volume = METRES_PER_VOXEL * METRES_PER_VOXEL * METRES_PER_VOXEL;
        let mass_g = (density * 1000.0 * volume + 0.5) as u64;
        (mass_g > 0 && mass_g <= MAX_VAPOUR_TOTAL_G).then_some(mass_g)
    }

    /// Declared V11/V12 water account in grams: every resident liquid WATER
    /// voxel, every coarse-vapour gram, and every whole cloud/rain packet.
    /// Soil moisture is a gameplay index and ordinary steam is outside this
    /// account; neither is silently assigned a mass here.
    pub fn water_account_g(&self) -> u64 {
        let Some(packet) = self.voxel_mass_g(WATER) else { return 0 };
        let liquid = self.chunks.iter().flatten().fold(0u64, |total, c| {
            total + c.blocks.iter().filter(|&&id| id == WATER).count() as u64
        });
        liquid * packet + self.vapour_total_g() + self.weather_total_packets() * packet
    }

    /// Return the validated V10 table belonging to a declared PROGRAM row.
    /// The table is declaration state, not a per-cell byte or a hidden `Mat`
    /// field. Legacy replay tables cannot acquire PROGRAM retroactively.
    pub fn program(&self, id: u16) -> Option<crate::declare::Program> {
        if self.legacy_layout || self.mat(id).kind != KIND_PROGRAM || (id as usize) < BLOCK_COUNT {
            return None;
        }
        self.declarations.get(id as usize - BLOCK_COUNT)?.program
    }

    #[inline]
    pub fn row_glow(&self, id: u16, data: u8) -> u8 {
        crate::blocks::row_glow(&self.mats, id, data)
    }

    /// Read the explicit V5 soil state. Non-soil and non-resident cells read
    /// as zero; callers must also check the block when testing fertility.
    #[inline]
    pub fn get_soil(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        if y < 0 || y >= WORLD_H {
            return (0, 0);
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let Some(c) = self.chunk(cx, cy, cz) else { return (0, 0) };
        let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
        (c.soil_fertility[i], c.soil_moisture[i])
    }

    /// Read the row-interpreted auxiliary byte pair. Non-resident cells have
    /// the same zero/default state as a newly generated chunk.
    #[inline]
    pub fn get_aux(&self, x: i32, y: i32, z: i32) -> u16 {
        if y < 0 || y >= WORLD_H {
            return 0;
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
        self.chunk(cx, cy, cz).map_or(0, |c| c.aux[i])
    }

    /// V12 weather phase at a voxel. Only marked steam cells are weather;
    /// ordinary steam, information rows and organic rows keep their old meaning.
    #[inline]
    pub fn weather_at(&self, x: i32, y: i32, z: i32) -> u8 {
        if self.get_block(x, y, z) != STEAM {
            return 0;
        }
        weather_phase(self.get_aux(x, y, z))
    }

    /// Whether every marked steam cell has a valid V12 weather value. This is
    /// also a save-time guard against emitting a file the loader must refuse.
    pub fn weather_state_valid(&self) -> bool {
        self.chunks.iter().flatten().all(|c| {
            c.blocks.iter().zip(&c.aux).all(|(id, aux)| {
                *id != STEAM || aux & WEATHER_AUX_MASK == 0 || valid_weather_aux(*aux)
            })
        })
    }

    /// Number of whole water-voxel packets held by cloud/rain cells. This is a
    /// bounded grid scan for tools and tests, not a simulation worklist.
    pub fn weather_total_packets(&self) -> u64 {
        self.chunks.iter().flatten().fold(0u64, |total, c| {
            total
                + c.blocks
                    .iter()
                    .zip(&c.aux)
                    .filter(|(id, aux)| **id == STEAM && weather_phase(**aux) != 0)
                    .count() as u64
        })
    }

    /// Write auxiliary state without touching the cell's declared `data` byte.
    /// The caller remains responsible for waking affected processors.
    pub fn set_aux(&mut self, x: i32, y: i32, z: i32, value: u16) -> bool {
        if y < 0 || y >= WORLD_H {
            return false;
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
        let Some(c) = self.chunk_mut(cx, cy, cz) else { return false };
        let old = c.aux[i];
        if c.blocks[i] == STEAM && value & WEATHER_AUX_MASK != 0 && !valid_weather_aux(value) {
            return false;
        }
        if old == value {
            return true;
        }
        let weather = c.blocks[i] == STEAM
            && (weather_phase(old) != 0 || weather_phase(value) != 0);
        c.aux[i] = value;
        if let Some(s) = slot_of(cx, cy, cz) {
            self.modified[s] = true;
        }
        if weather {
            self.mark_dirty(cx, cy, cz);
        }
        true
    }

    /// Input and output masks for an information row. The legacy NOT data
    /// facing is translated only when no explicit V8 mask is present; old saves
    /// therefore keep their D44 behavior without a migration write.
    pub fn info_masks(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        let packed = self.get_aux(x, y, z);
        let id = self.get_block(x, y, z);
        let kind = self.mat(id).kind;
        if kind == KIND_SELECT {
            // SELECT has four named faces, not the V8 two-mask interpretation.
            // A malformed auxiliary word closes every face rather than falling
            // back to the legacy all-faces default.
            return select_info_masks(packed).unwrap_or((0, 0));
        }
        if kind == KIND_PROGRAM {
            return program_info_masks(packed).unwrap_or((0, 0));
        }
        if packed != 0 {
            return unpack_face_masks(packed);
        }
        if kind == KIND_NOT {
            if let Some(f) = not_facing(self.get_data(x, y, z)) {
                let output = face_bit(f).unwrap_or(0);
                let input = face_bit([-f[0], -f[1], -f[2]]).unwrap_or(0);
                return (input, output);
            }
        }
        (FACE_ALL, FACE_ALL)
    }

    /// The four named faces of a SELECT, in control/A/B/output order. `None`
    /// means the row is not SELECT or its auxiliary layout is malformed.
    pub fn select_faces(&self, x: i32, y: i32, z: i32) -> Option<[[i32; 3]; 4]> {
        if self.mat(self.get_block(x, y, z)).kind != KIND_SELECT {
            return None;
        }
        select_faces(self.get_aux(x, y, z))
    }

    /// Alias for callers that call the four-face value a layout.
    pub fn select_layout(&self, x: i32, y: i32, z: i32) -> Option<[[i32; 3]; 4]> {
        self.select_faces(x, y, z)
    }

    /// The four named faces of a declared PROGRAM row. Its table remains in
    /// the declaration; this auxiliary word only describes the wiring.
    pub fn program_faces(&self, x: i32, y: i32, z: i32) -> Option<[[i32; 3]; 4]> {
        if self.mat(self.get_block(x, y, z)).kind != KIND_PROGRAM {
            return None;
        }
        program_faces(self.get_aux(x, y, z))
    }

    /// Set a complete PROGRAM layout atomically, using the same validation as
    /// SELECT but a distinct auxiliary tag so the two state meanings cannot be
    /// confused.
    pub fn set_program_faces(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        faces: [[i32; 3]; 4],
    ) -> bool {
        if self.mat(self.get_block(x, y, z)).kind != KIND_PROGRAM {
            return false;
        }
        let Some(packed) = pack_program_faces(faces) else { return false };
        if self.get_aux(x, y, z) == packed {
            return true;
        }
        if !self.set_aux(x, y, z, packed) {
            return false;
        }
        self.enqueue(x, y, z);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            self.enqueue(nx, ny, nz);
        }
        true
    }

    /// Set a complete SELECT layout atomically. Duplicate/non-axis faces and
    /// malformed rows are refused without changing the existing layout.
    pub fn set_select_faces(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        faces: [[i32; 3]; 4],
    ) -> bool {
        if self.mat(self.get_block(x, y, z)).kind != KIND_SELECT {
            return false;
        }
        let Some(packed) = pack_select_faces(faces) else { return false };
        if self.get_aux(x, y, z) == packed {
            return true;
        }
        if !self.set_aux(x, y, z, packed) {
            return false;
        }
        self.enqueue(x, y, z);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            self.enqueue(nx, ny, nz);
        }
        true
    }

    /// Alias for `set_select_faces`.
    pub fn set_select_layout(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        faces: [[i32; 3]; 4],
    ) -> bool {
        self.set_select_faces(x, y, z, faces)
    }

    /// Set independent input/output faces on an ordinary information primitive.
    /// SELECT and PROGRAM require four named faces and deliberately refuse
    /// this lossy two-mask operation rather than guessing which input is control.
    /// Masks use `FACINGS` bit order; `FACE_ALL` and zero select all/none.
    /// Invalid rows, masks, or non-resident cells are refused without a write.
    pub fn set_info_faces(&mut self, x: i32, y: i32, z: i32, input: u8, output: u8) -> bool {
        let id = self.get_block(x, y, z);
        let kind = self.mat(id).kind;
        if input > FACE_ALL
            || output > FACE_ALL
            || !is_information_kind(kind)
            || matches!(kind, KIND_SELECT | KIND_PROGRAM)
        {
            return false;
        }
        // Keep the legacy NOT data facing coherent when the new masks describe
        // exactly that convention. Independent masks clear those legacy bits;
        // the explicit auxiliary masks remain authoritative either way.
        if kind == KIND_NOT {
            let output_face = (0..6).find(|i| output == (1u8 << i)).map(|i| FACINGS[i]);
            let coherent = output_face.is_some_and(|f| {
                input == face_bit([-f[0], -f[1], -f[2]]).unwrap_or(0)
            });
            let code = if coherent {
                FACINGS.iter().position(|f| Some(*f) == output_face).map_or(0, |i| i as u8 + 1)
            } else {
                0
            };
            let data = self.get_data(x, y, z);
            let next = (data & 0xf1) | (code << 1);
            if next != data {
                self.set_data(x, y, z, next);
            }
        }
        let packed = pack_face_masks(input, output);
        if self.get_aux(x, y, z) == packed {
            return true;
        }
        if !self.set_aux(x, y, z, packed) {
            return false;
        }
        self.enqueue(x, y, z);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            self.enqueue(nx, ny, nz);
        }
        true
    }

    /// The legacy one-face convention: read from the back and drive toward the
    /// supplied axis direction. This is available for every information row.
    pub fn set_facing(&mut self, x: i32, y: i32, z: i32, facing: [i32; 3]) -> bool {
        let Some(output) = face_bit(facing) else { return false };
        let Some(input) = face_bit([-facing[0], -facing[1], -facing[2]]) else { return false };
        let kind = self.mat(self.get_block(x, y, z)).kind;
        if kind == KIND_SELECT {
            let Some(faces) = default_select_faces(facing) else { return false };
            return self.set_select_faces(x, y, z, faces);
        }
        if kind == KIND_PROGRAM {
            let Some(faces) = default_program_faces(facing) else { return false };
            return self.set_program_faces(x, y, z, faces);
        }
        self.set_info_faces(x, y, z, input, output)
    }

    /// Return the single output direction, if the row has one; multi-face and
    /// undirected rows return None.
    pub fn facing(&self, x: i32, y: i32, z: i32) -> Option<[i32; 3]> {
        let (_, output) = self.info_masks(x, y, z);
        if output == 0 || output & (output - 1) != 0 {
            return None;
        }
        (0..6).find(|i| output == (1u8 << i)).map(|i| FACINGS[i])
    }

    pub fn clear_facing(&mut self, x: i32, y: i32, z: i32) -> bool {
        let kind = self.mat(self.get_block(x, y, z)).kind;
        if kind == KIND_SELECT {
            let Some(faces) = default_select_faces(FACINGS[2]) else { return false };
            return self.set_select_faces(x, y, z, faces);
        }
        if kind == KIND_PROGRAM {
            let Some(faces) = default_program_faces(FACINGS[2]) else { return false };
            return self.set_program_faces(x, y, z, faces);
        }
        self.set_info_faces(x, y, z, FACE_ALL, FACE_ALL)
    }

    /// Change soil state without touching the cell's `data` byte. Returns
    /// false for non-soil matter or a cell outside the resident world.
    pub fn set_soil(&mut self, x: i32, y: i32, z: i32, fertility: u8, moisture: u8) -> bool {
        if y < 0 || y >= WORLD_H || !matches!(self.get_block(x, y, z), DIRT | GRASS) {
            return false;
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
        let Some(c) = self.chunk_mut(cx, cy, cz) else { return false };
        if c.soil_fertility[i] == fertility && c.soil_moisture[i] == moisture {
            return true;
        }
        c.soil_fertility[i] = fertility;
        c.soil_moisture[i] = moisture;
        let s = slot_of(cx, cy, cz).unwrap();
        self.modified[s] = true;
        true
    }

    /// Vapour mass in the coarse cell containing a voxel, in grams.
    pub fn vapour_at(&self, x: i32, y: i32, z: i32) -> u64 {
        vapour_key(x, y, z)
            .and_then(|key| self.vapour.get(&key).copied())
            .unwrap_or(0)
    }

    /// Total water mass carried by the atmospheric field. The insertion and
    /// load paths enforce `MAX_VAPOUR_TOTAL_G`, so this sum cannot overflow.
    pub fn vapour_total_g(&self) -> u64 {
        self.vapour.values().fold(0u64, |total, mass| total + mass)
    }

    /// A bounded, declared humidity index in permille. This is deliberately
    /// not a claim to be relative humidity from a pressure/temperature EOS.
    pub fn vapour_humidity_permille(&self, x: i32, y: i32, z: i32) -> u32 {
        let mass = self.vapour_at(x, y, z);
        ((mass.saturating_mul(1000) / VAPOUR_SATURATION_G).min(1000)) as u32
    }

    pub(crate) fn vapour_can_add(&self, key: VapourKey, mass_g: u64) -> bool {
        if mass_g == 0 || !valid_vapour_key(key) {
            return false;
        }
        let new_cell = !self.vapour.contains_key(&key);
        if new_cell && self.vapour.len() >= MAX_VAPOUR_CELLS {
            return false;
        }
        if self.vapour.get(&key).copied().unwrap_or(0).checked_add(mass_g).is_none() {
            return false;
        }
        self.vapour_total_g()
            .checked_add(mass_g)
            .is_some_and(|total| total <= MAX_VAPOUR_TOTAL_G)
    }

    /// Add mass without ever creating water from an empty field. The caller
    /// performs the corresponding block removal in the same law.
    pub(crate) fn vapour_add(&mut self, key: VapourKey, mass_g: u64) -> bool {
        if !self.vapour_can_add(key, mass_g) {
            return false;
        }
        let cell = self.vapour.get(&key).copied().unwrap_or(0) + mass_g;
        self.vapour.insert(key, cell);
        true
    }

    /// Roll back a field insertion if the corresponding block write refuses.
    pub(crate) fn vapour_remove(&mut self, key: VapourKey, mass_g: u64) -> bool {
        let Some(current) = self.vapour.get(&key).copied() else {
            return false;
        };
        let Some(next) = current.checked_sub(mass_g) else {
            return false;
        };
        if next == 0 {
            self.vapour.remove(&key);
        } else {
            self.vapour.insert(key, next);
        }
        true
    }

    /// Domain-separated atmospheric fold. Empty V11 state adds no bits, which
    /// preserves every pre-V11 resident-state hash.
    pub(crate) fn fold_vapour(&self, h: &mut u64) {
        if self.vapour.is_empty() {
            return;
        }
        let fold = |h: &mut u64, value: u64| {
            *h = mix64(*h ^ value.wrapping_add(0x9e37_79b9_7f4a_7c15));
        };
        fold(h, 0x5641_504f_5241_5450); // "VAPOURT"
        fold(h, self.vapour.len() as u64);
        for (&(x, y, z), &mass) in &self.vapour {
            fold(h, x as i64 as u64);
            fold(h, y as i64 as u64);
            fold(h, z as i64 as u64);
            fold(h, mass);
        }
    }

    #[inline]
    pub fn draw_face(&self, self_id: u16, neighbor_id: u16) -> bool {
        crate::blocks::draw_face(&self.mats, self_id, neighbor_id)
    }

    #[inline]
    pub fn light_transmits(&self, id: u16) -> bool {
        crate::blocks::light_transmits(&self.mats, id)
    }

    #[inline]
    pub fn block_default_temp(&self, id: u16) -> i16 {
        block_default_temp(&self.mats, id)
    }

    /// Full deterministic resident-state hash. Declaration source is folded
    /// semantically (through its canonical source), after the legacy resident
    /// fields and the V5 soil arrays. The soil fold is intentional: fertility
    /// and moisture are state, not a rendering detail. Declaration tables add
    /// a domain-separated fold when present.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let fold = |h: &mut u64, v: u64| {
            *h = mix64(*h ^ v.wrapping_add(0x9e37_79b9_7f4a_7c15));
        };
        fold(&mut h, self.seed ^ 0x5354_4154_45);
        fold(&mut h, self.tick);
        for c in self.chunks.iter().flatten() {
            for i in 0..CHUNK_VOL {
                fold(&mut h, c.blocks[i] as u64);
                fold(&mut h, c.light[i] as u64);
                fold(&mut h, c.glow[i] as u64);
                fold(&mut h, (c.temp[i] as u16) as u64);
                fold(&mut h, c.temp_residual[i].to_bits());
                fold(&mut h, c.latent[i].to_bits());
                fold(&mut h, c.fuel[i].to_bits());
                fold(&mut h, c.data[i] as u64);
                fold(&mut h, c.soil_fertility[i] as u64);
                fold(&mut h, c.soil_moisture[i] as u64);
            }
            // Zero auxiliary state is the legacy encoding and adds no fold,
            // preserving old hashes. Nonzero V7/V8 state is domain-separated
            // and includes its cell index, so moving state cannot alias.
            if c.aux.iter().any(|&v| v != 0) {
                fold(&mut h, 0x4155_5578); // "AUXx"
                for (i, &value) in c.aux.iter().enumerate() {
                    if value != 0 {
                        fold(&mut h, i as u64);
                        fold(&mut h, u64::from(value));
                    }
                }
            }
            for word in c.shaped {
                fold(&mut h, word);
            }
        }
        self.fold_vapour(&mut h);
        if !self.declarations.is_empty() {
            fold(&mut h, 0x4445_434c_4152_4554); // "DECLARET"
            fold(&mut h, self.declarations.len() as u64);
            for declaration in &self.declarations {
                let source = declaration.canonical_source();
                fold(&mut h, source.len() as u64);
                for &byte in source.as_bytes() {
                    fold(&mut h, byte as u64);
                }
            }
        }
        h
    }

    /// Construct the pre-V9 material table for replaying an unmarked HUS2
    /// scroll. This is a compatibility boundary, not a second authoring mode:
    /// its first declaration is id 35 and its sealed state uses that old table.
    pub fn new_legacy(seed: u64) -> Self {
        let mut w = Self::new(seed);
        w.mats.truncate(LEGACY_BUILTIN_COUNT);
        w.legacy_layout = true;
        w
    }

    pub fn new(seed: u64) -> Self {
        let n = (WCX * WCZ * WCY) as usize;
        let mut w = World {
            seed,
            mats: crate::blocks::builtin_mats(),
            declarations: Vec::new(),
            legacy_layout: false,
            tick: 0,
            chunks: (0..n).map(|_| None).collect(),
            dirty: vec![false; n],
            stale: vec![false; n],
            relit: vec![false; n],
            modified: vec![false; n],
            pristine: (0..n).map(|_| None).collect(),
            moved: vec![0; n],
            px: 0,
            pz: 0,
            spawn: (0, 40, 0),
            arrival: (0, 0),
            knoll: 0.0,
            shade: Vec::new(),
            queued: std::collections::BTreeSet::new(),
            organic_epochs: std::array::from_fn(|_| std::collections::BTreeSet::new()),
            pending_info: Vec::new(),
            hot: std::collections::BTreeSet::new(),
            vapour: std::collections::BTreeMap::new(),
            events: Vec::new(),
            ledger: crate::ledger::Ledger::ZERO,
        };
        // Shape the land for this seed, then generate the arrival area.
        w.shape_land();
        let (ax, az) = w.arrival;
        for cy in 0..WCY {
            for cz in -1..=1 {
                for cx in -1..=1 {
                    w.ensure_chunk(ax.div_euclid(CHUNK) + cx, cy, az.div_euclid(CHUNK) + cz);
                }
            }
        }
        w.spawn = (ax, w.height_at(ax, az) + 1, az);
        w.compute_light_all();
        w
    }

    /// Everything that follows from the seed alone: where the player arrives,
    /// and the shade every column will cast.
    pub fn shape_land(&mut self) {
        // The search for the arrival must see the land without its meadow.
        self.arrival = (i32::MIN / 2, 0);
        let (ax, az) = self.find_arrival();
        self.knoll = self.relief(ax as f32, az as f32);
        self.arrival = (ax, az);
        self.init_shade();
    }

    // ------------------------------------------------------------ accessors
    #[inline]
    pub fn chunk(&self, cx: i32, cy: i32, cz: i32) -> Option<&Chunk> {
        let s = slot_of(cx, cy, cz)?;
        self.chunks[s].as_ref()
    }

    #[inline]
    pub fn chunk_mut(&mut self, cx: i32, cy: i32, cz: i32) -> Option<&mut Chunk> {
        let s = slot_of(cx, cy, cz)?;
        self.chunks[s].as_mut()
    }

    #[inline]
    fn slot_of_self(&self, cx: i32, cy: i32, cz: i32) -> Option<usize> {
        slot_of(cx, cy, cz)
    }

    pub(crate) fn organic_phase(&self, x: i32, y: i32, z: i32) -> usize {
        (hash3(self.seed ^ 0x564f_5247, x, y, z) % 16) as usize
    }

    fn refresh_organic(&mut self, x: i32, y: i32, z: i32) {
        let m = self.mat(self.get_block(x, y, z));
        let at = (x, y, z);
        let phase = self.organic_phase(x, y, z);
        if m.decay_period > 0 || m.seed_period > 0 {
            self.organic_epochs[phase].insert(at);
        } else {
            self.organic_epochs[phase].remove(&at);
        }
    }

    fn register_chunk_organic(&mut self, cx: i32, cy: i32, cz: i32) {
        let Some(c) = self.chunk(cx, cy, cz) else { return };
        let mut found = Vec::new();
        for (i, &id) in c.blocks.iter().enumerate() {
            let m = self.mat(id);
            if m.decay_period > 0 || m.seed_period > 0 {
                let lx = i % CHUNK as usize;
                let ly = i / (CHUNK as usize * CHUNK as usize);
                let lz = i / CHUNK as usize % CHUNK as usize;
                found.push((cx * CHUNK + lx as i32, cy * CHUNK + ly as i32, cz * CHUNK + lz as i32));
            }
        }
        for at in found {
            let phase = self.organic_phase(at.0, at.1, at.2);
            self.organic_epochs[phase].insert(at);
        }
    }

    /// Rebuild the derived scheduler index after a load or a batch of direct
    /// chunk edits. It contains no state that can diverge from block rows.
    pub(crate) fn rebuild_organic_cells(&mut self) {
        for epoch in &mut self.organic_epochs {
            epoch.clear();
        }
        for s in 0..self.chunks.len() {
            if self.chunks[s].is_none() {
                continue;
            }
            let ly = s % WCY as usize;
            let r = s / WCY as usize;
            let lx = r % WCX as usize;
            let lz = r / WCX as usize;
            let cx = lx as i32 - WCX / 2;
            let cy = ly as i32;
            let cz = lz as i32 - WCZ / 2;
            self.register_chunk_organic(cx, cy, cz);
        }
    }

    /// Make a chunk resident. The whole column is generated at once and lit from
    /// the top down, because a chunk's daylight depends on everything above it.
    pub fn ensure_chunk(&mut self, cx: i32, cy: i32, cz: i32) {
        match slot_of(cx, cy, cz) {
            Some(s) if self.chunks[s].is_none() => {}
            _ => return,
        }
        let fresh: Vec<usize> = self
            .generate_column(cx, cz)
            .into_iter()
            .enumerate()
            .filter_map(|(y, mut c)| {
                let s = slot_of(cx, y as i32, cz)?;
                if self.chunks[s].is_some() {
                    return None;
                }
                c.find_emitters(&self.mats);
                self.chunks[s] = Some(c);
                Some(y)
            })
            .collect();
        for &y in &fresh {
            self.register_chunk_organic(cx, y as i32, cz);
        }
        self.shade_column(cx, cz);
        // Daylight now; the rest once the neighbours are here (`settle_light`).
        for &y in fresh.iter().rev() {
            self.daybreak(cx, y as i32, cz);
        }
        // Columns lit before this one arrived have not seen its light.
        for dz in -1..=1 {
            for dx in -1..=1 {
                if (dx, dz) != (0, 0) {
                    for cy in 0..WCY {
                        if let Some(s) = slot_of(cx + dx, cy, cz + dz) {
                            self.stale[s] = self.chunks[s].is_some();
                        }
                    }
                }
            }
        }
    }

    /// Recompute one chunk's light and mark it for remeshing.
    pub fn relight(&mut self, cx: i32, cy: i32, cz: i32) {
        self.ensure_chunk(cx, cy, cz);
        self.compute_light_chunk(cx, cy, cz);
        if let Some(s) = slot_of(cx, cy, cz) {
            self.dirty[s] = true;
        }
    }

    #[inline]
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u16 {
        if y < 0 {
            return BEDROCK;
        }
        if y >= WORLD_H {
            return AIR;
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let lx = x.rem_euclid(CHUNK) as usize;
        let ly = y.rem_euclid(CHUNK) as usize;
        let lz = z.rem_euclid(CHUNK) as usize;
        match self.chunk(cx, cy, cz) {
            Some(c) => c.blocks[lidx(lx, ly, lz)],
            None => AIR,
        }
    }

    #[inline]
    pub fn get_light(&self, x: i32, y: i32, z: i32) -> u8 {
        let (sky, glow) = self.sky_glow(x, y, z);
        sky.max(glow)
    }

    /// (daylight, fire-and-lava light) at a cell.
    #[inline]
    pub fn sky_glow(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        if y >= WORLD_H {
            return (15, 0);
        }
        if y < 0 {
            return (0, 0);
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let lx = x.rem_euclid(CHUNK) as usize;
        let ly = y.rem_euclid(CHUNK) as usize;
        let lz = z.rem_euclid(CHUNK) as usize;
        match self.chunk(cx, cy, cz) {
            Some(c) => {
                let i = lidx(lx, ly, lz);
                (c.light[i], c.glow[i])
            }
            None => (15, 0),
        }
    }

    #[inline]
    pub fn get_temp(&self, x: i32, y: i32, z: i32) -> i16 {
        if y < 0 || y >= WORLD_H {
            return AMBIENT_K;
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let lx = x.rem_euclid(CHUNK) as usize;
        let ly = y.rem_euclid(CHUNK) as usize;
        let lz = z.rem_euclid(CHUNK) as usize;
        match self.chunk(cx, cy, cz) {
            Some(c) => c.temp[lidx(lx, ly, lz)],
            None => AMBIENT_K,
        }
    }

    /// Set a block. Returns the previous id. Marks the chunk (and neighbours on a
    /// boundary) dirty and modified.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16) -> u16 {
        if y < 0 || y >= WORLD_H {
            return AIR;
        }
        // An unknown kind is refused outright: the cell is only written once its
        // kind is known to the tables below (and everywhere else it can appear).
        if (id as usize) >= self.mats.len() || (id as usize) >= MAX_MATERIALS {
            return AIR;
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let lx = x.rem_euclid(CHUNK);
        let ly = y.rem_euclid(CHUNK);
        let lz = z.rem_euclid(CHUNK);
        let s = match self.slot_of_self(cx, cy, cz) {
            Some(s) => s,
            None => return AIR,
        };
        let idx = lidx(lx as usize, ly as usize, lz as usize);
        let (old, old_glow, new_glow) = {
            let chunk = match self.chunks[s].as_mut() {
                Some(c) => c,
                None => return AIR,
            };
            let old = chunk.blocks[idx];
            // Emitter membership follows the actual light reading, including
            // information rows whose `data` byte—not `emissive`—is the source.
            // A block write resets data, so the new row starts quiet.
            let old_glow = crate::blocks::row_glow(&self.mats, old, chunk.data[idx]);
            let new_glow = crate::blocks::row_glow(&self.mats, id, 0);
            chunk.blocks[idx] = id;
            if old_glow > 0 && new_glow == 0 {
                chunk.emitters.retain(|&i| i != idx as u16);
            } else if old_glow == 0 && new_glow > 0 && !chunk.emitters.contains(&(idx as u16)) {
                chunk.emitters.push(idx as u16);
            }
            // Whatever a law moves or remakes takes nature's shape again.
            chunk.shaped[idx / 64] &= !(1 << (idx % 64));
            // What was there does not carry over: neither age, pressure,
            // V7/V8 auxiliary state, nor temperature.
            chunk.data[idx] = 0;
            chunk.aux[idx] = 0;
            let (fertility, moisture) = default_soil(self.seed, x, y, z, id);
            chunk.soil_fertility[idx] = fertility;
            chunk.soil_moisture[idx] = moisture;
            chunk.temp[idx] = block_default_temp(&self.mats, id);
            chunk.temp_residual[idx] = 0.0;
            chunk.latent[idx] = 0.0;
            chunk.fuel[idx] = 0.0;
            (old, old_glow, new_glow)
        };
        self.modified[s] = true;
        self.refresh_organic(x, y, z);
        if self.note_shade(x, y, z) {
            // Shadows are settled in the mesh and reach east and west.
            for dx in [-CHUNK, CHUNK] {
                for below in 0..=cy {
                    self.mark_dirty((x + dx).div_euclid(CHUNK), below, cz);
                }
            }
        }
        // A mesh reads cells up to two away (corner smoothing and normals), and
        // daylight falls down the whole column.
        for dy in [-2, 0, 2] {
            for dz in [-2, 0, 2] {
                for dx in [-2, 0, 2] {
                    self.mark_dirty(
                        (x + dx).div_euclid(CHUNK),
                        (y + dy).div_euclid(CHUNK),
                        (z + dz).div_euclid(CHUNK),
                    );
                }
            }
        }
        if self.mat(old).opaque != self.mat(id).opaque {
            // daylight below, and what spreads sideways from it
            for below in 0..cy {
                self.mark_dirty(cx, below, cz);
                for dz in [-2, 0, 2] {
                    for dx in [-2, 0, 2] {
                        self.mark_relit((x + dx).div_euclid(CHUNK), below, (z + dz).div_euclid(CHUNK));
                    }
                }
            }
        }
        // Firelight carries further than a mesh reads. Information rows carry
        // only on/off glow and participate through the tracked emitter set.
        let fire = old_glow.max(new_glow);
        let reach = if fire > 0 {
            fire
        } else if self.light_transmits(old) != self.light_transmits(id) {
            let near = neighbors6(x, y, z).into_iter().chain([(x, y, z)]);
            near.map(|(x, y, z)| self.sky_glow(x, y, z).1).max().unwrap_or(0)
        } else {
            0
        };
        if reach > 2 {
            self.mark_within(x, y, z, reach as i32);
        }
        // Wake the simulation: the changed cell and its neighbours may react
        // (flow, fall, ignite, grow) wherever they are — not only near the
        // terrain surface heightmap that enqueue_area scans.
        self.enqueue(x, y, z);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            self.enqueue(nx, ny, nz);
        }
        old
    }

    /// Change a cell by hand: set matter down, or dig it out (`id` = AIR).
    /// Where natural matter is concerned the cut edges are drawn as they are,
    /// where untouched land is drawn smooth.
    pub fn place_block(&mut self, x: i32, y: i32, z: i32, id: u16) -> u16 {
        let old = self.set_block(x, y, z, id);
        let shapes_land = is_natural(if id == AIR { old } else { id });
        if shapes_land && self.get_block(x, y, z) == id {
            if let Some(s) = self.slot_of_self(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)) {
                if let Some(c) = self.chunks[s].as_mut() {
                    let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
                    c.shaped[i / 64] |= 1 << (i % 64);
                }
            }
        }
        old
    }

    pub fn shaped(&self, x: i32, y: i32, z: i32) -> bool {
        if y < 0 || y >= WORLD_H {
            return false;
        }
        let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
        match self.chunk(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)) {
            Some(c) => c.shaped[i / 64] >> (i % 64) & 1 == 1,
            None => false,
        }
    }

    #[inline]
    fn mark_dirty(&mut self, cx: i32, cy: i32, cz: i32) {
        if let Some(s) = slot_of(cx, cy, cz) {
            self.dirty[s] = true;
            self.stale[s] = true;
        }
    }

    pub(crate) fn mark_relit(&mut self, cx: i32, cy: i32, cz: i32) {
        if let Some(s) = slot_of(cx, cy, cz) {
            self.relit[s] = true;
            self.stale[s] = true;
        }
    }

    /// Mark as relit every chunk within `d` steps of a cell (d < CHUNK).
    pub(crate) fn mark_within(&mut self, x: i32, y: i32, z: i32, d: i32) {
        let (cx, cy, cz) = (x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK));
        // steps from the cell to the chunk `o` along one axis
        let away = |v: i32, o: i32| match o {
            -1 => v.rem_euclid(CHUNK) + 1,
            0 => 0,
            _ => CHUNK - v.rem_euclid(CHUNK),
        };
        for oy in -1..=1 {
            for oz in -1..=1 {
                for ox in -1..=1 {
                    if away(x, ox) + away(y, oy) + away(z, oz) <= d {
                        self.mark_relit(cx + ox, cy + oy, cz + oz);
                    }
                }
            }
        }
    }

    pub fn set_player(&mut self, x: i32, z: i32) {
        self.px = x;
        self.pz = z;
    }

    // ------------------------------------------------------------ worldgen
    /// The river's z at this x: the valley winds from west to east.
    pub fn river_z(&self, x: f32) -> f32 {
        (fbm2(self.seed ^ 0x5151, x * 0.013, 0.37, 3, 2.0, 0.5) - 0.5) * 64.0 - 6.0
    }

    /// The land's shape before rounding to blocks: a river valley, a long ridge
    /// to the south where the player arrives, and a range to the north whose
    /// faces break into cliff bands.
    pub fn relief(&self, x: f32, z: f32) -> f32 {
        let s = self.seed;
        let sea = SEA as f32;
        let river = self.river_z(x);
        let d = z - river;
        let north = smooth(4.0, 58.0, -d);
        let south = smooth(4.0, 44.0, d);
        let hills = fbm2(s ^ 0x1111, x * 0.024, z * 0.024, 4, 2.0, 0.5) - 0.5;
        let spurs = ridged(s ^ 0x6161, x * 0.017, z * 0.021, 4);
        // A saddle in the northern range keeps the far snow in sight.
        let saddle = 1.0 - 0.62 * dome(x + 30.0, 56.0);
        let mut h = sea + 1.6 + hills * 5.0;
        h += south * (21.0 + hills * 18.0) - smooth(60.0, 118.0, d) * 13.0;
        h += north * (8.0 + spurs * 34.0 + hills * 12.0) * saddle;
        // A headland on the east side of the valley, steep towards the river.
        let head = smooth(24.0, 46.0, x + hills * 14.0) * smooth(13.0, 21.0, -d + hills * 9.0);
        h += head * (15.0 + spurs * 9.0);
        // Rock bands: stretches of the slopes step into cliffs.
        let band = smooth(0.46, 0.58, fbm2(s ^ 0x2222, x * 0.031, z * 0.031, 2, 2.0, 0.5))
            .max(head * 0.9)
            * (north + south * 0.45).min(1.0);
        let t = h / 8.0;
        let step = (t.floor() + smooth(0.34, 0.66, t - t.floor())) * 8.0;
        h += (step - h) * band * 0.9;
        // The river cuts its own bed.
        let bed = 1.0 - smooth(2.5, 9.0, d.abs() + hills * 5.0);
        h + (sea - 3.0 - h) * bed
    }

    /// The relief with the arrival's meadow shaped into it: a shoulder of the
    /// ridge that slopes gently north and east before it drops to the river.
    pub fn land(&self, x: f32, z: f32) -> f32 {
        let h = self.relief(x, z);
        let (ax, az) = (self.arrival.0 as f32, self.arrival.1 as f32);
        let (dx, dz) = (x - ax, z - az);
        let reach = ((dx * dx) / 1.6 + (dz + 7.0) * (dz + 7.0)).sqrt();
        if reach >= 27.0 {
            return h;
        }
        let ripple = fbm2(self.seed ^ 0x1212, x * 0.09, z * 0.09, 3, 2.0, 0.5) - 0.5;
        let meadow = self.knoll - (-dz).max(0.0) * 0.17 - (dx - 2.0).max(0.0) * 0.32 + ripple * 2.4;
        h + (meadow - h) * (1.0 - smooth(15.0, 27.0, reach))
    }

    /// Terrain surface height (the topmost solid block).
    pub fn height_at(&self, x: i32, z: i32) -> i32 {
        (self.land(x as f32, z as f32).round() as i32).clamp(4, 90)
    }

    /// Where the great spruce of the first view stands.
    pub fn great_tree(&self) -> (i32, i32) {
        (self.arrival.0 - 11, self.arrival.1 - 10)
    }

    /// Low groves where the trees are broadleaf rather than spruce.
    pub fn broadleaf(&self, x: i32, z: i32) -> bool {
        fbm2(self.seed ^ 0x3b3b, x as f32 * 0.04, z as f32 * 0.04, 2, 2.0, 0.5) > 0.60
            && self.height_at(x, z) < SEA + 10
    }

    fn cave(&self, x: i32, y: i32, z: i32) -> f32 {
        fbm3(self.seed ^ 0x4444, x as f32 * 0.055, y as f32 * 0.075, z as f32 * 0.055, 2, 2.0, 0.5)
    }

    fn ore(&self, x: i32, y: i32, z: i32, salt: u64, threshold: f32, max_y: i32) -> bool {
        if y > max_y {
            return false;
        }
        fbm3(self.seed ^ salt, x as f32 * 0.16, y as f32 * 0.16, z as f32 * 0.16, 1, 2.0, 0.5) > threshold
    }

    /// What lies on top of a column of height `h` whose lowest neighbouring
    /// surface is `low`.
    pub fn surface_block(&self, x: i32, z: i32, h: i32, low: i32) -> u16 {
        if h <= SEA + 1 {
            return if hash01(self.seed ^ 0x8889, x, h, z) < 0.3 { GRAVEL } else { SAND };
        }
        if h - low >= 3 {
            return STONE;
        }
        // A worn track leads off past the big tree, and stone shows through the turf.
        let (dx, dz) = ((x - self.arrival.0) as f32, (z - self.arrival.1) as f32);
        let track = dx + 3.0 + (-dz - 1.0) * 0.55 + (dz * 0.45).sin() * 1.2;
        if track.abs() < 1.2 && (-14.0..=3.0).contains(&dz) {
            let wear = hash01(self.seed ^ 0x8a8a, x, h, z);
            if wear < 0.8 {
                return if wear < 0.06 { GRAVEL } else { DIRT };
            }
        }
        if fbm2(self.seed ^ 0x5a5a, x as f32 * 0.11, z as f32 * 0.11, 2, 2.0, 0.5) > 0.75 {
            return STONE;
        }
        GRASS
    }

    /// The block at height `y` of a column whose surface is `h` and whose lowest
    /// neighbouring surface is `low`. Faces exposed by a drop are bare rock.
    fn column_block(&self, x: i32, y: i32, z: i32, h: i32, low: i32) -> u16 {
        if y == 0 {
            return BEDROCK;
        }
        if y > h {
            return if y <= SEA { WATER } else { AIR };
        }
        // Caves stay underground: carved through a thin crest they leave holes
        // and floating stones, and the peaks are meant to read as one mass.
        if y > 1 && y < h.min(SEA + 3) - 3 && self.cave(x, y, z) > 0.64 {
            return AIR;
        }
        if y == h {
            return self.surface_block(x, z, h, low);
        }
        if y > h - 4 {
            if h <= SEA + 2 {
                return SAND;
            }
            return if y > low { STONE } else { DIRT };
        }
        if self.ore(x, y, z, 0x5555, 0.74, 62) {
            return COAL;
        }
        if self.ore(x, y, z, 0x6666, 0.80, 42) {
            return IRON;
        }
        if self.ore(x, y, z, 0x7777, 0.87, 26) {
            return GOLD;
        }
        if y < 4 && hash01(self.seed ^ 0x8888, x, y, z) < 0.4 {
            return GRAVEL;
        }
        STONE
    }

    /// Where the player arrives: a high point of the southern ridge from which
    /// the ground falls away northward, over the valley to the far range.
    pub fn find_arrival(&self) -> (i32, i32) {
        let axis = self.river_z(0.0) as i32;
        let mut best = (0, axis + 46);
        let mut score = f32::MIN;
        for dz in 34..=64 {
            for x in [0, -6, 6, -12, 12] {
                let z = axis + dz;
                let h = self.height_at(x, z) as f32;
                // How far the ground ahead rises above the line of sight.
                let mut blocked = 0.0f32;
                for k in (3..=42).step_by(3) {
                    let ahead = self.height_at(x, z - k) as f32;
                    blocked = blocked.max(ahead - (h + 1.2 - k as f32 * 0.16));
                }
                let flat = (self.height_at(x + 2, z) - self.height_at(x - 2, z)).abs() as f32;
                let v = h - blocked * 3.0 - flat * 2.0 - (x as f32).abs() * 0.1;
                if h < 72.0 && v > score {
                    score = v;
                    best = (x, z);
                }
            }
        }
        best
    }

    /// The composed tree rooted at this column, if any. V6 worldgen retains
    /// only the seven arrival trees (D15); all other adult voxels must come
    /// from a seed growing through the simulation, not from generation.
    pub fn tree_at(&self, x: i32, z: i32) -> Option<Tree> {
        // The first entry of VIEW below is the one `great_tree` names.
        let (ax, az) = self.arrival;
        // The trees of the first view: a great spruce at the left, a stand ahead.
        const VIEW: [(i32, i32, i32); 7] = [
            (-11, -10, 17), (-2, -17, 11), (1, -21, 9), (-5, -23, 8),
            (15, -15, 7), (19, -24, 9), (-14, -3, 10),
        ];
        for (dx, dz, height) in VIEW {
            if (x, z) == (ax + dx, az + dz) {
                let h = self.height_at(x, z);
                return (h > SEA + 1 && h < 76).then_some(Tree { ground: h, height, broad: false });
            }
        }
        None
    }

    /// Species and size for a tree grown from a seed at `(x, y, z)`. The root
    /// is one cell above its soil, so the shape routines can use the same
    /// ground-relative coordinates as composed worldgen trees. This is a
    /// deterministic game calibration, not a claim about a real species.
    pub(crate) fn seed_tree(&self, x: i32, y: i32, z: i32) -> Tree {
        let roll = hash3(self.seed ^ 0x6e6e_6e6e, x, y, z);
        let broad = roll & 1 == 0;
        let vary = ((roll >> 8) & 0xff) as i32;
        let height = if broad { 4 + vary % 3 } else { 6 + vary % 6 };
        Tree { ground: y - 1, height, broad }
    }

    /// Material cells for a grown tree, in deterministic trunk-then-crown
    /// order. Worldgen uses the callback forms below without allocating; the
    /// simulation collects this small plan to preflight and commit it atomically.
    pub(crate) fn tree_shape(&self, x: i32, y: i32, z: i32, t: Tree) -> Vec<(i32, i32, i32, u16)> {
        let mut cells = Vec::new();
        if t.broad {
            Self::broadleaf_cells(self.seed, x, t.ground, z, t.height, |cx, cy, cz, id| {
                cells.push((cx, cy, cz, id));
            });
        } else {
            Self::spruce_cells(self.seed, x, t.ground, z, t.height, |cx, cy, cz, id| {
                cells.push((cx, cy, cz, id));
            });
        }
        debug_assert!(cells.iter().any(|&(cx, cy, cz, id)| (cx, cy, cz) == (x, y, z) && id == LOG));
        cells
    }

    /// Stamp every composed tree whose crown can reach this chunk, each once.
    fn grow_trees(&self, chunk: &mut Chunk, cx: i32, cy: i32, cz: i32, roots: &[(i32, i32, Tree)]) {
        let base = (cx * CHUNK, cy * CHUNK, cz * CHUNK);
        for &(x, z, t) in roots {
            if t.ground + t.height + 4 < base.1 || t.ground >= base.1 + CHUNK {
                continue;
            }
            if t.broad {
                Self::broadleaf_cells(self.seed, x, t.ground, z, t.height, |x, y, z, id| {
                    put(chunk, base, x, y, z, id);
                });
            } else {
                Self::spruce_cells(self.seed, x, t.ground, z, t.height, |x, y, z, id| {
                    put(chunk, base, x, y, z, id);
                });
            }
        }
    }

    /// Tiers of boughs that narrow to a spire, around a trunk that stops well
    /// inside the crown so it never pokes out of the top. The callback lets
    /// worldgen write one chunk and the V6 law preflight the same complete shape.
    pub(crate) fn spruce_cells(
        seed: u64,
        x: i32,
        g: i32,
        z: i32,
        th: i32,
        mut emit: impl FnMut(i32, i32, i32, u16),
    ) {
        for i in 1..=th - 4 {
            emit(x, g + i, z, LOG);
        }
        if th >= 15 {
            // a flared foot for the great one
            for (dx, dz) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                for i in -1..=1 {
                    emit(x + dx, g + i, z + dz, LOG);
                }
            }
        }
        // The great one's crown starts high, over its bare dead limbs, and its
        // lower boughs are thin enough to see sky through.
        let first = if th >= 15 { 7 } else { 2 + th / 7 };
        let open = if th >= 15 { 0.4 } else { 0.0 };
        let widest = (1.3 + th as f32 * 0.16).min(4.2);
        for i in first..=th {
            let t = (i - first) as f32 / (th - first + 1) as f32;
            let mut r = widest * (1.0 - t) + 0.45;
            if th >= 15 {
                // the great one carries its boughs in tiers, with sky between
                if (i - first) % 3 != 0 {
                    r *= 0.3;
                }
            } else if (i - first) % 2 == 1 {
                r *= 0.62;
            }
            if i < th - 1 {
                r = r.max(if th >= 15 && (i - first) % 3 != 0 { 0.5 } else { 1.05 });
            }
            let ri = r as i32 + 1;
            for dz in -ri..=ri {
                for dx in -ri..=ri {
                    let spread = if th >= 15 { 2.0 } else { 0.8 };
                    let ragged = (hash01(seed ^ 0x99b0, x + dx, g + i, z + dz) - 0.5) * spread;
                    let gap = t < 0.8 && hash01(seed ^ 0x99b1, x + dx, g + i, z + dz) < open;
                    if (dx, dz) != (0, 0) && !gap && ((dx * dx + dz * dz) as f32).sqrt() <= r + ragged {
                        emit(x + dx, g + i, z + dz, LEAVES);
                    }
                }
            }
        }
        for i in (th - 3).max(1)..=th + 2 {
            emit(x, g + i, z, LEAVES);
        }
    }

    /// A short trunk inside a round, ragged crown, shared by worldgen and V6.
    pub(crate) fn broadleaf_cells(
        seed: u64,
        x: i32,
        g: i32,
        z: i32,
        th: i32,
        mut emit: impl FnMut(i32, i32, i32, u16),
    ) {
        for i in 1..=th {
            emit(x, g + i, z, LOG);
        }
        for dy in -1i32..=2 {
            for dz in -3i32..=3 {
                for dx in -3i32..=3 {
                    let v = dy as f32 - 0.5;
                    let d = (dx * dx + dz * dz) as f32 / 7.3 + v * v / 2.6;
                    let y = g + th + dy;
                    if d <= 1.0 && hash01(seed ^ 0x99c0, x + dx, y, z + dz) < 0.82 {
                        emit(x + dx, y, z + dz, LEAVES);
                    }
                }
            }
        }
    }

    /// What a whole column shares: surface heights (with a one-cell apron, for
    /// cliff detection) and the trees whose crowns may overhang it.
    pub fn column_context(&self, cx: i32, cz: i32) -> ([[i32; 18]; 18], Vec<(i32, i32, Tree)>) {
        let base_x = cx * CHUNK;
        let base_z = cz * CHUNK;
        let mut heights = [[0i32; 18]; 18];
        for (j, row) in heights.iter_mut().enumerate() {
            for (i, h) in row.iter_mut().enumerate() {
                *h = self.height_at(base_x + i as i32 - 1, base_z + j as i32 - 1);
            }
        }
        let mut roots = Vec::new();
        for z in base_z - 5..base_z + CHUNK + 5 {
            for x in base_x - 5..base_x + CHUNK + 5 {
                if let Some(t) = self.tree_at(x, z) {
                    roots.push((x, z, t));
                }
            }
        }
        (heights, roots)
    }

    pub fn generate_column(&self, cx: i32, cz: i32) -> Vec<Chunk> {
        let (heights, roots) = self.column_context(cx, cz);
        (0..WCY)
            .map(|cy| self.generate_chunk(cx, cy, cz, &heights, &roots))
            .collect()
    }

    /// One chunk of a column, from the column's shared context. This is the
    /// pristine chunk a save diffs against; generating the whole column to
    /// diff one chunk of it made saving cost ten times the saving.
    pub fn generate_chunk(
        &self,
        cx: i32,
        cy: i32,
        cz: i32,
        heights: &[[i32; 18]; 18],
        roots: &[(i32, i32, Tree)],
    ) -> Chunk {
        let base_x = cx * CHUNK;
        let base_z = cz * CHUNK;
        {
            let mut c = Chunk::new();
                let base_y = cy * CHUNK;
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let h = heights[lz + 1][lx + 1];
                        let low = heights[lz][lx + 1]
                            .min(heights[lz + 2][lx + 1])
                            .min(heights[lz + 1][lx])
                            .min(heights[lz + 1][lx + 2]);
                        for ly in 0..16usize {
                            let x = base_x + lx as i32;
                            let y = base_y + ly as i32;
                            let z = base_z + lz as i32;
                            let i = lidx(lx, ly, lz);
                            let id = self.column_block(x, y, z, h, low);
                            c.blocks[i] = id;
                            let (fertility, moisture) = default_soil(self.seed, x, y, z, id);
                            c.soil_fertility[i] = fertility;
                            c.soil_moisture[i] = moisture;
                        }
                    }
                }
                self.grow_trees(&mut c, cx, cy, cz, &roots);
                // Lava pools in deep caves.
                for ly in 0..16i32 {
                    for lz in 0..16i32 {
                        for lx in 0..16i32 {
                            let (x, y, z) = (base_x + lx, base_y + ly, base_z + lz);
                            let i = lidx(lx as usize, ly as usize, lz as usize);
                            if c.blocks[i] == AIR && y < 12 && hash01(self.seed ^ 0xaaaa, x, y, z) < 0.02 {
                                c.blocks[i] = LAVA;
                                c.temp[i] = block_default_temp(&self.mats, LAVA);
                            }
                        }
                    }
                }
                c
            }
    }

    // ------------------------------------------------------------ lighting
    /// Daylight every resident chunk, leaving firelight to `settle_light`.
    pub fn compute_light_all(&mut self) {
        // Relight only resident chunks. Generating the whole world here would cost
        // seconds at startup/load; chunks light themselves when they generate.
        for cy in 0..WCY {
            for cz in -HALF_Z..HALF_Z {
                for cx in -HALF_X..HALF_X {
                    if slot_of(cx, cy, cz).map_or(false, |s| self.chunks[s].is_some()) {
                        self.daybreak(cx, cy, cz);
                    }
                }
            }
        }
    }

    /// Give a chunk its daylight and leave it to be settled.
    fn daybreak(&mut self, cx: i32, cy: i32, cz: i32) {
        let Some(s) = slot_of(cx, cy, cz) else { return };
        let light = self.daylight(cx, cy, cz);
        if let Some(c) = self.chunks[s].as_mut() {
            c.light = light;
            self.stale[s] = true;
        }
    }

    /// Bring up to date all the light a mesh of this chunk reads.
    pub fn settle_light(&mut self, cx: i32, cy: i32, cz: i32) {
        for ny in cy - 1..=cy + 1 {
            for nz in cz - 1..=cz + 1 {
                for nx in cx - 1..=cx + 1 {
                    if slot_of(nx, ny, nz).is_some_and(|s| self.stale[s]) {
                        self.compute_light_chunk(nx, ny, nz);
                    }
                }
            }
        }
    }

    /// Recompute the light for one chunk: daylight, and the glow of fire and
    /// lava. Both cross chunk edges, so the neighbouring columns should be here.
    pub fn compute_light_chunk(&mut self, cx: i32, cy: i32, cz: i32) {
        let s = match slot_of(cx, cy, cz) {
            Some(s) if self.chunks[s].is_some() => s,
            _ => return,
        };
        let light = self.daylight(cx, cy, cz);
        let glow = self.firelight(cx, cy, cz);
        if let Some(c) = self.chunks[s].as_mut() {
            c.light = light;
            c.glow = glow;
        }
        self.stale[s] = false;
    }

    /// Full above the highest opaque block of each column and none below, then
    /// two passes of spreading into cave mouths and under overhangs. Worked out
    /// two cells past the chunk, so the spreading leaves no seam.
    fn daylight(&self, cx: i32, cy: i32, cz: i32) -> Vec<u8> {
        const APRON: usize = 2;
        const SIDE: usize = 16 + 2 * APRON;
        let base = [cx, cy, cz].map(|c| c * CHUNK - APRON as i32);
        // the nine columns round this one
        let columns: [[Option<&Chunk>; WCY as usize]; 9] = std::array::from_fn(|i| {
            std::array::from_fn(|ky| self.chunk(cx + i as i32 % 3 - 1, ky as i32, cz + i as i32 / 3 - 1))
        });
        let solid = |x: usize, z: usize, y: i32| -> bool {
            if y < 0 {
                return true;
            }
            let (gx, gz) = ((x + 16 - APRON) / 16, (z + 16 - APRON) / 16);
            let (lx, lz) = ((x + 16 - APRON) % 16, (z + 16 - APRON) % 16);
            match columns[gz * 3 + gx][(y / CHUNK) as usize] {
                Some(c) => self.mat(c.blocks[lidx(lx, (y % CHUNK) as usize, lz)]).opaque,
                None => true,
            }
        };
        // Each column's highest opaque cell, looked for no lower than this box.
        // Columns that are not here count as closed: they give no light.
        let mut top = [i32::MAX; SIDE * SIDE];
        for z in 0..SIDE {
            for x in 0..SIDE {
                let (gx, gz) = ((x + 16 - APRON) / 16, (z + 16 - APRON) / 16);
                if columns[gz * 3 + gx][0].is_some() {
                    let mut y = self.shade_top(base[0] + x as i32, base[2] + z as i32) - 1;
                    while y >= base[1] && !solid(x, z, y) {
                        y -= 1;
                    }
                    top[z * SIDE + x] = y;
                }
            }
        }
        // Open sky throughout, or buried with no daylight near: nothing to spread.
        let inner = APRON..SIDE - APRON;
        if inner.clone().all(|z| top[z * SIDE..][inner.clone()].iter().all(|&t| t < cy * CHUNK)) {
            return vec![15; CHUNK_VOL];
        }
        if top.iter().all(|&t| t >= base[1] + SIDE as i32 - 1) {
            return vec![0; CHUNK_VOL];
        }

        let at = |x: usize, y: usize, z: usize| (y * SIDE + z) * SIDE + x;
        let mut light = vec![0u8; SIDE * SIDE * SIDE];
        let mut open = vec![false; SIDE * SIDE * SIDE];
        for z in 0..SIDE {
            for x in 0..SIDE {
                for y in 0..SIDE {
                    let world = base[1] + y as i32;
                    if world > top[z * SIDE + x] {
                        light[at(x, y, z)] = 15;
                    } else {
                        open[at(x, y, z)] = world < WORLD_H && !solid(x, z, world);
                    }
                }
            }
        }
        let (row, layer) = (SIDE, SIDE * SIDE);
        for pass in 1..=APRON {
            let from = light.clone();
            for y in pass..SIDE - pass {
                for z in pass..SIDE - pass {
                    for x in pass..SIDE - pass {
                        let i = at(x, y, z);
                        if open[i] {
                            let beside = [i - 1, i + 1, i - row, i + row, i - layer, i + layer]
                                .into_iter()
                                .map(|j| from[j])
                                .max()
                                .unwrap_or(0);
                            light[i] = light[i].max(beside.saturating_sub(1));
                        }
                    }
                }
            }
        }
        let mut out = vec![0u8; CHUNK_VOL];
        for ly in 0..16 {
            for lz in 0..16 {
                for lx in 0..16 {
                    out[lidx(lx, ly, lz)] = light[at(lx + APRON, ly + APRON, lz + APRON)];
                }
            }
        }
        out
    }

    /// The glow of every fire and lava near enough to reach into the chunk,
    /// flooding through whatever lies between.
    fn firelight(&self, cx: i32, cy: i32, cz: i32) -> Vec<u8> {
        const R: i32 = 14; // no source reaches further
        const SIDE: i32 = CHUNK + 2 * R;
        let at = |p: [i32; 3]| ((p[1] * SIDE + p[2]) * SIDE + p[0]) as usize;
        // steps from a cell of the box to the chunk inside it
        let away = |p: [i32; 3]| {
            let gap = |v: i32| (R - v).max(v - (R + CHUNK - 1)).max(0);
            gap(p[0]) + gap(p[1]) + gap(p[2])
        };
        let near: [Option<&Chunk>; 27] = std::array::from_fn(|i| {
            let i = i as i32;
            self.chunk(cx + i % 3 - 1, cy + i / 9 - 1, cz + i / 3 % 3 - 1)
        });
        let mut out = vec![0u8; CHUNK_VOL];

        // one queue for each level, brightest first
        let mut queues: [Vec<[i32; 3]>; 16] = Default::default();
        let mut lit = false;
        for (n, c) in near.iter().enumerate() {
            let Some(c) = c else { continue };
            let n = n as i32;
            let corner = [n % 3 - 1, n / 9 - 1, n / 3 % 3 - 1].map(|d| R + d * CHUNK);
            for &i in &c.emitters {
                let e = self.row_glow(c.blocks[i as usize], c.data[i as usize]);
                let i = i as i32;
                let p = [corner[0] + i % 16, corner[1] + i / 256, corner[2] + i / 16 % 16];
                if away(p) < e as i32 {
                    queues[e as usize].push(p);
                    lit = true;
                }
            }
        }
        if !lit {
            return out;
        }
        let mut best = vec![0u8; (SIDE * SIDE * SIDE) as usize];
        for level in (1..16).rev() {
            for &p in &queues[level] {
                best[at(p)] = best[at(p)].max(level as u8);
            }
        }
        // Cells outside the loaded world are open air, as `get_block` reads them.
        let transmits = |p: [i32; 3]| {
            let [x, y, z] = p.map(|v| (v - R + CHUNK) as usize);
            match near[(y / 16) * 9 + (z / 16) * 3 + x / 16] {
                Some(c) => self.light_transmits(c.blocks[lidx(x % 16, y % 16, z % 16)]),
                None => cy * CHUNK + (p[1] - R) >= 0,
            }
        };
        for level in (2..16).rev() {
            while let Some(p) = queues[level].pop() {
                if best[at(p)] != level as u8 {
                    continue;
                }
                let next = level as u8 - 1;
                for (dx, dy, dz) in NEIGHBORS_LOCAL {
                    let n = [p[0] + dx, p[1] + dy, p[2] + dz];
                    // only onward where it can still reach the chunk
                    if away(n) >= next as i32 || best[at(n)] >= next || !transmits(n) {
                        continue;
                    }
                    best[at(n)] = next;
                    queues[next as usize].push(n);
                }
            }
        }
        for ly in 0..16 {
            for lz in 0..16 {
                for lx in 0..16 {
                    out[lidx(lx, ly, lz)] = best[at([R + lx as i32, R + ly as i32, R + lz as i32])];
                }
            }
        }
        out
    }
}

/// Unit offsets of the six face-adjacent neighbours, for in-chunk light floods.
pub const NEIGHBORS_LOCAL: [(i32, i32, i32); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, 1),
    (0, 0, -1),
];

#[inline]
pub fn neighbors6(x: i32, y: i32, z: i32) -> [(i32, i32, i32); 6] {
    [
        (x + 1, y, z),
        (x - 1, y, z),
        (x, y + 1, z),
        (x, y - 1, z),
        (x, y, z + 1),
        (x, y, z - 1),
    ]
}

#[inline]
pub fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A rounded bump of half-width `r` around zero.
fn dome(v: f32, r: f32) -> f32 {
    let k = (1.0 - (v / r) * (v / r)).max(0.0);
    k * k
}

/// Write a tree block if it falls inside this chunk. Trunks push through leaves;
/// leaves only fill air.
fn put(chunk: &mut Chunk, base: (i32, i32, i32), x: i32, y: i32, z: i32, id: u16) {
    let (lx, ly, lz) = (x - base.0, y - base.1, z - base.2);
    if !(0..CHUNK).contains(&lx) || !(0..CHUNK).contains(&ly) || !(0..CHUNK).contains(&lz) {
        return;
    }
    let i = lidx(lx as usize, ly as usize, lz as usize);
    if chunk.blocks[i] == AIR || (id == LOG && chunk.blocks[i] == LEAVES) {
        chunk.blocks[i] = id;
    }
}

#[inline]
pub fn block_default_temp(mats: &[Mat], id: u16) -> i16 {
    // The row's spawn temperature (D19): sources spawn at their source
    // temperature; steam spawns at 400 K, above its condense point, so it
    // lives a while before it cools and falls back. 0 means ambient.
    let spawn = crate::blocks::mat(mats, id).spawn_k;
    if spawn > 0 {
        spawn
    } else {
        AMBIENT_K
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::{BUILTIN_MATS, KIND_SOLID, STONE};

    /// V1 gate (PLAN-VISION-20.md): the material table is world-owned state,
    /// not a process-global static, while built-in rows stay identical.
    #[test]
    fn worlds_own_their_material_tables_and_refuse_unknown_ids() {
        let mut a = World::new(12345);
        let mut b = World::new(12345);
        let (x, z) = a.arrival;
        let y = WORLD_H - 4;

        assert_eq!(a.mats.len(), BUILTIN_MATS.len());
        assert_eq!(b.mats.len(), BUILTIN_MATS.len());
        assert_eq!(a.mats[STONE as usize].hardness, b.mats[STONE as usize].hardness);

        let mut extra = b.mats[STONE as usize];
        extra.hardness = 123;
        b.mats.push(extra);
        let new_id = BUILTIN_MATS.len() as u16;
        assert_eq!(a.mats.len(), BUILTIN_MATS.len());
        assert_eq!(b.mats.len(), BUILTIN_MATS.len() + 1);
        assert_eq!(BUILTIN_MATS.len(), crate::blocks::BLOCK_COUNT);
        assert_eq!(b.mat(new_id).hardness, 123);
        assert_eq!(b.mat(new_id).kind, KIND_SOLID);

        // Built-in rows are untouched; each world accepts only its own table.
        assert_eq!(a.set_block(x, y, z, new_id), AIR);
        assert_eq!(a.get_block(x, y, z), AIR);
        assert_eq!(b.set_block(x, y, z, new_id), AIR);
        assert_eq!(b.get_block(x, y, z), new_id);
        assert_eq!(a.get_block(x, y, z), AIR);
    }
    #[test]
    fn declaration_registration_is_atomic_and_bounded() {
        let mut w = World::new(12345);
        let source = "name = registered-solid\nkind = solid\nsolid = true\nopaque = true\n";
        let id = w.declare_matter(source).unwrap();
        assert_eq!(id as usize, BUILTIN_MATS.len());
        assert_eq!(w.declarations.len(), 1);
        assert_eq!(w.declarations[0].name, "registered-solid");

        let before = (w.mats.len(), w.declarations.len());
        assert!(matches!(
            w.declare_matter(source),
            Err(crate::declare::DeclareError::DuplicateName(_))
        ));
        assert!(w.declare_matter("name = bad\nkind = plasma\n").is_err());
        assert!(w.declare_matter("name = bad\nkind = solid\nhardness = 256\n").is_err());
        assert!(matches!(
            w.declare_matter("name = stone\nkind = solid\n"),
            Err(crate::declare::DeclareError::DuplicateName(_))
        ));
        assert_eq!((w.mats.len(), w.declarations.len()), before);

        while w.mats.len() < crate::blocks::MAX_MATERIALS {
            let n = w.mats.len();
            w.declare_matter(&format!("name = row-{n}\nkind = solid\n")).unwrap();
        }
        let before = (w.mats.len(), w.declarations.len());
        assert_eq!(w.mats.len(), crate::blocks::MAX_MATERIALS);
        assert!(matches!(
            w.declare_matter("name = overflow\nkind = solid\n"),
            Err(crate::declare::DeclareError::TableFull)
        ));
        assert_eq!((w.mats.len(), w.declarations.len()), before);
    }

    #[test]
    fn v10_program_is_refused_by_the_legacy_declaration_layout() {
        let source = "name = legacy-process\nkind = program\ntable = 0,0,0,0,0,0,0,1\n";
        let mut current = World::new(12346);
        assert!(current.declare_matter(source).is_ok());

        let mut legacy = World::new_legacy(12346);
        let before = (legacy.mats.len(), legacy.declarations.len());
        assert!(matches!(
            legacy.declare_matter(source),
            Err(crate::declare::DeclareError::UnknownKind(name)) if name == "program"
        ));
        assert_eq!((legacy.mats.len(), legacy.declarations.len()), before);
    }

}
