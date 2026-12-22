// The simulation: gravity, liquid flow, heat diffusion, phase change, fire, growth.
//
// Doctrine (from PERFORMANCE.md): the universe is a query, not a loop. Only cells that
// may change are processed — a worklist of queued cells plus a sparse set of hot cells.
// Nothing is simulated because the clock advanced; it is simulated because something
// happened near it.

use crate::blocks::*;
use crate::noise::hash01;
use crate::world::{neighbors6, World, AMBIENT_K};

const IGNITION_K: i16 = 520;
const MAX_QUEUE: usize = 200_000;

impl World {
    // ------------------------------------------------------------ small helpers
    #[inline]
    pub fn get_data(&self, x: i32, y: i32, z: i32) -> u8 {
        if y < 0 || y >= crate::world::WORLD_H {
            return 0;
        }
        let cx = x.div_euclid(crate::world::CHUNK);
        let cy = y.div_euclid(crate::world::CHUNK);
        let cz = z.div_euclid(crate::world::CHUNK);
        let lx = x.rem_euclid(crate::world::CHUNK) as usize;
        let ly = y.rem_euclid(crate::world::CHUNK) as usize;
        let lz = z.rem_euclid(crate::world::CHUNK) as usize;
        match self.chunk(cx, cy, cz) {
            Some(c) => c.data[crate::world::lidx(lx, ly, lz)],
            None => 0,
        }
    }

    #[inline]
    pub fn set_data(&mut self, x: i32, y: i32, z: i32, v: u8) {
        if y < 0 || y >= crate::world::WORLD_H {
            return;
        }
        let cx = x.div_euclid(crate::world::CHUNK);
        let cy = y.div_euclid(crate::world::CHUNK);
        let cz = z.div_euclid(crate::world::CHUNK);
        let lx = x.rem_euclid(crate::world::CHUNK) as usize;
        let ly = y.rem_euclid(crate::world::CHUNK) as usize;
        let lz = z.rem_euclid(crate::world::CHUNK) as usize;
        if let Some(c) = self.chunk_mut(cx, cy, cz) {
            c.data[crate::world::lidx(lx, ly, lz)] = v;
        }
    }

    #[inline]
    pub fn set_temp(&mut self, x: i32, y: i32, z: i32, t: i16) {
        let t = t.clamp(0, 3000);
        if y < 0 || y >= crate::world::WORLD_H {
            return;
        }
        let cx = x.div_euclid(crate::world::CHUNK);
        let cy = y.div_euclid(crate::world::CHUNK);
        let cz = z.div_euclid(crate::world::CHUNK);
        let lx = x.rem_euclid(crate::world::CHUNK) as usize;
        let ly = y.rem_euclid(crate::world::CHUNK) as usize;
        let lz = z.rem_euclid(crate::world::CHUNK) as usize;
        if let Some(c) = self.chunk_mut(cx, cy, cz) {
            let i = crate::world::lidx(lx, ly, lz);
            if (c.temp[i] as i32 - t as i32).abs() >= 2 {
                c.temp[i] = t;
            }
        }
        let key = (x, y, z);
        if (t as i32 - AMBIENT_K as i32).abs() > 2 {
            self.hot.insert(key);
        } else {
            self.hot.remove(&key);
        }
    }

    #[inline]
    pub fn enqueue(&mut self, x: i32, y: i32, z: i32) {
        if self.queued.len() >= MAX_QUEUE {
            return;
        }
        if y < 0 || y >= crate::world::WORLD_H {
            return;
        }
        self.queued.insert((x, y, z));
    }

    fn enqueue_area(&mut self, px: i32, pz: i32, r: i32) {
        // height_at is the analytic terrain surface; scan a generous band above
        // it so seas, lakes, tree canopies and player builds stay awake.
        let py = self.height_at(px, pz);
        for dy in -4..=16 {
            for dz in -r..=r {
                for dx in -r..=r {
                    self.enqueue(px + dx, py + dy, pz + dz);
                }
            }
        }
    }

    #[inline]
    fn adjacent_matches(&self, x: i32, y: i32, z: i32, target: u16) -> bool {
        for (nx, ny, nz) in neighbors6(x, y, z) {
            if self.get_block(nx, ny, nz) == target {
                return true;
            }
        }
        false
    }

    // ------------------------------------------------------------ the tick
    pub fn step(&mut self) {
        self.tick = self.tick.wrapping_add(1);

        // Keep the neighbourhood of the player alive.
        self.enqueue_area(self.px, self.pz, 2);

        let cells: Vec<(i32, i32, i32)> = self.queued.iter().cloned().collect();
        self.queued.clear();
        for (x, y, z) in cells {
            self.process_cell(x, y, z);
        }

        self.step_heat();

        // Sources hold their own temperature.
        let hot: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        for (x, y, z) in hot {
            let id = self.get_block(x, y, z);
            let t = match id {
                LAVA => 1300,
                FIRE => 900,
                _ => continue,
            };
            self.set_temp(x, y, z, t);
        }
    }

    fn process_cell(&mut self, x: i32, y: i32, z: i32) {
        let id = self.get_block(x, y, z);
        if id == AIR {
            return;
        }
        let m = mat(id);

        match id {
            FIRE => self.process_fire(x, y, z),
            LAVA => self.process_lava(x, y, z),
            WATER | STEAM => self.process_water(x, y, z, id),
            _ => {}
        }

        if m.gravity {
            self.process_gravity(x, y, z, id);
        }
        if m.plant {
            self.process_plant(x, y, z, id);
        }

        // Ignition by adjacency and temperature.
        if m.flammable > 0 && self.get_temp(x, y, z) >= IGNITION_K {
            if self.adjacent_matches(x, y, z, FIRE) || self.adjacent_matches(x, y, z, LAVA) {
                self.ignite(x, y, z);
                return;
            }
        }

        self.process_phase(x, y, z, id);
    }

    // ------------------------------------------------------------ gravity
    fn process_gravity(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let below = self.get_block(x, y - 1, z);
        if below == AIR || below == WATER || below == STEAM || below == LAVA {
            self.set_block(x, y - 1, z, id);
            self.set_block(x, y, z, below);
            self.enqueue(x, y - 1, z);
            self.enqueue(x, y, z);
            for (nx, ny, nz) in neighbors6(x, y - 1, z) {
                self.enqueue(nx, ny, nz);
            }
        }
    }

    // ------------------------------------------------------------ liquids
    fn process_water(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if id == STEAM {
            // Rise and dissipate.
            let above = self.get_block(x, y + 1, z);
            if above == AIR && hash01(self.seed ^ 0xcccc, x, y, z) < 0.5 {
                self.set_block(x, y + 1, z, STEAM);
                self.set_block(x, y, z, AIR);
                self.enqueue(x, y + 1, z);
            } else if hash01(self.seed ^ 0xcccd, x, y, z) < 0.02 {
                self.set_block(x, y, z, AIR);
            }
            return;
        }

        // Water meeting lava makes stone and steam.
        for (nx, ny, nz) in neighbors6(x, y, z) {
            if self.get_block(nx, ny, nz) == LAVA {
                self.set_block(nx, ny, nz, STONE);
                self.set_block(x, y, z, STEAM);
                self.enqueue(nx, ny, nz);
                return;
            }
        }

        let dist = self.get_data(x, y, z);
        let below = self.get_block(x, y - 1, z);
        if below == AIR || below == STEAM {
            self.set_block(x, y - 1, z, WATER);
            self.set_data(x, y - 1, z, dist);
            self.set_block(x, y, z, AIR);
            self.enqueue(x, y - 1, z);
            self.enqueue(x, y, z);
            return;
        }
        // Spread sideways, losing one unit of pressure per cell.
        if dist >= 6 {
            return;
        }
        let start = (hash01(self.seed ^ 0xbbbb, x, y, z + self.tick as i32) * 4.0) as usize;
        for k in 0..4 {
            let d = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)][(start + k) % 4];
            let nx = x + d.0;
            let nz = z + d.1;
            let nid = self.get_block(nx, y, nz);
            if nid == AIR || nid == STEAM {
                self.set_block(nx, y, nz, WATER);
                self.set_data(nx, y, nz, dist + 1);
                self.set_block(x, y, z, AIR);
                self.enqueue(nx, y, nz);
                self.enqueue(x, y, z);
                return;
            }
        }
    }

    fn process_lava(&mut self, x: i32, y: i32, z: i32) {
        // Lava is viscous: it flows on every third tick.
        if self.tick % 3 != 0 {
            return;
        }
        self.set_temp(x, y, z, 1300);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            let nid = self.get_block(nx, ny, nz);
            if MATS[nid as usize].flammable > 0 {
                self.ignite(nx, ny, nz);
            }
            if nid == WATER {
                self.set_block(nx, ny, nz, STEAM);
                self.set_block(x, y, z, STONE);
                self.enqueue(nx, ny, nz);
                return;
            }
        }
        let below = self.get_block(x, y - 1, z);
        if below == AIR || below == WATER {
            self.set_block(x, y - 1, z, LAVA);
            self.set_block(x, y, z, AIR);
            self.enqueue(x, y - 1, z);
        }
    }

    // ------------------------------------------------------------ fire
    fn ignite(&mut self, x: i32, y: i32, z: i32) {
        self.set_block(x, y, z, FIRE);
        self.set_data(x, y, z, 0);
        self.set_temp(x, y, z, 900);
        self.enqueue(x, y, z);
    }

    fn process_fire(&mut self, x: i32, y: i32, z: i32) {
        self.set_temp(x, y, z, 900);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            let nt = self.get_temp(nx, ny, nz).saturating_add(250);
            self.set_temp(nx, ny, nz, nt);
            let nid = self.get_block(nx, ny, nz);
            if MATS[nid as usize].flammable > 0 && nid != FIRE {
                self.ignite(nx, ny, nz);
            }
            if nid == WATER {
                // Extinguish.
                self.set_block(x, y, z, AIR);
                self.set_block(nx, ny, nz, STEAM);
                self.enqueue(x, y, z);
                self.enqueue(nx, ny, nz);
                return;
            }
        }
        let age = self.get_data(x, y, z).saturating_add(1);
        if age > 24 {
            let r = hash01(self.seed ^ 0xdddd, x, y, z);
            let remain = if r < 0.25 { ASH } else { AIR };
            self.set_block(x, y, z, remain);
            self.hot.remove(&(x, y, z));
        } else {
            self.set_data(x, y, z, age);
            self.enqueue(x, y, z);
        }
    }

    // ------------------------------------------------------------ heat
    fn step_heat(&mut self) {
        let cells: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        let mut updates: Vec<(i32, i32, i32, i16)> = Vec::new();
        for (x, y, z) in cells {
            let t = self.get_temp(x, y, z);
            let c = MATS[self.get_block(x, y, z) as usize].conductivity as f32;
            for (nx, ny, nz) in neighbors6(x, y, z) {
                let nt = self.get_temp(nx, ny, nz);
                let nc = MATS[self.get_block(nx, ny, nz) as usize].conductivity as f32;
                let k = (c + nc) / 2.0 / 255.0 * 0.6;
                let d = (t as f32 - nt as f32) * k;
                if d.abs() < 0.5 {
                    continue;
                }
                updates.push((nx, ny, nz, (nt as f32 + d).round() as i16));
                updates.push((x, y, z, (t as f32 - d).round() as i16));
            }
        }
        for (x, y, z, t) in updates {
            self.set_temp(x, y, z, t);
        }
        let all: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        for (x, y, z) in all {
            let t = self.get_temp(x, y, z);
            if (t as i32 - AMBIENT_K as i32).abs() <= 2 {
                self.hot.remove(&(x, y, z));
            } else {
                self.enqueue(x, y, z);
            }
        }
    }

    // ------------------------------------------------------------ phase change
    fn process_phase(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let t = self.get_temp(x, y, z);
        let to = match id {
            WATER if t >= 373 => Some(STEAM),
            WATER if t <= 270 => Some(ICE),
            ICE if t >= 274 => Some(WATER),
            SNOW if t >= 274 => Some(WATER),
            STEAM if t <= 368 => Some(WATER),
            STONE | COBBLE if t >= 1500 => Some(LAVA),
            LAVA if t <= 1150 => Some(STONE),
            _ => None,
        };
        if let Some(nid) = to {
            self.set_block(x, y, z, nid);
            self.enqueue(x, y, z);
        }
    }

    // ------------------------------------------------------------ growth
    fn process_plant(&mut self, x: i32, y: i32, z: i32, id: u16) {
        // Conditions: light, water nearby, and a solid/soil block below (for ground plants).
        let light = self.get_light(x, y, z);
        if light < 8 {
            return;
        }
        let stage = match id {
            SEED => 0,
            PLANT1 => 1,
            PLANT2 => 2,
            TALLGRASS => 3,
            _ => return,
        };
        if stage >= 3 {
            return;
        }
        let counter = self.get_data(x, y, z).saturating_add(1);
        if counter < 20 {
            self.set_data(x, y, z, counter);
            return;
        }
        let near_water = self.adjacent_matches(x, y, z, WATER) || self.get_block(x, y, z + 1) == WATER;
        if !near_water && !self.adjacent_matches(x, y, z, DIRT) && !self.adjacent_matches(x, y, z, GRASS) {
            self.set_data(x, y, z, 0);
            return;
        }
        let next = match id {
            SEED => PLANT1,
            PLANT1 => PLANT2,
            PLANT2 => TALLGRASS,
            _ => return,
        };
        self.set_block(x, y, z, next);
        self.set_data(x, y, z, 0);
        self.enqueue(x, y, z);
        // Spread.
        if next == TALLGRASS {
            let start = (hash01(self.seed ^ 0xeeee, x, y, z) * 4.0) as usize;
            for k in 0..4 {
                let d = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)][(start + k) % 4];
                let nx = x + d.0;
                let nz = z + d.1;
                if self.get_block(nx, y, nz) == AIR && self.get_block(nx, y - 1, nz) == GRASS {
                    self.set_block(nx, y, nz, SEED);
                    self.enqueue(nx, y, nz);
                    break;
                }
            }
        }
    }
}
