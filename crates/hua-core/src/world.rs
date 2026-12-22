// World state: a bounded voxel grid, deterministic worldgen, and lighting.
//
// The world is a fixed-size grid of chunk slots. Chunks are generated lazily from
// (seed, chunk coord) and cached; nothing about generation depends on visit order.

use crate::blocks::*;
use crate::noise::*;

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
    pub light: Vec<u8>,
    pub temp: Vec<i16>,
    pub data: Vec<u8>,
}

impl Chunk {
    pub fn new() -> Self {
        Chunk {
            blocks: vec![0; CHUNK_VOL],
            light: vec![0; CHUNK_VOL],
            temp: vec![AMBIENT_K; CHUNK_VOL],
            data: vec![0; CHUNK_VOL],
        }
    }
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
    /// Cells that may change next tick (event-driven, not a full-grid tick).
    pub queued: std::collections::BTreeSet<(i32, i32, i32)>,
    /// Cells whose temperature is above ambient.
    pub hot: std::collections::BTreeSet<(i32, i32, i32)>,
}

#[inline]
fn slot_of(cx: i32, cy: i32, cz: i32) -> Option<usize> {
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
            queued: std::collections::BTreeSet::new(),
            hot: std::collections::BTreeSet::new(),
        };
        // Generate the spawn area and find a spawn point.
        for cy in 0..WCY {
            for cz in -1..=1 {
                for cx in -1..=1 {
                    w.ensure_chunk(cx, cy, cz);
                }
            }
        }
        let h = w.height_at(0, 0);
        w.spawn = (0, h + 1, 0);
        w.compute_light_all();
        w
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

    /// Generate a chunk if it is not resident, and light it. Safe to call repeatedly.
    pub fn ensure_chunk(&mut self, cx: i32, cy: i32, cz: i32) {
        if let Some(s) = slot_of(cx, cy, cz) {
            if self.chunks[s].is_none() {
                let c = self.generate_chunk(cx, cy, cz);
                self.chunks[s] = Some(c);
                // A fresh chunk must mesh lit or it renders black. Neighbours that
                // arrive later do not re-light this one — acceptable at slice scale.
                self.compute_light_chunk(cx, cy, cz);
            }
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
        if y < 0 || y >= WORLD_H {
            return 0;
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let lx = x.rem_euclid(CHUNK) as usize;
        let ly = y.rem_euclid(CHUNK) as usize;
        let lz = z.rem_euclid(CHUNK) as usize;
        match self.chunk(cx, cy, cz) {
            Some(c) => c.light[lidx(lx, ly, lz)],
            None => 0,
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
            // Temperature initialisation for the new block.
            chunk.temp[idx] = block_default_temp(id);
            old
        };
        self.dirty[s] = true;
        self.modified[s] = true;
        // Neighbour chunks need a remesh if we touched a boundary face.
        if lx == 0 {
            self.mark_dirty(cx - 1, cy, cz);
        }
        if lx == CHUNK - 1 {
            self.mark_dirty(cx + 1, cy, cz);
        }
        if ly == 0 {
            self.mark_dirty(cx, cy - 1, cz);
        }
        if ly == CHUNK - 1 {
            self.mark_dirty(cx, cy + 1, cz);
        }
        if lz == 0 {
            self.mark_dirty(cx, cy, cz - 1);
        }
        if lz == CHUNK - 1 {
            self.mark_dirty(cx, cy, cz + 1);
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
    pub fn height_at(&self, x: i32, z: i32) -> i32 {
        let s = 0.045;
        let base = fbm2(self.seed ^ 0x1111, x as f32 * s, z as f32 * s, 4, 2.0, 0.5);
        let hill = fbm2(self.seed ^ 0x2222, x as f32 * 0.012, z as f32 * 0.012, 3, 2.0, 0.5);
        let h = 18.0 + base * 30.0 + hill * 20.0;
        h.round() as i32
    }

    fn moisture(&self, x: i32, z: i32) -> f32 {
        fbm2(self.seed ^ 0x3333, x as f32 * 0.011, z as f32 * 0.011, 3, 2.0, 0.5)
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

    fn column_block(&self, x: i32, y: i32, z: i32) -> u16 {
        let h = self.height_at(x, z);
        if y == 0 {
            return BEDROCK;
        }
        if y > h {
            return if y <= SEA { WATER } else { AIR };
        }
        // Caves carve below the surface but never through the top or the bedrock.
        if y > 1 && y < h - 1 && self.cave(x, y, z) > 0.64 {
            return AIR;
        }
        if y == h {
            if h <= SEA + 1 {
                return SAND;
            }
            if h > 74 {
                return SNOW;
            }
            return GRASS;
        }
        if y > h - 4 {
            return if h <= SEA + 2 { SAND } else { DIRT };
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

    fn tree_at(&self, x: i32, z: i32) -> Option<(i32, i32)> {
        let h = self.height_at(x, z);
        if h <= SEA + 1 || h > 72 {
            return None;
        }
        if self.moisture(x, z) < 0.45 {
            return None;
        }
        let r = hash01(self.seed ^ 0x9999, x, 0, z);
        if r > 0.02 {
            return None;
        }
        let th = 4 + (hash01(self.seed ^ 0x999a, x, 0, z) * 3.0) as i32;
        Some((h, th))
    }

    fn grow_trees(&self, chunk: &mut Chunk, cx: i32, cy: i32, cz: i32) {
        let base_x = cx * CHUNK;
        let base_y = cy * CHUNK;
        let base_z = cz * CHUNK;
        for lz in 0..16i32 {
            for lx in 0..16i32 {
                for dz in -2..=2i32 {
                    for dx in -2..=2i32 {
                        let ox = base_x + lx + dx;
                        let oz = base_z + lz + dz;
                        if let Some((ground, th)) = self.tree_at(ox, oz) {
                            self.stamp_tree(chunk, ox, ground, th, oz, base_x, base_y, base_z);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stamp_tree(
        &self,
        chunk: &mut Chunk,
        ox: i32,
        ground: i32,
        th: i32,
        oz: i32,
        base_x: i32,
        base_y: i32,
        base_z: i32,
    ) {
        // Trunk.
        for i in 1..=th {
            let y = ground + i;
            self.put_if_inside(chunk, ox, y, oz, LOG, base_x, base_y, base_z);
        }
        // Leaf blob.
        let top = ground + th;
        for dy in -2..=1i32 {
            let r: i32 = if dy >= 0 { 1 } else { 2 };
            for ddx in -r..=r {
                for ddz in -r..=r {
                    if ddx == 0 && ddz == 0 && dy < 0 {
                        continue;
                    }
                    if ddx.abs() == r && ddz.abs() == r && r == 2 {
                        continue; // trim corners
                    }
                    let y = top + dy;
                    let id = self.get_block(ox + ddx, y, oz + ddz);
                    if id == AIR {
                        self.put_if_inside(chunk, ox + ddx, y, oz + ddz, LEAVES, base_x, base_y, base_z);
                    }
                }
            }
        }
    }

    #[inline]
    fn put_if_inside(
        &self,
        chunk: &mut Chunk,
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        base_x: i32,
        base_y: i32,
        base_z: i32,
    ) {
        if x < base_x || x >= base_x + CHUNK || z < base_z || z >= base_z + CHUNK || y < base_y || y >= base_y + CHUNK
        {
            return;
        }
        let idx = lidx(
            (x - base_x) as usize,
            (y - base_y) as usize,
            (z - base_z) as usize,
        );
        chunk.blocks[idx] = id;
    }

    fn generate_chunk(&self, cx: i32, cy: i32, cz: i32) -> Chunk {
        let mut c = Chunk::new();
        let base_x = cx * CHUNK;
        let base_y = cy * CHUNK;
        let base_z = cz * CHUNK;
        for ly in 0..16i32 {
            for lz in 0..16i32 {
                for lx in 0..16i32 {
                    let x = base_x + lx;
                    let y = base_y + ly;
                    let z = base_z + lz;
                    let idx = lidx(lx as usize, ly as usize, lz as usize);
                    c.blocks[idx] = self.column_block(x, y, z);
                }
            }
        }
        self.grow_trees(&mut c, cx, cy, cz);
        // Lava pools in deep caves.
        for ly in 0..16i32 {
            for lz in 0..16i32 {
                for lx in 0..16i32 {
                    let x = base_x + lx;
                    let y = base_y + ly;
                    let z = base_z + lz;
                    let idx = lidx(lx as usize, ly as usize, lz as usize);
                    if c.blocks[idx] == AIR && y < 12 && hash01(self.seed ^ 0xaaaa, x, y, z) < 0.02 {
                        c.blocks[idx] = LAVA;
                    }
                }
            }
        }
        for i in 0..CHUNK_VOL {
            c.temp[i] = AMBIENT_K;
        }
        c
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
        let base_x = cx * CHUNK;
        let base_y = cy * CHUNK;
        let base_z = cz * CHUNK;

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

        // Block light: bounded relaxation inside this chunk only. Light entering
        // from a neighbouring chunk arrives through the bleed passes below.
        // Keeping the search local is what bounds the work — a neighbour's
        // ungenerated light reads 0, so a world-space flood would re-seed itself
        // forever. Cells only re-expand on an improvement, so the queue is capped
        // at 15 entries per cell.
        let src = self.chunks[s].as_ref().unwrap();
        let mut best = src.light.clone();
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
        let c = self.chunks[s].as_mut().unwrap();
        for i in 0..CHUNK_VOL {
            if best[i] > c.light[i] {
                c.light[i] = best[i];
            }
        }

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

    #[inline]
    fn set_light(&mut self, x: i32, y: i32, z: i32, l: u8) {
        if y < 0 || y >= WORLD_H {
            return;
        }
        let cx = x.div_euclid(CHUNK);
        let cy = y.div_euclid(CHUNK);
        let cz = z.div_euclid(CHUNK);
        let lx = x.rem_euclid(CHUNK) as usize;
        let ly = y.rem_euclid(CHUNK) as usize;
        let lz = z.rem_euclid(CHUNK) as usize;
        if let Some(s) = slot_of(cx, cy, cz) {
            if let Some(c) = self.chunks[s].as_mut() {
                c.light[lidx(lx, ly, lz)] = l;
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
pub fn block_default_temp(id: u16) -> i16 {
    match id {
        LAVA => 1300,
        FIRE => 900,
        _ => AMBIENT_K,
    }
}
