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
/// Exchanges smaller than this are let be, which bounds how far warmth creeps.
const FLOOR: f32 = 0.5;
const MAX_QUEUE: usize = 200_000;
const MAX_EVENTS: usize = 256;
/// How near (in blocks) a change must be to count as witnessed.
const WITNESS: i32 = 24;

/// Why something became something else.
pub mod cause {
    pub const HEAT: u8 = 1;
    pub const COLD: u8 = 2;
    /// Water met lava.
    pub const MEET: u8 = 3;
    pub const KINDLE: u8 = 4;
    /// Fire used up its fuel.
    pub const SPENT: u8 = 5;
    pub const QUENCH: u8 = 6;
    pub const GROW: u8 = 7;
    pub const DISPERSE: u8 = 8;
}

/// One transformation the laws performed. Nothing scripts these: the journal
/// only ever hears about changes the simulation actually made.
#[derive(Clone, Copy)]
pub struct Event {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub from: u8,
    pub to: u8,
    pub cause: u8,
}

/// What matter of this kind turns into at this temperature, and why.
fn phase(id: u16, t: i16) -> Option<(u16, u8)> {
    match id {
        WATER if t >= 373 => Some((STEAM, cause::HEAT)),
        WATER if t <= 270 => Some((ICE, cause::COLD)),
        ICE | SNOW if t >= 274 => Some((WATER, cause::HEAT)),
        STEAM if t <= 368 => Some((WATER, cause::COLD)),
        STONE | COBBLE if t >= 1500 => Some((LAVA, cause::HEAT)),
        LAVA if t <= 1150 => Some((STONE, cause::COLD)),
        _ => None,
    }
}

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

    /// Whether a cell is part of the world that is here to be changed.
    #[inline]
    fn resident(&self, x: i32, y: i32, z: i32) -> bool {
        use crate::world::CHUNK;
        self.chunk(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)).is_some()
    }

    /// Note a cell's temperature without making it a source of heat flow.
    #[inline]
    fn put_temp(&mut self, x: i32, y: i32, z: i32, t: i16) {
        use crate::world::{lidx, CHUNK};
        if let Some(c) = self.chunk_mut(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)) {
            let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
            c.temp[i] = t;
        }
    }

    #[inline]
    pub fn set_temp(&mut self, x: i32, y: i32, z: i32, t: i16) {
        if self.write_temp(x, y, z, t) {
            self.hot.insert((x, y, z));
        } else {
            self.hot.remove(&(x, y, z));
        }
    }

    /// `set_temp` for a cell already on the warm list.
    fn rewarm(&mut self, (x, y, z): (i32, i32, i32), t: i16) {
        if !self.write_temp(x, y, z, t) {
            self.hot.remove(&(x, y, z));
        }
    }

    /// Store a temperature; returns whether it is far enough from the air's to
    /// keep the cell on the warm list.
    fn write_temp(&mut self, x: i32, y: i32, z: i32, t: i16) -> bool {
        let t = t.clamp(0, 3000);
        if y < 0 || y >= crate::world::WORLD_H {
            return false;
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
        (t as i32 - AMBIENT_K as i32).abs() > 2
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

    /// Change a cell as a consequence of a law, and remember that it happened.
    fn transform(&mut self, x: i32, y: i32, z: i32, to: u16, cause: u8) {
        let from = self.set_block(x, y, z, to);
        if from != to
            && self.events.len() < MAX_EVENTS
            && (x - self.px).abs() <= WITNESS
            && (z - self.pz).abs() <= WITNESS
        {
            self.events.push(Event { x, y, z, from: from as u8, to: to as u8, cause });
        }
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

        // A cell that moved or changed above is no longer `id`: applying `id`'s
        // laws to what is left behind would make matter out of nothing.
        if self.get_block(x, y, z) != id {
            return;
        }
        if m.gravity {
            self.process_gravity(x, y, z, id);
            if self.get_block(x, y, z) != id {
                return;
            }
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
            self.process_steam(x, y, z);
            return;
        }

        // Water meeting lava makes stone and steam.
        for (nx, ny, nz) in neighbors6(x, y, z) {
            if self.get_block(nx, ny, nz) == LAVA {
                self.transform(nx, ny, nz, STONE, cause::MEET);
                self.transform(x, y, z, STEAM, cause::MEET);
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
            // Beyond the edge of the world there is nowhere to go.
            if (nid == AIR || nid == STEAM) && self.resident(nx, y, nz) {
                self.set_block(nx, y, nz, WATER);
                self.set_data(nx, y, nz, dist + 1);
                self.set_block(x, y, z, AIR);
                self.enqueue(nx, y, nz);
                self.enqueue(x, y, z);
                return;
            }
        }
    }

    /// Steam rises and thins away, losing a degree a tick. Once it is below
    /// the boil it falls back as water (`process_phase`).
    fn process_steam(&mut self, x: i32, y: i32, z: i32) {
        self.enqueue(x, y, z);
        // It climbs one cell a tick: a cell it has just reached waits.
        let now = (self.tick & 0x7f) as u8;
        if self.get_data(x, y, z) == now {
            return;
        }
        let t = self.get_temp(x, y, z) - 1;
        let salt = self.seed ^ self.tick.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        if self.get_block(x, y + 1, z) == AIR && hash01(salt ^ 0xcccc, x, y, z) < 0.5 {
            self.set_block(x, y + 1, z, STEAM);
            self.set_block(x, y, z, AIR);
            self.set_data(x, y + 1, z, now);
            self.put_temp(x, y + 1, z, t);
            self.enqueue(x, y + 1, z);
        } else if hash01(salt ^ 0xcccd, x, y, z) < 0.02 {
            self.transform(x, y, z, AIR, cause::DISPERSE);
        } else {
            self.put_temp(x, y, z, t);
        }
    }

    fn process_lava(&mut self, x: i32, y: i32, z: i32) {
        self.set_temp(x, y, z, 1300);
        // Lava is viscous: it flows on every third tick, and waits for its turn.
        if self.tick % 3 != 0 {
            self.enqueue(x, y, z);
            return;
        }
        for (nx, ny, nz) in neighbors6(x, y, z) {
            let nid = self.get_block(nx, ny, nz);
            if MATS[nid as usize].flammable > 0 {
                self.ignite(nx, ny, nz);
            }
            if nid == WATER {
                self.transform(nx, ny, nz, STEAM, cause::MEET);
                self.transform(x, y, z, STONE, cause::MEET);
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
        self.transform(x, y, z, FIRE, cause::KINDLE);
        self.set_data(x, y, z, 0);
        self.set_temp(x, y, z, 900);
        self.enqueue(x, y, z);
    }

    fn process_fire(&mut self, x: i32, y: i32, z: i32) {
        self.set_temp(x, y, z, 900);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            // A flame cannot make anything hotter than itself.
            let t = self.get_temp(nx, ny, nz);
            if t < 900 {
                self.set_temp(nx, ny, nz, (t + 250).min(900));
            }
            let nid = self.get_block(nx, ny, nz);
            if MATS[nid as usize].flammable > 0 && nid != FIRE {
                self.ignite(nx, ny, nz);
            }
            if nid == WATER {
                // Extinguish.
                self.transform(x, y, z, AIR, cause::QUENCH);
                self.transform(nx, ny, nz, STEAM, cause::HEAT);
                self.enqueue(x, y, z);
                self.enqueue(nx, ny, nz);
                return;
            }
        }
        let age = self.get_data(x, y, z).saturating_add(1);
        if age > 24 {
            let r = hash01(self.seed ^ 0xdddd, x, y, z);
            let remain = if r < 0.25 { ASH } else { AIR };
            self.transform(x, y, z, remain, cause::SPENT);
            self.hot.remove(&(x, y, z));
        } else {
            self.set_data(x, y, z, age);
            self.enqueue(x, y, z);
        }
    }

    // ------------------------------------------------------------ heat
    /// A cell's temperature and conductivity, looked up once.
    #[inline]
    fn thermal(&self, (x, y, z): (i32, i32, i32)) -> (f32, f32) {
        use crate::world::{lidx, CHUNK};
        let cell = self.chunk(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)).map(|c| {
            let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
            (c.temp[i], c.blocks[i])
        });
        let (t, id) = cell.unwrap_or((AMBIENT_K, if y < 0 { BEDROCK } else { AIR }));
        (t as f32, MATS[id as usize].conductivity as f32)
    }

    fn step_heat(&mut self) {
        // Neighbouring cells exchange heat, each pair once, and each cell then
        // takes the sum of its exchanges, so no direction is favoured.
        let cells: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect(); // sorted
        let mut gain = vec![0.0f32; cells.len()];
        let mut beyond = Vec::new(); // what reaches cells not yet warm
        // The neighbours on any one side come up in the same order as the cells,
        // so each side needs only a cursor to tell which of them are warm.
        let mut cursor = [0; 6];
        for (i, &at) in cells.iter().enumerate() {
            let (t, c) = self.thermal(at);
            for (n, next) in neighbors6(at.0, at.1, at.2).into_iter().zip(&mut cursor) {
                while cells.get(*next).is_some_and(|&warm| warm < n) {
                    *next += 1;
                }
                let j = (cells.get(*next) == Some(&n)).then_some(*next);
                // a pair of warm cells is settled once, by the lesser of the two
                if j.is_some() && n < at {
                    continue;
                }
                let (nt, nc) = self.thermal(n);
                // at most a seventh of the difference, so six neighbours cannot overshoot
                let d = (t - nt) * ((c + nc) / 2.0 / 255.0 * 0.6).min(1.0 / 7.0);
                if d.abs() < FLOOR {
                    continue;
                }
                gain[i] -= d;
                match j {
                    Some(j) => gain[j] += d,
                    None => beyond.push((n, d)),
                }
            }
        }
        for (&at, &gain) in cells.iter().zip(&gain) {
            if gain != 0.0 {
                self.rewarm(at, (self.thermal(at).0 + gain).round() as i16);
            }
        }
        beyond.sort_unstable_by_key(|b| b.0);
        for group in beyond.chunk_by(|a, b| a.0 == b.0) {
            let (x, y, z) = group[0].0;
            let t = group.iter().fold(self.thermal((x, y, z)).0, |t, b| t + b.1);
            self.set_temp(x, y, z, t.round() as i16);
        }
        let all: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        for (x, y, z) in all {
            let t = self.get_temp(x, y, z);
            if (t as i32 - AMBIENT_K as i32).abs() <= 2 {
                self.hot.remove(&(x, y, z));
            } else {
                // Warmth needs looking at only where it could change something.
                let id = self.get_block(x, y, z);
                if phase(id, t).is_some() || (MATS[id as usize].flammable > 0 && t >= IGNITION_K) {
                    self.enqueue(x, y, z);
                }
            }
        }
    }

    // ------------------------------------------------------------ phase change
    fn process_phase(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if let Some((to, why)) = phase(id, self.get_temp(x, y, z)) {
            self.transform(x, y, z, to, why);
            self.enqueue(x, y, z);
        }
    }

    // ------------------------------------------------------------ growth
    fn process_plant(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let below = self.get_block(x, y - 1, z);
        // A grown plant goes when the ground is dug from under it.
        if id != SEED && below == AIR {
            self.set_block(x, y, z, AIR);
            return;
        }
        if !matches!(id, SEED | PLANT1 | PLANT2) {
            return;
        }
        // A young plant stays awake until it is grown, near the player or not.
        self.enqueue(x, y, z);
        // Conditions: light, something under it, and soil or water beside it.
        if below == AIR || self.get_light(x, y, z) < 8 {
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
        self.transform(x, y, z, next, cause::GROW);
        self.set_data(x, y, z, 0);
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
