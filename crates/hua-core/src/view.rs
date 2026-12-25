// What the camera sees: which chunks to mesh next and which to drop, the
// camera's matrices, what to draw and in what order, and the light of the hour.
// The client keeps the GPU buffers and issues the calls this describes.
//
// A frame is `u32`/`f32` words:
//   0 vp[16]        16 inverse vp[16]   32 eye[3]   35 camera right[3]  38 up[3]
//   41 night        42 sun dir[3]       45 sun colour, sky and ground ambient,
//   zenith, middle, horizon, air, mist (3 each, to 69)
//   69 sun tan, azimuth sector (0..4)  71 pixel size at unit depth
//   72 point sprite scale               73 chunks n, land runs l, tree runs t
//   76 n × [slot, surface indices, solid indices, blend indices, tufts, width]
//      (nearest first; a solid's cut-outs follow its surfaces)
//   then l × [first index, count] and t × [first tile, trees]

use crate::far;
use crate::mesh;
use crate::paint;
use crate::player::Player;
use crate::sky;
use crate::world::{slot_of, World, CHUNK, WCX, WCY, WCZ};
use std::f64::consts::PI;

const NEAR: f64 = 0.1;
const FAR: f64 = 2600.0;
const FOV: f64 = 70.0 * PI / 180.0;
const SLOTS: usize = (WCX * WCZ * WCY) as usize;

/// What the client has on the GPU for one chunk.
#[derive(Clone, Copy, Default)]
struct Chunk {
    meshed: bool,
    surfaces: u32,
    solid: u32,
    blend: u32,
    tufts: u32,
}

/// One square of the far land (see far.rs).
struct Tile {
    lo: [f64; 3],
    hi: [f64; 3],
    first: u32,
    count: u32,
    first_tree: u32,
    trees: u32,
    /// The chunk column it stands in for, if it has one.
    column: Option<(i32, i32)>,
}

/// How far and how richly to draw.
pub struct Detail {
    /// Voxel chunks are drawn this many chunks out.
    pub reach: i32,
    /// Grass is drawn this many blocks out.
    pub grass: f64,
    /// How much of the far forest is drawn, 0..1, per tile outside the walkable
    /// world (tiles over unmeshed columns always draw in full). 0 is the floor:
    /// only those column tiles keep their trees; 1 draws every tree.
    pub forest: f64,
}

pub struct View {
    chunks: Vec<Chunk>,
    tiles: Vec<Tile>,
    /// The mesh last streamed, and its place: [slot, origin x, y, z, ptr, len].
    pub mesh: Vec<u8>,
    pub streamed: [u32; 6],
    /// [count, slots to free...].
    pub evicted: Vec<u32>,
    /// A texture or the far land's buffers, held until the client has uploaded it.
    pub asset: Vec<u8>,
    pub frame: Vec<u32>,
    /// Scratch: (distance, slot) of the chunks in view, and the tiles shown.
    order: Vec<(f64, usize)>,
    shown: Vec<bool>,
}

fn coords(slot: usize) -> (i32, i32, i32) {
    let cy = (slot % WCY as usize) as i32;
    let column = (slot / WCY as usize) as i32;
    (column % WCX - WCX / 2, cy, column / WCX - WCZ / 2)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

impl View {
    pub fn new() -> Self {
        View {
            chunks: vec![Chunk::default(); SLOTS],
            tiles: Vec::new(),
            mesh: Vec::new(),
            streamed: [0; 6],
            evicted: Vec::new(),
            asset: Vec::new(),
            frame: Vec::new(),
            order: Vec::new(),
            shown: Vec::new(),
        }
    }

    /// Mesh the next missing or changed chunk within `reach` of (x, z), nearest
    /// columns first. False when everything in reach is up to date.
    pub fn stream(&mut self, w: &mut World, x: f64, z: f64, reach: i32) -> bool {
        // Chunks on which only the light changed wait for everything else.
        self.stream_one(w, x, z, reach, false) || self.stream_one(w, x, z, reach, true)
    }

    fn stream_one(&mut self, w: &mut World, x: f64, z: f64, reach: i32, relit: bool) -> bool {
        let (pcx, pcz) = ((x / CHUNK as f64).floor() as i32, (z / CHUNK as f64).floor() as i32);
        for r in 0..=reach {
            for dz in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dz.abs()) != r {
                        continue;
                    }
                    let (cx, cz) = (pcx + dx, pcz + dz);
                    for cy in 0..WCY {
                        let Some(s) = slot_of(cx, cy, cz) else { continue };
                        if self.chunks[s].meshed && !w.dirty[s] && !(relit && w.relit[s]) {
                            continue;
                        }
                        // A mesh reads its neighbours, so all nine columns come first.
                        for nz in -1..=1 {
                            for nx in -1..=1 {
                                w.ensure_chunk(cx + nx, 0, cz + nz);
                            }
                        }
                        w.settle_light(cx, cy, cz);
                        self.mesh = mesh::mesh_chunk(w, cx, cy, cz);
                        w.dirty[s] = false;
                        w.relit[s] = false;
                        let m = &self.mesh;
                        self.chunks[s] = Chunk {
                            meshed: true,
                            solid: word(m, 4),
                            blend: word(m, 12),
                            surfaces: word(m, 16),
                            tufts: word(m, 20),
                        };
                        let origin = [cx, cy, cz].map(|c| (c * CHUNK) as u32);
                        let (ptr, len) = (m.as_ptr() as usize as u32, m.len() as u32);
                        self.streamed = [s as u32, origin[0], origin[1], origin[2], ptr, len];
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Drop chunks far from (x, z), listing them for the client to free.
    pub fn evict(&mut self, x: f64, z: f64, reach: i32) {
        let lim = ((reach + 3) * CHUNK) as f64;
        self.evicted.clear();
        self.evicted.push(0);
        for (s, c) in self.chunks.iter_mut().enumerate() {
            let (cx, _, cz) = coords(s);
            let off = |c: i32, v: f64| (((c * CHUNK) + CHUNK / 2) as f64 - v).abs() > lim;
            if c.meshed && (off(cx, x) || off(cz, z)) {
                c.meshed = false;
                self.evicted.push(s as u32);
            }
        }
        self.evicted[0] = self.evicted.len() as u32 - 1;
    }

    /// Paint a texture (paint.rs) into `asset`.
    pub fn paint(&mut self, seed: u32, which: u32) {
        self.asset = paint::paint(seed, which);
    }

    /// Build the far land for this world into `asset`, and note its tiles.
    pub fn build_far(&mut self, w: &World) {
        self.asset = far::far_mesh(w);
        let b = &self.asset;
        self.tiles = (0..word(b, 0) as usize)
            .map(|i| {
                let at = 16 + i * 44;
                let f = |k: usize| f32::from_bits(word(b, at + k * 4)) as f64;
                let u = |k: usize| word(b, at + 20 + k * 4);
                let (cx, cz) = (u(4) as i32, u(5) as i32);
                Tile {
                    lo: [f(0), 0.0, f(1)],
                    hi: [f(2), f(4), f(3)],
                    first: u(0),
                    count: u(1),
                    first_tree: u(2),
                    trees: u(3),
                    column: (cx != i32::MIN).then_some((cx, cz)),
                }
            })
            .collect();
    }

    fn column_meshed(&self, cx: i32, cz: i32) -> bool {
        (0..WCY).all(|cy| slot_of(cx, cy, cz).is_some_and(|s| self.chunks[s].meshed))
    }

    /// Describe the frame seen by `player` on a `width` × `height` canvas.
    pub fn frame(&mut self, player: &Player, width: f64, height: f64, tod: f64, detail: &Detail) {
        let eye = player.eye();
        let cp = player.pitch.cos();
        let ahead = [player.yaw.sin() * cp, player.pitch.sin(), -player.yaw.cos() * cp];
        let view = look_at(eye, [0, 1, 2].map(|i| eye[i] + ahead[i]));
        let vp = mul(&perspective(width / height), &view);
        let planes = frustum(&vp);

        let hour = sky::hour(tod);
        let s = if hour.sun_elevation_deg >= 0.0 { hour.sun_dir } else { hour.light_dir };
        let mut f = std::mem::take(&mut self.frame);
        f.clear();
        let mut put = |v: &[f64]| f.extend(v.iter().map(|&x| (x as f32).to_bits()));
        put(&vp.map(f64::from));
        put(&invert(&vp).map(f64::from));
        put(&eye);
        put(&[view[0], view[4], view[8]].map(f64::from));
        put(&[view[1], view[5], view[9]].map(f64::from));
        put(&[hour.night]);
        put(&s);
        let k = &hour.sky;
        for c in [k.sun_color, k.amb_sky, k.amb_ground, k.zenith, k.middle, k.horizon, k.air, k.mist] {
            put(&c);
        }
        // The baked profile is north/east/south/west. Select its interpolated
        // sector from the actual light azimuth; x remains the elevation tangent.
        let horizontal = s[0].hypot(s[2]).max(1e-6);
        let mut azimuth = if hour.sun_elevation_deg >= 0.0 {
            hour.sun_azimuth_deg.to_radians()
        } else {
            s[0].atan2(-s[2])
        };
        if azimuth < 0.0 {
            azimuth += PI * 2.0;
        }
        let sector = (azimuth / (PI / 2.0)).clamp(0.0, 3.999_999);
        put(&[s[1] / horizontal, sector]);
        let tan = (FOV / 2.0).tan();
        put(&[2.0 * tan / height, height / (2.0 * tan)]);
        let counts = f.len();
        f.extend([0, 0, 0]);

        // Voxel chunks in reach and in view, nearest first. The far land stands
        // in beyond them.
        let (pcx, pcz) = ((eye[0] / 16.0).floor() as i32, (eye[2] / 16.0).floor() as i32);
        let near = |cx: i32, cz: i32| (cx - pcx).abs().max((cz - pcz).abs()) <= detail.reach;
        self.order.clear();
        for (slot, c) in self.chunks.iter().enumerate() {
            let (cx, cy, cz) = coords(slot);
            if !c.meshed || (c.solid == 0 && c.blend == 0 && c.tufts == 0) || !near(cx, cz) {
                continue;
            }
            let at = [cx, cy, cz].map(|v| (v * CHUNK) as f64);
            // Padded: rounded corners and boughs reach past the chunk box.
            if !visible(&planes, at.map(|v| v - 2.0), at.map(|v| v + 18.0)) {
                continue;
            }
            let d = (0..3).map(|i| (at[i] + 8.0 - eye[i]).powi(2)).sum();
            self.order.push((d, slot));
        }
        self.order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for &(_, slot) in &self.order {
            let c = self.chunks[slot];
            let (cx, _, cz) = coords(slot);
            let gap = |c: i32, v: f64| {
                let lo = (c * CHUNK) as f64;
                (lo - v).max(0.0).max(v - lo - CHUNK as f64)
            };
            let flat = gap(cx, eye[0]).hypot(gap(cz, eye[2]));
            // Farther chunks draw a leading share of their tufts, with broader blades.
            let (mut tufts, mut wide) = (0, 1.0);
            if detail.grass > 0.0 && flat <= detail.grass && c.tufts > 0 {
                let share = if flat < detail.grass * 0.25 {
                    1.0
                } else if flat < detail.grass * 0.55 {
                    0.6
                } else {
                    0.34
                };
                (tufts, wide) = ((c.tufts as f64 * share).ceil() as u32, 1.0 / share.sqrt());
            }
            f.extend([slot as u32, c.surfaces, c.solid, c.blend, tufts, (wide as f32).to_bits()]);
        }
        f[counts] = self.order.len() as u32;

        // Far tiles in view whose column the voxels do not cover.
        let mut shown = std::mem::take(&mut self.shown);
        shown.clear();
        shown.extend(self.tiles.iter().map(|t| {
            !t.column.is_some_and(|(cx, cz)| near(cx, cz) && self.column_meshed(cx, cz))
                && visible(&planes, t.lo, t.hi)
        }));
        // Tiles sit in order in both buffers, so neighbours share a draw call.
        runs(&shown, |i, j| {
            let (a, b) = (&self.tiles[i], &self.tiles[j]);
            f.extend([a.first, b.first + b.count - a.first]);
            f[counts + 1] += 1;
        });
        if detail.forest >= 1.0 {
            // Every tree, merged into runs along the buffer.
            runs(&shown, |i, j| {
                let (a, b) = (&self.tiles[i], &self.tiles[j]);
                let trees = b.first_tree + b.trees - a.first_tree;
                if trees > 0 {
                    f.extend([i as u32, trees]);
                    f[counts + 2] += 1;
                }
            });
        } else if detail.forest <= 0.0 {
            // At the lowest quality only the walkable world keeps its trees.
            shown.iter_mut().zip(&self.tiles).for_each(|(s, t)| *s &= t.column.is_some());
            runs(&shown, |i, j| {
                let (a, b) = (&self.tiles[i], &self.tiles[j]);
                let trees = b.first_tree + b.trees - a.first_tree;
                if trees > 0 {
                    f.extend([i as u32, trees]);
                    f[counts + 2] += 1;
                }
            });
        } else {
            // Part of the forest: a share of each tile's trees (their order in
            // the buffer is shuffled at build, so a prefix thins evenly).
            for (i, &on) in shown.iter().enumerate() {
                let t = &self.tiles[i];
                if !on || t.trees == 0 {
                    continue;
                }
                let n = if t.column.is_some() || detail.forest >= 1.0 {
                    t.trees
                } else {
                    ((t.trees as f64 * detail.forest).ceil() as u32).min(t.trees)
                };
                if n > 0 {
                    f.extend([i as u32, n]);
                    f[counts + 2] += 1;
                }
            }
        }
        self.shown = shown;
        self.frame = f;
    }
}

/// Call `run` with the first and last index of each unbroken stretch of `true`.
fn runs(on: &[bool], mut run: impl FnMut(usize, usize)) {
    let mut i = 0;
    while i < on.len() {
        if on[i] {
            let mut j = i;
            while j + 1 < on.len() && on[j + 1] {
                j += 1;
            }
            run(i, j);
            i = j;
        }
        i += 1;
    }
}

// ------------------------------------------------------------ matrices
// Column-major, as WebGL takes them; computed in f64 and stored as f32.

type Mat4 = [f32; 16];

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 0.0 {
        v.map(|c| c / len)
    } else {
        v
    }
}

fn look_at(eye: [f64; 3], center: [f64; 3]) -> Mat4 {
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let z = normalize([0, 1, 2].map(|i| eye[i] - center[i]));
    let x = normalize(cross([0.0, 1.0, 0.0], z));
    let y = cross(z, x);
    let dot = |a: [f64; 3]| a[0] * eye[0] + a[1] * eye[1] + a[2] * eye[2];
    [
        x[0], y[0], z[0], 0.0,
        x[1], y[1], z[1], 0.0,
        x[2], y[2], z[2], 0.0,
        -dot(x), -dot(y), -dot(z), 1.0,
    ]
    .map(|v| v as f32)
}

fn perspective(aspect: f64) -> Mat4 {
    let f = 1.0 / (FOV / 2.0).tan();
    let nf = 1.0 / (NEAR - FAR);
    let mut m = [0.0f32; 16];
    m[0] = (f / aspect) as f32;
    m[5] = f as f32;
    m[10] = ((FAR + NEAR) * nf) as f32;
    m[11] = -1.0;
    m[14] = (2.0 * FAR * NEAR * nf) as f32;
    m
}

fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut o = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] as f64 * b[c * 4 + k] as f64).sum::<f64>() as f32;
        }
    }
    o
}

/// The inverse by cofactors, or the identity if there is none.
fn invert(m: &Mat4) -> Mat4 {
    let m = m.map(f64::from);
    // The 3 × 3 minor left when row `r` and column `c` are struck out.
    let minor = |r: usize, c: usize| {
        let at = |i: usize, j: usize| {
            let (i, j) = (i + (i >= r) as usize, j + (j >= c) as usize);
            m[j * 4 + i]
        };
        at(0, 0) * (at(1, 1) * at(2, 2) - at(1, 2) * at(2, 1))
            - at(0, 1) * (at(1, 0) * at(2, 2) - at(1, 2) * at(2, 0))
            + at(0, 2) * (at(1, 0) * at(2, 1) - at(1, 1) * at(2, 0))
    };
    let mut adj = [0.0f64; 16];
    for c in 0..4 {
        for r in 0..4 {
            adj[c * 4 + r] = if (r + c) % 2 == 0 { minor(c, r) } else { -minor(c, r) };
        }
    }
    let det: f64 = (0..4).map(|k| m[k] * adj[k * 4]).sum();
    if det == 0.0 {
        let mut id = [0.0f32; 16];
        (0..4).for_each(|i| id[i * 5] = 1.0);
        return id;
    }
    adj.map(|v| (v / det) as f32)
}

/// The six planes of a view-projection matrix's frustum, normals inward.
fn frustum(m: &Mat4) -> [[f64; 4]; 6] {
    let m = m.map(f64::from);
    [(0, -1.0), (0, 1.0), (1, -1.0), (1, 1.0), (2, -1.0), (2, 1.0)].map(|(axis, sign)| {
        let p = [0, 1, 2, 3].map(|c| m[c * 4 + 3] + sign * m[c * 4 + axis]);
        let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        if len > 0.0 {
            p.map(|v| v / len)
        } else {
            p
        }
    })
}

/// Whether a box reaches inside every plane (testing its corner farthest along
/// each normal).
fn visible(planes: &[[f64; 4]; 6], lo: [f64; 3], hi: [f64; 3]) -> bool {
    planes.iter().all(|p| {
        let far = [0, 1, 2].map(|i| if p[i] >= 0.0 { hi[i] } else { lo[i] });
        p[0] * far[0] + p[1] * far[1] + p[2] * far[2] + p[3] >= 0.0
    })
}
