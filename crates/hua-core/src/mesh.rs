// Chunk mesher: face culling, baked ambient occlusion, baked light, atlas UVs.
//
// Output layout (all little-endian):
//   u32 solid_verts, u32 solid_indices, u32 blend_verts, u32 blend_indices
//   solid vertices (16 B each), solid indices (u32 each),
//   blend vertices (16 B each), blend indices (u32 each)
//
// Vertex (16 B):
//   0 u8 px, 1 u8 py, 2 u8 pz, 3 pad,
//   4 i8 nx, 5 i8 ny, 6 i8 nz, 7 pad,
//   8 u8 tile, 9 u8 u, 10 u8 v, 11 pad,
//   12 u8 r, 13 u8 g, 14 u8 b, 15 u8 a      (a brightness multiplier; albedo is in the atlas)

use crate::blocks::*;
use crate::world::{lidx, World, CHUNK};

pub const VERTEX_STRIDE: usize = 16;

#[derive(Clone, Copy)]
struct Face {
    n: (i32, i32, i32),
    /// four corner offsets, CCW seen from outside
    c: [(i32, i32, i32); 4],
    /// which axis is "up" for tile orientation (0=x,1=y,2=z)
    top: bool,
}

const FACES: [Face; 6] = [
    Face { n: (1, 0, 0), c: [(1, 0, 1), (1, 0, 0), (1, 1, 0), (1, 1, 1)], top: false },
    Face { n: (0, 1, 0), c: [(0, 1, 1), (1, 1, 1), (1, 1, 0), (0, 1, 0)], top: true },
    Face { n: (0, 0, 1), c: [(0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)], top: false },
    Face { n: (-1, 0, 0), c: [(0, 0, 0), (0, 0, 1), (0, 1, 1), (0, 1, 0)], top: false },
    Face { n: (0, -1, 0), c: [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1)], top: false },
    Face { n: (0, 0, -1), c: [(1, 0, 0), (0, 0, 0), (0, 1, 0), (1, 1, 0)], top: false },
];

#[inline]
fn uv(i: usize) -> (u8, u8) {
    const UV: [(u8, u8); 4] = [(0, 0), (1, 0), (1, 1), (0, 1)];
    UV[i]
}

/// Neighbour cache spans local coords -2..=17 (20^3) so face neighbours and
/// AO taps at chunk borders are plain array reads, not world lookups.
const HALO: usize = 20;

#[inline]
fn hidx(lx: i32, ly: i32, lz: i32) -> usize {
    (((ly + 2) as usize) * HALO + ((lz + 2) as usize)) * HALO + ((lx + 2) as usize)
}

/// Ambient occlusion for one vertex of a face, sampled from the opaque cache.
#[inline]
fn ao_for(opaque: &[bool], lx: i32, ly: i32, lz: i32, f: &Face, corner: (i32, i32, i32)) -> u8 {
    // The air cell whose neighbourhood we sample (local coords).
    let ax = lx + f.n.0;
    let ay = ly + f.n.1;
    let az = lz + f.n.2;
    // The two tangent axes of this face.
    let (a1, a2) = match f.n.0.abs() {
        1 => (1usize, 2usize),
        _ => match f.n.1.abs() {
            1 => (0usize, 2usize),
            _ => (0usize, 1usize),
        },
    };
    let c = [corner.0, corner.1, corner.2];
    let s1 = if c[a1] == 1 { 1i32 } else { -1 };
    let s2 = if c[a2] == 1 { 1i32 } else { -1 };
    let mut d1 = [0i32; 3];
    let mut d2 = [0i32; 3];
    let mut dc = [0i32; 3];
    d1[a1] = s1;
    d2[a2] = s2;
    dc[a1] = s1;
    dc[a2] = s2;
    let o1 = opaque[hidx(ax + d1[0], ay + d1[1], az + d1[2])] as u8;
    let o2 = opaque[hidx(ax + d2[0], ay + d2[1], az + d2[2])] as u8;
    let oc = opaque[hidx(ax + dc[0], ay + dc[1], az + dc[2])] as u8;
    if o1 != 0 && o2 != 0 {
        0
    } else {
        3 - (o1 + o2 + oc)
    }
}

#[inline]
fn push_vertex(
    out: &mut Vec<u8>,
    px: u8,
    py: u8,
    pz: u8,
    nx: i8,
    ny: i8,
    nz: i8,
    tile: u8,
    u: u8,
    v: u8,
    bright: u8,
    alpha: u8,
) {
    out.push(px);
    out.push(py);
    out.push(pz);
    out.push(0);
    out.push(nx as u8);
    out.push(ny as u8);
    out.push(nz as u8);
    out.push(0);
    out.push(tile);
    out.push(u);
    out.push(v);
    out.push(0);
    out.push(bright);
    out.push(bright);
    out.push(bright);
    out.push(alpha);
}

/// Opacity for blended materials; solid materials are fully opaque.
#[inline]
fn blend_alpha(id: u16) -> u8 {
    match id {
        WATER => 165,
        GLASS => 80,
        ICE => 205,
        _ => 255,
    }
}

#[inline]
fn bright(light: u8, emissive: u8, ao: u8) -> u8 {
    let l = if emissive > light { emissive } else { light };
    let lf = 0.18 + 0.82 * (l as f32 / 15.0);
    let aof = [0.45f32, 0.68, 0.85, 1.0][ao as usize];
    (lf * aof * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Two intersecting diagonal quads for a plant cell, emitted in both windings
/// so the cutout blade is visible from every side under backface culling.
#[allow(clippy::too_many_arguments)]
fn push_cross_quad(
    out_v: &mut Vec<u8>,
    out_i: &mut Vec<u8>,
    lx: i32,
    ly: i32,
    lz: i32,
    tile: u8,
    bright: u8,
) {
    const PLANES: [[(u8, u8, u8); 4]; 2] = [
        [(0, 0, 0), (1, 0, 1), (1, 1, 1), (0, 1, 0)],
        [(1, 0, 0), (0, 0, 1), (0, 1, 1), (1, 1, 0)],
    ];
    for corners in PLANES {
        let base = (out_v.len() / VERTEX_STRIDE) as u32;
        for (k, c) in corners.iter().enumerate() {
            let (u, v) = uv(k);
            push_vertex(
                out_v,
                (lx as u8) + c.0,
                (ly as u8) + c.1,
                (lz as u8) + c.2,
                0,
                1,
                0,
                tile,
                u,
                v,
                bright,
                255,
            );
        }
        for o in [0u32, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2] {
            out_i.extend_from_slice(&(base + o).to_le_bytes());
        }
    }
}

/// Mesh one chunk into a byte buffer. Returns the buffer (empty if the chunk is absent).
pub fn mesh_chunk(w: &World, cx: i32, cy: i32, cz: i32) -> Vec<u8> {
    let mut solid_v: Vec<u8> = Vec::new();
    let mut solid_i: Vec<u8> = Vec::new();
    let mut blend_v: Vec<u8> = Vec::new();
    let mut blend_i: Vec<u8> = Vec::new();

    let chunk = match w.chunk(cx, cy, cz) {
        Some(c) => c,
        None => {
            let mut h = Vec::with_capacity(16);
            h.extend_from_slice(&0u32.to_le_bytes());
            h.extend_from_slice(&0u32.to_le_bytes());
            h.extend_from_slice(&0u32.to_le_bytes());
            h.extend_from_slice(&0u32.to_le_bytes());
            return h;
        }
    };

    let base_x = cx * CHUNK;
    let base_y = cy * CHUNK;
    let base_z = cz * CHUNK;

    // Neighbour cache: interior copied from the chunk itself (free), only the
    // two-cell halo shell pays world lookups. A wholly empty chunk returns
    // before the halo fill — it has no faces of its own.
    let mut ids = vec![AIR; HALO * HALO * HALO];
    let mut opaque = vec![false; HALO * HALO * HALO];
    let mut any = false;
    for ly in 0..16i32 {
        for lz in 0..16i32 {
            for lx in 0..16i32 {
                let id = chunk.blocks[lidx(lx as usize, ly as usize, lz as usize)];
                if id != AIR {
                    any = true;
                }
                let h = hidx(lx, ly, lz);
                ids[h] = id;
                opaque[h] = MATS[id as usize].opaque;
            }
        }
    }
    if !any {
        let mut h = Vec::with_capacity(16);
        for _ in 0..4 {
            h.extend_from_slice(&0u32.to_le_bytes());
        }
        return h;
    }
    for hy in -2i32..18 {
        for hz in -2i32..18 {
            for hx in -2i32..18 {
                if (0..16).contains(&hx) && (0..16).contains(&hy) && (0..16).contains(&hz) {
                    continue;
                }
                let id = w.get_block(base_x + hx, base_y + hy, base_z + hz);
                let h = hidx(hx, hy, hz);
                ids[h] = id;
                opaque[h] = MATS[id as usize].opaque;
            }
        }
    }

    for ly in 0..16i32 {
        for lz in 0..16i32 {
            for lx in 0..16i32 {
                let idx = lidx(lx as usize, ly as usize, lz as usize);
                let id = chunk.blocks[idx];
                if id == AIR {
                    continue;
                }
                let m = mat(id);
                let bx = base_x + lx;
                let by = base_y + ly;
                let bz = base_z + lz;
                let blend = m.blend;

                if m.plant {
                    let light = w.get_light(bx, by, bz);
                    push_cross_quad(
                        &mut blend_v,
                        &mut blend_i,
                        lx,
                        ly,
                        lz,
                        m.tile_top,
                        bright(light, m.emissive, 3),
                    );
                    continue;
                }

                for f in FACES.iter() {
                    let nx = bx + f.n.0;
                    let ny = by + f.n.1;
                    let nz = bz + f.n.2;
                    let nid = ids[hidx(lx + f.n.0, ly + f.n.1, lz + f.n.2)];
                    if !draw_face(id, nid) {
                        continue;
                    }
                    let tile = if f.top {
                        m.tile_top
                    } else if f.n.1 == -1 {
                        m.tile_bottom
                    } else {
                        m.tile_side
                    };
                    let light = w.get_light(nx, ny, nz);
                    let (vv, ii) = if blend {
                        (&mut blend_v, &mut blend_i)
                    } else {
                        (&mut solid_v, &mut solid_i)
                    };
                    let base = (vv.len() / VERTEX_STRIDE) as u32;
                    for k in 0..4 {
                        let c = f.c[k];
                        let (u, v) = uv(k);
                        let ao = ao_for(&opaque, lx, ly, lz, f, c);
                        let px = (lx + c.0) as u8;
                        let py = (ly + c.1) as u8;
                        let pz = (lz + c.2) as u8;
                        push_vertex(
                            vv,
                            px,
                            py,
                            pz,
                            f.n.0 as i8,
                            f.n.1 as i8,
                            f.n.2 as i8,
                            tile,
                            u,
                            v,
                            bright(light, m.emissive, ao),
                            if blend { blend_alpha(id) } else { 255 },
                        );
                    }
                    let order = [0u32, 1, 2, 0, 2, 3];
                    for o in order {
                        ii.extend_from_slice(&(base + o).to_le_bytes());
                    }
                }
            }
        }
    }

    let sv = (solid_v.len() / VERTEX_STRIDE) as u32;
    let si = (solid_i.len() / 4) as u32;
    let bv = (blend_v.len() / VERTEX_STRIDE) as u32;
    let bi = (blend_i.len() / 4) as u32;

    let mut out = Vec::with_capacity(16 + solid_v.len() + solid_i.len() + blend_v.len() + blend_i.len());
    out.extend_from_slice(&sv.to_le_bytes());
    out.extend_from_slice(&si.to_le_bytes());
    out.extend_from_slice(&bv.to_le_bytes());
    out.extend_from_slice(&bi.to_le_bytes());
    out.extend_from_slice(&solid_v);
    out.extend_from_slice(&solid_i);
    out.extend_from_slice(&blend_v);
    out.extend_from_slice(&blend_i);
    out
}
