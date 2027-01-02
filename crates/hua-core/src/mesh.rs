// Chunk mesher.
//
// Nature's matter is drawn smooth: every voxel-grid corner of a natural surface
// is pulled to the average of the surface crossings around it (surface nets), so
// terraces become slopes and cliffs become peaks, while collision and picking
// still use the plain grid underneath. Crafted matter, and natural matter set
// down or dug out by hand, keeps the edges it was given. Leaves, flames and
// vapour are cards that face the camera, and turf grows tufts of grass.
//
// Output layout (all little-endian):
//   u32 solid_verts, u32 solid_indices, u32 blend_verts, u32 blend_indices,
//   u32 surface_indices, u32 tufts
//   solid vertices (20 B each), solid indices (u32 each),
//   blend vertices (20 B each), blend indices (u32 each), tufts (12 B each)
//
// The first `surface_indices` solid indices are whole surfaces; the rest are
// cut-out shapes (foliage, plants, flame), drawn by a shader that discards.
//
// Vertex (20 B):
//   0 i16 x, 2 i16 y, 4 i16 z     chunk-local position, 1/1024 block
//   6 u8 kind | corner << 4
//   7 u8 variant                  per-cell randomness; leaves: bit 0 = broadleaf;
//                                bit 3 = film of dew (D37; plant rows excluded);
//                                steam: bit 6 = rain, bit 7 = cloud (V12)
//   8 i8 nx, 9 i8 ny, 10 i8 nz    unit normal × 127
//  11 u8 material id
//  12 u8 skylight, 13 u8 ambient occlusion, 14 u8 fire/lava glow, 15 u8 alpha
//  16 u8 packed N/E horizons, 17 u8 packed S/W horizons (see shade.rs), 18 u16 0
//
// Tuft (12 B):
//   0 i16 x, y, z  root, 1/1024 block
//   6 u8 variant, 7 u8 skylight, 8 u8 glow,
//   9 u8 packed N/E horizons, 10 u8 packed S/W horizons, 11 u8 kind

use crate::blocks::*;
use crate::noise::{hash3, mix64};
use crate::world::{lidx, World, CHUNK};

pub const VERTEX_STRIDE: usize = 20;
pub const TUFT_STRIDE: usize = 12;

// Tuft kinds, matched by the grass shader.
const TUFTS_PER_CELL: usize = 5;
const TURF: u8 = 0;
const TALL: u8 = 1;
const BROAD: u8 = 2;
const DRY: u8 = 3;

// Surface kinds, matched by the fragment shader.
const SURFACE: u8 = 0;
const CRAFT: u8 = 1;
const LEAF: u8 = 2;
const PLANT: u8 = 3;
const FLAME: u8 = 4;
const WATER_SKIN: u8 = 5;
const PANE: u8 = 6;
const MOLTEN: u8 = 7;
const PUFF: u8 = 8;
/// Natural matter set down by hand.
const HAND: u8 = 9;
/// A dead limb: a fixed card, unlike the leaves that turn to the eye.
const SNAG: u8 = 10;

/// How far a natural corner travels toward the surface-net position.
const ROUNDING: f32 = 0.95;
/// The same beside matter shaped by hand: just enough to soften a block's edge.
const HAND_ROUNDING: f32 = 0.2;

struct Face {
    n: [i32; 3],
    /// Four corner offsets, CCW seen from outside.
    c: [[i32; 3]; 4],
}

const FACES: [Face; 6] = [
    Face { n: [1, 0, 0], c: [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]] },
    Face { n: [0, 1, 0], c: [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]] },
    Face { n: [0, 0, 1], c: [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]] },
    Face { n: [-1, 0, 0], c: [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]] },
    Face { n: [0, -1, 0], c: [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]] },
    Face { n: [0, 0, -1], c: [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]] },
];

/// Neighbour cache spanning local coords -2..=17, so face, AO, light and
/// smoothing taps at chunk borders are plain array reads.
const HALO: i32 = 20;

#[inline]
fn hidx(x: i32, y: i32, z: i32) -> usize {
    (((y + 2) * HALO + (z + 2)) * HALO + (x + 2)) as usize
}

struct Halo<'a> {
    mats: &'a [Mat],
    ids: Vec<u16>,
    /// Cells shaped by hand: matter set down, or space dug out.
    hand: Vec<bool>,
    /// (skylight, glow), filled for -1..=16.
    light: Vec<(u8, u8)>,
}

impl Halo<'_> {
    #[inline]
    fn id(&self, p: [i32; 3]) -> u16 {
        self.ids[hidx(p[0], p[1], p[2])]
    }

    #[inline]
    fn opaque(&self, p: [i32; 3]) -> bool {
        crate::blocks::mat(self.mats, self.id(p)).opaque
    }
}

#[derive(Clone, Copy)]
struct Corner {
    offset: [f32; 3],
    /// Smooth normal, or `None` where the corner keeps its cut face.
    normal: Option<[f32; 3]>,
    /// Sun horizons at the displaced corner.
    sun: [u8; 2],
}

/// Surface-net position and normal of the grid corner `p` (local coords 0..=16).
/// Depends only on the voxels around the corner, so neighbouring chunks agree.
fn corner(h: &Halo<'_>, p: [i32; 3]) -> Corner {
    let mut solid = [false; 8];
    let mut by_hand = false;
    for (n, s) in solid.iter_mut().enumerate() {
        let v = [
            p[0] - 1 + (n & 1) as i32,
            p[1] - 1 + ((n >> 1) & 1) as i32,
            p[2] - 1 + ((n >> 2) & 1) as i32,
        ];
        let id = h.id(v);
        *s = crate::blocks::mat(h.mats, id).opaque;
        if *s && !is_natural(id) {
            return Corner { offset: [0.0; 3], normal: None, sun: [0; 2] };
        }
        by_hand |= h.hand[hidx(v[0], v[1], v[2])];
    }
    // Mean midpoint of the dual-cube edges that cross from matter to space.
    let at = |n: usize, a: usize| if (n >> a) & 1 == 1 { 0.5f32 } else { -0.5 };
    let mut sum = [0.0f32; 3];
    let mut count = 0.0;
    for n in 0..8usize {
        for bit in [1usize, 2, 4] {
            if n & bit == 0 && solid[n] != solid[n | bit] {
                for (a, s) in sum.iter_mut().enumerate() {
                    *s += (at(n, a) + at(n | bit, a)) * 0.5;
                }
                count += 1.0;
            }
        }
    }
    let rounding = if by_hand { HAND_ROUNDING } else { ROUNDING };
    let k = if count > 0.0 { rounding / count } else { 0.0 };
    let offset = [sum[0] * k, sum[1] * k, sum[2] * k];
    if by_hand {
        // Flat faces, so the block reads as a block.
        return Corner { offset, normal: None, sun: [0; 2] };
    }

    // Normal: away from matter, weighted over the 4×4×4 voxels around.
    let mut g = [0.0f32; 3];
    for dz in -2..2 {
        for dy in -2..2 {
            for dx in -2..2 {
                if !h.opaque([p[0] + dx, p[1] + dy, p[2] + dz]) {
                    continue;
                }
                let d = [dx as f32 + 0.5, dy as f32 + 0.5, dz as f32 + 0.5];
                let w = 1.0 / (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
                for a in 0..3 {
                    g[a] -= d[a] * w;
                }
            }
        }
    }
    let len = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
    let normal = if len > 1e-3 { Some([g[0] / len, g[1] / len, g[2] / len]) } else { None };
    Corner { offset, normal, sun: [0; 2] }
}

/// The grid corner `p`, with its sun horizons, computed once per chunk.
fn cached(corners: &mut [Option<Corner>], h: &Halo, w: &World, base: [i32; 3], p: [i32; 3]) -> Corner {
    let slot = ((p[1] * 17 + p[2]) * 17 + p[0]) as usize;
    *corners[slot].get_or_insert_with(|| {
        let mut c = corner(h, p);
        c.sun = w.horizons([0, 1, 2].map(|a| (base[a] + p[a]) as f32 + c.offset[a]));
        c
    })
}

struct Vertex {
    pos: [f32; 3],
    kind: u8,
    corner: u8,
    variant: u8,
    normal: [f32; 3],
    mat: u8,
    sky: u8,
    ao: u8,
    glow: u8,
    alpha: u8,
    sun: [u8; 2],
}

#[derive(Default)]
struct Buffers {
    v: Vec<u8>,
    i: Vec<u8>,
    /// Indices of cut-out shapes; they follow `i` in the output.
    cut: Vec<u8>,
}

impl Buffers {
    fn count(&self) -> u32 {
        (self.v.len() / VERTEX_STRIDE) as u32
    }

    fn push(&mut self, v: &Vertex) {
        for p in v.pos {
            self.v.extend_from_slice(&((p * 1024.0).round() as i16).to_le_bytes());
        }
        self.v.push(v.kind | (v.corner << 4));
        self.v.push(v.variant);
        for n in v.normal {
            self.v.push((n * 127.0).round() as i8 as u8);
        }
        self.v.extend_from_slice(&[v.mat, v.sky, v.ao, v.glow, v.alpha, v.sun[0], v.sun[1], 0, 0]);
    }

    fn tris(&mut self, base: u32, order: &[u32]) {
        for o in order {
            self.i.extend_from_slice(&(base + o).to_le_bytes());
        }
    }

    fn cut_tris(&mut self, base: u32, order: &[u32]) {
        for o in order {
            self.cut.extend_from_slice(&(base + o).to_le_bytes());
        }
    }
}

/// Light (0..15) scaled to a byte.
#[inline]
fn lum(v: u8) -> u8 {
    v.min(15) * 17
}

/// Smooth skylight, glow and ambient occlusion at one corner of a face: the
/// average over the open cells that touch that corner in front of the face.
fn face_corner_light(h: &Halo, cell: [i32; 3], f: &Face, c: [i32; 3]) -> (u8, u8, u8) {
    let front = [cell[0] + f.n[0], cell[1] + f.n[1], cell[2] + f.n[2]];
    let (a1, a2) = if f.n[0] != 0 {
        (1, 2)
    } else if f.n[1] != 0 {
        (0, 2)
    } else {
        (0, 1)
    };
    let mut side1 = front;
    side1[a1] += if c[a1] == 1 { 1 } else { -1 };
    let mut side2 = front;
    side2[a2] += if c[a2] == 1 { 1 } else { -1 };
    let mut diag = side1;
    diag[a2] += if c[a2] == 1 { 1 } else { -1 };

    let (o1, o2, od) = (h.opaque(side1), h.opaque(side2), h.opaque(diag));
    let ao = if o1 && o2 { 0 } else { 3 - (o1 as usize + o2 as usize + od as usize) };

    let mut sky = 0u32;
    let mut glow = 0u32;
    let mut n = 0u32;
    for (p, blocked) in [(front, false), (side1, o1), (side2, o2), (diag, od || (o1 && o2))] {
        if !blocked {
            let (s, g) = h.light[hidx(p[0], p[1], p[2])];
            sky += s as u32 * 17;
            glow += g as u32 * 17;
            n += 1;
        }
    }
    let n = n.max(1);
    ((sky / n) as u8, (glow / n) as u8, [115, 170, 215, 255][ao])
}

#[inline]
fn face_normal(f: &Face) -> [f32; 3] {
    [f.n[0] as f32, f.n[1] as f32, f.n[2] as f32]
}

fn empty_mesh() -> Vec<u8> {
    vec![0; 24]
}

/// Which way a leaf cluster faces: away from the foliage around it. Also how
/// deep in the crown it sits.
fn crown_facing(h: &Halo, cell: [i32; 3]) -> ([f32; 3], u8) {
    let mut sum = [0.0f32; 3];
    let mut near = 0;
    for dy in -1..=1 {
        for dz in -2..=2 {
            for dx in -2..=2 {
                let p = [cell[0] + dx, cell[1] + dy, cell[2] + dz];
                if p.iter().any(|&v| !(-2..18).contains(&v)) {
                    continue;
                }
                let id = h.id(p);
                if (id == LEAVES || id == LOG) && (dx, dy, dz) != (0, 0, 0) {
                    let d = [dx as f32, dy as f32, dz as f32];
                    let w = 1.0 / (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
                    for a in 0..3 {
                        sum[a] -= d[a] * w;
                    }
                    near += (dx.abs() <= 1 && dz.abs() <= 1) as u8;
                }
            }
        }
    }
    sum[1] += 0.7;
    let len = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt().max(1e-3);
    (sum.map(|v| v / len), near)
}

/// Grass tufts rooted on the top of the cell below `cell`, following the same
/// rounded surface the turf is drawn with.
struct Sward<'a> {
    /// `layers[k]` holds the k-th tuft of each cell. They are written out in
    /// order, so drawing any leading share of them thins the grass evenly.
    layers: [Vec<u8>; TUFTS_PER_CELL],
    halo: &'a Halo<'a>,
    w: &'a World,
    base: [i32; 3],
}

impl Sward<'_> {
    fn grow(&mut self, corners: &mut [Option<Corner>], cell: [i32; 3], count: u32, kind: u8, seed: u64) {
        let [lx, ly, lz] = cell;
        // The four corners of the ground face, rounded only where the ground is.
        let smooth = is_natural(self.halo.id([lx, ly - 1, lz]));
        let ground = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, k)| {
            let p = [lx + i, ly, lz + k];
            let c = cached(corners, self.halo, self.w, self.base, p);
            let off = if smooth { c.offset } else { [0.0; 3] };
            [p[0] as f32 + off[0], p[1] as f32 + off[1], p[2] as f32 + off[2]]
        });
        let (sky, glow) = self.halo.light[hidx(lx, ly, lz)];
        let at = |a: usize, u: f32, v: f32| {
            let x0 = ground[0][a] + (ground[1][a] - ground[0][a]) * u;
            let x1 = ground[2][a] + (ground[3][a] - ground[2][a]) * u;
            x0 + (x1 - x0) * v
        };
        let sun = self.w.horizons([
            self.base[0] as f32 + at(0, 0.5, 0.5),
            self.base[1] as f32 + at(1, 0.5, 0.5) + 0.3,
            self.base[2] as f32 + at(2, 0.5, 0.5),
        ]);
        for n in 0..count.min(TUFTS_PER_CELL as u32) {
            let r = mix64(seed ^ (n as u64) << 40);
            let unit = |shift: u32| ((r >> shift) & 0xff) as f32 / 255.0;
            let (u, v) = (unit(0), unit(8));
            let out = &mut self.layers[n as usize];
            for a in 0..3 {
                out.extend_from_slice(&((at(a, u, v) * 1024.0).round() as i16).to_le_bytes());
            }
            out.extend_from_slice(&[(r >> 16) as u8, lum(sky), lum(glow), sun[0], sun[1], kind]);
        }
    }
}

/// Ways a dead limb can point: mostly east and south, out towards the meadow.
/// A table, because sine and cosine would add kilobytes to the kernel.
const LIMB_WAYS: [(f32, f32); 6] = [(0.77, -0.64), (0.99, -0.12), (0.94, 0.34), (0.77, 0.64), (0.5, 0.87), (0.0, 1.0)];

/// The great spruce keeps its dead lower limbs: pale bare sprays off the trunk.
fn dead_limbs(out: &mut Buffers, cell: [i32; 3], seed: u64, sky: u8, sun: [u8; 2]) {
    for n in 0..2u64 {
        let r = mix64(seed ^ n << 40);
        let unit = |shift: u32| ((r >> shift) & 0xff) as f32 / 255.0;
        let (dx, dz) = LIMB_WAYS[(r >> 48) as usize % LIMB_WAYS.len()];
        let length = 3.8 + unit(8) * 3.4;
        let half = length * 0.22;
        let droop = unit(16) * 1.4 - 0.3;
        let [x, y, z] = [cell[0] as f32 + 0.5, cell[1] as f32 + unit(24), cell[2] as f32 + 0.5];
        let (ex, ey, ez) = (x + dx * length, y - droop, z + dz * length);
        let corners = [[x, y - half, z], [ex, ey - half, ez], [ex, ey + half, ez], [x, y + half, z]];
        let first = out.count();
        for (corner, pos) in corners.into_iter().enumerate() {
            out.push(&Vertex {
                pos,
                kind: SNAG,
                corner: corner as u8,
                variant: r as u8,
                normal: [-dz, 0.0, dx],
                mat: LOG as u8,
                sky,
                ao: 255,
                glow: 0,
                alpha: 255,
                sun,
            });
        }
        out.cut_tris(first, &[0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2]);
    }
}

/// Mesh one chunk into a byte buffer. Returns a zeroed header if there is nothing to draw.
pub fn mesh_chunk(w: &World, cx: i32, cy: i32, cz: i32) -> Vec<u8> {
    let chunk = match w.chunk(cx, cy, cz) {
        Some(c) => c,
        None => return empty_mesh(),
    };
    if chunk.blocks.iter().all(|&id| id == AIR) {
        return empty_mesh();
    }
    let base = [cx * CHUNK, cy * CHUNK, cz * CHUNK];

    let mut halo = Halo {
        mats: &w.mats,
        ids: vec![AIR; (HALO * HALO * HALO) as usize],
        hand: vec![false; (HALO * HALO * HALO) as usize],
        light: vec![(0, 0); (HALO * HALO * HALO) as usize],
    };
    for y in -2..18 {
        for z in -2..18 {
            for x in -2..18 {
                let inside = (0..16).contains(&x) && (0..16).contains(&y) && (0..16).contains(&z);
                let i = hidx(x, y, z);
                halo.ids[i] = if inside {
                    chunk.blocks[lidx(x as usize, y as usize, z as usize)]
                } else {
                    w.get_block(base[0] + x, base[1] + y, base[2] + z)
                };
                halo.hand[i] = w.shaped(base[0] + x, base[1] + y, base[2] + z);
                if (-1..17).contains(&x) && (-1..17).contains(&y) && (-1..17).contains(&z) {
                    halo.light[i] = w.sky_glow(base[0] + x, base[1] + y, base[2] + z);
                }
            }
        }
    }

    let mut corners: Vec<Option<Corner>> = vec![None; 17 * 17 * 17];
    let mut solid = Buffers::default();
    let mut blend = Buffers::default();
    let mut sward = Sward { layers: Default::default(), halo: &halo, w, base };
    let mut broad: [Option<bool>; 256] = [None; 256];

    for ly in 0..16i32 {
        for lz in 0..16i32 {
            for lx in 0..16i32 {
                let cell = [lx, ly, lz];
                let id = halo.id(cell);
                if id == AIR {
                    continue;
                }
                let m = w.mat(id);
                let (wx, wy, wz) = (base[0] + lx, base[1] + ly, base[2] + lz);
                // Glisten, bit 3 of variant: a skin of dew on solid matter
                // (D37). The fragment shader sheens sky-facing faces; the
                // film itself is `data` grams on the cell.
                let mut variant = (hash3(0x0ddb, wx, wy, wz) >> 24) as u8;
                if m.kind == KIND_SOLID && !m.plant && w.get_data(wx, wy, wz) > 0 {
                    variant |= 0x08;
                }
                let (sky, glow) = halo.light[hidx(lx, ly, lz)];

                let centre = [wx as f32 + 0.5, wy as f32 + 0.5, wz as f32 + 0.5];

                if id == LOG && (wx, wz) == w.great_tree() && (2..=8).contains(&(wy - w.height_at(wx, wz))) {
                    dead_limbs(&mut solid, cell, hash3(0x5a46, wx, wy, wz), lum(sky), w.horizons(centre));
                }

                // Cards that face the camera: all four vertices sit at the
                // centre and the vertex shader spreads them apart.
                let card = match id {
                    LEAVES => {
                        let hidden = FACES.iter().all(|f| {
                            let n = [lx + f.n[0], ly + f.n[1], lz + f.n[2]];
                            halo.id(n) == LEAVES || halo.opaque(n)
                        });
                        if hidden {
                            continue;
                        }
                        let kind = broad[(lz * 16 + lx) as usize].get_or_insert_with(|| w.broadleaf(wx, wz));
                        let (normal, depth) = crown_facing(&halo, cell);
                        Some((LEAF, (variant & !1) | *kind as u8, normal, 255 - depth.min(18) * 7, false))
                    }
                    FIRE => Some((FLAME, variant, [0.0, 1.0, 0.0], 255, false)),
                    STEAM => {
                        // Weather owns the two high variant bits. Clearing them
                        // for ordinary steam keeps random hash variation from
                        // being interpreted as rain by the existing shader.
                        let weather = match w.weather_at(wx, wy, wz) {
                            crate::world::WEATHER_RAIN => 0x40,
                            crate::world::WEATHER_CLOUD => 0x80,
                            _ => 0,
                        };
                        Some((PUFF, (variant & 0x3f) | weather, [0.0, 1.0, 0.0], 255, true))
                    }
                    _ => None,
                };
                if let Some((kind, variant, normal, ao, translucent)) = card {
                    let sun = w.horizons(centre);
                    let buf = if translucent { &mut blend } else { &mut solid };
                    let first = buf.count();
                    for k in 0..4 {
                        buf.push(&Vertex {
                            pos: [lx as f32 + 0.5, ly as f32 + 0.5, lz as f32 + 0.5],
                            kind,
                            corner: k,
                            variant,
                            normal,
                            mat: id as u8,
                            sky: lum(sky),
                            ao,
                            glow: lum(glow.max(m.emissive)),
                            alpha: 255,
                            sun,
                        });
                    }
                    if translucent {
                        buf.tris(first, &[0, 1, 2, 0, 2, 3]);
                    } else {
                        buf.cut_tris(first, &[0, 1, 2, 0, 2, 3]);
                    }
                    if kind == FLAME {
                        // Two fixed crossed planes beside the billboard, so the
                        // tongue has extent from the side as well (their normals
                        // tell the vertex shader to leave the corners be).
                        for (plane, normal) in [
                            ([[0.0, 0.0, 0.5], [1.0, 0.0, 0.5], [1.0, 1.0, 0.5], [0.0, 1.0, 0.5]], [1.0, 0.0, 0.0]),
                            ([[0.5, 0.0, 0.0], [0.5, 0.0, 1.0], [0.5, 1.0, 1.0], [0.5, 1.0, 0.0]], [0.0, 0.0, 1.0]),
                        ] {
                            let first = solid.count();
                            for (k, c) in plane.iter().enumerate() {
                                solid.push(&Vertex {
                                    pos: [lx as f32 + c[0], ly as f32 + c[1], lz as f32 + c[2]],
                                    kind,
                                    corner: k as u8,
                                    variant,
                                    normal,
                                    mat: id as u8,
                                    sky: lum(sky),
                                    ao: 255,
                                    glow: lum(glow.max(m.emissive)),
                                    alpha: 255,
                                    sun,
                                });
                            }
                            solid.cut_tris(first, &[0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2]);
                        }
                    }
                    continue;
                }

                if id == TALLGRASS {
                    sward.grow(&mut corners, cell, 5, TALL, hash3(0x7a11, wx, wy, wz));
                    continue;
                }

                if m.plant {
                    const PLANES: [[[i32; 3]; 4]; 2] = [
                        [[0, 0, 0], [1, 0, 1], [1, 1, 1], [0, 1, 0]],
                        [[1, 0, 0], [0, 0, 1], [0, 1, 1], [1, 1, 0]],
                    ];
                    let sun = w.horizons(centre);
                    for plane in PLANES {
                        let first = solid.count();
                        for (k, c) in plane.iter().enumerate() {
                            solid.push(&Vertex {
                                pos: [(lx + c[0]) as f32, (ly + c[1]) as f32, (lz + c[2]) as f32],
                                kind: PLANT,
                                corner: k as u8,
                                variant,
                                normal: [0.0, 1.0, 0.0],
                                mat: id as u8,
                                sky: lum(sky),
                                ao: 255,
                                glow: lum(glow),
                                alpha: 255,
                                sun,
                            });
                        }
                        solid.cut_tris(first, &[0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2]);
                    }
                    continue;
                }

                let (kind, alpha) = match id {
                    WATER => (WATER_SKIN, 170),
                    GLASS => (PANE, 70),
                    ICE => (PANE, 200),
                    LAVA => (MOLTEN, 255),
                    _ if is_natural(id) => (if halo.hand[hidx(lx, ly, lz)] { HAND } else { SURFACE }, 255),
                    _ => (CRAFT, 255),
                };
                let liquid_top = m.liquid && halo.id([lx, ly + 1, lz]) != id;
                if id == GRASS && halo.id([lx, ly + 1, lz]) == AIR {
                    // Thickness and height come in patches a few blocks wide.
                    let patch = (hash3(0x9a55, wx >> 2, 0, wz >> 2) >> 7) as u32 & 0xff;
                    let seed = hash3(0x57a1, wx, wy, wz);
                    let count = match patch {
                        0..=25 => 1 + ((seed >> 33) as u32 & 1),
                        26..=190 => 3 + ((seed >> 34) as u32 & 1),
                        _ => 5,
                    };
                    let kind = match (seed >> 48) & 0x3f {
                        0..=4 => BROAD,
                        5..=6 => DRY,
                        _ if patch > 190 => TALL,
                        _ => TURF,
                    };
                    sward.grow(&mut corners, [lx, ly + 1, lz], count, kind, seed);
                }
                // A buried sod shows no grass.
                let paint = if kind == HAND && id == GRASS && halo.opaque([lx, ly + 1, lz]) { DIRT } else { id };
                for f in FACES.iter() {
                    let n = [lx + f.n[0], ly + f.n[1], lz + f.n[2]];
                    if !w.draw_face(id, halo.id(n)) {
                        continue;
                    }
                    // Sod cut through by digging shows the soil under it.
                    let dug = halo.id(n) == AIR && halo.hand[hidx(n[0], n[1], n[2])];
                    let paint = if id == GRASS && f.n[1] == 0 && dug { DIRT } else { paint };
                    let buf = if m.blend { &mut blend } else { &mut solid };
                    let first = buf.count();
                    let mut pos = [[0.0f32; 3]; 4];
                    let mut open = [0u32; 4];
                    for k in 0..4 {
                        let c = f.c[k];
                        let p = [lx + c[0], ly + c[1], lz + c[2]];
                        let (sky, glow, ao) = face_corner_light(&halo, cell, f, c);
                        let mut at = [p[0] as f32, p[1] as f32, p[2] as f32];
                        let mut normal = face_normal(f);
                        let cn = cached(&mut corners, &halo, w, base, p);
                        if kind == SURFACE || kind == HAND {
                            for a in 0..3 {
                                at[a] += cn.offset[a];
                            }
                            if let Some(n) = cn.normal {
                                normal = n;
                            }
                        }
                        if liquid_top && c[1] == 1 {
                            at[1] -= 0.125;
                        }
                        pos[k] = at;
                        open[k] = ao as u32 + sky as u32;
                        buf.push(&Vertex {
                            pos: at,
                            kind,
                            corner: k as u8,
                            variant,
                            normal,
                            mat: paint as u8,
                            sky,
                            ao,
                            glow: glow.max(lum(m.emissive)),
                            alpha,
                            sun: cn.sun,
                        });
                    }
                    // Split along the shorter diagonal on rounded land, and along
                    // the brighter one on flat faces so shading interpolates evenly.
                    let d = |a: usize, b: usize| (0..3).map(|i| (pos[a][i] - pos[b][i]).powi(2)).sum::<f32>();
                    let along02 = if kind == SURFACE || kind == HAND {
                        d(0, 2) <= d(1, 3)
                    } else {
                        open[0] + open[2] >= open[1] + open[3]
                    };
                    if along02 {
                        buf.tris(first, &[0, 1, 2, 0, 2, 3]);
                    } else {
                        buf.tris(first, &[1, 2, 3, 1, 3, 0]);
                    }
                }
            }
        }
    }

    let sv = solid.count();
    let bv = blend.count();
    let surfaces = (solid.i.len() / 4) as u32;
    let si = surfaces + (solid.cut.len() / 4) as u32;
    let bi = (blend.i.len() / 4) as u32;
    let grass = sward.layers.concat();
    let tufts = (grass.len() / TUFT_STRIDE) as u32;
    let mut out = Vec::with_capacity(24 + solid.v.len() + si as usize * 4 + blend.v.len() + blend.i.len() + grass.len());
    for n in [sv, si, bv, bi, surfaces, tufts] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(&solid.v);
    out.extend_from_slice(&solid.i);
    out.extend_from_slice(&solid.cut);
    out.extend_from_slice(&blend.v);
    out.extend_from_slice(&blend.i);
    out.extend_from_slice(&grass);
    out
}
