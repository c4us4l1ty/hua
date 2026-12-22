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

// ---------------------------------------------------------------- atlas tiles
// The atlas is a 16x16 grid of 16x16 px tiles (256x256 px), generated at boot.
pub const T_GRASS_TOP: u8 = 0;
pub const T_GRASS_SIDE: u8 = 1;
pub const T_DIRT: u8 = 2;
pub const T_STONE: u8 = 3;
pub const T_SAND: u8 = 4;
pub const T_WATER: u8 = 5;
pub const T_LOG_SIDE: u8 = 6;
pub const T_LOG_TOP: u8 = 8;
pub const T_LEAVES: u8 = 9;
pub const T_COAL: u8 = 10;
pub const T_IRON: u8 = 11;
pub const T_GOLD: u8 = 12;
pub const T_PLANKS: u8 = 13;
pub const T_COBBLE: u8 = 14;
pub const T_BRICK: u8 = 15;
pub const T_GLASS: u8 = 16;
pub const T_ICE: u8 = 17;
pub const T_LAVA: u8 = 18;
pub const T_FIRE: u8 = 19;
pub const T_GRAVEL: u8 = 20;
pub const T_BEDROCK: u8 = 21;
pub const T_TALLGRASS: u8 = 22;
pub const T_SEED: u8 = 23;
pub const T_PLANT1: u8 = 24;
pub const T_PLANT2: u8 = 25;
pub const T_ASH: u8 = 26;
pub const T_SNOW: u8 = 27;

#[derive(Clone, Copy)]
pub struct Mat {
    pub name: &'static str,
    pub tile_top: u8,
    pub tile_side: u8,
    pub tile_bottom: u8,
    /// Base albedo, used by the renderer to generate the atlas tile.
    pub color: [u8; 3],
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
    tile_top: u8,
    tile_side: u8,
    tile_bottom: u8,
    color: [u8; 3],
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
        tile_top,
        tile_side,
        tile_bottom,
        color,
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
    m("air", 0, 0, 0, [0, 0, 0], false, false, false, false, 0, 0, 0, 0, 0, 0, false, false),
    m("stone", T_STONE, T_STONE, T_STONE, [106, 116, 128], true, true, false, false, 0, 0, 90, 60, 1500, 0, false, false),
    m("dirt", T_DIRT, T_DIRT, T_DIRT, [107, 90, 67], true, true, false, false, 0, 0, 40, 40, 0, 0, false, false),
    m("grass", T_GRASS_TOP, T_GRASS_SIDE, T_DIRT, [63, 90, 46], true, true, false, false, 0, 0, 45, 40, 0, 0, false, false),
    m("sand", T_SAND, T_SAND, T_SAND, [184, 168, 136], true, true, false, false, 0, 0, 35, 30, 0, 0, true, false),
    m("water", T_WATER, T_WATER, T_WATER, [47, 95, 122], false, false, true, true, 0, 0, 0, 80, 0, 373, false, false),
    m("log", T_LOG_TOP, T_LOG_SIDE, T_LOG_TOP, [90, 70, 50], true, true, false, false, 90, 0, 60, 40, 0, 0, false, false),
    m("leaves", T_LEAVES, T_LEAVES, T_LEAVES, [36, 64, 31], true, false, false, false, 45, 0, 15, 20, 0, 0, false, false),
    m("coal_ore", T_COAL, T_COAL, T_COAL, [60, 62, 66], true, true, false, false, 0, 0, 110, 50, 0, 0, false, false),
    m("iron_ore", T_IRON, T_IRON, T_IRON, [150, 128, 116], true, true, false, false, 0, 0, 130, 70, 0, 0, false, false),
    m("gold_ore", T_GOLD, T_GOLD, T_GOLD, [196, 168, 84], true, true, false, false, 0, 0, 140, 90, 0, 0, false, false),
    m("planks", T_PLANKS, T_PLANKS, T_PLANKS, [138, 111, 77], true, true, false, false, 70, 0, 55, 35, 0, 0, false, false),
    m("cobble", T_COBBLE, T_COBBLE, T_COBBLE, [93, 100, 109], true, true, false, false, 0, 0, 100, 55, 1500, 0, false, false),
    m("brick", T_BRICK, T_BRICK, T_BRICK, [122, 74, 58], true, true, false, false, 0, 0, 110, 55, 0, 0, false, false),
    m("glass", T_GLASS, T_GLASS, T_GLASS, [174, 191, 205], true, false, true, false, 0, 0, 20, 10, 0, 0, false, false),
    m("ice", T_ICE, T_ICE, T_ICE, [168, 200, 216], true, false, true, false, 0, 0, 30, 60, 273, 0, false, false),
    m("lava", T_LAVA, T_LAVA, T_LAVA, [200, 106, 42], false, false, true, true, 0, 15, 0, 70, 0, 0, false, false),
    m("fire", T_FIRE, T_FIRE, T_FIRE, [224, 160, 48], false, false, true, false, 0, 12, 0, 20, 0, 0, false, false),
    m("steam", T_WATER, T_WATER, T_WATER, [200, 210, 220], false, false, true, false, 0, 0, 0, 20, 0, 0, false, false),
    m("gravel", T_GRAVEL, T_GRAVEL, T_GRAVEL, [122, 122, 114], true, true, false, false, 0, 0, 50, 45, 0, 0, true, false),
    m("bedrock", T_BEDROCK, T_BEDROCK, T_BEDROCK, [42, 45, 51], true, true, false, false, 0, 0, 255, 10, 0, 0, false, false),
    m("tallgrass", T_TALLGRASS, T_TALLGRASS, T_TALLGRASS, [74, 99, 48], false, false, false, false, 30, 0, 5, 10, 0, 0, false, true),
    m("seed", T_SEED, T_SEED, T_SEED, [106, 138, 58], false, false, false, false, 20, 0, 5, 10, 0, 0, false, true),
    m("plant1", T_PLANT1, T_PLANT1, T_PLANT1, [63, 106, 42], false, false, false, false, 40, 0, 5, 10, 0, 0, false, true),
    m("plant2", T_PLANT2, T_PLANT2, T_PLANT2, [47, 90, 32], false, false, false, false, 50, 0, 5, 10, 0, 0, false, true),
    m("ash", T_ASH, T_ASH, T_ASH, [58, 58, 58], true, true, false, false, 0, 0, 20, 20, 0, 0, true, false),
    m("snow", T_SNOW, T_SNOW, T_SNOW, [223, 230, 234], true, true, false, false, 0, 0, 25, 25, 273, 0, false, false),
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

/// Does light pass through this block (with the standard 1-per-step decay)?
#[inline]
pub fn light_transmits(id: u16) -> bool {
    !MATS[id as usize].opaque
}
