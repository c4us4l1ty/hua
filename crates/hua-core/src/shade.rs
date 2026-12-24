// Sun shadows, settled per vertex when a chunk is meshed.
//
// The sun rises in the west (-x) and sets in the east (+x), leaning south, so a
// point's shadow through the whole day follows from two numbers: how high the
// land and trees stand towards sunrise, and towards sunset. Each is kept as the
// tangent of that horizon angle; the shaders compare it with the sun's.

use crate::blocks::*;
use crate::world::{World, CHUNK, WCX, WORLD_H};

/// Columns across the world, which is square.
const SPAN: i32 = WCX * CHUNK;
const HALF: i32 = SPAN / 2;

/// Distances, in blocks, at which the line to the sun is tested.
const STEPS: [f32; 12] = [1.1, 2.1, 3.3, 4.7, 6.4, 8.5, 11.0, 14.0, 18.0, 23.0, 30.0, 40.0];
/// How far the sun's path leans south (z per unit x); `sky.rs` lights with the same.
pub const SUN_LEAN: f32 = 0.45;

#[inline]
fn casts(id: u16) -> bool {
    MATS[id as usize].opaque || id == LEAVES
}

#[inline]
fn column(x: i32, z: i32) -> Option<usize> {
    let (i, j) = (x + HALF, z + HALF);
    ((0..SPAN).contains(&i) && (0..SPAN).contains(&j)).then(|| (i + j * SPAN) as usize)
}

impl World {
    /// Every column's shade from the land and the trees it will grow, so that
    /// shadows are right before their casters are generated.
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
        (0..WORLD_H).rev().find(|&y| casts(self.get_block(x, y, z))).map_or(0, |y| (y + 1) as u8)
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
        if casts(self.get_block(x, y, z)) {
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

    /// Tangents of the horizon towards sunrise and sunset, as bytes (255 = 2.0).
    pub fn horizons(&self, p: [f32; 3]) -> [u8; 2] {
        let k = 1.0 / (1.0 + SUN_LEAN * SUN_LEAN).sqrt();
        [-1.0f32, 1.0].map(|side| {
            let (dx, dz) = (side * k, SUN_LEAN * k);
            let rise = STEPS
                .iter()
                .fold(0.0f32, |rise, &t| rise.max((self.top(p[0] + dx * t, p[2] + dz * t) - 0.8 - p[1]) / t));
            (rise.min(2.0) * 127.5) as u8
        })
    }
}
