// Block ids and the material table — the authored budget of the universe.
//
// A block type is one row, never a module. Every behaviour (burning, flowing, falling,
// melting, glowing) is a *property* read from this table, so a new block is a new row.

use crate::physics::{Quantity, Source};

/// Number of built-in block ids. Declared rows append after these.
pub const BLOCK_COUNT: usize = 36;
/// The pre-V9 built-in table ended at REGISTER (id 34). Old saves and HUS2
/// scrolls use this boundary before declared rows are appended.
pub const LEGACY_BUILTIN_COUNT: usize = 35;
/// The byte representation used by mesh vertices, events and HUA cell records
/// caps the whole table at 256 rows (ids 0..=255).
pub const MAX_MATERIALS: usize = 256;

// ---------------------------------------------------------------- block ids
pub const AIR: u16 = 0;
pub const STONE: u16 = 1;
pub const DIRT: u16 = 2;
pub const GRASS: u16 = 3;
pub const SAND: u16 = 4;
pub const WATER: u16 = 5;
pub const LOG: u16 = 6;
pub const LEAVES: u16 = 7;
pub const COAL: u16 = 8;
pub const IRON: u16 = 9;
pub const GOLD: u16 = 10;
pub const PLANKS: u16 = 11;
pub const COBBLE: u16 = 12;
pub const BRICK: u16 = 13;
pub const GLASS: u16 = 14;
pub const ICE: u16 = 15;
pub const LAVA: u16 = 16;
pub const FIRE: u16 = 17;
pub const STEAM: u16 = 18;
pub const GRAVEL: u16 = 19;
pub const BEDROCK: u16 = 20;
pub const TALLGRASS: u16 = 21;
pub const SEED: u16 = 22;

/// A V7 canopy-dispersed seed is the only seed entitled to fall. This mark
/// lives in auxiliary state so an ordinary hand-placed seed keeps its legacy
/// stationary behavior; moving the marked seed carries the mark with it.
pub const AUX_DISPERSED_SEED: u16 = 0x8000;
pub const PLANT1: u16 = 23;
pub const PLANT2: u16 = 24;
pub const ASH: u16 = 25;
pub const SNOW: u16 = 26;
pub const SIGNAL: u16 = 27;
pub const LAMP: u16 = 28;
pub const GATE: u16 = 29;
pub const LATCH: u16 = 30;
pub const COUNTER: u16 = 31;
pub const NOT: u16 = 32;
pub const DISPLAY: u16 = 33;
pub const REGISTER: u16 = 34;
/// V9 conditional composition: one control face selects between two data
/// inputs, and the selected pulse leaves through the output face.
pub const SELECT: u16 = 35;

/// Simulation dispatch class (`Mat::kind`): which processor a cell runs.
/// The laws dispatch on this row data, never on the block id (DECISIONS D19).
pub const KIND_SOLID: u8 = 0;
pub const KIND_LIQUID: u8 = 1;
pub const KIND_GAS: u8 = 2;
pub const KIND_FIRE: u8 = 3;
pub const KIND_SIGNAL: u8 = 4;
pub const KIND_LAMP: u8 = 5;
pub const KIND_GATE: u8 = 6;
/// A pulse memory cell: a rising edge at its inputs flips its remembered
/// bit; the bit is held until the next rising edge flips it back.
pub const KIND_LATCH: u8 = 7;
/// A pulse counter: a rising edge at its inputs steps a two-bit count
/// (bits 0-1); the count's high bit (bit 1) is its output — a half-period
/// pulse, dividing the input rate by four when read at the boundary.
pub const KIND_COUNTER: u8 = 8;
/// An inverter: its output is lit while no pulse reaches it, and dark while
/// one does. `data` bit 0 is the output; it has no edge memory, it is a level.
/// The only primitive here whose output is the complement of its input, which
/// is what makes NOT + GATE complete and an odd loop of inverters a clock.
pub const KIND_NOT: u8 = 9;
/// A readout: shows the value of the counter or register beside it as its
/// brightness (`data` holds the value; `row_glow` is the display coding).
/// It is not an emitter, so it never feeds a pulse back.
pub const KIND_DISPLAY: u8 = 10;
/// A four-bit register: `data` bits 0-3 are the value (0-15, wrapping); bit 4
/// is previous-input-high (edge memory). A rising edge at its inputs steps the
/// value; it holds between edges; its most significant bit is its output.
pub const KIND_REGISTER: u8 = 11;
/// A two-input multiplexer. Its auxiliary word names four distinct faces in
/// the order control, input A, input B, output; `data` bit 0 is the output.
pub const KIND_SELECT: u8 = 12;
/// A declared, data-only process. Its eight-entry truth table lives in the
/// declaration, while this kind only supplies the processor dispatch class.
pub const KIND_PROGRAM: u8 = 13;

/// The six directions a directed inverter can face (its output side).
/// `data` bits 1-3 hold `index + 1` for the facing; 0 means no facing, and
/// such an inverter is undirected (it reads and drives every neighbour).
pub const FACINGS: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// The facing an inverter's `data` byte declares, or `None` if it has none.
#[inline]
pub fn not_facing(data: u8) -> Option<[i32; 3]> {
    match (data >> 1) & 7 {
        0 => None,
        c => FACINGS.get(c as usize - 1).copied(),
    }
}

/// The `data` byte of an inverter with output `lit` and output side `facing`.
/// A vector that is not one of `FACINGS` yields no facing (undirected).
#[inline]
pub fn not_data(lit: bool, facing: [i32; 3]) -> u8 {
    let code = FACINGS.iter().position(|f| *f == facing).map_or(0, |i| i as u8 + 1);
    (code << 1) | u8::from(lit)
}

/// All six axis faces, and the explicit empty mask used by the V8 packed
/// representation. A mask is a bit set in `FACINGS` order.
pub const FACE_ALL: u8 = 0b0011_1111;
pub const FACE_NONE_CODE: u8 = 64;

#[inline]
pub fn is_information_kind(kind: u8) -> bool {
    (KIND_SIGNAL..=KIND_PROGRAM).contains(&kind)
}

/// Bit for an axis delta, or None for a non-axis/zero vector.
#[inline]
pub fn face_bit(delta: [i32; 3]) -> Option<u8> {
    FACINGS.iter().position(|f| *f == delta).map(|i| 1u8 << i)
}

/// The four faces of a SELECT, in control/A/B/output order. A zero auxiliary
/// word uses this canonical layout: control below, A east, B west, output up.
/// Keeping the zero default makes a directly placed SELECT useful without a
/// separate initialization pass, while every non-zero layout is explicit.
pub fn default_select_faces(output: [i32; 3]) -> Option<[[i32; 3]; 4]> {
    let output_bit = face_bit(output)?;
    let control = [-output[0], -output[1], -output[2]];
    let control_bit = face_bit(control)?;
    let mut remaining = FACINGS.iter().copied().filter(|face| {
        face_bit(*face).is_some_and(|bit| bit != output_bit && bit != control_bit)
    });
    let a = remaining.next()?;
    let b = remaining.next()?;
    Some([control, a, b, output])
}

/// SELECT uses the row's auxiliary `u16`, rather than the two-mask V8 encoding.
/// The high nibble is a tag and each of the low twelve bits groups stores one
/// three-bit face code (1..=6 in `FACINGS` order). Four distinct faces are
/// required; malformed or incomplete layouts fail closed in the simulation.
pub const SELECT_AUX_TAG: u16 = 0xa000;

#[inline]
fn select_face_code(face: [i32; 3]) -> Option<u8> {
    face_bit(face).map(|bit| bit.trailing_zeros() as u8 + 1)
}

/// Encode a complete SELECT layout. Duplicate, non-axis, or missing faces are
/// refused rather than silently turning into an undirected connection.
pub fn pack_select_faces(faces: [[i32; 3]; 4]) -> Option<u16> {
    let mut packed = SELECT_AUX_TAG;
    for (index, face) in faces.iter().copied().enumerate() {
        let code = select_face_code(face)?;
        if (0..index).any(|earlier| select_face_code(faces[earlier]) == Some(code)) {
            return None;
        }
        packed |= u16::from(code) << (index * 3);
    }
    Some(packed)
}

/// Decode a SELECT layout. Zero is the canonical default; every other value
/// must carry the tag and four valid, distinct face codes.
pub fn select_faces(packed: u16) -> Option<[[i32; 3]; 4]> {
    if packed == 0 {
        return default_select_faces(FACINGS[2]);
    }
    if packed & 0xf000 != SELECT_AUX_TAG {
        return None;
    }
    let mut faces = [[0; 3]; 4];
    for (index, face) in faces.iter_mut().enumerate() {
        let code = ((packed >> (index * 3)) & 7) as u8;
        if !(1..=6).contains(&code) {
            return None;
        }
        *face = FACINGS[code as usize - 1];
    }
    for i in 0..4 {
        for j in 0..i {
            if faces[i] == faces[j] {
                return None;
            }
        }
    }
    Some(faces)
}

/// The two masks used by the shared connection router for a SELECT. The
/// input mask is the union of control/A/B; the output mask is just the output
/// face. Role-specific A/B/control selection happens in the processor itself.
pub fn select_info_masks(packed: u16) -> Option<(u8, u8)> {
    let faces = select_faces(packed)?;
    let input = face_bit(faces[0])? | face_bit(faces[1])? | face_bit(faces[2])?;
    let output = face_bit(faces[3])?;
    Some((input, output))
}

/// The SELECT truth table. Control low chooses input A; control high chooses
/// input B. Keeping this as one small function makes the processor and its
/// exhaustive regression test share exactly the same conditional law.
#[inline]
pub fn select_output(control: bool, input_a: bool, input_b: bool) -> bool {
    if control { input_b } else { input_a }
}

/// PROGRAM uses the same four roles as SELECT but a distinct auxiliary tag.
/// The table itself is declaration state, never hidden in this per-cell word.
pub const PROGRAM_AUX_TAG: u16 = 0xb000;

pub fn default_program_faces(output: [i32; 3]) -> Option<[[i32; 3]; 4]> {
    default_select_faces(output)
}

fn pack_four_faces_tagged(faces: [[i32; 3]; 4], tag: u16) -> Option<u16> {
    let mut packed = tag;
    for (index, face) in faces.iter().copied().enumerate() {
        let code = select_face_code(face)?;
        if (0..index).any(|earlier| select_face_code(faces[earlier]) == Some(code)) {
            return None;
        }
        packed |= u16::from(code) << (index * 3);
    }
    Some(packed)
}

fn decode_four_faces_tagged(packed: u16, tag: u16) -> Option<[[i32; 3]; 4]> {
    if packed & 0xf000 != tag {
        return None;
    }
    let mut faces = [[0; 3]; 4];
    for (index, face) in faces.iter_mut().enumerate() {
        let code = ((packed >> (index * 3)) & 7) as u8;
        if !(1..=6).contains(&code) {
            return None;
        }
        *face = FACINGS[code as usize - 1];
    }
    for i in 0..4 {
        for j in 0..i {
            if faces[i] == faces[j] {
                return None;
            }
        }
    }
    Some(faces)
}

pub fn pack_program_faces(faces: [[i32; 3]; 4]) -> Option<u16> {
    pack_four_faces_tagged(faces, PROGRAM_AUX_TAG)
}

pub fn program_faces(packed: u16) -> Option<[[i32; 3]; 4]> {
    if packed == 0 {
        return default_program_faces(FACINGS[2]);
    }
    decode_four_faces_tagged(packed, PROGRAM_AUX_TAG)
}

pub fn program_info_masks(packed: u16) -> Option<(u8, u8)> {
    let faces = program_faces(packed)?;
    let input = face_bit(faces[0])? | face_bit(faces[1])? | face_bit(faces[2])?;
    let output = face_bit(faces[3])?;
    Some((input, output))
}

/// Pack two six-bit masks into the auxiliary `u16`. Zero is the legacy
/// all-faces value; 64 is an explicitly empty mask; 1..=63 are literal masks.
/// Seven bits per mask leave room for those sentinels and keep the representation
/// deterministic on both native and WASM targets.
#[inline]
pub fn pack_face_masks(input: u8, output: u8) -> u16 {
    let code = |mask: u8| if mask == FACE_ALL { 0 } else if mask == 0 { FACE_NONE_CODE } else { mask };
    u16::from(code(input)) | (u16::from(code(output)) << 7)
}

#[inline]
pub fn unpack_face_masks(packed: u16) -> (u8, u8) {
    // Bits 14–15 are reserved. A malformed record must not turn into the
    // zero code's legacy all-faces default on either axis.
    if packed & 0xc000 != 0 {
        return (0, 0);
    }
    let decode = |code: u8| match code {
        0 => Some(FACE_ALL),
        FACE_NONE_CODE => Some(0),
        1..=63 => Some(code),
        _ => None,
    };
    match (decode((packed & 0x7f) as u8), decode(((packed >> 7) & 0x7f) as u8)) {
        (Some(input), Some(output)) => (input, output),
        _ => (0, 0), // malformed state fails closed, never opens a feedback face
    }
}

/// SI bulk properties and their provenance. These are data, not permission to
/// call an assumed bulk approximation a measurement. The legacy heat fields
/// below remain separate until the simulation is deliberately migrated.
#[derive(Clone, Copy)]
pub struct PhysicalMat {
    pub density_kg_m3: Quantity,
    pub specific_heat_j_kg_k: Quantity,
    pub thermal_conductivity_w_m_k: Quantity,
    pub emissivity: Quantity,
    /// Latent heat of fusion, J/kg. `Unknown` where no transition exists or
    /// no defensible value exists; required for any row with a melt/freeze
    /// transition (the solver refuses to transition without it).
    pub latent_fusion_j_kg: Quantity,
    /// Latent heat of vaporisation, J/kg. `Unknown` likewise.
    pub latent_vaporisation_j_kg: Quantity,
}

impl PhysicalMat {
    pub const fn unknown() -> Self {
        PhysicalMat {
            density_kg_m3: Quantity::unknown("kg m^-3"),
            specific_heat_j_kg_k: Quantity::unknown("J kg^-1 K^-1"),
            thermal_conductivity_w_m_k: Quantity::unknown("W m^-1 K^-1"),
            emissivity: Quantity::unknown("dimensionless"),
            latent_fusion_j_kg: Quantity::unknown("J kg^-1"),
            latent_vaporisation_j_kg: Quantity::unknown("J kg^-1"),
        }
    }

    /// Attach the latent heats this matter's transitions pay with. Values are
    /// declared, never invented at the call site.
    const fn with_latent(mut self, fusion: Quantity, vaporisation: Quantity) -> Self {
        self.latent_fusion_j_kg = fusion;
        self.latent_vaporisation_j_kg = vaporisation;
        self
    }
}

#[derive(Clone, Copy)]
pub struct Mat {
    /// Blocks movement.
    pub solid: bool,
    /// Blocks light completely and culls neighbouring faces.
    pub opaque: bool,
    /// Rendered in the transparent pass (alpha blend).
    pub blend: bool,
    /// Flows (mesh surface height, swimming). Sim dispatch uses `kind`.
    pub liquid: bool,
    /// One of `KIND_*`: which sim processor runs for this matter.
    pub kind: u8,
    /// 0..255 fuel value.
    pub flammable: u8,
    /// 0..15 emitted light.
    pub emissive: u8,
    /// 0 = instant, 255 = unbreakable.
    pub hardness: u8,
    /// 0..255 thermal conductivity (how fast heat crosses into a neighbour).
    pub conductivity: u8,
    /// 1..255 relative thermal mass (how much a neighbour's heat moves this
    /// cell's temperature). 128 is the reference the exchange cap assumes.
    pub heat_capacity: u8,
    /// At/above this temperature this matter becomes `melt_to`. 0 = never melts.
    pub melt: i16,
    pub melt_to: u16,
    /// At/above this temperature this matter becomes `boil_to`. 0 = never boils.
    pub boil: i16,
    pub boil_to: u16,
    /// At/below this temperature this matter becomes `freeze_to` (freezing,
    /// condensing, setting — one low-temperature law). 0 = never.
    pub freeze: i16,
    pub freeze_to: u16,
    /// Temperature this matter holds itself at while it exists (lava, fire);
    /// 0 = not a heat source. Enforced every tick by the sim.
    pub source_k: i16,
    /// Temperature a cell of this matter starts at when created; 0 = ambient.
    pub spawn_k: i16,
    /// Liquids: ticks between flow steps (water 1, lava 3 — viscosity).
    pub flow_period: u8,
    /// Liquids: sideways spread range in cells (water 6, lava 0 = falls only).
    pub spread: u8,
    /// Falls under gravity.
    pub gravity: bool,
    /// Can grow (plants).
    pub plant: bool,
    /// V7 organic decay interval in 16-tick epochs; zero disables decay.
    /// The per-cell age lives in `Chunk::aux`, never in the plant/information
    /// `data` byte.
    pub decay_period: u8,
    /// Matter left when an organic cell finishes decaying (normally ASH).
    pub decay_to: u16,
    /// Relative fertility returned to the nearest soil below a decaying cell.
    pub soil_bonus: u8,
    /// V7 mature-tree seed dispersal interval in 16-tick epochs; zero disables reproduction.
    pub seed_period: u8,
    /// Relative fertility spent from the root soil for each dispersed seed.
    pub seed_cost: u8,
    /// May fall only while carrying the V7 dispersed-seed auxiliary mark.
    /// Ordinary seeds retain their legacy non-gravitational placement behavior.
    pub dispersal_gravity: bool,
    /// SI bulk properties with provenance. Unknown is preferred to an invented
    /// value; assumed bulk calibrations carry a basis and uncertainty.
    pub physical: PhysicalMat,
}

const fn m(
    solid: bool,
    opaque: bool,
    blend: bool,
    liquid: bool,
    kind: u8,
    flammable: u8,
    emissive: u8,
    hardness: u8,
    conductivity: u8,
    heat_capacity: u8,
    melt: i16,
    melt_to: u16,
    boil: i16,
    boil_to: u16,
    freeze: i16,
    freeze_to: u16,
    source_k: i16,
    spawn_k: i16,
    flow_period: u8,
    spread: u8,
    gravity: bool,
    plant: bool,
) -> Mat {
    Mat {
        solid,
        opaque,
        blend,
        liquid,
        kind,
        flammable,
        emissive,
        hardness,
        conductivity,
        heat_capacity,
        melt,
        melt_to,
        boil,
        boil_to,
        freeze,
        freeze_to,
        source_k,
        spawn_k,
        flow_period,
        spread,
        gravity,
        plant,
        decay_period: 0,
        decay_to: 0,
        soil_bonus: 0,
        seed_period: 0,
        seed_cost: 0,
        dispersal_gravity: false,
        physical: PhysicalMat::unknown(),
    }
}

impl Mat {
    const fn with_physical(mut self, physical: PhysicalMat) -> Mat {
        self.physical = physical;
        self
    }

    /// Declare the V7 organic life cycle on a built-in row. Declared rows keep
    /// the zero defaults and therefore cannot accidentally inherit decomposition
    /// or reproduction merely by being flammable or plant-like.
    const fn with_organic(mut self, decay_period: u8, decay_to: u16, soil_bonus: u8, seed_period: u8, seed_cost: u8) -> Mat {
        self.decay_period = decay_period;
        self.decay_to = decay_to;
        self.soil_bonus = soil_bonus;
        self.seed_period = seed_period;
        self.seed_cost = seed_cost;
        self
    }

    const fn with_dispersal_gravity(mut self) -> Mat {
        self.dispersal_gravity = true;
        self
    }
}

/// Declared bulk approximation with a 10% uncertainty on density, heat
/// capacity and conductivity, and 0.05 on emissivity. The basis is part of the
/// value; these sigmas are calibration bounds, not fitted measurement errors.
/// The water row, with the three quantities the cited method supplies marked
/// `derived` at the declared state point (D39) — density, specific heat and
/// thermal conductivity of the liquid at 20 °C, 1 atm — and the one it cannot
/// (emissivity of a liquid surface) kept Assumed with its declared basis.
/// Every value was read from CoolProp 8.2.0 on 2027-01-01, not typed in from
/// memory; the densities the game shows are the method's, not ours.
/// The steam row, derived at its declared spawn point (D40) — the same
/// cited method as the water row, applied to the vapour at 400 K / 1 atm.
/// Emissivity stays honestly `Unknown` (no EOS supplies it for a gas and the
/// world refuses to invent one); fusion is meaningless for a gas and stays
/// `Unknown`.
const fn steam_physical() -> PhysicalMat {
    PhysicalMat {
        density_kg_m3: Quantity::derived_sourced_static(0.5549439034904987, "kg m^-3", 5.0e-3, STEAM_EOS_METHOD, COOLPROP_SOURCE),
        specific_heat_j_kg_k: Quantity::derived_sourced_static(2009.2902478486992, "J kg^-1 K^-1", 5.0, STEAM_EOS_METHOD, COOLPROP_SOURCE),
        thermal_conductivity_w_m_k: Quantity::derived_sourced_static(2.683028972628991e-2, "W m^-1 K^-1", 5.0e-4, STEAM_EOS_METHOD, COOLPROP_SOURCE),
        emissivity: Quantity::unknown("dimensionless"),
        latent_fusion_j_kg: Quantity::unknown("J kg^-1"),
        latent_vaporisation_j_kg: Quantity::unknown("J kg^-1"),
    }
}

const fn water_physical() -> PhysicalMat {
    PhysicalMat {
        density_kg_m3: Quantity::derived_sourced_static(998.2071504679437, "kg m^-3", 1.0e-1, WATER_EOS_METHOD, COOLPROP_SOURCE),
        specific_heat_j_kg_k: Quantity::derived_sourced_static(4184.0509245230505, "J kg^-1 K^-1", 5.0e-1, WATER_EOS_METHOD, COOLPROP_SOURCE),
        thermal_conductivity_w_m_k: Quantity::derived_sourced_static(5.980123555234505e-1, "W m^-1 K^-1", 2.0e-3, WATER_EOS_METHOD, COOLPROP_SOURCE),
        emissivity: Quantity::assumed_static(0.96, "dimensionless", 0.96 * 0.05, "water-liquid-surface-emissivity-declared"),
        latent_fusion_j_kg: Quantity::unknown("J kg^-1"),
        latent_vaporisation_j_kg: Quantity::unknown("J kg^-1"),
    }
}

/// Granite bulk properties, sourced (P3.6, D54). The values are the ones the row
/// has always used; each lies inside the cited range, and the uncertainty is
/// half that range. Emissivity has no source and stays assumed.
const GRANITE_SOURCE: Source = Source {
    dataset: "matmake-granite-properties (citing Cardarelli 2018; CRC Handbook 97th ed.)",
    revision: "fetched-2027-01-01",
};

// D54/V14 pinned readings. A revision identifies the retrieved dataset, not a
// claim that a secondary aggregation is a primary measurement. Quantities that
// do not match the row's material class and dry state remain Assumed instead.
const SOIL_CONDUCTIVITY_REVIEW_SOURCE: Source = Source {
    dataset: "Canadian Geotechnical Journal — Effective thermal conductivity of granular soils",
    revision: "doi:10.1139/cgj-2023-0465; online 2024-10-23; section 2.3.1 dry-soil range 0.15-0.45; fetched-2027-01-02",
};
const SAND_DATASET_SOURCE: Source = Source {
    dataset: "Campanale et al. 2025 — Thermal properties of sands, Table 1 (43 dry samples)",
    revision: "doi:10.1038/s41598-025-93054-w; PMC11897330; fetched-2027-01-02; tools/sand-source.csv; rounded mean +/- sample SD",
};
const SAND_DENSITY_METHOD: &str =
    "Campanale et al. 2025 Table 1: rounded mean and sample SD of bulk density over 43 dry samples; across-type variability, not instrument uncertainty";
const SAND_CP_METHOD: &str =
    "Campanale et al. 2025 Table 1: per-sample cp=(rho*c)/rho from volumetric heat capacity and bulk density; rounded mean and sample SD over 43 dry samples";
const SAND_CONDUCTIVITY_METHOD: &str =
    "Campanale et al. 2025 Table 1: rounded mean and sample SD of thermal conductivity over 43 dry samples; across-type variability, not instrument uncertainty";
const COOLPROP_SOURCE: Source = Source {
    dataset: "CoolProp 8.2.0 — default Water EOS (PyPI wheel, x86_64)",
    revision: "8.2.0; read 2027-01-01; state points in method",
};
const ISA_SOURCE: Source = Source {
    dataset: "ISA-1976 standard atmosphere — sea-level ideal-gas density",
    revision: "1976; physics.rs isa-1976-sea-level-ideal-gas",
};

// V15 ice readings. The EOS pressure is MPa in the IAPWS interface; the
// state point is 273.15 K and 0.101325 MPa (one standard atmosphere), not
// 101.325 MPa. The density/cp bands are deliberately conservative model
// uncertainties around IAPWS Table 5's near-273 K, low-pressure entries.
const IAPWS_ICE_SOURCE: Source = Source {
    dataset: "IAPWS R10-06(2009) — Equation of State 2006 for H2O Ice Ih",
    revision: "2009; iapws 1.5.5; 273.15 K, 0.101325 MPa; read 2027-01-02",
};
const IAPWS_ICE_DENSITY_METHOD: &str =
    "IAPWS R10-06(2009) ice Ih EOS rho(T,p) at 273.15 K, 0.101325 MPa; conservative 0.1% model-uncertainty band";
const IAPWS_ICE_CP_METHOD: &str =
    "IAPWS R10-06(2009) ice Ih EOS cp(T,p) at 273.15 K, 0.101325 MPa; 2% combined-standard-uncertainty band";
const NIST_ICE_CONDUCTIVITY_SOURCE: Source = Source {
    dataset: "NIST Harvey ice Ih table; Wood 2016 citing Andersson & Inaba (5% k estimate)",
    revision: "NIST pub_id=926353, 0 C/101325 Pa; LPSC 2016 3084; DOI 10.1039/B500373C; fetched 2027-01-02",
};

const fn granite_physical() -> PhysicalMat {
    PhysicalMat {
        // Density 2640..2760 kg m^-3.
        density_kg_m3: Quantity::measured_static(2700.0, "kg m^-3", 60.0, GRANITE_SOURCE),
        // Specific heat 775..837 J kg^-1 K^-1.
        specific_heat_j_kg_k: Quantity::measured_static(790.0, "J kg^-1 K^-1", 31.0, GRANITE_SOURCE),
        // Thermal conductivity 1.2..4.2 W m^-1 K^-1.
        thermal_conductivity_w_m_k: Quantity::measured_static(2.5, "W m^-1 K^-1", 1.5, GRANITE_SOURCE),
        emissivity: Quantity::assumed_static(0.90, "dimensionless", 0.05, "granite-emissivity-game-approximation"),
        latent_fusion_j_kg: Quantity::unknown("J kg^-1"),
        latent_vaporisation_j_kg: Quantity::unknown("J kg^-1"),
    }
}

/// Bulk readings audited under D54. Each thermal/bulk quantity carries its own
/// measured, derived or assumed provenance; emissivity and latent heats retain
/// their explicit assumption/unknown contracts.
const fn sourced_bulk_physical(
    density: Quantity,
    specific_heat: Quantity,
    conductivity: Quantity,
    emissivity: f64,
    basis: &'static str,
) -> PhysicalMat {
    PhysicalMat {
        density_kg_m3: density,
        specific_heat_j_kg_k: specific_heat,
        thermal_conductivity_w_m_k: conductivity,
        emissivity: Quantity::assumed_static(emissivity, "dimensionless", 0.05, basis),
        latent_fusion_j_kg: Quantity::unknown("J kg^-1"),
        latent_vaporisation_j_kg: Quantity::unknown("J kg^-1"),
    }
}

const fn assumed_physical(
    density: f64,
    cp: f64,
    conductivity: f64,
    emissivity: f64,
    basis: &'static str,
) -> PhysicalMat {
    PhysicalMat {
        density_kg_m3: Quantity::assumed_static(
            density,
            "kg m^-3",
            density * 0.1,
            basis,
        ),
        specific_heat_j_kg_k: Quantity::assumed_static(
            cp,
            "J kg^-1 K^-1",
            cp * 0.1,
            basis,
        ),
        thermal_conductivity_w_m_k: Quantity::assumed_static(
            conductivity,
            "W m^-1 K^-1",
            conductivity * 0.1,
            basis,
        ),
        emissivity: Quantity::assumed_static(emissivity, "dimensionless", 0.05, basis),
        latent_fusion_j_kg: Quantity::unknown("J kg^-1"),
        latent_vaporisation_j_kg: Quantity::unknown("J kg^-1"),
    }
}

/// Pure hexagonal ice at the declared near-freezing reference state. Density
/// and cp are EOS derivations; conductivity is the NIST/Harvey table reading
/// with Wood 2016's cited 5% accuracy estimate. The shared water/ice fusion bill
/// remains Assumed in V15 so this provenance increment does not retune the
/// phase law. Emissivity remains a declared surface assumption.
const fn ice_physical() -> PhysicalMat {
    PhysicalMat {
        density_kg_m3: Quantity::derived_sourced_static(
            916.7218325273816,
            "kg m^-3",
            0.9167218325273816,
            IAPWS_ICE_DENSITY_METHOD,
            IAPWS_ICE_SOURCE,
        ),
        specific_heat_j_kg_k: Quantity::derived_sourced_static(
            2096.6953332244573,
            "J kg^-1 K^-1",
            41.93390666448915,
            IAPWS_ICE_CP_METHOD,
            IAPWS_ICE_SOURCE,
        ),
        thermal_conductivity_w_m_k: Quantity::measured_static(
            2.16,
            "W m^-1 K^-1",
            0.108,
            NIST_ICE_CONDUCTIVITY_SOURCE,
        ),
        emissivity: Quantity::assumed_static(
            0.97,
            "dimensionless",
            0.05,
            "ice-surface-emissivity-game-approximation",
        ),
        latent_fusion_j_kg: LATENT_WATER_FUSION,
        latent_vaporisation_j_kg: LATENT_UNKNOWN,
    }
}

/// Gases do not have a meaningful surface emissivity in this table. Keep that
/// quantity unknown instead of assigning a convenient zero.
const fn gas_physical(density: f64, cp: f64, conductivity: f64, basis: &'static str) -> PhysicalMat {
    PhysicalMat {
        density_kg_m3: Quantity::assumed_static(
            density,
            "kg m^-3",
            density * 0.1,
            basis,
        ),
        specific_heat_j_kg_k: Quantity::assumed_static(
            cp,
            "J kg^-1 K^-1",
            cp * 0.1,
            basis,
        ),
        thermal_conductivity_w_m_k: Quantity::assumed_static(
            conductivity,
            "W m^-1 K^-1",
            conductivity * 0.1,
            basis,
        ),
        emissivity: Quantity::unknown("dimensionless"),
        latent_fusion_j_kg: Quantity::unknown("J kg^-1"),
        latent_vaporisation_j_kg: Quantity::unknown("J kg^-1"),
    }
}

/// Dry air at the ISA sea-level reference. Density is derived by the atmosphere
/// model; the heat-capacity and conductivity values remain declared game
/// approximations, and emissivity is unknown rather than zero.
const fn air_physical() -> PhysicalMat {
    PhysicalMat {
        density_kg_m3: Quantity::derived_sourced_static(
            1.225_000_018,
            "kg m^-3",
            0.0,
            "isa-1976-sea-level-ideal-gas",
            ISA_SOURCE,
        ),
        specific_heat_j_kg_k: Quantity::assumed_static(
            1005.0,
            "J kg^-1 K^-1",
            100.0,
            "dry-air-sea-level-game-approximation",
        ),
        thermal_conductivity_w_m_k: Quantity::assumed_static(
            0.026,
            "W m^-1 K^-1",
            0.005,
            "dry-air-sea-level-game-approximation",
        ),
        emissivity: Quantity::unknown("dimensionless"),
        latent_fusion_j_kg: Quantity::unknown("J kg^-1"),
        latent_vaporisation_j_kg: Quantity::unknown("J kg^-1"),
    }
}

/// The declared latent heats, J/kg. Values cited are the standard tabulated
/// constants for the pure substance; the bulk rows carry them as declared
/// approximations (their sealed contexts are game-scale, so bulk-class σ bounds
/// them), not as personal measurements. Rows without a declared fusion or
/// vaporisation transition carry `Unknown` and cannot be given one by the sim.
///
/// The cited equation-of-state implementation for the water row (D39): every
/// value it supplies is *derived from a named, checkable method* at a declared
/// state point — never typed in as if it were a handbook reading.
const WATER_EOS_METHOD: &str =
    "CoolProp 8.2.0 (PyPI wheel, x86_64), default 'Water' EOS; read 2027-01-01 \
     at 293.15 K, 101 325 Pa (liquid) / saturation at 368.15 K (valley T_sat, D35)";
/// The steam row's own declared spawn point (400 K, 1 atm — D40): the row is
/// derived where it actually exists, vapour just past its valley condense pin,
/// not at some unrelated reference state.
const STEAM_EOS_METHOD: &str =
    "CoolProp 8.2.0 (PyPI wheel, x86_64), default 'Water' EOS, vapour at the row's \
     declared spawn point (400.0 K, 101 325 Pa); read 2027-01-01";
const LATENT_UNKNOWN: Quantity = Quantity::unknown("J kg^-1");
/// Retained Assumed and shared by water and ice deliberately. The handbook
/// band (332–334 kJ/kg) is quoted, not re-derived; V15 sources the ice bulk
/// properties without retuning this shared phase bill. A future phase-law
/// increment can promote both rows together with a pinned fusion source.
const LATENT_WATER_FUSION: Quantity =
    Quantity::assumed_static(3.34e5, "J kg^-1", 1.0e3, "shared-water-ice-fusion-enthalpy-standard-table-band-332-334-kJ/kg-quoted-not-rederived");
/// Derived at the valley's altitude-adjusted saturation temperature (368.15 K,
/// the T_sat the world's boil/condense laws ride, D35), not at the 373.15 K
/// sea-level reference — the row pays its latent bills where it actually boils.
/// The same method at 373.15 K reads 2.2564e6 J/kg (σ 5.0e3).
const LATENT_WATER_VAPOR: Quantity = Quantity::derived_sourced_static(
    2.2695248e6,
    "J kg^-1",
    5.0e3,
    "CoolProp 8.2.0 default 'Water' EOS, h(sat vapour) - h(sat liquid) at 368.15 K (valley T_sat, D35); 2.2564e6 J/kg at 373.15 K",
    COOLPROP_SOURCE,
);
const LATENT_BASALT_FUSION: Quantity =
    Quantity::assumed_static(4.2e5, "J kg^-1", 1.0e5, "molten-basalt-fusion-enthalpy-game-approximation");
const LATENT_SILICA_FUSION: Quantity =
    Quantity::assumed_static(1.5e5, "J kg^-1", 5.0e4, "silica-fusion-enthalpy-game-approximation");

/// The built-in rows. Every `World` starts with a copy of this table in
/// `World::mats` (V1); declared rows append to that copy, never to this static.
pub static BUILTIN_MATS: [Mat; BLOCK_COUNT] = [
    // air
    m(false, false, false, false, KIND_SOLID, 0, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(air_physical()),
    // stone — melts to lava at 1500 K
    m(true, true, false, false, KIND_SOLID, 0, 0, 90, 60, 128, 1500, LAVA, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(granite_physical().with_latent(LATENT_BASALT_FUSION, LATENT_UNKNOWN)),
    // dirt
    m(true, true, false, false, KIND_SOLID, 0, 0, 40, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(sourced_bulk_physical(
            // The density and cp remain the original declared calibrations:
            // the candidate density table is moisture-dependent and ORNL calls
            // its typical 850 J kg^-1 K^-1 an assumed value, not a measurement.
            Quantity::assumed_static(1600.0, "kg m^-3", 160.0, "dry-soil-bulk-game-approximation"),
            Quantity::assumed_static(800.0, "J kg^-1 K^-1", 80.0, "dry-soil-bulk-game-approximation"),
            // The CGJ review directly gives dry-soil effective conductivity
            // 0.15..0.45 W m^-1 K^-1 over the stated porosity range.
            Quantity::measured_static(0.30, "W m^-1 K^-1", 0.15, SOIL_CONDUCTIVITY_REVIEW_SOURCE),
            0.90,
            "dry-soil-emissivity-game-approximation",
        )),
    // grass
    m(true, true, false, false, KIND_SOLID, 0, 0, 45, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1500.0, 800.0, 0.30, 0.90, "dry-turf-bulk-game-approximation")),
    // sand — falls; held in great heat (1100 K, lava-class heat) it melts to glass
    m(true, true, false, false, KIND_SOLID, 0, 0, 35, 30, 96, 1100, GLASS, 0, 0, 0, 0, 0, 0, 0, 0, true, false)
        .with_physical(sourced_bulk_physical(
            // Campanale et al. (2025), Table 1: 43 dry sand types, measured at
            // room temperature. All three rows are derived across-type summaries
            // (rounded mean +/- sample SD) of tools/sand-source.csv, not instrument
            // uncertainties. cp is derived per sample as volumetric heat capacity
            // / bulk density before summarising.
            Quantity::derived_sourced_static(1468.0, "kg m^-3", 175.0, SAND_DENSITY_METHOD, SAND_DATASET_SOURCE),
            Quantity::derived_sourced_static(796.0, "J kg^-1 K^-1", 65.0, SAND_CP_METHOD, SAND_DATASET_SOURCE),
            Quantity::derived_sourced_static(0.245, "W m^-1 K^-1", 0.043, SAND_CONDUCTIVITY_METHOD, SAND_DATASET_SOURCE),
            0.90,
            "dry-quartz-emissivity-game-approximation",
        ).with_latent(LATENT_SILICA_FUSION, LATENT_UNKNOWN)),
    // water — boils 373 K to steam, freezes 270 K to ice; spreads 6, every tick
    m(false, false, true, true, KIND_LIQUID, 0, 0, 0, 80, 255, 0, 0, 373, STEAM, 270, ICE, 0, 0, 1, 6, false, false)
        .with_physical(water_physical().with_latent(LATENT_WATER_FUSION, LATENT_WATER_VAPOR)),
    // log — burns; a mature trunk slowly returns its biomass to ash and soil.
    m(true, true, false, false, KIND_SOLID, 90, 0, 60, 40, 80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_organic(90, ASH, 12, 38, 12)
        .with_physical(assumed_physical(500.0, 1700.0, 0.15, 0.90, "pine-bulk-game-approximation-species-moisture-fibre-not-matched")),
    // leaves — burn and decay faster than wood, returning a smaller fertility share.
    m(true, false, false, false, KIND_SOLID, 45, 0, 15, 20, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_organic(45, ASH, 2, 0, 0)
        .with_physical(assumed_physical(400.0, 1500.0, 0.10, 0.90, "canopy-bulk-game-approximation-generic-leaf-state-not-matched")),
    // coal ore
    m(true, true, false, false, KIND_SOLID, 0, 0, 110, 50, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1400.0, 1000.0, 0.20, 0.85, "coal-ore-bulk-game-approximation")),
    // iron ore
    m(true, true, false, false, KIND_SOLID, 0, 0, 130, 70, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(3500.0, 600.0, 5.0, 0.85, "iron-ore-bulk-game-approximation")),
    // gold ore
    m(true, true, false, false, KIND_SOLID, 0, 0, 140, 90, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(4000.0, 500.0, 10.0, 0.85, "gold-ore-bulk-game-approximation")),
    // planks — burn
    m(true, true, false, false, KIND_SOLID, 70, 0, 55, 35, 80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(550.0, 1700.0, 0.15, 0.90, "pine-planks-game-approximation-species-moisture-fibre-not-matched")),
    // cobble — melts to lava at 1500 K
    m(true, true, false, false, KIND_SOLID, 0, 0, 100, 55, 128, 1500, LAVA, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        // Basalt is only a declared class approximation, not a cobble
        // measurement; keep the original calibration and provenance honest.
        .with_physical(assumed_physical(2800.0, 800.0, 2.0, 0.90, "basalt-bulk-game-approximation").with_latent(LATENT_BASALT_FUSION, LATENT_UNKNOWN)),
    // brick
    m(true, true, false, false, KIND_SOLID, 0, 0, 110, 55, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1800.0, 840.0, 0.70, 0.90, "fired-clay-game-approximation")),
    // glass — never melts (melt 0: the row, not a special case)
    m(true, false, true, false, KIND_SOLID, 0, 0, 20, 10, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        // Schott's broad silicate/optical-glass ranges and MakeItFrom's
        // soda-lime ranges are not one measurement of this row. Retain the
        // declared game calibration instead of inventing a precise sigma.
        .with_physical(assumed_physical(2500.0, 840.0, 1.0, 0.84, "soda-lime-glass-game-approximation")),
    // ice — melts 274 K to water
    m(true, false, true, false, KIND_SOLID, 0, 0, 30, 60, 128, 274, WATER, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(ice_physical()),
    // lava — a heat source at 1300 K; sets to stone at 1150 K; flows every 3rd tick, falls only
    m(false, false, true, true, KIND_LIQUID, 0, 15, 0, 70, 160, 0, 0, 0, 0, 1150, STONE, 1300, 1300, 3, 0, false, false)
        .with_physical(assumed_physical(2600.0, 1000.0, 1.5, 0.90, "molten-basalt-game-approximation").with_latent(LATENT_BASALT_FUSION, LATENT_UNKNOWN)),
    // fire — a heat source at 900 K (a flame heats nothing hotter than itself)
    m(false, false, true, false, KIND_FIRE, 0, 12, 0, 20, 16, 0, 0, 0, 0, 0, 0, 900, 900, 0, 0, false, false)
        .with_physical(gas_physical(0.5, 1000.0, 0.05, "flame-gas-game-approximation")),
    // steam — spawns at 400 K (above the condense point, so it lives a while); condenses 368 K
    m(false, false, true, false, KIND_GAS, 0, 0, 0, 0, 32, 0, 0, 0, 0, 368, WATER, 0, 400, 0, 0, false, false)
        .with_physical(steam_physical().with_latent(LATENT_UNKNOWN, LATENT_WATER_VAPOR)),
    // gravel — falls
    m(true, true, false, false, KIND_SOLID, 0, 0, 50, 45, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, true, false)
        // All three bulk values stay at the original calibration. The
        // Definecivil density page is internally inconsistent, the E3S cp
        // dataset is consolidated Cretaceous rock rather than loose gravel,
        // and the Sensors table's rendered columns are incomplete.
        .with_physical(assumed_physical(1700.0, 800.0, 0.30, 0.90, "dry-gravel-bulk-game-approximation")),
    // bedrock
    m(true, true, false, false, KIND_SOLID, 0, 0, 255, 10, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(2800.0, 800.0, 2.5, 0.90, "bedrock-stone-game-approximation")),
    // tall grass — grows, burns
    m(false, false, false, false, KIND_SOLID, 30, 0, 5, 10, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, true)
        .with_physical(assumed_physical(400.0, 1500.0, 0.10, 0.90, "plant-canopy-game-approximation")),
    // seed — grows and falls when a mature canopy disperses it.
    m(false, false, false, false, KIND_SOLID, 20, 0, 5, 10, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, true)
        .with_dispersal_gravity()
        .with_physical(assumed_physical(400.0, 1500.0, 0.10, 0.90, "plant-canopy-game-approximation")),
    // plant stage 1
    m(false, false, false, false, KIND_SOLID, 40, 0, 5, 10, 48, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, true)
        .with_physical(assumed_physical(400.0, 1500.0, 0.10, 0.90, "plant-canopy-game-approximation")),
    // plant stage 2
    m(false, false, false, false, KIND_SOLID, 50, 0, 5, 10, 48, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, true)
        .with_physical(assumed_physical(400.0, 1500.0, 0.10, 0.90, "plant-canopy-game-approximation")),
    // ash — falls
    m(true, true, false, false, KIND_SOLID, 0, 0, 20, 20, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, true, false)
        .with_physical(assumed_physical(800.0, 800.0, 0.10, 0.90, "burnt-soil-game-approximation")),
    // snow — melts 274 K to water
    m(true, true, false, false, KIND_SOLID, 0, 0, 25, 25, 96, 274, WATER, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(250.0, 2100.0, 0.25, 0.97, "settled-snow-game-approximation-density-texture-not-matched").with_latent(LATENT_WATER_FUSION, LATENT_UNKNOWN)),
    // signal — an information carrier; `data` is the pulse level (15 at a
    // source, one less per cell). A declared control primitive, not matter.
    m(true, false, false, false, KIND_SIGNAL, 0, 0, 4, 10, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(700.0, 900.0, 0.5, 0.70, "game-control-primitive-pulse-approximation")),
    // lamp — an information → light transducer; `data` 0/1 selects quiet/lit.
    m(true, false, true, false, KIND_LAMP, 0, 0, 5, 30, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(520.0, 1000.0, 0.8, 0.75, "game-control-primitive-lamp-approximation")),
    // gate — an information threshold; `data` 1 when two pulses meet it.
    m(true, false, false, false, KIND_GATE, 0, 0, 7, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1200.0, 1000.0, 0.5, 0.65, "game-control-primitive-gate-approximation")),
    // latch — a one-bit memory; a rising edge flips it, it holds until the
    // next edge. `data` bit 0 is the remembered state, bit 1 the previous
    // input-high reading (edge memory, not exposed to the game).
    m(true, false, false, false, KIND_LATCH, 0, 0, 7, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1200.0, 1000.0, 0.5, 0.65, "game-control-primitive-latch-approximation")),
    // counter — an information frequency divider; `data` bits 0-1 count
    // rising edges; the high bit drives the output (lit at count 2 and 3);
    // bit 3 is the previous input-high reading (edge memory, not exposed).
    m(true, false, false, false, KIND_COUNTER, 0, 0, 7, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1200.0, 1000.0, 0.5, 0.65, "game-control-primitive-counter-approximation")),
    // inverter — lit while no pulse reaches it; `data` bit 0 is its output.
    m(true, false, false, false, KIND_NOT, 0, 0, 7, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1200.0, 1000.0, 0.5, 0.65, "game-control-primitive-inverter-approximation")),
    // display — a readout; its brightness is the value of the counter or
    // register beside it (0 dark, 1..=15 at 4..=18).
    m(true, false, false, false, KIND_DISPLAY, 0, 0, 7, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1200.0, 1000.0, 0.5, 0.65, "game-control-primitive-display-approximation")),
    // register — a four-bit counter; its top bit is its output.
    m(true, false, false, false, KIND_REGISTER, 0, 0, 7, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1200.0, 1000.0, 0.5, 0.65, "game-control-primitive-register-approximation")),
    // select — control chooses A (low) or B (high); `data` bit 0 is the result.
    m(true, false, false, false, KIND_SELECT, 0, 0, 7, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false)
        .with_physical(assumed_physical(1200.0, 1000.0, 0.5, 0.65, "game-control-primitive-select-approximation")),
];

/// A fresh world's material table: the built-in rows, owned by the world.
/// Declared rows append to this copy (V2+); the static table never changes.
pub fn builtin_mats() -> Vec<Mat> {
    BUILTIN_MATS.to_vec()
}

/// Look up a row in a world's material table. An out-of-range id is refused by
/// `World::set_block` before it can be stored; reading AIR is always safe.
#[inline]
pub fn mat(mats: &[Mat], id: u16) -> &Mat {
    mats.get(id as usize).unwrap_or(&BUILTIN_MATS[AIR as usize])
}

/// A row's light-emission reading for one cell. Information rows are not
/// material firelight: their `data` byte is the pulse level (0 = quiet, nonzero
/// = lit); anything else uses the row's declared static emissive level.
#[inline]
pub fn row_glow(mats: &[Mat], id: u16, data: u8) -> u8 {
    let m = mat(mats, id);
    match m.kind {
        KIND_SIGNAL => u8::from(data != 0) * 4,
        KIND_GATE => u8::from(data != 0) * 7,
        KIND_LAMP => u8::from(data != 0) * 13,
        KIND_LATCH => u8::from(data & 1 != 0) * 7,
        KIND_COUNTER => u8::from(data & 2 != 0) * 7,
        KIND_NOT => u8::from(data & 1 != 0) * 7,
        // Display coding: 0 is dark; value v (1..=15) lights at 3 + v.
        KIND_DISPLAY => match data & 15 {
            0 => 0,
            v => 3 + v,
        },
        KIND_REGISTER => u8::from(data & 8 != 0) * 13,
        KIND_SELECT | KIND_PROGRAM => u8::from(data & 1 != 0) * 7,
        _ => m.emissive,
    }
}

/// Should the face between `self` and `neighbour` be drawn?
#[inline]
pub fn draw_face(mats: &[Mat], self_id: u16, neighbor_id: u16) -> bool {
    if neighbor_id == self_id {
        return false;
    }
    !mat(mats, neighbor_id).opaque
}

/// Matter that nature shapes or grows. The mesher rounds it into landforms and
/// trunks; everything else (planks, brick, cobble, glass) keeps its cut edges.
#[inline]
pub fn is_natural(id: u16) -> bool {
    matches!(id, STONE | DIRT | GRASS | SAND | COAL | IRON | GOLD | GRAVEL | BEDROCK | ASH | SNOW | LOG)
}

/// Does light pass through this block (with the standard 1-per-step decay)?
#[inline]
pub fn light_transmits(mats: &[Mat], id: u16) -> bool {
    !mat(mats, id).opaque
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{thermal_diffusivity, Prov};

    #[test]
    fn every_row_has_explicit_si_provenance() {
        for (id, row) in BUILTIN_MATS.iter().enumerate() {
            let quantities = [
                row.physical.density_kg_m3,
                row.physical.specific_heat_j_kg_k,
                row.physical.thermal_conductivity_w_m_k,
                row.physical.emissivity,
                row.physical.latent_fusion_j_kg,
                row.physical.latent_vaporisation_j_kg,
            ];
            assert!(row.physical.density_kg_m3.value() > 0.0, "row {id} density range");
            assert!(row.physical.specific_heat_j_kg_k.value() > 0.0, "row {id} cp range");
            assert!(row.physical.thermal_conductivity_w_m_k.value() >= 0.0, "row {id} k range");
            let emissivity = row.physical.emissivity;
            assert!(
                matches!(emissivity.prov(), Prov::Unknown)
                    || (emissivity.value() >= 0.0 && emissivity.value() <= 1.0),
                "row {id} emissivity range"
            );
            for quantity in quantities {
                assert!(!quantity.unit().is_empty(), "row {id} has no unit");
                if matches!(quantity.prov(), Prov::Unknown) {
                    assert!(quantity.value().is_nan(), "row {id} unknown is not NaN");
                    assert!(quantity.sigma().is_infinite());
                } else {
                    assert!(quantity.value().is_finite(), "row {id} has a non-finite value");
                    assert!(quantity.sigma().is_finite(), "row {id} has invalid sigma");
                }
            }
            // A missing row must not silently become a zero-valued material.
            assert!(!matches!(row.physical.density_kg_m3.prov(), Prov::Unknown), "row {id} density");
            assert!(!matches!(row.physical.specific_heat_j_kg_k.prov(), Prov::Unknown), "row {id} cp");
            assert!(!matches!(row.physical.thermal_conductivity_w_m_k.prov(), Prov::Unknown), "row {id} k");
        }
    }

    #[test]
    fn the_water_row_carries_the_cited_eos_derivation() {
        // D39: the water row's density, specific heat and thermal conductivity
        // are derived from the cited EOS at the declared state point — never
        // typed in from memory — and the latent vapour enthalpy is derived at
        // the valley's T_sat. The fusion enthalpy stays Assumed by honesty:
        // the cited method has no solid phase, so no number is invented.
        let w = &BUILTIN_MATS[WATER as usize].physical;
        assert_eq!(w.density_kg_m3.value(), 998.2071504679437);
        assert_eq!(w.specific_heat_j_kg_k.value(), 4184.0509245230505);
        assert_eq!(w.thermal_conductivity_w_m_k.value(), 5.980123555234505e-1);
        for q in [&w.density_kg_m3, &w.specific_heat_j_kg_k, &w.thermal_conductivity_w_m_k] {
            assert!(
                matches!(q.prov(), Prov::Derived { .. }),
                "water row quantity must carry the cited EOS derivation"
            );
        }
        assert!(matches!(w.emissivity.prov(), Prov::Assumed { .. }));
        assert!(matches!(w.latent_vaporisation_j_kg.prov(), Prov::Derived { .. }));
        assert!(matches!(w.latent_fusion_j_kg.prov(), Prov::Assumed { .. }));
    }

    #[test]
    fn the_steam_row_is_derived_at_its_spawn_point_and_ice_uses_pinned_readings() {
        // D40: steam's density/cp/k are derived from the cited EOS where the
        // row actually lives (400 K / 1 atm). V15: ice density/cp come from
        // IAPWS R10-06 at 273.15 K / 0.101325 MPa; conductivity is the NIST
        // ice-Ih table reading with its declared 5% accuracy band.
        let steam = &BUILTIN_MATS[STEAM as usize].physical;
        assert_eq!(steam.density_kg_m3.value(), 0.5549439034904987);
        assert_eq!(steam.specific_heat_j_kg_k.value(), 2009.2902478486992);
        assert_eq!(steam.thermal_conductivity_w_m_k.value(), 2.683028972628991e-2);
        for q in [&steam.density_kg_m3, &steam.specific_heat_j_kg_k, &steam.thermal_conductivity_w_m_k] {
            assert!(matches!(q.prov(), Prov::Derived { .. }), "steam must carry the cited derivation");
        }
        assert!(matches!(steam.emissivity.prov(), Prov::Unknown));
        let ice = &BUILTIN_MATS[ICE as usize].physical;
        assert_eq!(ice.density_kg_m3.value(), 916.7218325273816);
        assert_eq!(ice.density_kg_m3.sigma(), 0.9167218325273816);
        assert_eq!(ice.specific_heat_j_kg_k.value(), 2096.6953332244573);
        assert_eq!(ice.specific_heat_j_kg_k.sigma(), 41.93390666448915);
        assert_eq!(ice.thermal_conductivity_w_m_k.value(), 2.16);
        assert_eq!(ice.thermal_conductivity_w_m_k.sigma(), 0.108);
        for q in [&ice.density_kg_m3, &ice.specific_heat_j_kg_k] {
            assert!(matches!(q.prov(), Prov::Derived { .. }), "ice EOS quantity must be Derived");
            assert!(q.source().is_some_and(|s| s.dataset.contains("IAPWS") && !s.revision.is_empty()));
        }
        assert!(matches!(ice.thermal_conductivity_w_m_k.prov(), Prov::Measured { .. }));
        assert!(ice.thermal_conductivity_w_m_k.source().is_some_and(|s| s.dataset.contains("NIST")));
        assert!(matches!(ice.emissivity.prov(), Prov::Assumed { .. }));
        assert!(matches!(ice.latent_fusion_j_kg.prov(), Prov::Assumed { .. }));
        assert!(matches!(ice.latent_vaporisation_j_kg.prov(), Prov::Unknown));
    }

    #[test]
    fn every_declared_transition_declares_its_latent_heat() {
        for (id, row) in BUILTIN_MATS.iter().enumerate() {
            if row.melt > 0 && row.melt_to != 0 {
                let q = row.physical.latent_fusion_j_kg;
                assert!(!matches!(q.prov(), Prov::Unknown), "row {id} melt without latent fusion");
                assert!(q.value() > 0.0, "row {id} latent fusion range");
            }
            if row.freeze > 0 && row.freeze_to != 0 {
                let q = if row.kind == KIND_GAS {
                    row.physical.latent_vaporisation_j_kg
                } else {
                    row.physical.latent_fusion_j_kg
                };
                assert!(!matches!(q.prov(), Prov::Unknown), "row {id} freeze without latent heat");
                assert!(q.value() > 0.0, "row {id} freeze latent range");
            }
            if row.boil > 0 && row.boil_to != 0 {
                let q = row.physical.latent_vaporisation_j_kg;
                assert!(!matches!(q.prov(), Prov::Unknown), "row {id} boil without latent vaporisation");
                assert!(q.value() > 0.0, "row {id} latent vaporisation range");
            }
        }
    }

    #[test]
    fn water_ice_and_steam_carry_the_standard_latent_values() {
        let w = &BUILTIN_MATS[WATER as usize].physical;
        assert_eq!(w.latent_fusion_j_kg.value(), 3.34e5);
        assert_eq!(w.latent_vaporisation_j_kg.value(), 2.2695248e6);
        assert_eq!(BUILTIN_MATS[ICE as usize].physical.latent_fusion_j_kg.value(), 3.34e5);
        assert_eq!(BUILTIN_MATS[STEAM as usize].physical.latent_vaporisation_j_kg.value(), 2.2695248e6);
        // Rows without transitions carry Unknown latents, not invented numbers.
        assert!(matches!(BUILTIN_MATS[GLASS as usize].physical.latent_fusion_j_kg.prov(), Prov::Unknown));
        assert!(matches!(BUILTIN_MATS[STONE as usize].physical.latent_vaporisation_j_kg.prov(), Prov::Unknown));
    }

    #[test]
    fn knowledge_rows_carry_pinned_sources() {
        // D39/D54/V14: every material Measured or Derived claim carries a
        // non-empty dataset and revision. Assumed and Unknown remain honest
        // alternatives; they are never silently promoted by this guard.
        let water = &BUILTIN_MATS[WATER as usize].physical;
        assert!(matches!(water.density_kg_m3.prov(), Prov::Derived { .. }));
        assert!(matches!(water.specific_heat_j_kg_k.prov(), Prov::Derived { .. }));
        assert!(matches!(water.thermal_conductivity_w_m_k.prov(), Prov::Derived { .. }));
        for (id, row) in BUILTIN_MATS.iter().enumerate() {
            let quantities = [
                row.physical.density_kg_m3,
                row.physical.specific_heat_j_kg_k,
                row.physical.thermal_conductivity_w_m_k,
                row.physical.emissivity,
                row.physical.latent_fusion_j_kg,
                row.physical.latent_vaporisation_j_kg,
            ];
            for q in quantities {
                if matches!(q.prov(), Prov::Measured { .. } | Prov::Derived { .. }) {
                    assert!(q.source().is_some_and(|s| !s.dataset.is_empty() && !s.revision.is_empty()),
                        "row {id} knowledge claim has no pinned source");
                }
            }
        }
        let stone = BUILTIN_MATS[STONE as usize].physical;
        for q in [stone.density_kg_m3, stone.specific_heat_j_kg_k, stone.thermal_conductivity_w_m_k] {
            assert!(matches!(q.prov(), Prov::Measured { .. }));
            assert!(q.source().is_some_and(|s| !s.dataset.is_empty() && !s.revision.is_empty()));
        }
        let dirt = BUILTIN_MATS[DIRT as usize].physical;
        assert!(matches!(dirt.density_kg_m3.prov(), Prov::Assumed { .. }));
        assert!(matches!(dirt.specific_heat_j_kg_k.prov(), Prov::Assumed { .. }));
        assert!(matches!(dirt.thermal_conductivity_w_m_k.prov(), Prov::Measured { .. }));
        assert!(dirt.thermal_conductivity_w_m_k.source().is_some());
        let sand = BUILTIN_MATS[SAND as usize].physical;
        assert!(matches!(sand.density_kg_m3.prov(), Prov::Derived { .. }));
        assert!(matches!(sand.specific_heat_j_kg_k.prov(), Prov::Derived { .. }));
        assert!(matches!(sand.thermal_conductivity_w_m_k.prov(), Prov::Derived { .. }));
        for q in [sand.density_kg_m3, sand.specific_heat_j_kg_k, sand.thermal_conductivity_w_m_k] {
            assert!(q.source().is_some_and(|s| !s.dataset.is_empty() && !s.revision.is_empty()));
        }
        let gravel = BUILTIN_MATS[GRAVEL as usize].physical;
        assert!(matches!(gravel.density_kg_m3.prov(), Prov::Assumed { .. }));
        assert!(matches!(gravel.specific_heat_j_kg_k.prov(), Prov::Assumed { .. }));
        assert!(matches!(gravel.thermal_conductivity_w_m_k.prov(), Prov::Assumed { .. }));
        assert_eq!(gravel.thermal_conductivity_w_m_k.value(), 0.30);
        assert_eq!(gravel.thermal_conductivity_w_m_k.sigma(), 0.03);
        for physical in [stone, dirt, sand, gravel] {
            assert!(matches!(physical.emissivity.prov(), Prov::Assumed { .. }));
        }
        // Do not promote a different material's table to cobble or glass:
        // these remain explicitly declared game calibrations (V14 audit).
        for id in [COBBLE, GLASS] {
            let physical = BUILTIN_MATS[id as usize].physical;
            for q in [physical.density_kg_m3, physical.specific_heat_j_kg_k, physical.thermal_conductivity_w_m_k, physical.emissivity] {
                assert!(matches!(q.prov(), Prov::Assumed { .. }), "V14 row {id} must stay Assumed");
            }
        }
        assert!(matches!(BUILTIN_MATS[AIR as usize].physical.emissivity.prov(), Prov::Unknown));
        assert!(matches!(BUILTIN_MATS[FIRE as usize].physical.emissivity.prov(), Prov::Unknown));
        assert!(matches!(BUILTIN_MATS[STEAM as usize].physical.emissivity.prov(), Prov::Unknown));
    }

    #[test]
    fn v14_dry_state_readings_match_their_declared_uncertainty_basis() {
        let dirt = BUILTIN_MATS[DIRT as usize].physical;
        assert_eq!(dirt.density_kg_m3.value(), 1600.0);
        assert_eq!(dirt.density_kg_m3.sigma(), 160.0);
        assert!(matches!(dirt.density_kg_m3.prov(), Prov::Assumed { .. }));
        assert_eq!(dirt.specific_heat_j_kg_k.value(), 800.0);
        assert_eq!(dirt.specific_heat_j_kg_k.sigma(), 80.0);
        assert!(matches!(dirt.specific_heat_j_kg_k.prov(), Prov::Assumed { .. }));
        assert_eq!(dirt.thermal_conductivity_w_m_k.value(), 0.30);
        assert_eq!(dirt.thermal_conductivity_w_m_k.sigma(), 0.15);

        let sand = BUILTIN_MATS[SAND as usize].physical;
        assert_eq!(sand.density_kg_m3.value(), 1468.0);
        assert_eq!(sand.density_kg_m3.sigma(), 175.0);
        assert_eq!(sand.specific_heat_j_kg_k.value(), 796.0);
        assert_eq!(sand.specific_heat_j_kg_k.sigma(), 65.0);
        assert!(matches!(sand.specific_heat_j_kg_k.prov(), Prov::Derived { .. }));
        assert_eq!(sand.thermal_conductivity_w_m_k.value(), 0.245);
        assert_eq!(sand.thermal_conductivity_w_m_k.sigma(), 0.043);

        let gravel = BUILTIN_MATS[GRAVEL as usize].physical;
        assert_eq!(gravel.density_kg_m3.value(), 1700.0);
        assert_eq!(gravel.density_kg_m3.sigma(), 170.0);
        assert!(matches!(gravel.density_kg_m3.prov(), Prov::Assumed { .. }));
        assert_eq!(gravel.specific_heat_j_kg_k.value(), 800.0);
        assert_eq!(gravel.specific_heat_j_kg_k.sigma(), 80.0);
        assert!(matches!(gravel.specific_heat_j_kg_k.prov(), Prov::Assumed { .. }));
        assert_eq!(gravel.thermal_conductivity_w_m_k.value(), 0.30);
        assert_eq!(gravel.thermal_conductivity_w_m_k.sigma(), 0.03);
    }

    #[test]
    fn v15_ambiguous_organics_and_air_remain_explicit_assumptions() {
        // V15 does not manufacture a generic species-, moisture-, fibre-,
        // leaf-state, or snow-texture measurement from candidate tables.
        let air = &BUILTIN_MATS[AIR as usize].physical;
        assert!(matches!(air.density_kg_m3.prov(), Prov::Derived { .. }));
        assert!(matches!(air.specific_heat_j_kg_k.prov(), Prov::Assumed { .. }));
        assert!(matches!(air.thermal_conductivity_w_m_k.prov(), Prov::Assumed { .. }));
        assert!(matches!(air.emissivity.prov(), Prov::Unknown));
        for (id, density, cp, conductivity) in [
            (LOG, 500.0, 1700.0, 0.15),
            (LEAVES, 400.0, 1500.0, 0.10),
            (PLANKS, 550.0, 1700.0, 0.15),
            (SNOW, 250.0, 2100.0, 0.25),
        ] {
            let physical = &BUILTIN_MATS[id as usize].physical;
            assert_eq!(physical.density_kg_m3.value(), density, "row {id} density");
            assert_eq!(physical.specific_heat_j_kg_k.value(), cp, "row {id} cp");
            assert_eq!(physical.thermal_conductivity_w_m_k.value(), conductivity, "row {id} k");
            for q in [
                physical.density_kg_m3,
                physical.specific_heat_j_kg_k,
                physical.thermal_conductivity_w_m_k,
            ] {
                assert!(matches!(q.prov(), Prov::Assumed { .. }), "row {id} must remain Assumed");
                assert!(q.source().is_none(), "row {id} assumed value must not claim a source");
            }
        }
        // The shared fusion value is intentionally not changed by the ice
        // bulk-property provenance increment.
        assert_eq!(BUILTIN_MATS[WATER as usize].physical.latent_fusion_j_kg.value(), 3.34e5);
        assert_eq!(BUILTIN_MATS[ICE as usize].physical.latent_fusion_j_kg.value(), 3.34e5);
    }

    #[test]
    fn legacy_heat_calibration_is_unchanged() {
        assert_eq!(BUILTIN_MATS[WATER as usize].conductivity, 80);
        assert_eq!(BUILTIN_MATS[WATER as usize].heat_capacity, 255);
        assert_eq!(BUILTIN_MATS[STONE as usize].conductivity, 60);
        assert_eq!(BUILTIN_MATS[STONE as usize].heat_capacity, 128);
    }

    #[test]
    fn conductivity_ordering_is_physical_for_the_declared_bulk_values() {
        let k = |id| BUILTIN_MATS[id as usize].physical.thermal_conductivity_w_m_k.value();
        assert!(k(IRON) > k(STONE));
        assert!(k(STONE) > k(LOG));
        assert!(k(LOG) > k(AIR));
        let water_alpha = thermal_diffusivity(
            BUILTIN_MATS[WATER as usize].physical.thermal_conductivity_w_m_k.value(),
            BUILTIN_MATS[WATER as usize].physical.density_kg_m3.value(),
            BUILTIN_MATS[WATER as usize].physical.specific_heat_j_kg_k.value(),
        );
        assert!(water_alpha > 0.0 && water_alpha.is_finite());
    }

    #[test]
    fn face_mask_records_round_trip_and_malformed_values_fail_closed() {
        for input in 0..=FACE_ALL {
            for output in 0..=FACE_ALL {
                assert_eq!(unpack_face_masks(pack_face_masks(input, output)), (input, output));
            }
        }
        for malformed in [0x4000, 0x8000, 0xc000, 0x0041, 0x2080] {
            assert_eq!(unpack_face_masks(malformed), (0, 0), "malformed mask {malformed:#06x}");
        }
    }

    #[test]
    fn select_layouts_round_trip_and_malformed_layouts_fail_closed() {
        let faces = [[0, -1, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0]];
        let packed = pack_select_faces(faces).expect("four distinct axis faces");
        assert_eq!(select_faces(packed), Some(faces));
        assert_eq!(select_info_masks(packed), Some((face_bit(faces[0]).unwrap() | face_bit(faces[1]).unwrap() | face_bit(faces[2]).unwrap(), face_bit(faces[3]).unwrap())));
        assert_eq!(select_faces(0), default_select_faces(FACINGS[2]));
        assert!(pack_select_faces([[0, 0, 0], [1, 0, 0], [-1, 0, 0], [0, 1, 0]]).is_none());
        assert!(pack_select_faces([faces[0], faces[0], faces[2], faces[3]]).is_none());
        for malformed in [1, 0x4000, 0x8000, 0xc000, SELECT_AUX_TAG, SELECT_AUX_TAG | (1 << 12)] {
            assert_eq!(select_faces(malformed), None, "malformed layout {malformed:#06x}");
        }
    }

    #[test]
    fn information_rows_are_data_transducers_not_static_glow() {
        for id in [SIGNAL, LAMP, GATE, LATCH, COUNTER, NOT, REGISTER, SELECT] {
            let row = &BUILTIN_MATS[id as usize];
            assert_eq!(row.emissive, 0);
            assert_eq!(row_glow(&BUILTIN_MATS, id, 0), 0);
        }
        assert!(row_glow(&BUILTIN_MATS, SIGNAL, 1) > 0);
        assert!(row_glow(&BUILTIN_MATS, GATE, 1) > 0);
        assert!(row_glow(&BUILTIN_MATS, LAMP, 1) > 0);
        assert!(row_glow(&BUILTIN_MATS, LATCH, 1) > 0);
        assert!(row_glow(&BUILTIN_MATS, COUNTER, 2) > 0);
        assert!(row_glow(&BUILTIN_MATS, NOT, 1) > 0);
        assert_eq!(row_glow(&BUILTIN_MATS, NOT, 0), 0, "a dark inverter does not glow");
        assert!(row_glow(&BUILTIN_MATS, SELECT, 1) > 0);
        assert_eq!(row_glow(&BUILTIN_MATS, SELECT, 0), 0);
        assert!(BUILTIN_MATS[SELECT as usize].kind == KIND_SELECT);
        assert!(BUILTIN_MATS[NOT as usize].kind == KIND_NOT);
        assert!(BUILTIN_MATS[SIGNAL as usize].kind == KIND_SIGNAL);
        assert!(BUILTIN_MATS[LAMP as usize].kind == KIND_LAMP);
        assert!(BUILTIN_MATS[GATE as usize].kind == KIND_GATE);
        assert!(BUILTIN_MATS[LATCH as usize].kind == KIND_LATCH);
        assert!(BUILTIN_MATS[COUNTER as usize].kind == KIND_COUNTER);
        // The latch remembers in bit 0 only; glow follows the remembered bit.
        assert_eq!(row_glow(&BUILTIN_MATS, LATCH, 0b010), 0, "edge memory alone does not glow");
        assert!(row_glow(&BUILTIN_MATS, LATCH, 0b001) > 0, "the remembered bit glows");
        // The counter's edge memory (bit 3) never glows; its high count bit does.
        assert_eq!(row_glow(&BUILTIN_MATS, COUNTER, 0b1000), 0, "edge memory alone does not glow");
        assert_eq!(row_glow(&BUILTIN_MATS, COUNTER, 0b0001), 0, "a lone count bit does not glow");
        assert!(row_glow(&BUILTIN_MATS, COUNTER, 0b0010) > 0, "the high count bit (the divider's output) glows");
    }
}
