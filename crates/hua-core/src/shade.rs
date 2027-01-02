// Sun shadows, settled per vertex when a chunk is meshed.
//
// Four cardinal horizon tangents are baked per vertex (north, east, south,
// west). The frame's real solar azimuth selects and interpolates between them
// in the shader. Two bytes hold all four values as nibbles, so the existing
// mesh, tuft, far-vertex and far-tree ABI strides do not change.

use crate::blocks::*;
use crate::world::{World, CHUNK, WCX, WORLD_H};

/// Columns across the world, which is square.
const SPAN: i32 = WCX * CHUNK;
const HALF: i32 = SPAN / 2;

/// Distances, in blocks, at which the line to the sun is tested.
const STEPS: [f32; 12] = [1.1, 2.1, 3.3, 4.7, 6.4, 8.5, 11.0, 14.0, 18.0, 23.0, 30.0, 40.0];
/// Cardinal directions in world coordinates: north (-z), east (+x), south
/// (+z), west (-x). This order is also the shader's azimuth interpolation order.
pub const HORIZON_DIRECTIONS: [(f32, f32); 4] = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];

/// Pack four horizon tangents (0..2) into two bytes, four bits per tangent.
/// The shader decodes with the same 0..15 -> 0..2 mapping.
pub fn pack_horizons(h: [f32; 4]) -> [u8; 2] {
    let q = h.map(|v| (v.clamp(0.0, 2.0) * 7.5).round() as u8);
    [q[0] | (q[1] << 4), q[2] | (q[3] << 4)]
}

#[inline]
fn casts(mats: &[Mat], id: u16) -> bool {
    crate::blocks::mat(mats, id).opaque || id == LEAVES
}

#[inline]
fn column(x: i32, z: i32) -> Option<usize> {
    let (i, j) = (x + HALF, z + HALF);
    ((0..SPAN).contains(&i) && (0..SPAN).contains(&j)).then(|| (i + j * SPAN) as usize)
}

impl World {
    /// Every column's shade from the land and the composed trees worldgen will
    /// place. Grown trees update this field through `set_block`/`note_shade`.
    pub fn init_shade(&mut self) {
        let mut shade = vec![0u8; (SPAN * SPAN) as usize];
        for z in -HALF..HALF {
            for x in -HALF..HALF {
                shade[column(x, z).unwrap()] = (self.height_at(x, z) + 1) as u8;
            }
        }
        for z in -HALF..HALF {
            for x in -HALF..HALF {
                let Some(t) = self.tree_at(x, z) else { continue };
                let r = if t.broad { 2 } else { (t.height / 4).min(3) };
                for dz in -r..=r {
                    for dx in -r..=r {
                        let Some(c) = column(x + dx, z + dz) else { continue };
                        let fall = dx.abs().max(dz.abs()) * if t.broad { 1 } else { t.height / 4 };
                        let top = (t.ground + t.height + 2 - fall).clamp(0, WORLD_H) as u8;
                        shade[c] = shade[c].max(top);
                    }
                }
            }
        }
        self.shade = shade;
    }

    fn column_top(&self, x: i32, z: i32) -> u8 {
        (0..WORLD_H).rev().find(|&y| casts(&self.mats, self.get_block(x, y, z))).map_or(0, |y| (y + 1) as u8)
    }

    /// One past the highest cell of a column that casts shade: all above is open.
    pub fn shade_top(&self, x: i32, z: i32) -> i32 {
        column(x, z).map_or(0, |c| self.shade[c] as i32)
    }

    /// Take the shade of a generated (or restored) chunk column from its blocks.
    pub fn shade_column(&mut self, cx: i32, cz: i32) {
        for z in cz * CHUNK..(cz + 1) * CHUNK {
            for x in cx * CHUNK..(cx + 1) * CHUNK {
                if let Some(c) = column(x, z) {
                    self.shade[c] = self.column_top(x, z);
                }
            }
        }
    }

    /// A cell changed. True if the column now casts a different shadow.
    pub fn note_shade(&mut self, x: i32, y: i32, z: i32) -> bool {
        let Some(c) = column(x, z) else { return false };
        let old = self.shade[c];
        let top = (y + 1) as u8;
        if casts(&self.mats, self.get_block(x, y, z)) {
            self.shade[c] = old.max(top);
        } else if old == top {
            self.shade[c] = self.column_top(x, z);
        }
        self.shade[c] != old
    }

    #[inline]
    fn top_at(&self, x: i32, z: i32) -> f32 {
        column(x, z).map_or(0.0, |c| self.shade[c] as f32)
    }

    /// Height of the shade-casting surface, interpolated between column centres.
    pub fn top(&self, x: f32, z: f32) -> f32 {
        let (fx, fz) = (x - 0.5, z - 0.5);
        let (i, j) = (fx.floor(), fz.floor());
        let (u, v) = (fx - i, fz - j);
        let (i, j) = (i as i32, j as i32);
        let a = self.top_at(i, j) * (1.0 - u) + self.top_at(i + 1, j) * u;
        let b = self.top_at(i, j + 1) * (1.0 - u) + self.top_at(i + 1, j + 1) * u;
        a + (b - a) * v
    }

    /// Packed tangents towards north, east, south and west. The rays are axis
    /// aligned, so this is deterministic arithmetic and needs no solar libm on
    /// the STATE path. The presentation layer chooses the direction from the
    /// actual sun azimuth.
    pub fn horizons(&self, p: [f32; 3]) -> [u8; 2] {
        let h = HORIZON_DIRECTIONS.map(|(dx, dz)| {
            STEPS.iter().fold(0.0f32, |rise, &t| {
                rise.max((self.top(p[0] + dx * t, p[2] + dz * t) - 0.8 - p[1]) / t)
            })
        });
        pack_horizons(h)
    }
}
