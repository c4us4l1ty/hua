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
pub const SEA: i32 = 34;
pub const AMBIENT_K: i16 = 293;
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
    pub data: Vec<u8>,
    /// One bit per cell: matter set down by hand, which keeps a true edge.
    pub shaped: [u64; CHUNK_VOL / 64],
}

impl Chunk {
    pub fn new() -> Self {
        Chunk {
            blocks: vec![0; CHUNK_VOL],
            light: vec![0; CHUNK_VOL],
            glow: vec![0; CHUNK_VOL],
            temp: vec![AMBIENT_K; CHUNK_VOL],
            data: vec![0; CHUNK_VOL],
            shaped: [0; CHUNK_VOL / 64],
        }
    }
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
    pub tick: u64,
    pub chunks: Vec<Option<Chunk>>,
    pub dirty: Vec<bool>,
    pub modified: Vec<bool>,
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
    /// Cells whose temperature is above ambient.
    pub hot: std::collections::BTreeSet<(i32, i32, i32)>,
    /// Transformations witnessed near the player, waiting for the client.
    pub events: Vec<Event>,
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
    pub fn new(seed: u64) -> Self {
        let n = (WCX * WCZ * WCY) as usize;
        let mut w = World {
            seed,
            tick: 0,
            chunks: (0..n).map(|_| None).collect(),
            dirty: vec![false; n],
            modified: vec![false; n],
            moved: vec![0; n],
            px: 0,
            pz: 0,
            spawn: (0, 40, 0),
            arrival: (0, 0),
            knoll: 0.0,
            shade: Vec::new(),
            queued: std::collections::BTreeSet::new(),
            hot: std::collections::BTreeSet::new(),
            events: Vec::new(),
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
            .filter_map(|(y, c)| {
                let s = slot_of(cx, y as i32, cz)?;
                if self.chunks[s].is_some() {
                    return None;
                }
                self.chunks[s] = Some(c);
                Some(y)
            })
            .collect();
        for &y in fresh.iter().rev() {
            self.compute_light_chunk(cx, y as i32, cz);
        }
        self.shade_column(cx, cz);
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
        let old = {
            let chunk = match self.chunks[s].as_mut() {
                Some(c) => c,
                None => return AIR,
            };
            let old = chunk.blocks[idx];
            chunk.blocks[idx] = id;
            // Whatever a law moves or remakes takes nature's shape again.
            chunk.shaped[idx / 64] &= !(1 << (idx % 64));
            // Temperature initialisation for the new block.
            chunk.temp[idx] = block_default_temp(id);
            old
        };
        self.modified[s] = true;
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
        if MATS[old as usize].opaque != MATS[id as usize].opaque {
            for below in 0..cy {
                self.mark_dirty(cx, below, cz);
            }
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

    fn moisture(&self, x: i32, z: i32) -> f32 {
        fbm2(self.seed ^ 0x3333, x as f32 * 0.027, z as f32 * 0.027, 3, 2.0, 0.5)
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

    /// The tree rooted at this column, if any: one candidate per 4×4 cell.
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
        let (cx, cz) = (x.div_euclid(4), z.div_euclid(4));
        let roll = hash3(self.seed ^ 0x9999, cx, 0, cz);
        if x != cx * 4 + (roll % 3) as i32 || z != cz * 4 + (roll >> 8) as i32 % 3 {
            return None;
        }
        // A clearing at the arrival, open towards the valley.
        let (dx, dz) = (x - ax, z - az);
        let wedge = if dx < 0 { 5 - dz / 2 } else { 9 - dz };
        if dx * dx + dz * dz < 110 || (dz < 0 && dz > -52 && dx.abs() < wedge) {
            return None;
        }
        let density = smooth(0.34, 0.50, self.moisture(x, z)) * 0.92 + 0.06;
        if ((roll >> 16) & 0xffff) as f32 / 65535.0 > density {
            return None;
        }
        let h = self.height_at(x, z);
        if h <= SEA + 1 {
            return None;
        }
        let steep = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .any(|&(dx, dz)| h - self.height_at(x + dx, z + dz) >= 4);
        if steep {
            return None;
        }
        let broad = self.broadleaf(x, z);
        let vary = (roll >> 40) as i32 & 0xff;
        let height = if broad { 4 + vary % 3 } else { 6 + vary % 6 };
        Some(Tree { ground: h, height, broad })
    }

    /// Stamp every tree whose crown can reach this chunk, each exactly once.
    fn grow_trees(&self, chunk: &mut Chunk, cx: i32, cy: i32, cz: i32, roots: &[(i32, i32, Tree)]) {
        let base = (cx * CHUNK, cy * CHUNK, cz * CHUNK);
        for &(x, z, t) in roots {
            if t.ground + t.height + 4 < base.1 || t.ground >= base.1 + CHUNK {
                continue;
            }
            if t.broad {
                self.stamp_broadleaf(chunk, base, x, t.ground, z, t.height);
            } else {
                self.stamp_spruce(chunk, base, x, t.ground, z, t.height);
            }
        }
    }

    /// Tiers of boughs that narrow to a spire, around a trunk that stops well
    /// inside the crown so it never pokes out of the top.
    fn stamp_spruce(&self, chunk: &mut Chunk, base: (i32, i32, i32), x: i32, g: i32, z: i32, th: i32) {
        for i in 1..=th - 4 {
            put(chunk, base, x, g + i, z, LOG);
        }
        if th >= 15 {
            // a flared foot for the great one
            for (dx, dz) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                for i in -1..=1 {
                    put(chunk, base, x + dx, g + i, z + dz, LOG);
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
                    let ragged = (hash01(self.seed ^ 0x99b0, x + dx, g + i, z + dz) - 0.5) * spread;
                    let gap = t < 0.8 && hash01(self.seed ^ 0x99b1, x + dx, g + i, z + dz) < open;
                    if (dx, dz) != (0, 0) && !gap && ((dx * dx + dz * dz) as f32).sqrt() <= r + ragged {
                        put(chunk, base, x + dx, g + i, z + dz, LEAVES);
                    }
                }
            }
        }
        for i in (th - 3).max(1)..=th + 2 {
            put(chunk, base, x, g + i, z, LEAVES);
        }
    }

    /// A short trunk inside a round, ragged crown.
    fn stamp_broadleaf(&self, chunk: &mut Chunk, base: (i32, i32, i32), x: i32, g: i32, z: i32, th: i32) {
        for i in 1..=th {
            put(chunk, base, x, g + i, z, LOG);
        }
        for dy in -1i32..=2 {
            for dz in -3i32..=3 {
                for dx in -3i32..=3 {
                    let v = dy as f32 - 0.5;
                    let d = (dx * dx + dz * dz) as f32 / 7.3 + v * v / 2.6;
                    let y = g + th + dy;
                    if d <= 1.0 && hash01(self.seed ^ 0x99c0, x + dx, y, z + dz) < 0.82 {
                        put(chunk, base, x + dx, y, z + dz, LEAVES);
                    }
                }
            }
        }
    }

    fn generate_column(&self, cx: i32, cz: i32) -> Vec<Chunk> {
        let base_x = cx * CHUNK;
        let base_z = cz * CHUNK;
        // Surface heights with a one-cell apron, for cliff detection.
        let mut heights = [[0i32; 18]; 18];
        for (j, row) in heights.iter_mut().enumerate() {
            for (i, h) in row.iter_mut().enumerate() {
                *h = self.height_at(base_x + i as i32 - 1, base_z + j as i32 - 1);
            }
        }
        let mut roots = Vec::new();
        for z in base_z - 4..base_z + CHUNK + 4 {
            for x in base_x - 4..base_x + CHUNK + 4 {
                if let Some(t) = self.tree_at(x, z) {
                    roots.push((x, z, t));
                }
            }
        }
        (0..WCY)
            .map(|cy| {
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
                            c.blocks[lidx(lx, ly, lz)] = self.column_block(x, y, z, h, low);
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
                                c.temp[i] = block_default_temp(LAVA);
                            }
                        }
                    }
                }
                c
            })
            .collect()
    }

    // ------------------------------------------------------------ lighting
    pub fn compute_light_all(&mut self) {
        // Relight only resident chunks. Generating the whole world here would cost
        // seconds at startup/load; chunks light themselves when they generate.
        for cy in 0..WCY {
            for cz in -HALF_Z..HALF_Z {
                for cx in -HALF_X..HALF_X {
                    if slot_of(cx, cy, cz).map_or(false, |s| self.chunks[s].is_some()) {
                        self.compute_light_chunk(cx, cy, cz);
                    }
                }
            }
        }
    }

    /// Recompute the light for one chunk. Expensive; call only for dirty chunks.
    pub fn compute_light_chunk(&mut self, cx: i32, cy: i32, cz: i32) {
        let s = match slot_of(cx, cy, cz) {
            Some(s) => s,
            None => return,
        };
        if self.chunks[s].is_none() {
            return;
        }
        let base_y = cy * CHUNK;

        // Highest opaque block per column. Scan resident chunks directly with
        // local indexing instead of a world-space get_block per cell (the old
        // scan cost dominated chunk generation on slow CPUs). Absent chunks
        // read as air, exactly as get_block reports them, and an opaque top
        // below this chunk only means "sky everywhere here" — the MIN case.
        let mut top = [[i32::MIN; 16]; 16];
        for lz in 0..16usize {
            for lx in 0..16usize {
                let mut t = i32::MIN;
                'above: for cy2 in (cy + 1..WCY).rev() {
                    if let Some(s2) = slot_of(cx, cy2, cz) {
                        if let Some(c2) = &self.chunks[s2] {
                            for ly in (0..16usize).rev() {
                                if MATS[c2.blocks[lidx(lx, ly, lz)] as usize].opaque {
                                    t = cy2 * CHUNK + ly as i32;
                                    break 'above;
                                }
                            }
                        }
                    }
                }
                if t == i32::MIN {
                    if let Some(c0) = &self.chunks[s] {
                        for ly in (0..16usize).rev() {
                            if MATS[c0.blocks[lidx(lx, ly, lz)] as usize].opaque {
                                t = base_y + ly as i32;
                                break;
                            }
                        }
                    }
                }
                top[lx][lz] = t;
            }
        }

        // Sky light: full above the highest opaque block, zero at or below it.
        {
            let c = self.chunks[s].as_mut().unwrap();
            for ly in 0..16usize {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let y = base_y + ly as i32;
                        let sky = if y > top[lx][lz] { 15 } else { 0 };
                        c.light[lidx(lx, ly, lz)] = if sky > 0 { sky } else { 0 };
                    }
                }
            }
        }

        // Glow from fire and lava: bounded relaxation inside this chunk only. Light entering
        // from a neighbouring chunk arrives through the bleed passes below.
        // Keeping the search local is what bounds the work — a neighbour's
        // ungenerated light reads 0, so a world-space flood would re-seed itself
        // forever. Cells only re-expand on an improvement, so the queue is capped
        // at 15 entries per cell.
        let src = self.chunks[s].as_ref().unwrap();
        let mut best = vec![0u8; CHUNK_VOL];
        let mut q: Vec<(u8, u8, u8, u8)> = Vec::with_capacity(64);
        for ly in 0..CHUNK as usize {
            for lz in 0..CHUNK as usize {
                for lx in 0..CHUNK as usize {
                    let id = src.blocks[lidx(lx, ly, lz)];
                    let e = MATS[id as usize].emissive;
                    if e > 0 {
                        best[lidx(lx, ly, lz)] = e;
                        q.push((lx as u8, ly as u8, lz as u8, e));
                    }
                }
            }
        }
        let blocks = src.blocks.clone();
        let mut head = 0;
        while head < q.len() {
            let (lx, ly, lz, l) = q[head];
            head += 1;
            if l <= 1 {
                continue;
            }
            for (dx, dy, dz) in NEIGHBORS_LOCAL {
                let nx = lx as i32 + dx;
                let ny = ly as i32 + dy;
                let nz = lz as i32 + dz;
                if nx < 0 || nx > 15 || ny < 0 || ny > 15 || nz < 0 || nz > 15 {
                    continue;
                }
                let ni = lidx(nx as usize, ny as usize, nz as usize);
                if !light_transmits(blocks[ni]) {
                    continue;
                }
                let nl = l - 1;
                if nl > best[ni] {
                    best[ni] = nl;
                    q.push((nx as u8, ny as u8, nz as u8, nl));
                }
            }
        }
        self.chunks[s].as_mut().unwrap().glow = best;

        // A couple of horizontal bleed passes soften cave mouths and overhangs.
        for _ in 0..2 {
            let snapshot: Vec<u8> = self.chunks[s].as_ref().unwrap().light.clone();
            let c = self.chunks[s].as_mut().unwrap();
            for ly in 0..16usize {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let i = lidx(lx, ly, lz);
                        let id = c.blocks[i];
                        if MATS[id as usize].opaque {
                            continue;
                        }
                        let mut best = c.light[i];
                        for (dx, dy, dz) in [
                            (1i32, 0i32, 0i32),
                            (-1, 0, 0),
                            (0, 1, 0),
                            (0, -1, 0),
                            (0, 0, 1),
                            (0, 0, -1),
                        ] {
                            let nx = lx as i32 + dx;
                            let ny = ly as i32 + dy;
                            let nz = lz as i32 + dz;
                            if nx < 0 || nx > 15 || ny < 0 || ny > 15 || nz < 0 || nz > 15 {
                                continue;
                            }
                            let j = lidx(nx as usize, ny as usize, nz as usize);
                            let v = snapshot[j].saturating_sub(1);
                            if v > best {
                                best = v;
                            }
                        }
                        c.light[i] = best;
                    }
                }
            }
        }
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
pub fn block_default_temp(id: u16) -> i16 {
    match id {
        LAVA => 1300,
        FIRE => 900,
        _ => AMBIENT_K,
    }
}
