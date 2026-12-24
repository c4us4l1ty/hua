// Block ids and the material table — the authored budget of the universe.
//
// A block type is one row, never a module. Every behaviour (burning, flowing, falling,
// melting, glowing) is a *property* read from this table, so a new block is a new row.

/// Number of block ids. Ids are `0..BLOCK_COUNT`.
pub const BLOCK_COUNT: usize = 27;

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
pub const PLANT1: u16 = 23;
pub const PLANT2: u16 = 24;
pub const ASH: u16 = 25;
pub const SNOW: u16 = 26;

/// Simulation dispatch class (`Mat::kind`): which processor a cell runs.
/// The laws dispatch on this row data, never on the block id (DECISIONS D19).
pub const KIND_SOLID: u8 = 0;
pub const KIND_LIQUID: u8 = 1;
pub const KIND_GAS: u8 = 2;
pub const KIND_FIRE: u8 = 3;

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
    }
}

pub static MATS: [Mat; BLOCK_COUNT] = [
    // air
    m(false, false, false, false, KIND_SOLID, 0, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // stone — melts to lava at 1500 K
    m(true, true, false, false, KIND_SOLID, 0, 0, 90, 60, 128, 1500, LAVA, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // dirt
    m(true, true, false, false, KIND_SOLID, 0, 0, 40, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // grass
    m(true, true, false, false, KIND_SOLID, 0, 0, 45, 40, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // sand — falls; held in great heat (1100 K, lava-class heat) it melts to glass
    m(true, true, false, false, KIND_SOLID, 0, 0, 35, 30, 96, 1100, GLASS, 0, 0, 0, 0, 0, 0, 0, 0, true, false),
    // water — boils 373 K to steam, freezes 270 K to ice; spreads 6, every tick
    m(false, false, true, true, KIND_LIQUID, 0, 0, 0, 80, 255, 0, 0, 373, STEAM, 270, ICE, 0, 0, 1, 6, false, false),
    // log — burns
    m(true, true, false, false, KIND_SOLID, 90, 0, 60, 40, 80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // leaves — burns
    m(true, false, false, false, KIND_SOLID, 45, 0, 15, 20, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // coal ore
    m(true, true, false, false, KIND_SOLID, 0, 0, 110, 50, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // iron ore
    m(true, true, false, false, KIND_SOLID, 0, 0, 130, 70, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // gold ore
    m(true, true, false, false, KIND_SOLID, 0, 0, 140, 90, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // planks — burn
    m(true, true, false, false, KIND_SOLID, 70, 0, 55, 35, 80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // cobble — melts to lava at 1500 K
    m(true, true, false, false, KIND_SOLID, 0, 0, 100, 55, 128, 1500, LAVA, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // brick
    m(true, true, false, false, KIND_SOLID, 0, 0, 110, 55, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // glass — never melts (melt 0: the row, not a special case)
    m(true, false, true, false, KIND_SOLID, 0, 0, 20, 10, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // ice — melts 274 K to water
    m(true, false, true, false, KIND_SOLID, 0, 0, 30, 60, 128, 274, WATER, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // lava — a heat source at 1300 K; sets to stone at 1150 K; flows every 3rd tick, falls only
    m(false, false, true, true, KIND_LIQUID, 0, 15, 0, 70, 160, 0, 0, 0, 0, 1150, STONE, 1300, 1300, 3, 0, false, false),
    // fire — a heat source at 900 K (a flame heats nothing hotter than itself)
    m(false, false, true, false, KIND_FIRE, 0, 12, 0, 20, 16, 0, 0, 0, 0, 0, 0, 900, 900, 0, 0, false, false),
    // steam — spawns at 400 K (above the condense point, so it lives a while); condenses 368 K
    m(false, false, true, false, KIND_GAS, 0, 0, 0, 0, 32, 0, 0, 0, 0, 368, WATER, 0, 400, 0, 0, false, false),
    // gravel — falls
    m(true, true, false, false, KIND_SOLID, 0, 0, 50, 45, 96, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, true, false),
    // bedrock
    m(true, true, false, false, KIND_SOLID, 0, 0, 255, 10, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
    // tall grass — grows, burns
    m(false, false, false, false, KIND_SOLID, 30, 0, 5, 10, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, true),
    // seed — grows
    m(false, false, false, false, KIND_SOLID, 20, 0, 5, 10, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, true),
    // plant stage 1
    m(false, false, false, false, KIND_SOLID, 40, 0, 5, 10, 48, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, true),
    // plant stage 2
    m(false, false, false, false, KIND_SOLID, 50, 0, 5, 10, 48, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false, true),
    // ash — falls
    m(true, true, false, false, KIND_SOLID, 0, 0, 20, 20, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, true, false),
    // snow — melts 274 K to water
    m(true, true, false, false, KIND_SOLID, 0, 0, 25, 25, 96, 274, WATER, 0, 0, 0, 0, 0, 0, 0, 0, false, false),
];

#[inline]
pub fn mat(id: u16) -> &'static Mat {
    &MATS[id as usize]
}

/// Should the face between `self` and `neighbour` be drawn?
#[inline]
pub fn draw_face(self_id: u16, neighbor_id: u16) -> bool {
    if neighbor_id == self_id {
        return false;
    }
    !MATS[neighbor_id as usize].opaque
}

/// Matter that nature shapes or grows. The mesher rounds it into landforms and
/// trunks; everything else (planks, brick, cobble, glass) keeps its cut edges.
#[inline]
pub fn is_natural(id: u16) -> bool {
    matches!(id, STONE | DIRT | GRASS | SAND | COAL | IRON | GOLD | GRAVEL | BEDROCK | ASH | SNOW | LOG)
}

/// Does light pass through this block (with the standard 1-per-step decay)?
#[inline]
pub fn light_transmits(id: u16) -> bool {
    !MATS[id as usize].opaque
}
