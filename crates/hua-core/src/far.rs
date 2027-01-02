// The far field: the land past the voxels that stream in, as one coarse
// heightfield with conifers standing on it, built once per world.
//
// Inside the world's 256 blocks it follows the same land and composed worldgen
// trees as the voxels at build time, in tiles that match chunk columns, so the
// client draws a tile only while its column is not meshed. This snapshot does
// not add far-tree instances for later growth; grown trees are ordinary voxel
// state. Beyond the walkable square the independent backdrop rises
// into forested ridges and a snow range.
//
// Output (all little-endian):
//   u32 tiles, u32 vertices, u32 indices, u32 trees
//   tiles    (44 B): f32 x0, z0, x1, z1, top; u32 first index, index count,
//                    first tree, tree count; i32 cx, cz (i32::MIN: not a column)
//   vertices (16 B): i16 x, y, z (1/8 block), u8 packed N/E horizons,
//                    u8 packed S/W horizons, i8 nx, ny, nz, u8 water,
//                    u8 r, g, b, u8 0
//   indices  (u32)
//   trees    (12 B): i16 x, y, z (1/8 block), u8 height (1/4), u8 width (1/8),
//                    u8 packed N/E horizons, u8 packed S/W horizons,
//                    u8 shade, u8 broadleaf

use crate::noise::{fbm2, hash3, ridged};
use crate::shade::{pack_horizons, HORIZON_DIRECTIONS};
use crate::world::{smooth, World, CHUNK, SEA, WCX};

/// Water stands where the voxel river does.
const WATER_Y: f32 = SEA as f32 + 0.875;
/// Half the width of the walkable world.
const EDGE: i32 = WCX * CHUNK / 2;
/// Forests thin out above this height in the backdrop.
const TREE_LINE: f32 = 142.0;

fn cone(dx: f32, dz: f32, r: f32) -> f32 {
    (1.0 - (dx * dx + dz * dz).sqrt() / r).max(0.0).powf(1.3)
}

impl World {
    /// Height of the far land's surface. Inside the world it is the land itself;
    /// outside, forested ridges rise to a snow range in the north.
    pub fn backdrop(&self, x: f32, z: f32) -> f32 {
        let t = smooth(118.0, 250.0, x.abs().max(z.abs()));
        let near = if t < 1.0 { self.land(x, z).clamp(4.0, 90.0) + 1.0 } else { 0.0 };
        if t <= 0.0 {
            return near;
        }
        let s = self.seed;
        let r = (x * x + z * z).sqrt();
        let folds = ridged(s ^ 0x7171, x * 0.0078, z * 0.0078, 4);
        let rough = fbm2(s ^ 0x7272, x * 0.034, z * 0.034, 3, 2.0, 0.5) - 0.5;
        let mut far = 22.0 + folds * (46.0 + 56.0 * smooth(130.0, 460.0, r)) + rough * 10.0;
        // A forested massif closes the right-hand side of the first view.
        far += 46.0 * cone(x - 215.0, z + 190.0, 210.0) * (0.6 + folds * 0.8);
        let north = smooth(430.0, 650.0, -z + x.abs() * 0.12);
        if north > 0.0 {
            let crags = ridged(s ^ 0x7373, x * 0.0085, z * 0.0085, 4);
            let chain = (1.0 - ((z + 790.0) / 250.0).powi(2)).max(0.0);
            let summits = 215.0 * cone(x + 390.0, z + 700.0, 320.0)
                + 160.0 * cone(x + 90.0, z + 800.0, 230.0)
                + 140.0 * cone(x - 180.0, z + 850.0, 250.0);
            far += north * (chain * (50.0 + crags * 84.0) + summits * (0.85 + crags * 0.36));
        }
        near + (far - near) * t
    }
}

/// Heights on a regular lattice, so normals and sun horizons are cheap.
struct Grid {
    origin: i32,
    cell: i32,
    n: i32,
    h: Vec<f32>,
    /// How far each point's ground lies under trees, 0 to 1.
    cover: Vec<f32>,
}

impl Grid {
    fn new(w: &World, origin: i32, cell: i32, n: i32) -> Grid {
        let mut h = Vec::with_capacity((n * n) as usize);
        let mut cover = Vec::with_capacity((n * n) as usize);
        for j in 0..n {
            for i in 0..n {
                let (x, z) = ((origin + i * cell) as f32, (origin + j * cell) as f32);
                h.push(w.backdrop(x, z).max(WATER_Y));
                cover.push(smooth(0.34, 0.50, fbm2(w.seed ^ 0x3333, x * 0.02, z * 0.02, 3, 2.0, 0.5)));
            }
        }
        Grid { origin, cell, n, h, cover }
    }

    fn at(&self, i: i32, j: i32) -> f32 {
        self.h[(j.clamp(0, self.n - 1) * self.n + i.clamp(0, self.n - 1)) as usize]
    }

    /// The cover at vertex (i, j) of a tile cornered at (x0, z0).
    fn cover_at(&self, i: i32, j: i32, x0: i32, z0: i32) -> f32 {
        let (i, j) = ((x0 - self.origin) / self.cell + i, (z0 - self.origin) / self.cell + j);
        self.cover[(j.clamp(0, self.n - 1) * self.n + i.clamp(0, self.n - 1)) as usize]
    }

    /// Set the cover inside the walkable world from where its composed trees stand.
    fn plant(&mut self, w: &World) {
        let inside = |k: i32| (self.origin + k * self.cell).abs() < EDGE;
        for j in (0..self.n).filter(|&j| inside(j)) {
            for i in (0..self.n).filter(|&i| inside(i)) {
                self.cover[(j * self.n + i) as usize] = 0.0;
            }
        }
        for z in -EDGE..EDGE {
            for x in -EDGE..EDGE {
                if w.tree_at(x, z).is_none() {
                    continue;
                }
                let (tx, tz) = (x as f32 + 0.5, z as f32 + 0.5);
                let near = |t: f32| ((t - self.origin as f32) / self.cell as f32).round() as i32;
                for j in near(tz) - 1..=near(tz) + 1 {
                    for i in near(tx) - 1..=near(tx) + 1 {
                        let px = (self.origin + i * self.cell) as f32 - tx;
                        let pz = (self.origin + j * self.cell) as f32 - tz;
                        let weight = 1.0 - (px * px + pz * pz).sqrt() / 6.0;
                        if weight > 0.0 && inside(i) && inside(j) {
                            let c = &mut self.cover[(j * self.n + i) as usize];
                            *c = (*c + weight * 0.7).min(1.0);
                        }
                    }
                }
            }
        }
    }

    fn sample(&self, x: f32, z: f32) -> f32 {
        let (fx, fz) = ((x - self.origin as f32) / self.cell as f32, (z - self.origin as f32) / self.cell as f32);
        let (i, j) = (fx.floor(), fz.floor());
        let (u, v) = (fx - i, fz - j);
        let (i, j) = (i as i32, j as i32);
        let a = self.at(i, j) * (1.0 - u) + self.at(i + 1, j) * u;
        let b = self.at(i, j + 1) * (1.0 - u) + self.at(i + 1, j + 1) * u;
        a + (b - a) * v
    }

    fn normal(&self, x: f32, z: f32) -> [f32; 3] {
        let c = self.cell as f32;
        let dx = (self.sample(x + c, z) - self.sample(x - c, z)) / (2.0 * c);
        let dz = (self.sample(x, z + c) - self.sample(x, z - c)) / (2.0 * c);
        let len = (dx * dx + 1.0 + dz * dz).sqrt();
        [-dx / len, 1.0 / len, -dz / len]
    }

    /// As `World::horizons`, over the coarse land: north, east, south, west.
    fn horizons(&self, x: f32, y: f32, z: f32) -> [u8; 2] {
        let h = HORIZON_DIRECTIONS.map(|(dx, dz)| {
            [1.2f32, 2.3, 3.8, 6.0, 9.0, 13.0, 19.0].iter().fold(0.0f32, |rise, &steps| {
                let t = steps * self.cell as f32;
                rise.max((self.sample(x + dx * t, z + dz * t) - 1.0 - y) / t)
            })
        });
        pack_horizons(h)
    }
}

#[derive(Default)]
struct Field {
    tiles: Vec<u8>,
    verts: Vec<u8>,
    indices: Vec<u8>,
    trees: Vec<u8>,
}

fn fixed(out: &mut Vec<u8>, p: [f32; 3]) {
    for v in p {
        out.extend_from_slice(&((v * 8.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
    }
}

/// Ground colour of the far land; the near colours match `matter.ts`.
fn colour(w: &World, x: f32, y: f32, z: f32, ny: f32, cover: f32) -> [f32; 3] {
    let s = w.seed;
    let out = smooth(118.0, 250.0, x.abs().max(z.abs()));
    let tint = fbm2(s ^ 0x7474, x * 0.05, z * 0.05, 3, 2.0, 0.5);
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    if y <= WATER_Y + 0.05 {
        // the voxel river lets its sandy bed show through
        return [62.0, 82.0, 88.0];
    }
    let meadow = mix([58.0, 86.0, 30.0], [40.0, 62.0, 30.0], smooth(0.35, 0.65, tint));
    let strata = fbm2(s ^ 0x7575, (x + z) * 0.03, y * 0.22, 2, 2.0, 0.5);
    let rock = mix([112.0, 104.0, 98.0], [168.0, 154.0, 138.0], smooth(0.3, 0.7, strata));
    // Sparse scrub keeps the backdrop's slopes from reading as bare.
    let steep = 1.0 - smooth(0.55 + out * 0.02, 0.74, ny);
    let mut c = mix(meadow, rock, steep);
    if y < SEA as f32 + 2.2 {
        c = [150.0, 134.0, 100.0];
    }
    // Under forest the ground is in the trees' shade, so gaps between crowns stay dark.
    let wooded = cover * smooth(0.52, 0.68, ny)
        * smooth(SEA as f32 + 2.0, SEA as f32 + 5.0, y) * (1.0 - smooth(TREE_LINE - 10.0, TREE_LINE, y));
    c = mix(c, [28.0, 44.0, 32.0], wooded * 0.8);
    let range = smooth(380.0, 520.0, -z);
    let flank = range * (1.0 - smooth(196.0 + tint * 46.0, 250.0 + tint * 46.0, y));
    c = mix(c, [24.0, 36.0, 38.0], flank * (0.85 - 0.3 * steep));
    // Only the far country is high enough for snow; it clings to steeper ground on the range.
    let line = 150.0 + range * 62.0 + tint * 56.0;
    let snow = smooth(line - 2.0, line + 8.0 * out + 1.0, y) * smooth(0.36 - 0.2 * range, 0.62 - 0.16 * range, ny + (tint - 0.5) * 0.3);
    c = mix(c, rock, smooth(line - 14.0, line, y));
    mix(c, [204.0, 212.0, 228.0], snow)
}

impl Field {
    /// One square of the heightfield, with skirts that hide the seams.
    ///
    /// `skirts` picks the edges (-z, +z, -x, +x) that meet land drawn another way.
    fn tile(&mut self, w: &World, g: &Grid, x0: i32, z0: i32, size: i32, column: Option<(i32, i32)>, skirts: [bool; 4]) {
        let n = size / g.cell;
        let base = (self.verts.len() / 16) as u32;
        let first_index = (self.indices.len() / 4) as u32;
        let first_tree = (self.trees.len() / 12) as u32;
        let mut top = 0.0f32;
        let mut push = |verts: &mut Vec<u8>, i: i32, j: i32, drop: f32| {
            let (x, z) = ((x0 + i * g.cell) as f32, (z0 + j * g.cell) as f32);
            let y = g.sample(x, z);
            top = top.max(y);
            let normal = g.normal(x, z);
            fixed(verts, [x, y - drop, z]);
            verts.extend_from_slice(&g.horizons(x, y, z));
            verts.extend(normal.map(|v| (v * 127.0).round() as i8 as u8));
            verts.push((y <= WATER_Y + 0.05) as u8);
            let c = colour(w, x, y, z, normal[1], g.cover_at(i, j, x0, z0));
            verts.extend(c.map(|v| v.clamp(0.0, 255.0) as u8));
            verts.push(0);
        };
        for j in 0..=n {
            for i in 0..=n {
                push(&mut self.verts, i, j, 0.0);
            }
        }
        // Skirt vertices: the four edges again, hung below.
        let drop = g.cell as f32 * 0.9 + 1.0;
        for k in 0..=n {
            for (i, j) in [(k, 0), (k, n), (0, k), (n, k)] {
                push(&mut self.verts, i, j, drop);
            }
        }
        let grid = |i: i32, j: i32| base + (j * (n + 1) + i) as u32;
        let skirt = |k: i32, edge: u32| base + ((n + 1) * (n + 1)) as u32 + k as u32 * 4 + edge;
        let indices = &mut self.indices;
        let mut tri = |a: u32, b: u32, c: u32| {
            for v in [a, b, c] {
                indices.extend_from_slice(&v.to_le_bytes());
            }
        };
        for j in 0..n {
            for i in 0..n {
                tri(grid(i, j), grid(i, j + 1), grid(i + 1, j + 1));
                tri(grid(i, j), grid(i + 1, j + 1), grid(i + 1, j));
            }
        }
        for k in 0..n {
            for edge in (0..4u32).filter(|&e| skirts[e as usize]) {
                let (a, b) = match edge {
                    0 => (grid(k, 0), grid(k + 1, 0)),
                    1 => (grid(k, n), grid(k + 1, n)),
                    2 => (grid(0, k), grid(0, k + 1)),
                    _ => (grid(n, k), grid(n, k + 1)),
                };
                let (c, d) = (skirt(k, edge), skirt(k + 1, edge));
                tri(a, b, c);
                tri(b, d, c);
            }
        }

        // The forest.
        if column.is_some() {
            for z in z0..z0 + size {
                for x in x0..x0 + size {
                    let Some(t) = w.tree_at(x, z) else { continue };
                    let (height, width) = if t.broad {
                        (t.height as f32 + 2.0, 5.6)
                    } else {
                        (t.height as f32 + 2.5, 2.0 * (1.3 + t.height as f32 * 0.16).min(4.2) + 1.0)
                    };
                    // Seated on the coarse land, which dips below the voxels at cliff lips.
                    let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
                    let at = [fx, (t.ground as f32 + 0.6).min(g.sample(fx, fz) - 0.2), fz];
                    top = top.max(at[1] + height);
                    self.tree(g, at, height, width, hash3(w.seed, x, 1, z), t.broad);
                }
            }
        } else {
            const SPACING: i32 = 5;
            let cells = |a: i32| a.div_euclid(SPACING) + (a.rem_euclid(SPACING) != 0) as i32;
            for cj in cells(z0)..cells(z0 + size) {
                for ci in cells(x0)..cells(x0 + size) {
                    let roll = hash3(w.seed ^ 0x7676, ci, 2, cj);
                    let x = (ci * SPACING) as f32 + (roll & 0xff) as f32 / 255.0 * 7.0;
                    let z = (cj * SPACING) as f32 + ((roll >> 8) & 0xff) as f32 / 255.0 * 7.0;
                    if x * x + z * z > 520.0 * 520.0 || x.abs().max(z.abs()) < (EDGE + 4) as f32 {
                        continue;
                    }
                    let y = g.sample(x, z);
                    let damp = fbm2(w.seed ^ 0x3333, x * 0.02, z * 0.02, 3, 2.0, 0.5);
                    let density = 0.3 + 0.7 * smooth(0.34, 0.50, damp);
                    if ((roll >> 16) & 0xff) as f32 / 255.0 > density
                        || y > TREE_LINE
                        || y < SEA as f32 + 3.0
                        || g.normal(x, z)[1] < 0.55
                    {
                        continue;
                    }
                    let size = ((roll >> 24) & 0xff) as f32 / 255.0;
                    let height = 4.0 + size * size * 8.5;
                    top = top.max(y + height);
                    self.tree(g, [x, y - 0.6, z], height, 3.0 + height * 0.2, roll, false);
                }
            }
        }
        // Shuffle this tile's trees (seeded by where it stands): drawing a
        // prefix of them, as lower quality levels do, then thins the forest
        // evenly instead of leaving whole rows standing.
        {
            let start = first_tree as usize * 12;
            let n = self.trees.len() / 12 - first_tree as usize;
            if n > 1 {
                let mut s = hash3(w.seed ^ 0x7887, x0, 17, z0);
                for i in (1..n).rev() {
                    s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    let j = ((s >> 33) as usize) % (i + 1);
                    for k in 0..12 {
                        self.trees.swap(start + i * 12 + k, start + j * 12 + k);
                    }
                }
            }
        }

        for v in [x0 as f32, z0 as f32, (x0 + size) as f32, (z0 + size) as f32, top] {
            self.tiles.extend_from_slice(&v.to_le_bytes());
        }
        let index_count = (self.indices.len() / 4) as u32 - first_index;
        let tree_count = (self.trees.len() / 12) as u32 - first_tree;
        for v in [first_index, index_count, first_tree, tree_count] {
            self.tiles.extend_from_slice(&v.to_le_bytes());
        }
        let (cx, cz) = column.unwrap_or((i32::MIN, i32::MIN));
        self.tiles.extend_from_slice(&cx.to_le_bytes());
        self.tiles.extend_from_slice(&cz.to_le_bytes());
    }

    fn tree(&mut self, g: &Grid, at: [f32; 3], height: f32, width: f32, roll: u64, broad: bool) {
        fixed(&mut self.trees, at);
        let sun = g.horizons(at[0], at[1] + height * 0.6, at[2]);
        self.trees.extend_from_slice(&[
            (height * 4.0).min(255.0) as u8,
            (width * 8.0).min(255.0) as u8,
            sun[0],
            sun[1],
            (roll >> 40) as u8,
            broad as u8,
        ]);
    }
}

/// Build the whole far field of a world.
pub fn far_mesh(w: &World) -> Vec<u8> {
    let mut near = Grid::new(w, -(EDGE + 8), 4, 69);
    near.plant(w);
    let mid = Grid::new(w, -576, 8, 145);
    let wide = Grid::new(w, -1152, 16, 145);
    let mut f = Field::default();
    let half = EDGE / CHUNK;
    for cz in -half..half {
        for cx in -half..half {
            f.tile(w, &near, cx * CHUNK, cz * CHUNK, CHUNK, Some((cx, cz)), [true; 4]);
        }
    }
    // Two rings, each with coarser cells: to 512 blocks, then to 1024. Tiles of
    // one ring share their edges exactly, so only the ring borders need skirts.
    for (grid, size, inner, outer) in [(&mid, 64, EDGE, 512), (&wide, 128, 512, 1024)] {
        for j in -8..8 {
            for i in -8..8 {
                let (x, z) = (i * size, j * size);
                if x >= -inner && x + size <= inner && z >= -inner && z + size <= inner {
                    continue;
                }
                // towards the finer land inside, or the coarser ring outside
                let across = |a: i32| (-inner..inner).contains(&a);
                let skirts = [
                    (z == inner && across(x)) || (z == -outer && outer < 1024),
                    (z + size == -inner && across(x)) || (z + size == outer && outer < 1024),
                    (x == inner && across(z)) || (x == -outer && outer < 1024),
                    (x + size == -inner && across(z)) || (x + size == outer && outer < 1024),
                ];
                f.tile(w, grid, x, z, size, None, skirts);
            }
        }
    }
    let mut out = Vec::with_capacity(16 + f.tiles.len() + f.verts.len() + f.indices.len() + f.trees.len());
    for n in [f.tiles.len() / 44, f.verts.len() / 16, f.indices.len() / 4, f.trees.len() / 12] {
        out.extend_from_slice(&(n as u32).to_le_bytes());
    }
    for part in [f.tiles, f.verts, f.indices, f.trees] {
        out.extend_from_slice(&part);
    }
    out
}
