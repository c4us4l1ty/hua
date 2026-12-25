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
/// Ignore only numerical noise; fractional residuals preserve real small fluxes.
const FLOOR: f64 = 1.0e-9;
/// Cells inside this ambient band need not drive the warm worklist. Their
/// fractional heat is still retained and can be accumulated by later exchanges.
const HOT_BAND_K: i32 = 2;
const MAX_QUEUE: usize = 200_000;

/// One voxel is one metre on a side. The tick duration and the visible-heat
/// multiplier are declared game calibrations, not measurements of a real voxel
/// or of a wall-clock second.
const HEAT_BLOCK_M: f64 = 1.0;
const HEAT_TICK_S: f64 = 1.0 / 12.0;
/// Sum of the explicit face coefficients at one cell must not exceed this.
const HEAT_STABILITY_LIMIT: f64 = 0.5;
/// Game-scale conduction multiplier for rows whose legacy conductivity is zero
/// (air and steam). Their SI readings remain available; this is a declared
/// voxel-game approximation, not a measured gas conductivity.
const GAS_HEAT_CONDUCTIVITY_SCALE: f64 = 0.0004;

/// Temperature and the two SI quantities needed by the finite-volume face law.
/// `capacity` is rho*cp (J m^-3 K^-1); `conductance` is
/// k*HEAT_TIME_SCALE*dt/dx^2.
#[derive(Clone, Copy)]
struct Thermal {
    temp: f64,
    capacity: f64,
    conductance: f64,
}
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
/// Read entirely from the material row (DECISIONS D19): `melt`/`boil` are the
/// high-temperature transitions, `freeze` the low-temperature one (freezing,
/// condensing, setting — one law). Hysteresis lives in the rows: water boils
/// at 373 K but steam only condenses at 368 K; stone melts at 1500 K but lava
/// only sets at 1150 K. A threshold of 0, or a target of 0, means "never".
fn phase(id: u16, t: i16) -> Option<(u16, u8)> {
    let m = mat(id);
    if m.melt > 0 && t >= m.melt && m.melt_to != 0 {
        Some((m.melt_to, cause::HEAT))
    } else if m.boil > 0 && t >= m.boil && m.boil_to != 0 {
        Some((m.boil_to, cause::HEAT))
    } else if m.freeze > 0 && t <= m.freeze && m.freeze_to != 0 {
        Some((m.freeze_to, cause::COLD))
    } else {
        None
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
            c.temp_residual[i] = 0.0;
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

    /// Store an integer temperature from a law or the public ABI. An
    /// unresident cell is untouched and cannot become a phantom heat source.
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
        let Some(c) = self.chunk_mut(cx, cy, cz) else { return false; };
        let i = crate::world::lidx(lx, ly, lz);
        c.temp[i] = t;
        c.temp_residual[i] = 0.0;
        (t as i32 - AMBIENT_K as i32).abs() > HOT_BAND_K
    }

    /// Store the solver's exact temperature while exposing the same rounded
    /// integer kelvin as the rest of the game. The residual is what lets a
    /// high-capacity cell accumulate several sub-kelvin exchanges.
    fn store_heat(&mut self, at: (i32, i32, i32), exact: f64) {
        let (x, y, z) = at;
        if y < 0 || y >= crate::world::WORLD_H || !exact.is_finite() {
            self.hot.remove(&at);
            return;
        }
        let exact = exact.clamp(0.0, 3000.0);
        let rounded = exact.round().clamp(0.0, 3000.0) as i16;
        let cx = x.div_euclid(crate::world::CHUNK);
        let cy = y.div_euclid(crate::world::CHUNK);
        let cz = z.div_euclid(crate::world::CHUNK);
        let lx = x.rem_euclid(crate::world::CHUNK) as usize;
        let ly = y.rem_euclid(crate::world::CHUNK) as usize;
        let lz = z.rem_euclid(crate::world::CHUNK) as usize;
        let Some(c) = self.chunk_mut(cx, cy, cz) else {
            self.hot.remove(&at);
            return;
        };
        let i = crate::world::lidx(lx, ly, lz);
        let previous = c.temp[i];
        if (previous as i32 - rounded as i32).abs() >= 2 {
            c.temp[i] = rounded;
            c.temp_residual[i] = exact - rounded as f64;
        } else {
            // Keep the fractional part without making a one-kelvin public
            // write; the next exchange can accumulate across that boundary.
            c.temp_residual[i] = exact - previous as f64;
        }
        let committed = c.temp[i];
        if (committed as i32 - AMBIENT_K as i32).abs() > HOT_BAND_K {
            self.hot.insert(at);
        } else {
            self.hot.remove(&at);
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

        // Sources hold their own temperature — their row's `source_k`.
        let hot: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        for (x, y, z) in hot {
            let sk = mat(self.get_block(x, y, z)).source_k;
            if sk > 0 {
                self.set_temp(x, y, z, sk);
            }
        }
    }

    fn process_cell(&mut self, x: i32, y: i32, z: i32) {
        let id = self.get_block(x, y, z);
        if id == AIR {
            return;
        }
        let m = mat(id);

        // Dispatch on the row's kind, never on the id (D19).
        match m.kind {
            KIND_LIQUID => self.process_liquid(x, y, z, id),
            KIND_GAS => self.process_steam(x, y, z),
            KIND_FIRE => self.process_fire(x, y, z),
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
    /// One liquid law for every liquid row (D19): the row's `flow_period`
    /// paces it (lava is viscous — it flows every third tick and waits for
    /// its turn), `spread` bounds sideways travel (lava only falls, and
    /// spread is pressure lost one unit per cell). A source liquid holds its
    /// `source_k`. The one reaction pair is water↔lava: whichever side is
    /// processed, the water becomes steam and the lava becomes stone
    /// (`cause::MEET`); lava also kindles flammable neighbours it touches.
    fn process_liquid(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let m = mat(id);
        if m.source_k > 0 {
            self.set_temp(x, y, z, m.source_k);
        }
        if m.flow_period > 1 && self.tick % m.flow_period as u64 != 0 {
            self.enqueue(x, y, z);
            return;
        }
        for (nx, ny, nz) in neighbors6(x, y, z) {
            let nid = self.get_block(nx, ny, nz);
            if id == LAVA && mat(nid).flammable > 0 {
                self.ignite(nx, ny, nz);
            }
            if id == WATER && nid == LAVA {
                self.transform(nx, ny, nz, STONE, cause::MEET);
                self.transform(x, y, z, STEAM, cause::MEET);
                self.enqueue(nx, ny, nz);
                return;
            }
            if id == LAVA && nid == WATER {
                self.transform(nx, ny, nz, STEAM, cause::MEET);
                self.transform(x, y, z, STONE, cause::MEET);
                self.enqueue(nx, ny, nz);
                return;
            }
        }

        let dist = self.get_data(x, y, z);
        let below = self.get_block(x, y - 1, z);
        if below == AIR || (id == WATER && below == STEAM) {
            self.set_block(x, y - 1, z, id);
            self.set_data(x, y - 1, z, dist);
            self.set_block(x, y, z, AIR);
            self.enqueue(x, y - 1, z);
            if id == WATER {
                self.enqueue(x, y, z);
            }
            return;
        }
        // Spread sideways, losing one unit of pressure per cell.
        if m.spread == 0 || dist >= m.spread {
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
                self.set_block(nx, y, nz, id);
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

    // ------------------------------------------------------------ fire
    fn ignite(&mut self, x: i32, y: i32, z: i32) {
        self.transform(x, y, z, FIRE, cause::KINDLE);
        self.set_data(x, y, z, 0);
        self.set_temp(x, y, z, mat(FIRE).spawn_k);
        self.enqueue(x, y, z);
    }

    fn process_fire(&mut self, x: i32, y: i32, z: i32) {
        let fk = mat(FIRE).source_k;
        self.set_temp(x, y, z, fk);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            // A flame cannot make anything hotter than itself.
            let t = self.get_temp(nx, ny, nz);
            if t < fk {
                self.set_temp(nx, ny, nz, (t + 250).min(fk));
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
    /// Keeping the public state as integer kelvin is deliberate: HUA3 does not
    /// serialise temperature, so this migration does not pretend to add
    /// thermal-state continuity to old saves.
    #[inline]
    fn thermal(&self, (x, y, z): (i32, i32, i32)) -> Option<Thermal> {
        use crate::world::{lidx, CHUNK};
        let cell = self.chunk(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)).map(|c| {
            let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
            (c.temp[i] as f64 + c.temp_residual[i], c.blocks[i])
        });
        let (temp, id) = cell.unwrap_or((AMBIENT_K as f64, if y < 0 { BEDROCK } else { AIR }));
        let p = &MATS[id as usize].physical;
        let rho = p.density_kg_m3.value();
        let cp = p.specific_heat_j_kg_k.value();
        // Nonzero legacy rows use their SI conductivity directly. The zero
        // legacy gas rows use a declared small game-scale multiplier so heated
        // gas can still cool into matter without a runaway gas-only front.
        let gas_scale = if MATS[id as usize].conductivity == 0 {
            GAS_HEAT_CONDUCTIVITY_SCALE
        } else {
            1.0
        };
        let k = p.thermal_conductivity_w_m_k.value() * gas_scale;
        if !temp.is_finite() || !rho.is_finite() || !cp.is_finite() || !k.is_finite()
            || rho <= 0.0 || cp <= 0.0 || k < 0.0
        {
            // Unknown or invalid provenance refuses an exchange; it is not
            // silently replaced by a convenient zero.
            return None;
        }
        let capacity = rho * cp;
        let fraction = crate::physics::sim_exchange_fraction(k, rho, cp, HEAT_TICK_S, HEAT_BLOCK_M);
        let conductance = fraction * capacity;
        if !capacity.is_finite() || !conductance.is_finite() || capacity <= 0.0 || conductance < 0.0 {
            return None;
        }
        Some(Thermal { temp, capacity, conductance })
    }

    /// Harmonic face conductance for two half-voxels in series. If either
    /// material has no known conductivity, the face is refused.
    #[inline]
    fn face_conductance(a: f64, b: f64) -> Option<f64> {
        if !a.is_finite() || !b.is_finite() || a < 0.0 || b < 0.0 || a + b <= 0.0 {
            return None;
        }
        let face = 2.0 * a * b / (a + b);
        face.is_finite().then_some(face)
    }

    /// One stable, energy-conserving face exchange. The returned values are
    /// temperature changes; multiplying each by its cell's rho*cp gives equal
    /// and opposite energy before the integer-kelvin store rounds it.
    fn exchange(a: Thermal, b: Thermal, load_a: f64, load_b: f64) -> Option<(f64, f64)> {
        let mut face = Self::face_conductance(a.conductance, b.conductance)?;
        let endpoint_load = load_a.max(load_b);
        if endpoint_load > HEAT_STABILITY_LIMIT {
            face *= HEAT_STABILITY_LIMIT / endpoint_load;
        }
        let q = face * (a.temp - b.temp);
        Some((-q / a.capacity, q / b.capacity))
    }

    fn step_heat(&mut self) {
        // Build the sorted hot set plus its immediate neighbours. A pair is
        // processed only from its lesser coordinate, exactly once. Vecs and
        // binary search retain deterministic order without hash iteration.
        let hot: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        let mut active = hot.clone();
        for &at in &hot {
            active.extend(neighbors6(at.0, at.1, at.2));
        }
        active.sort_unstable();
        active.dedup();
        // An unresident chunk is not an ambient heat sink: its temperature is
        // unknown, and a refused write must not drain a resident neighbour.
        active.retain(|&(x, y, z)| self.resident(x, y, z));
        let thermal: Vec<Option<Thermal>> = active.iter().map(|&at| self.thermal(at)).collect();
        let is_hot: Vec<bool> = active.iter().map(|&at| self.hot.contains(&at)).collect();

        // First find each cell's unscaled explicit load. Only pairs with a hot
        // endpoint are simulated, so a cold cell's load includes just its hot
        // neighbours. Every required thermal row is already in `active`; no
        // repeated chunk/material lookups are needed here.
        let mut load = vec![0.0f64; active.len()];
        for (i, &at) in active.iter().enumerate() {
            let Some(a) = thermal[i] else { continue };
            for n in neighbors6(at.0, at.1, at.2) {
                let Ok(j) = active.binary_search(&n) else { continue };
                if !is_hot[i] && !is_hot[j] {
                    continue;
                }
                let Some(b) = thermal[j] else { continue };
                if let Some(face) = Self::face_conductance(a.conductance, b.conductance) {
                    load[i] += face / a.capacity;
                }
            }
        }

        let mut gain = vec![0.0f64; active.len()];
        for (i, &at) in active.iter().enumerate() {
            for n in neighbors6(at.0, at.1, at.2) {
                // Every active pair has at least one hot endpoint. The lexical
                // test settles it once, irrespective of which endpoint is hot.
                if at >= n {
                    continue;
                }
                let Ok(j) = active.binary_search(&n) else { continue };
                if !is_hot[i] && !is_hot[j] {
                    continue;
                }
                let (Some(a), Some(b)) = (thermal[i], thermal[j]) else { continue };
                // q is energy per scaled tick. Equal and opposite q gives
                // rho*cp*DeltaT conservation before integer-K quantisation.
                let Some((da, db)) = Self::exchange(a, b, load[i], load[j]) else { continue };
                if da.abs() < FLOOR && db.abs() < FLOOR {
                    continue;
                }
                gain[i] += da;
                gain[j] += db;
            }
        }

        for (i, &at) in active.iter().enumerate() {
            if gain[i] == 0.0 {
                continue;
            }
            let Some(a) = thermal[i] else { continue; };
            let next = (a.temp + gain[i]).clamp(0.0, 3000.0);
            self.store_heat(at, next);
        }

        let all: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        for (x, y, z) in all {
            let t = self.get_temp(x, y, z);
            if (t as i32 - AMBIENT_K as i32).abs() <= HOT_BAND_K {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(k: f64, rho: f64, cp: f64, temp: f64) -> Thermal {
        let capacity = rho * cp;
        let conductance = crate::physics::sim_exchange_fraction(k, rho, cp, HEAT_TICK_S, HEAT_BLOCK_M)
            * capacity;
        Thermal { temp, capacity, conductance }
    }

    #[test]
    fn si_face_exchange_conserves_capacity_weighted_energy() {
        let lava = sample(1.5, 2600.0, 1000.0, 1300.0);
        let stone = sample(2.5, 2700.0, 790.0, 293.0);
        let (da, db) = World::exchange(lava, stone, 0.0, 0.0).expect("valid face");
        assert!(da < 0.0 && db > 0.0);
        let energy = lava.capacity * da + stone.capacity * db;
        assert!(energy.abs() < 1.0e-6, "energy residual {energy}");
    }

    #[test]
    fn six_neighbour_exchange_respects_the_stability_bound() {
        let hot = sample(0.05, 0.5, 1000.0, 900.0);
        let cold = sample(0.026, 1.225, 1005.0, 293.0);
        let face = World::face_conductance(hot.conductance, cold.conductance).unwrap();
        let load_hot = 6.0 * face / hot.capacity;
        let load_cold = 6.0 * face / cold.capacity;
        let (da, db) = World::exchange(hot, cold, load_hot, load_cold).unwrap();
        let delta = hot.temp - cold.temp;
        assert!(6.0 * (-da / delta) <= HEAT_STABILITY_LIMIT + 1.0e-12);
        assert!(6.0 * (db / delta) <= HEAT_STABILITY_LIMIT + 1.0e-12);
        assert!(World::face_conductance(f64::NAN, 1.0).is_none());
    }
}
