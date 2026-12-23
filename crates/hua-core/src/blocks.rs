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

#[derive(Clone, Copy)]
pub struct Mat {
    pub name: &'static str,
    /// Blocks movement.
    pub solid: bool,
    /// Blocks light completely and culls neighbouring faces.
    pub opaque: bool,
    /// Rendered in the transparent pass (alpha blend).
    pub blend: bool,
    /// Flows.
    pub liquid: bool,
    /// 0..255 fuel value.
    pub flammable: u8,
    /// 0..15 emitted light.
    pub emissive: u8,
    /// 0 = instant, 255 = unbreakable.
    pub hardness: u8,
    /// 0..255 thermal conductivity.
    pub conductivity: u8,
    /// Melting point in K; 0 = never.
    pub melt: i16,
    /// Boiling point in K; 0 = never.
    pub boil: i16,
    /// Falls under gravity.
    pub gravity: bool,
    /// Can grow (plants).
    pub plant: bool,
}

const fn m(
    name: &'static str,
    solid: bool,
    opaque: bool,
    blend: bool,
    liquid: bool,
    flammable: u8,
    emissive: u8,
    hardness: u8,
    conductivity: u8,
    melt: i16,
    boil: i16,
    gravity: bool,
    plant: bool,
) -> Mat {
    Mat {
        name,
        solid,
        opaque,
        blend,
        liquid,
        flammable,
        emissive,
        hardness,
        conductivity,
        melt,
        boil,
        gravity,
        plant,
    }
}

pub static MATS: [Mat; BLOCK_COUNT] = [
    m("air", false, false, false, false, 0, 0, 0, 0, 0, 0, false, false),
    m("stone", true, true, false, false, 0, 0, 90, 60, 1500, 0, false, false),
    m("dirt", true, true, false, false, 0, 0, 40, 40, 0, 0, false, false),
    m("grass", true, true, false, false, 0, 0, 45, 40, 0, 0, false, false),
    m("sand", true, true, false, false, 0, 0, 35, 30, 0, 0, true, false),
    m("water", false, false, true, true, 0, 0, 0, 80, 0, 373, false, false),
    m("log", true, true, false, false, 90, 0, 60, 40, 0, 0, false, false),
    m("leaves", true, false, false, false, 45, 0, 15, 20, 0, 0, false, false),
    m("coal_ore", true, true, false, false, 0, 0, 110, 50, 0, 0, false, false),
    m("iron_ore", true, true, false, false, 0, 0, 130, 70, 0, 0, false, false),
    m("gold_ore", true, true, false, false, 0, 0, 140, 90, 0, 0, false, false),
    m("planks", true, true, false, false, 70, 0, 55, 35, 0, 0, false, false),
    m("cobble", true, true, false, false, 0, 0, 100, 55, 1500, 0, false, false),
    m("brick", true, true, false, false, 0, 0, 110, 55, 0, 0, false, false),
    m("glass", true, false, true, false, 0, 0, 20, 10, 0, 0, false, false),
    m("ice", true, false, true, false, 0, 0, 30, 60, 273, 0, false, false),
    m("lava", false, false, true, true, 0, 15, 0, 70, 0, 0, false, false),
    m("fire", false, false, true, false, 0, 12, 0, 20, 0, 0, false, false),
    m("steam", false, false, true, false, 0, 0, 0, 20, 0, 0, false, false),
    m("gravel", true, true, false, false, 0, 0, 50, 45, 0, 0, true, false),
    m("bedrock", true, true, false, false, 0, 0, 255, 10, 0, 0, false, false),
    m("tallgrass", false, false, false, false, 30, 0, 5, 10, 0, 0, false, true),
    m("seed", false, false, false, false, 20, 0, 5, 10, 0, 0, false, true),
    m("plant1", false, false, false, false, 40, 0, 5, 10, 0, 0, false, true),
    m("plant2", false, false, false, false, 50, 0, 5, 10, 0, 0, false, true),
    m("ash", true, true, false, false, 0, 0, 20, 20, 0, 0, true, false),
    m("snow", true, true, false, false, 0, 0, 25, 25, 273, 0, false, false),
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
