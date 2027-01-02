// The simulation: gravity, liquid flow, heat diffusion, phase change, fire, growth.
//
// Doctrine (from PERFORMANCE.md): the universe is a query, not a loop. Only cells that
// may change are processed — a worklist of queued cells plus a sparse set of hot cells.
// Nothing is simulated because the clock advanced; it is simulated because something
// happened near it.

use crate::blocks::*;
use crate::ledger::Books;
use crate::noise::{hash01, hash3};
use crate::world::{neighbors6, World, AMBIENT_K};

const IGNITION_K: i16 = 520;
/// V7 organic ages advance once per this many simulation ticks. Row periods
/// count epochs, keeping their declared values in the existing byte budget.
const ORGANIC_EPOCH_TICKS: u64 = 16;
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
/// The heat pass is substepped this many times per tick. Hua's declared
/// calibration HEAT_TIME_SCALE (in `physics.rs`, an honest `Assumed`, σ 5e4,
/// "visible-heat-calibration-not-a-measurement") keeps game heat moving at a
/// visible pace; the Helicity hand-off's own instruction is to keep the honesty
/// and shrink the fudge as substeps grow. With SUBSTEPS the explicit exchange
/// applies α·Δt/SUBSTEPS n times — identical to one pass for unclamped faces,
/// but the stiff faces that used to clamp at HEAT_STABILITY_LIMIT now transfer
/// honestly instead of being smeared by the clamp. Declared, not measured;
/// the number is in the hash via the golden gate. (ENGINE §7, DECISIONS D30)
const HEAT_SUBSTEPS: u32 = 4;
/// Game-scale conduction multiplier for rows whose legacy conductivity is zero
/// (air and steam). Their SI readings remain available; this is a declared
/// voxel-game approximation, not a measured gas conductivity.
const GAS_HEAT_CONDUCTIVITY_SCALE: f64 = 0.0004;
/// The D29 anchor store lives in `thermo` (D38): the log reference's declared
/// 6.0e5 J. Other fuels scale from it by density × declared enthalpy of
/// combustion (`thermo::combustion_store_j`).
/// What a flame burns doing nothing: its light, heat shimmer and flicker
/// dissipation into the surroundings, declared (300 kW at voxel scale).
const FIRE_IDLE_DRAW_W: f64 = 3.0e5;
/// The store cannot release faster than this, ever — Helicity's FiniteSource
/// cap. Generous on purpose (a neighbour demand of that size would not fit in
/// a voxel's declared store); the cap is the guardrail, not the mechanism.
const FIRE_MAX_POWER_W: f64 = 5.0e6;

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
    /// V7 dead organic matter became ash and returned soil fertility.
    pub const DECAY: u8 = 9;
    /// V7 canopy matter became a dispersed seed (one cell for one cell).
    pub const REPRODUCE: u8 = 10;
    /// V7 crowding/shade thinned a plant into the decomposition path.
    pub const THIN: u8 = 11;
    pub const QUENCH: u8 = 6;
    pub const GROW: u8 = 7;
    pub const DISPERSE: u8 = 8;
    /// V11 liquid water became atmospheric vapour; the matching mass is in
    /// the coarse field rather than in a newly created block.
    pub const EVAPORATE: u8 = 12;
    /// V12 saturated vapour became one loaded cloud packet.
    pub const CONDENSE: u8 = 13;
    /// V12 rain became liquid water on impact; soil moisture remains a
    /// separate gameplay index, not an additional mass transfer.
    pub const RAIN: u8 = 14;
    /// V13 flowing water removed one granular cell from its bed or bank.
    pub const ERODE: u8 = 15;
    /// V13 an entrained granular cell arrived in a resident air cell.
    pub const DEPOSIT: u8 = 16;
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

/// Bit-exact state of one resident cell. Floating-point fields are stored as
/// bits so a snapshot/restore does not round, clamp, or canonicalize a NaN.
/// Soil and shaped describe the location/provenance and are restored only by
/// rollback; a law-driven move deliberately starts with a natural destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CellState {
    block: u16,
    data: u8,
    aux: u16,
    temp: i16,
    temp_residual: u64,
    latent: u64,
    fuel: u64,
    soil_fertility: u8,
    soil_moisture: u8,
    shaped: bool,
}

type CellAt = (i32, i32, i32);

/// The small amount of world bookkeeping touched by the two block writes in a
/// sediment move. Cloning the complete worklist on every erosion would be
/// needlessly expensive; set_block can only wake the written cell and its six
/// neighbours, so those memberships are journaled instead.
struct CellMoveRollback {
    source_at: CellAt,
    destination_at: CellAt,
    source: CellState,
    destination: CellState,
    events_len: usize,
    queued_touched: std::collections::BTreeSet<CellAt>,
    queued_present: std::collections::BTreeSet<CellAt>,
    source_hot: bool,
    destination_hot: bool,
    shade: Vec<u8>,
    dirty: Vec<bool>,
    stale: Vec<bool>,
    relit: Vec<bool>,
    modified: Vec<bool>,
}

/// What matter turns into when its plateau bill is paid, and why. Read
/// entirely from the row (DECISIONS D19): `melt`/`boil` are the intake
/// transitions, `freeze` the release one. Hysteresis lives in the rows:
/// stone melts at 1500 K but lava only sets at 1150 K; water's vaporisation
/// line rides the declared altitude adjustment (`thermo::boil_adjust_k`,
/// 368 K in this valley) while its condense pin stays at the steam row's
/// 368 K — the same saturation line (DECISIONS D35). A threshold of 0, or a
/// target of 0, means "never".
///
/// A KIND_GAS row can never flip on warm-up through a `boil` row — a gas does
/// not vaporise — so both this flip and `deposit_latent`'s vaporisation fold
/// exclude it; liquids and solids carrying a declared boil line still bill it.
/// The two selection rules are identical by construction: same plateaus, same
/// signs, same kind exclusion.
///
/// The flip happens exactly at the threshold where `t` still rests, and only
/// after the invested enthalpy has reached the row's latent heat per kilogram
/// times the voxel's mass — no arrival with extra sensible heat skips the
/// plateau, and no transition ever pays or receives for free.
fn phase_completed(mats: &[Mat], id: u16, t: i16, latent_j: f64, boil_adjust: i16) -> Option<(u16, u8, i16)> {
    let m = mat(mats, id);
    // The vaporisation line shifts with absolute altitude (DECISIONS D35);
    // the fusion line does not.
    let boil = m.boil - boil_adjust;
    let mass_kg = m.physical.density_kg_m3.value() * HEAT_BLOCK_M * HEAT_BLOCK_M * HEAT_BLOCK_M;
    let unlimited = !mass_kg.is_finite() || mass_kg <= 0.0;
    let paid = |l_j_kg: f64| {
        if !l_j_kg.is_finite() || l_j_kg <= 0.0 || unlimited {
            // No declared bill: fall back to the declared threshold law
            // rather than starve a transition forever.
            true
        } else {
            latent_j.abs() >= mass_kg * l_j_kg
        }
    };
    if m.kind != KIND_GAS
        && m.boil > 0
        && m.boil_to != 0
        && t >= boil
        && latent_j > 0.0
        && paid(m.physical.latent_vaporisation_j_kg.value())
    {
        return Some((m.boil_to, cause::HEAT, boil));
    }
    if m.melt > 0 && m.melt_to != 0 && t >= m.melt && latent_j > 0.0 && paid(m.physical.latent_fusion_j_kg.value()) {
        return Some((m.melt_to, cause::HEAT, m.melt));
    }
    if m.freeze > 0 && m.freeze_to != 0 && t <= m.freeze && latent_j < 0.0 {
        let q = if m.kind == KIND_GAS {
            m.physical.latent_vaporisation_j_kg.value()
        } else {
            m.physical.latent_fusion_j_kg.value()
        };
        if paid(q) {
            return Some((m.freeze_to, cause::COLD, m.freeze));
        }
    }
    None
}

/// Whether a cell of this matter at this temperature is anywhere near a
/// declared transition, so the worklist should keep it warm.
fn transition_near(mats: &[Mat], id: u16, t: i16, boil_adjust: i16) -> bool {
    let m = mat(mats, id);
    (m.melt > 0 && t >= m.melt) || (m.boil > 0 && t >= m.boil - boil_adjust) || (m.freeze > 0 && t <= m.freeze)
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
        let id = self.get_block(x, y, z);
        let old = self.get_data(x, y, z);
        if old == v {
            return;
        }
        let old_glow = self.row_glow(id, old);
        let new_glow = self.row_glow(id, v);
        let mut relit_reach = 0u8;
        let mut wrote = false;
        if let Some(c) = self.chunk_mut(cx, cy, cz) {
            let i = crate::world::lidx(lx, ly, lz);
            if (old_glow > 0) != (new_glow > 0) {
                if old_glow > 0 {
                    c.emitters.retain(|&j| j != i as u16);
                } else if !c.emitters.contains(&(i as u16)) {
                    c.emitters.push(i as u16);
                }
            }
            // Every glow-level change affects the flood, including one lit
            // information row becoming brighter or dimmer without going dark.
            if old_glow != new_glow {
                relit_reach = old_glow.max(new_glow);
            }
            c.data[i] = v;
            wrote = true;
        }
        if wrote {
            // Data is saved state (pulse level, growth age, pressure), not a
            // transient render hint. Without this mark a data-only simulation
            // step can change the world while save() omits the whole chunk.
            if let Some(s) = crate::world::slot_of(cx, cy, cz) {
                self.modified[s] = true;
            }
        }
        if relit_reach > 2 {
            self.mark_within(x, y, z, relit_reach as i32);
        }
    }

    /// Whether a cell is part of the world that is here to be changed.
    #[inline]
    fn resident(&self, x: i32, y: i32, z: i32) -> bool {
        use crate::world::CHUNK;
        self.chunk(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)).is_some()
    }

    /// Read every per-cell field that a whole-cell move must be able to put
    /// back. This is deliberately a raw snapshot, not the rounded public
    /// temperature or the save format (which intentionally omits transient
    /// thermal state).
    fn cell_state(&self, at: CellAt) -> Option<CellState> {
        use crate::world::CHUNK;
        let (x, y, z) = at;
        let c = self.chunk(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK))?;
        let i = crate::world::lidx(
            x.rem_euclid(CHUNK) as usize,
            y.rem_euclid(CHUNK) as usize,
            z.rem_euclid(CHUNK) as usize,
        );
        Some(CellState {
            block: c.blocks[i],
            data: c.data[i],
            aux: c.aux[i],
            temp: c.temp[i],
            temp_residual: c.temp_residual[i].to_bits(),
            latent: c.latent[i].to_bits(),
            fuel: c.fuel[i].to_bits(),
            soil_fertility: c.soil_fertility[i],
            soil_moisture: c.soil_moisture[i],
            shaped: c.shaped[i / 64] >> (i % 64) & 1 == 1,
        })
    }

    /// Keep the sparse hot index aligned with the raw integer temperature.
    /// `set_block` resets the arrays but historically does not update this
    /// index, so a move must do it explicitly at both endpoints.
    fn update_cell_hot(&mut self, at: CellAt) {
        let (x, y, z) = at;
        let hot = (i32::from(self.get_temp(x, y, z)) - i32::from(AMBIENT_K)).abs() > HOT_BAND_K;
        if hot {
            self.hot.insert(at);
        } else {
            self.hot.remove(&at);
        }
    }

    /// Restore a snapshot through the normal block/data/aux write paths, then
    /// put back the raw fields those paths intentionally reset. Snapshots come
    /// from resident cells and granular/air rows cannot have weather-only aux
    /// restrictions, so a valid snapshot restores without changing its meaning.
    fn restore_cell(&mut self, at: CellAt, state: CellState) -> bool {
        use crate::world::CHUNK;
        let (x, y, z) = at;
        if !self.resident(x, y, z)
            || state.block as usize >= self.mats.len()
            || state.block as usize >= MAX_MATERIALS
        {
            return false;
        }
        let _ = self.set_block(x, y, z, state.block);
        if self.get_block(x, y, z) != state.block {
            return false;
        }
        self.set_data(x, y, z, state.data);
        if !self.set_aux(x, y, z, state.aux) {
            return false;
        }
        let Some(c) = self.chunk_mut(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)) else {
            return false;
        };
        let i = crate::world::lidx(
            x.rem_euclid(CHUNK) as usize,
            y.rem_euclid(CHUNK) as usize,
            z.rem_euclid(CHUNK) as usize,
        );
        c.temp[i] = state.temp;
        c.temp_residual[i] = f64::from_bits(state.temp_residual);
        c.latent[i] = f64::from_bits(state.latent);
        c.fuel[i] = f64::from_bits(state.fuel);
        c.soil_fertility[i] = state.soil_fertility;
        c.soil_moisture[i] = state.soil_moisture;
        if state.shaped {
            c.shaped[i / 64] |= 1 << (i % 64);
        } else {
            c.shaped[i / 64] &= !(1 << (i % 64));
        }
        self.update_cell_hot(at);
        true
    }

    /// Capture the non-cell state that the two writes in a sediment move can
    /// touch. The full dirty vectors are small (one byte per chunk slot), while
    /// the worklist itself can contain 200,000 entries and is journaled narrowly.
    fn cell_move_rollback(
        &self,
        source_at: CellAt,
        destination_at: CellAt,
        source: CellState,
        destination: CellState,
    ) -> CellMoveRollback {
        let mut queued_touched = std::collections::BTreeSet::new();
        for at in [source_at, destination_at] {
            queued_touched.insert(at);
            queued_touched.extend(neighbors6(at.0, at.1, at.2));
        }
        let queued_present = queued_touched
            .iter()
            .copied()
            .filter(|at| self.queued.contains(at))
            .collect();
        CellMoveRollback {
            source_at,
            destination_at,
            source,
            destination,
            events_len: self.events.len(),
            queued_touched,
            queued_present,
            source_hot: self.hot.contains(&source_at),
            destination_hot: self.hot.contains(&destination_at),
            shade: self.shade.clone(),
            dirty: self.dirty.clone(),
            stale: self.stale.clone(),
            relit: self.relit.clone(),
            modified: self.modified.clone(),
        }
    }

    /// Undo both cell writes and every bookkeeping change made by them. The
    /// boolean is a debug assertion for an impossible invalid-snapshot path;
    /// the caller still returns `false` for the refused move either way.
    fn rollback_cell_move(&mut self, rollback: CellMoveRollback) -> bool {
        let source_restored = self.restore_cell(rollback.source_at, rollback.source);
        let destination_restored = self.restore_cell(rollback.destination_at, rollback.destination);
        self.events.truncate(rollback.events_len);
        for at in &rollback.queued_touched {
            if rollback.queued_present.contains(at) {
                self.queued.insert(*at);
            } else {
                self.queued.remove(at);
            }
        }
        if rollback.source_hot {
            self.hot.insert(rollback.source_at);
        } else {
            self.hot.remove(&rollback.source_at);
        }
        if rollback.destination_hot {
            self.hot.insert(rollback.destination_at);
        } else {
            self.hot.remove(&rollback.destination_at);
        }
        self.shade = rollback.shade;
        self.dirty = rollback.dirty;
        self.stale = rollback.stale;
        self.relit = rollback.relit;
        self.modified = rollback.modified;
        source_restored && destination_restored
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
        let raw = t;
        let t = t.clamp(0, 3000);
        // A clamped write creates or destroys energy. The guard is numerical,
        // not physical, so the books name it rather than hide it.
        let clamp_capacity = if t != raw {
            self.thermal((x, y, z)).map(|th| th.capacity)
        } else {
            None
        };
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
        if let Some(capacity) = clamp_capacity {
            let _ = self.ledger.book_energy(
                Books::OPEN,
                (t - raw) as f64 * capacity,
                Some("numerical clamp"),
            );
        }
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
        let raw = exact;
        let exact = exact.clamp(0.0, 3000.0);
        let clamp_capacity = if exact != raw {
            self.thermal(at).map(|th| th.capacity)
        } else {
            None
        };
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
        if let Some(capacity) = clamp_capacity {
            let _ = self.ledger.book_energy(
                Books::OPEN,
                (exact - raw) * capacity,
                Some("numerical clamp"),
            );
        }
        if (committed as i32 - AMBIENT_K as i32).abs() > HOT_BAND_K {
            self.hot.insert(at);
        } else {
            self.hot.remove(&at);
        }
    }

    /// Joules remaining in a fire cell's declared fuel store. Fires are a
    /// finite store of chemical energy, not a boundary condition: the store
    /// depletes every tick they burn (DECISIONS D29).
    fn fuel_at(&self, x: i32, y: i32, z: i32) -> f64 {
        if y < 0 || y >= crate::world::WORLD_H {
            return 0.0;
        }
        use crate::world::{lidx, CHUNK};
        let idx = lidx(
            x.rem_euclid(CHUNK) as usize,
            y.rem_euclid(CHUNK) as usize,
            z.rem_euclid(CHUNK) as usize,
        );
        self.chunk(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK))
            .map(|c| c.fuel[idx])
            .unwrap_or(0.0)
    }

    fn set_fuel(&mut self, x: i32, y: i32, z: i32, joules: f64) {
        if y < 0 || y >= crate::world::WORLD_H {
            return;
        }
        use crate::world::{lidx, CHUNK};
        let idx = lidx(
            x.rem_euclid(CHUNK) as usize,
            y.rem_euclid(CHUNK) as usize,
            z.rem_euclid(CHUNK) as usize,
        );
        self.chunk_mut(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK))
            .map(|c| c.fuel[idx] = joules);
    }

    /// Joules invested toward the pending transition in this cell right now.
    fn latent_at(&self, x: i32, y: i32, z: i32) -> f64 {
        if y < 0 || y >= crate::world::WORLD_H {
            return 0.0;
        }
        let cx = x.div_euclid(crate::world::CHUNK);
        let cy = y.div_euclid(crate::world::CHUNK);
        let cz = z.div_euclid(crate::world::CHUNK);
        let idx = crate::world::lidx(
            x.rem_euclid(crate::world::CHUNK) as usize,
            y.rem_euclid(crate::world::CHUNK) as usize,
            z.rem_euclid(crate::world::CHUNK) as usize,
        );
        self.chunk(cx, cy, cz).map(|c| c.latent[idx]).unwrap_or(0.0)
    }

    /// Fold the enthalpy that lies past a declared plateau into the cell's
    /// latent storage. Every joule above `melt`/`boil` (or below `freeze`)
    /// becomes progress on the bill instead of phantom sensible heat crossing
    /// the transition; the sensible temperature pins at the plateau. Returns
    /// the sensible temperature to store — pinned at the threshold whenever
    /// the cell stands past it, however it got there.
    fn deposit_latent(&mut self, at: (i32, i32, i32), a: &Thermal, exact: f64) -> f64 {
        let (x, y, z) = at;
        if y < 0 || y >= crate::world::WORLD_H || !exact.is_finite() {
            return exact;
        }
        let id = self.get_block(x, y, z);
        let row = self.mat(id);
        if row.melt == 0 && row.boil == 0 && row.freeze == 0 {
            return exact;
        }
        let mut exact = exact;
        let mut deposit = 0.0;
        // Funding in order: fusion (lower plateau) then vaporisation. The fold
        // is absolute — any enthalpy past the plateau belongs to the bill, not
        // to the moment it happened to arrive.
        if row.melt > 0 && row.melt_to != 0 {
            let thr = row.melt as f64;
            if exact > thr {
                deposit += (exact - thr) * a.capacity;
                exact = thr;
            }
        }
        if row.kind != KIND_GAS && row.boil > 0 && row.boil_to != 0 {
            let thr = (row.boil - crate::thermo::boil_adjust_k(y)) as f64;
            if exact > thr {
                deposit += (exact - thr) * a.capacity;
                exact = thr;
            }
        }
        if row.freeze > 0 && row.freeze_to != 0 {
            let thr = row.freeze as f64;
            if exact < thr {
                deposit -= (thr - exact) * a.capacity;
                exact = thr;
            }
        }
        if deposit != 0.0 {
            let cx = x.div_euclid(crate::world::CHUNK);
            let cy = y.div_euclid(crate::world::CHUNK);
            let cz = z.div_euclid(crate::world::CHUNK);
            let idx = crate::world::lidx(
                x.rem_euclid(crate::world::CHUNK) as usize,
                y.rem_euclid(crate::world::CHUNK) as usize,
                z.rem_euclid(crate::world::CHUNK) as usize,
            );
            if let Some(c) = self.chunk_mut(cx, cy, cz) {
                c.latent[idx] += deposit;
            }
        }
        exact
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
    fn transform(&mut self, x: i32, y: i32, z: i32, to: u16, cause: u8) -> u16 {
        let from = self.set_block(x, y, z, to);
        if from != to
            && self.events.len() < MAX_EVENTS
            && (x - self.px).abs() <= WITNESS
            && (z - self.pz).abs() <= WITNESS
        {
            self.events.push(Event { x, y, z, from: from as u8, to: to as u8, cause });
        }
        from
    }

    // ------------------------------------------------------------ the tick
    pub fn step(&mut self) {
        self.tick = self.tick.wrapping_add(1);

        // Keep the neighbourhood of the player alive.
        self.enqueue_area(self.px, self.pz, 2);

        // V7 organic life cycles are sparse and deterministic. The derived
        // resident index avoids a full-grid scan and, unlike a self-enqueue
        // every tick, keeps long-lived forests out of the hot worklist.
        let organic_due: Vec<(i32, i32, i32)> = self.organic_epochs[(self.tick % ORGANIC_EPOCH_TICKS) as usize]
            .iter()
            .copied()
            .collect();
        // Due organic cells are processed after the ordinary pass below. They
        // are not inserted into the physics worklist merely to advance an age.

        let cells: Vec<(i32, i32, i32)> = self.queued.iter().cloned().collect();
        self.queued.clear();
        for &(x, y, z) in &cells {
            self.process_cell(x, y, z);
        }
        // Commit the information writes together: each information cell read
        // the start-of-tick state, and its neighbours see the new state next
        // tick. A one-tick pulse is therefore seen by whatever it reaches.
        let pending = std::mem::take(&mut self.pending_info);
        for (x, y, z, v) in pending {
            self.set_data(x, y, z, v);
        }

        self.step_sky();

        self.step_heat();

        // Sources hold their own temperature — their row's `source_k`.
        let hot: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        for (x, y, z) in hot {
            let sk = self.mat(self.get_block(x, y, z)).source_k;
            if sk > 0 {
                self.hold_source(x, y, z, sk);
            }
        }

        // Age and reproduce only after the ordinary thermal/information pass.
        // This keeps an age-only tick from changing the physics worklist or its
        // floating-point evaluation order; new matter waits until the next tick.
        for (x, y, z) in organic_due {
            let id = self.get_block(x, y, z);
            let m = self.mat(id);
            if m.decay_period > 0 || m.seed_period > 0 {
                self.process_organic(x, y, z, id);
            }
        }

        // V11 is a sparse atmospheric pass, after the ordinary matter laws.
        // It uses the same start-of-tick candidate snapshot plus the hot set,
        // so a warm pool high above the player is not accidentally skipped.
        self.step_vapour(&cells);
    }

    /// V11 evaporation and coarse atmospheric transport. A due, warm,
    /// sky-facing water voxel is removed and exactly its declared mass is
    /// inserted into the sparse field. The field is advected from a snapshot,
    /// so map order cannot affect the result and no mass is duplicated.
    fn step_vapour(&mut self, candidates: &[(i32, i32, i32)]) {
        // Unmarked legacy replay worlds retain their pre-V11 behaviour. New
        // current worlds opt into the law by using the normal world constructor.
        if self.legacy_layout {
            return;
        }
        // Condense the previous field before advection/evaporation. This keeps
        // each pass atomic with respect to the start-of-tick atmospheric state
        // and gives warm and cool columns a deterministic saturation reading.
        if self.tick % crate::world::CONDENSATION_PERIOD_TICKS == 0 {
            self.condense_vapour();
        }
        if !self.vapour.is_empty() {
            if self.tick % crate::world::VAPOUR_RISE_TICKS == 0 {
                self.advect_vapour(crate::world::VAPOUR_RISE);
            }
            if self.tick % crate::world::VAPOUR_ADVECT_TICKS == 0 {
                self.advect_vapour(crate::world::VAPOUR_WIND);
            }
        }
        if self.tick % crate::world::EVAPORATION_PERIOD_TICKS != 0 {
            return;
        }

        // `queued` is the ordinary active set; `hot` keeps a warm pool above
        // the player alive even when it is outside the enqueue_area band.
        let mut due = candidates.to_vec();
        due.extend(self.hot.iter().copied());
        for &(x, y, z) in &due {
            let id = self.get_block(x, y, z);
            let Some((mass_g, latent_j_kg)) = self.evaporation_properties(id) else {
                continue;
            };
            let row = self.mat(id);
            let temperature = i32::from(self.get_temp(x, y, z));
            let warm = i32::from(AMBIENT_K) + i32::from(crate::world::EVAPORATION_MIN_WARM_K);
            let boil = i32::from(row.boil) - i32::from(crate::thermo::boil_adjust_k(y));
            if temperature < warm || temperature >= boil || self.get_block(x, y + 1, z) != AIR {
                continue;
            }
            let Some(key) = crate::world::vapour_key(x, y, z) else {
                continue;
            };
            let latent_j = (mass_g as f64 / 1000.0) * latent_j_kg;
            if !latent_j.is_finite() || !self.vapour_add(key, mass_g) {
                continue;
            }
            let from = self.transform(x, y, z, AIR, cause::EVAPORATE);
            if from != id {
                // The block write refused; do not leave an unmatched vapour
                // packet behind. Normal validated writes cannot take this path.
                self.vapour_remove(key, mass_g);
                continue;
            }
            // Latent heat leaves the thermal account into the declared
            // atmosphere. OPEN is intentional: this coarse gas model is not
            // presented as a closed, exact thermodynamic system.
            let _ = self
                .ledger
                .book_energy(Books::OPEN, -latent_j, Some("evaporation"));
        }
    }

    /// Read the row-driven properties needed for one whole-voxel evaporation.
    /// Declared rows have no invented transition or SI values and therefore do
    /// not accidentally join the water cycle.
    fn evaporation_properties(&self, id: u16) -> Option<(u64, f64)> {
        let row = self.mat(id);
        if row.kind != KIND_LIQUID
            || !row.liquid
            || row.boil <= 0
            || row.boil_to != STEAM
        {
            return None;
        }
        let density = row.physical.density_kg_m3.value();
        let latent = row.physical.latent_vaporisation_j_kg.value();
        if !density.is_finite()
            || density <= 0.0
            || !latent.is_finite()
            || latent <= 0.0
        {
            return None;
        }
        let mass_g = self.voxel_mass_g(id)?;
        Some((mass_g, latent))
    }

    /// Move every packet by one declared coarse-cell vector. Destinations must
    /// be inside the finite world and resident; otherwise the packet stays.
    /// Combining packets uses checked integer addition and restores the old
    /// snapshot on any unexpected overflow rather than dropping matter.
    fn advect_vapour(&mut self, delta: [i32; 3]) {
        let old = std::mem::take(&mut self.vapour);
        let mut next: std::collections::BTreeMap<crate::world::VapourKey, u64> =
            std::collections::BTreeMap::new();
        for (&key, &mass) in old.iter() {
            let candidate = (
                key.0 + delta[0] * crate::world::VAPOUR_CELL,
                key.1 + delta[1] * crate::world::VAPOUR_CELL,
                key.2 + delta[2] * crate::world::VAPOUR_CELL,
            );
            let destination = if crate::world::valid_vapour_key(candidate)
                && self.resident(candidate.0, candidate.1, candidate.2)
            {
                candidate
            } else {
                key
            };
            let combined = next
                .get(&destination)
                .copied()
                .unwrap_or(0)
                .checked_add(mass);
            let Some(combined) = combined else {
                self.vapour = old;
                return;
            };
            next.insert(destination, combined);
        }
        self.vapour = next;
    }

    /// A source holds its row's `source_k`. The energy that takes is a declared
    /// non-conservation term: the game says molten stone is hot and does not
    /// yet model what keeps it so, so the books say so by name instead of
    /// pretending the joules came from somewhere. Fire is deliberately not on
    /// this path — a flame is `process_fire`, a finite store (D29).
    fn hold_source(&mut self, x: i32, y: i32, z: i32, sk: i16) {
        let before = self.get_temp(x, y, z);
        if let Some(th) = self.thermal((x, y, z)) {
            let delta = (sk as f64 - before as f64) * th.capacity;
            if delta != 0.0 {
                let _ = self
                    .ledger
                    .book_energy(Books::OPEN, delta, Some("declared source"));
            }
        }
        self.set_temp(x, y, z, sk);
    }

    /// The sun does not wait for the matter queue. Every column in the
    /// gameplay neighbourhood has exactly one face open to the sky (its
    /// topmost non-air cell); this pass finds each of those faces every tick
    /// and books the exchange. Sitting outside the queue is deliberate — the
    /// event-driven band hugs terrain for processing matter, but sky-facing
    /// rock above it still warms in the sun. One bounded column scan per
    /// column; WORLD_H bounds it.
    fn step_sky(&mut self) {
        let r = 2i32; // the neighbourhood enqueue_area keeps alive
        let py = self.height_at(self.px, self.pz);
        let mut sun_total = 0.0f64;
        let mut sky_total = 0.0f64;
        let mut film_total = 0.0f64;
        for dz in -r..=r {
            for dx in -r..=r {
                let x = self.px + dx;
                let z = self.pz + dz;
                let mut face = None;
                let mut y = crate::world::WORLD_H - 1;
                while y >= py - 4 {
                    if self.get_block(x, y, z) != AIR {
                        face = Some(y);
                        break;
                    }
                    y -= 1;
                }
                let Some(y) = face else { continue };
                let id = self.get_block(x, y, z);
                let (sun_j, sky_j, film_j) = self.process_sky_exposure(x, y, z, id);
                sun_total += sun_j;
                sky_total += sky_j;
                film_total += film_j;
            }
        }
        // One named OPEN entry per side per tick — the books say what the
        // world took from the sky, not one line per column they took it in.
        if sun_total != 0.0 {
            let _ = self.ledger.book_energy(
                Books::OPEN,
                sun_total,
                Some("sun absorbed (declared clear-sky flux)"),
            );
        }
        if sky_total != 0.0 {
            let _ = self.ledger.book_energy(
                Books::OPEN,
                -sky_total,
                Some("clear-sky radiation (declared exchange)"),
            );
        }
        if film_total != 0.0 {
            let _ = self.ledger.book_energy(
                Books::OPEN,
                film_total,
                Some("atmospheric moisture (declared)"),
            );
        }
    }

    /// A metre of horizontal face open to the sky: clear-sky sunlight in,
    /// blackbody exchange with the effective sky out. Both terms are sources
    /// and sinks from *outside* the world — the sun's supply and the sky's
    /// heat capacity are not modelled here — so they are booked OPEN, each
    /// under its own name; the closed books stay untouched. Matter whose row
    /// declares no emissivity does not couple this increment (a named gap,
    /// not a deployed zero). The cell keeps its residual; a face standing at
    /// a phase plateau pays its bill with the arriving joules like any other.
    fn process_sky_exposure(&mut self, x: i32, y: i32, z: i32, id: u16) -> (f64, f64, f64) {
        // Only the cell open to the sky feels it: anything above, and it is
        // shade, not sky exposure. The top of the world is open sky by
        // construction (get_block returns AIR).
        if self.get_block(x, y + 1, z) != AIR {
            return (0.0, 0.0, 0.0);
        }
        let emissivity = self.mat(id).physical.emissivity.value();
        if !emissivity.is_finite() || emissivity <= 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let Some(th) = self.thermal((x, y, z)) else {
            return (0.0, 0.0, 0.0);
        };
        let tod = crate::world::scene_tod(self.tick);
        let (sun_w, sky_w) = crate::thermo::surface_exchange_w(emissivity, th.temp, tod);
        // One tick of time; the declared game factor is inside surface_exchange_w.
        let dt = HEAT_TICK_S;
        let sun_j = sun_w * dt;
        let sky_j = sky_w * dt;
        if sun_j == 0.0 && sky_j == 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let capacity = th.capacity;
        let exact = th.temp + (sun_j - sky_j) / capacity;
        let folded = self.deposit_latent((x, y, z), &th, exact);
        self.store_heat((x, y, z), folded);
        let film_j = self.process_dew(x, y, z, id, folded);
        (sun_j, sky_j, film_j)
    }

    /// A skin of dew on the metre of sky-facing face. Below the dew point of
    /// the air cell directly above (read as exact state, not a global mean —
    /// the film tracks the drifting valley instead of a fossilised 293 K),
    /// the face takes on a film; above it, the film evaporates back and can
    /// chill the face by the water row's own declared latent heat. The film
    /// lives in the cell's `data` byte in whole grams (1 g = 2.2695 kJ) — both
    /// directions are integer-atomic, so no sub-gram progress hides anywhere.
    /// Condensation enthalpy enters the face; evaporation enthalpy leaves it.
    /// Both ride one named OPEN aggregate per tick (`atmospheric moisture
    /// (declared)`) — the air's humidity is not the world's. The atmosphere
    /// is unmodeled beyond the one declared scene humidity constant.
    fn process_dew(&mut self, x: i32, y: i32, z: i32, id: u16, t_face: f64) -> f64 {
        let m = self.mat(id);
        // Rows whose `data` byte carries declared gameplay meaning — the plant
        // growth counter (SEED/PLANT1/PLANT2/TALLGRASS, D37) — are refused:
        // the film may not silently share a gameplay byte.
        if m.kind != KIND_SOLID || m.plant {
            return 0.0;
        }
        let Some(air) = self.thermal((x, y + 1, z)) else {
            return 0.0; // no exact air state — no humidity read, no film
        };
        let td = crate::thermo::dew_point_at_scene_humidity_k(air.temp);
        if td <= 0.0 {
            return 0.0; // air outside the committed dew-point band
        }
        let deficit = td - t_face;
        if deficit.abs() < 0.05 {
            return 0.0; // hysteresis around the dew point — no dithering
        }
        // Grams of water row's declared vaporisation enthalpy: the film does
        // real thermodynamic work on the face, and that is what bounds it.
        let j_per_g = self.mat(WATER).physical.latent_vaporisation_j_kg.value() / 1000.0;
        let current = self.get_data(x, y, z) as i64; // whole grams
        let step = ((deficit.abs() * 0.5).floor() as i64).max(1);
        let next = if deficit > 0.0 {
            (current + step).min(crate::thermo::FILM_CAP_G as i64)
        } else {
            (current - step).max(0)
        };
        let delta_g = next - current;
        if delta_g == 0 {
            return 0.0;
        }
        self.set_data(x, y, z, next as u8);
        let j = delta_g as f64 * j_per_g;
        // The enthalpy crosses: condensation (+j) warms the face, evaporation
        // (−j) cools it. Through the latent fold — a face standing at a
        // plateau pays its bill with arriving joules like any other.
        if let Some(th) = self.thermal((x, y, z)) {
            let exact = th.temp + j / th.capacity;
            let folded = self.deposit_latent((x, y, z), &th, exact);
            self.store_heat((x, y, z), folded);
        }
        j
    }

    fn process_cell(&mut self, x: i32, y: i32, z: i32) {
        let id = self.get_block(x, y, z);
        if id == AIR {
            return;
        }
        let m = self.mat(id);

        // V12 marked steam is owned by the weather law, not by ordinary gas
        // rise/dispersal or phase condensation. Unmarked steam is unchanged.
        if id == STEAM {
            let phase = crate::world::weather_phase(self.get_aux(x, y, z));
            if phase != 0 {
                self.process_weather(x, y, z, phase);
                return;
            }
        }

        // Dispatch on the row's kind, never on the id (D19).
        match m.kind {
            KIND_LIQUID => self.process_liquid(x, y, z, id),
            KIND_GAS => self.process_steam(x, y, z, id),
            KIND_FIRE => self.process_fire(x, y, z, id),
            KIND_SIGNAL | KIND_LAMP | KIND_GATE | KIND_LATCH | KIND_COUNTER | KIND_NOT | KIND_DISPLAY | KIND_REGISTER | KIND_SELECT | KIND_PROGRAM => {
                self.process_information(x, y, z)
            }
            _ => {}
        }

        // A cell that moved or changed above is no longer `id`: applying `id`'s
        // laws to what is left behind would make matter out of nothing.
        if self.get_block(x, y, z) != id {
            return;
        }
        let carried_seed = m.dispersal_gravity
            && self.get_aux(x, y, z) & AUX_DISPERSED_SEED != 0;
        if m.gravity || carried_seed {
            self.process_gravity(x, y, z, id);
            if self.get_block(x, y, z) != id {
                return;
            }
        }
        if m.plant {
            self.process_plant(x, y, z, id);
            if self.get_block(x, y, z) != id {
                return;
            }
        }
        // Ignition by adjacency and temperature.
        if m.flammable > 0 && self.get_temp(x, y, z) >= IGNITION_K {
            if self.adjacent_matches(x, y, z, FIRE) || self.adjacent_matches(x, y, z, LAVA) {
                self.ignite(x, y, z);
                return;
            }
        }

        self.process_phase(x, y, z);
    }

    // ------------------------------------------------------------ information
    /// A pulse is a byte of state, not magic: 15 at a declared source (fire,
    /// lava), one less per signal cell, full strength out of an open gate. The
    /// level lives in `data[]`; lighting reads it through `row_glow`.
    fn pulse_input(&self, id: u16, data: u8) -> u8 {
        let m = self.mat(id);
        if m.source_k > 0 {
            15
        } else if m.kind == KIND_SIGNAL && data != 0 {
            data.min(15)
        } else if m.kind == KIND_GATE && data != 0 {
            15
        } else if m.kind == KIND_LATCH && data & 1 != 0 {
            15
        } else if m.kind == KIND_COUNTER && data & 2 != 0 {
            15
        } else if m.kind == KIND_NOT && data & 1 != 0 {
            15
        } else if m.kind == KIND_REGISTER && data & 8 != 0 {
            15
        } else if matches!(m.kind, KIND_SELECT | KIND_PROGRAM) && data & 1 != 0 {
            15
        } else {
            0
        }
    }

    /// Whether a face connects two information participants. Input and output
    /// masks are independent, so a chain can turn a corner without making a
    /// primitive read the output it just drove. Environmental heat sources have
    /// no output mask; undirected rows retain the legacy all-face default.
    fn connection_allowed(&self, reader: (i32, i32, i32), src: (i32, i32, i32)) -> bool {
        let (rx, ry, rz) = reader;
        let (sx, sy, sz) = src;
        let rid = self.get_block(rx, ry, rz);
        if is_information_kind(self.mat(rid).kind) {
            let (input, _) = self.info_masks(rx, ry, rz);
            let delta = [sx - rx, sy - ry, sz - rz];
            if face_bit(delta).is_some_and(|bit| input & bit == 0) {
                return false;
            }
        }
        let sid = self.get_block(sx, sy, sz);
        if is_information_kind(self.mat(sid).kind) {
            let (_, output) = self.info_masks(sx, sy, sz);
            let delta = [rx - sx, ry - sy, rz - sz];
            if face_bit(delta).is_some_and(|bit| output & bit == 0) {
                return false;
            }
        }
        true
    }

    /// The level `src` delivers to the cell `reader`, after the shared V8 face
    /// law. A directed source drives only its output faces; a directed reader
    /// accepts input only on its input faces.
    fn feeds(&self, reader: (i32, i32, i32), src: (i32, i32, i32)) -> u8 {
        if !self.connection_allowed(reader, src) {
            return 0;
        }
        let (sx, sy, sz) = src;
        let sid = self.get_block(sx, sy, sz);
        let sd = self.get_data(sx, sy, sz);
        self.pulse_input(sid, sd)
    }

    fn process_information(&mut self, x: i32, y: i32, z: i32) {
        let id = self.get_block(x, y, z);
        let kind = self.mat(id).kind;
        if kind == KIND_SIGNAL {
            let mut best = 0u8;
            for (nx, ny, nz) in neighbors6(x, y, z) {
                let nid = self.get_block(nx, ny, nz);
                let level = self.feeds((x, y, z), (nx, ny, nz));
                if level == 0 {
                    continue;
                }
                // A signal source loses one step crossing into the next cell;
                // a declared heat source or an open gate starts it fresh.
                let step = if self.mat(nid).source_k > 0 || self.mat(nid).kind == KIND_GATE {
                    0
                } else {
                    1
                };
                best = best.max(level.saturating_sub(step));
            }
            let current = self.get_data(x, y, z);
            if best != current {
                self.pending_info.push((x, y, z, best));
                self.enqueue(x, y, z);
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
            return;
        }

        // The latch remembers: a rising edge at its inputs flips its stored
        // bit; the bit is held until the next rising edge flips it back. The
        // previous-input bit (bit 1) is what makes the edge detectable and is
        // edge memory, not state the game can read; the remembered bit is
        // bit 0, which is what glow and pulse_input read.
        if kind == KIND_LATCH {
            let mut inputs = 0u8;
            for (nx, ny, nz) in neighbors6(x, y, z) {
                if self.feeds((x, y, z), (nx, ny, nz)) > 0 {
                    inputs = inputs.saturating_add(1);
                }
            }
            let high = inputs > 0;
            let current = self.get_data(x, y, z);
            let state = current & 1;
            let prev = (current >> 1) & 1;
            let toggle = high && prev == 0;
            let next = (if toggle { state ^ 1 } else { state }) | (u8::from(high) << 1);
            if next != current {
                self.pending_info.push((x, y, z, next));
                self.enqueue(x, y, z);
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
            return;
        }

        // The counter counts: every rising edge steps a two-bit count
        // (bits 0-1); its high bit is its output — a half-period level,
        // dividing the input rate by four when read as a full cycle.
        // Bit 3 is the previous input-high reading (edge memory, not
        // exposed to the game). A static input therefore never advances
        // the count; only rising edges do.
        if kind == KIND_COUNTER {
            let mut inputs = 0u8;
            for (nx, ny, nz) in neighbors6(x, y, z) {
                if self.feeds((x, y, z), (nx, ny, nz)) > 0 {
                    inputs = inputs.saturating_add(1);
                }
            }
            let high = inputs > 0;
            let current = self.get_data(x, y, z);
            let count = current & 3;
            let prev = (current >> 3) & 1;
            let edge = high && prev == 0;
            let next_count = if edge { (count + 1) & 3 } else { count };
            let next = next_count | (u8::from(high) << 3);
            if next != current {
                self.pending_info.push((x, y, z, next));
                self.enqueue(x, y, z);
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
            return;
        }

        let mut inputs = 0u8;
        for (nx, ny, nz) in neighbors6(x, y, z) {
            if self.feeds((x, y, z), (nx, ny, nz)) > 0 {
                inputs = inputs.saturating_add(1);
            }
        }
        // The display reads the value of the counter or register beside it
        // (the first such neighbour in the fixed neighbour order); with none,
        // it reads zero. It is not an emitter, so nothing feeds back from it.
        if kind == KIND_DISPLAY {
            let mut value = 0u8;
            for (nx, ny, nz) in neighbors6(x, y, z) {
                if !self.connection_allowed((x, y, z), (nx, ny, nz)) {
                    continue;
                }
                let nid = self.get_block(nx, ny, nz);
                let nd = self.get_data(nx, ny, nz);
                let read = match self.mat(nid).kind {
                    KIND_COUNTER => Some(nd & 3),
                    KIND_REGISTER => Some(nd & 15),
                    _ => None,
                };
                if let Some(v) = read {
                    value = v;
                    break;
                }
            }
            if self.get_data(x, y, z) != value {
                self.pending_info.push((x, y, z, value));
            }
            return;
        }

        // The register counts: a rising edge at its inputs steps a four-bit
        // value (bits 0-3, wrapping 15 -> 0) and holds it between edges. Its
        // top bit (bit 3) is its output; bit 4 is edge memory.
        if kind == KIND_REGISTER {
            // Faces: the four horizontal faces count (a rising edge on any of
            // them steps the value); the bottom face is the serial clock and
            // the top face the serial data. On a rising edge of the clock the
            // value shifts left and takes the data bit, so four clock pulses,
            // most significant bit first, load a nibble. Nothing else moves it.
            let mut horizontal = 0u8;
            for (nx, ny, nz) in [(x + 1, y, z), (x - 1, y, z), (x, y, z + 1), (x, y, z - 1)] {
                if self.feeds((x, y, z), (nx, ny, nz)) > 0 {
                    horizontal = horizontal.saturating_add(1);
                }
            }
            let clock = self.feeds((x, y, z), (x, y - 1, z)) > 0;
            let data = self.feeds((x, y, z), (x, y + 1, z)) > 0;
            let high = horizontal > 0;
            let current = self.get_data(x, y, z);
            let value = current & 15;
            // Bit 4: previous horizontal-high (count edge). Bit 5: previous clock-high.
            let prev_count = (current >> 4) & 1;
            let prev_clock = (current >> 5) & 1;
            let count_edge = high && prev_count == 0;
            let clock_edge = clock && prev_clock == 0;
            let next_value = if clock_edge {
                ((value << 1) | u8::from(data)) & 15
            } else if count_edge {
                (value + 1) & 15
            } else {
                value
            };
            let next = next_value | (u8::from(high) << 4) | (u8::from(clock) << 5);
            if next != current {
                self.pending_info.push((x, y, z, next));
                self.enqueue(x, y, z);
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
            return;
        }

        // V10 PROGRAM reads the same four roles as SELECT, but its output is
        // selected from the declaration's eight-entry data table. The table is
        // copied out of the declaration before any pending write is committed;
        // there is no code evaluation or engine access in the declaration.
        if kind == KIND_PROGRAM {
            let current = self.get_data(x, y, z);
            let Some(table) = self.program(id) else {
                if current != 0 {
                    self.pending_info.push((x, y, z, 0));
                    self.enqueue(x, y, z);
                    for (nx, ny, nz) in neighbors6(x, y, z) {
                        self.enqueue(nx, ny, nz);
                    }
                }
                return;
            };
            let Some(faces) = program_faces(self.get_aux(x, y, z)) else {
                // A malformed wiring must not become an undirected process or
                // leave a stale output pulse glowing.
                if current != 0 {
                    self.pending_info.push((x, y, z, 0));
                    self.enqueue(x, y, z);
                    for (nx, ny, nz) in neighbors6(x, y, z) {
                        self.enqueue(nx, ny, nz);
                    }
                }
                return;
            };
            let at = (x, y, z);
            let neighbour = |face: [i32; 3]| (x + face[0], y + face[1], z + face[2]);
            let control = self.feeds(at, neighbour(faces[0])) > 0;
            let input_a = self.feeds(at, neighbour(faces[1])) > 0;
            let input_b = self.feeds(at, neighbour(faces[2])) > 0;
            let next = table.evaluate(control, input_a, input_b, current & 1 != 0);
            if next != current {
                self.pending_info.push((x, y, z, next));
                self.enqueue(x, y, z);
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
            return;
        }

        // SELECT is the first conditional composition primitive. Its auxiliary
        // word names four distinct faces in control/A/B/output order. Read each
        // role only on its own face; the shared router separately prevents the
        // output face from feeding the cell and its input faces from emitting.
        // The output is binary, like GATE/LATCH/NOT: a selected pulse becomes a
        // full-strength pulse when it leaves the output face.
        if kind == KIND_SELECT {
            let current = self.get_data(x, y, z);
            let Some(faces) = select_faces(self.get_aux(x, y, z)) else {
                // Fail closed: malformed state cannot turn into an undirected
                // multiplexer or leave a stale output glowing.
                if current != 0 {
                    self.pending_info.push((x, y, z, 0));
                    self.enqueue(x, y, z);
                    for (nx, ny, nz) in neighbors6(x, y, z) {
                        self.enqueue(nx, ny, nz);
                    }
                }
                return;
            };
            let at = (x, y, z);
            let neighbour = |face: [i32; 3]| (x + face[0], y + face[1], z + face[2]);
            let control = self.feeds(at, neighbour(faces[0])) > 0;
            let input_a = self.feeds(at, neighbour(faces[1])) > 0;
            let input_b = self.feeds(at, neighbour(faces[2])) > 0;
            let next = u8::from(select_output(control, input_a, input_b));
            if next != current {
                self.pending_info.push((x, y, z, next));
                self.enqueue(x, y, z);
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
            return;
        }

        // The inverter is the complement of its inputs: lit while no pulse
        // reaches it. It is a level, not an edge, so it needs no memory bit;
        // a change is announced to every neighbour, as a gate's is.
        if kind == KIND_NOT {
            let mut inputs = 0u8;
            for (nx, ny, nz) in neighbors6(x, y, z) {
                if self.feeds((x, y, z), (nx, ny, nz)) > 0 {
                    inputs = inputs.saturating_add(1);
                }
            }
            let lit = inputs == 0;
            let current = self.get_data(x, y, z);
            // Bit 0 is the output; bits 1-3 carry the facing and are kept.
            let next = (current & 0b1110) | u8::from(lit);
            if next != current {
                self.pending_info.push((x, y, z, next));
                self.enqueue(x, y, z);
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
            return;
        }

        // A lamp answers one pulse; a gate opens where two meet.
        let open = if kind == KIND_GATE { inputs >= 2 } else { inputs >= 1 };
        let current = self.get_data(x, y, z) != 0;
        if open != current {
            self.pending_info.push((x, y, z, u8::from(open)));
            self.enqueue(x, y, z);
            if kind == KIND_GATE {
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
        }
    }

    // ------------------------------------------------------------ gravity
    fn process_gravity(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let below = self.get_block(x, y - 1, z);
        if below == AIR || below == WATER || below == STEAM || below == LAVA {
            let carried_aux = self.get_aux(x, y, z) & AUX_DISPERSED_SEED;
            self.set_block(x, y - 1, z, id);
            if carried_aux != 0 {
                self.set_aux(x, y - 1, z, carried_aux);
            }
            self.set_block(x, y, z, below);
            self.enqueue(x, y - 1, z);
            self.enqueue(x, y, z);
            for (nx, ny, nz) in neighbors6(x, y - 1, z) {
                self.enqueue(nx, ny, nz);
            }
        }
    }

    // ------------------------------------------------------------ liquids
    /// V13 granular rows are the existing solid, gravity-driven, non-plant
    /// rows (sand, gravel and ash). Declared rows keep their zero defaults and
    /// therefore cannot accidentally acquire sediment behavior. Bedrock and
    /// other unbreakable matter are excluded by both row properties.
    fn granular_row(&self, id: u16) -> bool {
        let row = self.mat(id);
        row.kind == KIND_SOLID && row.gravity && !row.plant && row.hardness < 255
    }

    /// Entrain one whole granular cell into the air immediately downstream of
    /// a strong water flow. The water stays in place for this step; its ordinary
    /// flow can then occupy the vacated bank on a later tick. The moved cell
    /// keeps its data, auxiliary state and raw thermal representation, and
    /// ordinary gravity deposits it when the flow no longer entrains it.
    fn try_erode_sediment(&mut self, x: i32, y: i32, z: i32, id: u16) -> bool {
        if id != WATER {
            return false;
        }
        let row = self.mat(id);
        let dist = self.get_data(x, y, z);
        if row.spread == 0
            || dist >= row.spread
            || dist >= crate::world::SEDIMENT_SHEAR_THRESHOLD
        {
            return false;
        }
        let start = (hash01(self.seed ^ 0xeeee, x, y, z + self.tick as i32) * 4.0) as usize;
        for k in 0..4 {
            let d = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)][(start + k) % 4];
            let nx = x + d.0;
            let nz = z + d.1;
            let nid = self.get_block(nx, y, nz);
            if !self.granular_row(nid) {
                continue;
            }
            let bx = nx + d.0;
            let bz = nz + d.1;
            if !self.resident(bx, y, bz) || self.get_block(bx, y, bz) != AIR {
                continue;
            }
            let source_at = (nx, y, nz);
            let destination_at = (bx, y, bz);
            let Some(source_state) = self.cell_state(source_at) else {
                continue;
            };
            let Some(destination_state) = self.cell_state(destination_at) else {
                continue;
            };
            let rollback = self.cell_move_rollback(source_at, destination_at, source_state, destination_state);
            // Install the destination before removing the source. Every
            // unexpected refused write rolls back both cells, not just the
            // destination, and emits no journal entries for the aborted move.
            let old_destination = self.transform(bx, y, bz, nid, cause::DEPOSIT);
            if old_destination != AIR || self.get_block(bx, y, bz) != nid {
                let restored = self.rollback_cell_move(rollback);
                debug_assert!(restored, "sediment destination rollback failed");
                return false;
            }
            let old_source = self.transform(nx, y, nz, AIR, cause::ERODE);
            if old_source != nid || self.get_block(nx, y, nz) != AIR {
                let restored = self.rollback_cell_move(rollback);
                debug_assert!(restored, "sediment source rollback failed");
                return false;
            }
            // A moving grain carries its raw payload, but not the hand-shaped
            // provenance or soil index of its old location. In particular,
            // copying temp + residual through store_heat would change a valid
            // non-canonical (integer, residual) pair; restore the bits instead.
            let (soil_fertility, soil_moisture) =
                crate::world::default_soil(self.seed, bx, y, bz, nid);
            let delivered = CellState {
                shaped: false,
                soil_fertility,
                soil_moisture,
                ..source_state
            };
            if !self.restore_cell(destination_at, delivered) {
                let restored = self.rollback_cell_move(rollback);
                debug_assert!(restored, "sediment delivery rollback failed");
                return false;
            }
            self.update_cell_hot(source_at);
            self.enqueue(x, y, z);
            self.enqueue(nx, y, nz);
            self.enqueue(bx, y, bz);
            return true;
        }
        false
    }

    /// One liquid law for every liquid row (D19): the row's `flow_period`
    /// paces it (lava is viscous — it flows every third tick and waits for
    /// its turn), `spread` bounds sideways travel (lava only falls, and
    /// spread is pressure lost one unit per cell). A source liquid holds its
    /// `source_k`. The one reaction pair is water↔lava: whichever side is
    /// processed, the water becomes steam and the lava becomes stone
    /// (`cause::MEET`); lava also kindles flammable neighbours it touches.
    fn process_liquid(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let m = self.mat(id);
        if m.source_k > 0 {
            self.set_temp(x, y, z, m.source_k);
        }
        if m.flow_period > 1 && self.tick % m.flow_period as u64 != 0 {
            self.enqueue(x, y, z);
            return;
        }
        for (nx, ny, nz) in neighbors6(x, y, z) {
            let nid = self.get_block(nx, ny, nz);
            if id == LAVA && self.mat(nid).flammable > 0 {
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

        // V13 erosion is one atomic whole-cell step. A refused move leaves the
        // ordinary liquid law untouched; a successful move wakes both cells.
        if self.try_erode_sediment(x, y, z, id) {
            return;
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
    fn process_steam(&mut self, x: i32, y: i32, z: i32, id: u16) {
        self.enqueue(x, y, z);
        // It climbs one cell a tick: a cell it has just reached waits.
        let now = (self.tick & 0x7f) as u8;
        if self.get_data(x, y, z) == now {
            return;
        }
        // The thinning law cools the *exact* temperature (residual included),
        // one degree per tick. Reading the public rounded kelvin here made the
        // law a no-op: a one-kelvin loss never crosses the two-kelvin commit
        // band, so steam never actually cooled and condensation was
        // unreachable (found by the end-to-end sealed-steam test). The exact
        // value includes the faces' residual, so it decreases every tick.
        let Some(th) = self.thermal((x, y, z)) else {
            return;
        };
        let exact = th.temp - 1.0;
        let folded = self.deposit_latent((x, y, z), &th, exact);
        let pinned = (folded - exact).abs() > 1.0e-12;
        if !pinned {
            // Above the plateau the thinned joules leave the world: that is
            // the declared gas model, and the books carry it under its name.
            // At the plateau nothing leaves — the joules are the pending
            // vaporisation bill, exactly the enthalpy condensation owes.
            let _ = self
                .ledger
                .book_energy(Books::OPEN, -th.capacity, Some("declared gas model"));
        }
        // Saturated steam cannot thin away: once the cell stands at the
        // declared saturation plateau (368 K), the only physical outcome is
        // condensation when the bill is paid — the dispersal branch is legal
        // only strictly above the plateau, where unsaturated steam can expand
        // into unsaturated surroundings. Dispersal is booked with everything
        // it erases; a named declared term, never a silent hole.
        let plateau = self.mat(id).freeze;
        let at_plateau = plateau > 0 && (th.temp as i16) <= plateau;
        let salt = self.seed ^ self.tick.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        if self.get_block(x, y + 1, z) == AIR && hash01(salt ^ 0xcccc, x, y, z) < 0.5 {
            self.set_block(x, y + 1, z, id);
            self.set_block(x, y, z, AIR);
            self.set_data(x, y + 1, z, now);
            // The newborn cell carries the row's spawn warmth from set_block;
            // overwrite with the thinning's own exact value so rising steam
            // keeps cooling instead of reheating on every hop.
            self.store_plateau((x, y + 1, z), folded);
            self.enqueue(x, y + 1, z);
        } else if !at_plateau && hash01(salt ^ 0xcccd, x, y, z) < 0.02 {
            let erased = th.capacity * th.temp + self.latent_at(x, y, z).abs();
            let _ = self
                .ledger
                .book_energy(Books::OPEN, -erased, Some("declared gas model"));
            self.transform(x, y, z, AIR, cause::DISPERSE);
        } else {
            self.store_heat((x, y, z), folded);
        }
    }

    /// V12 weather cells are marked steam, so the ordinary gas processor never
    /// moves or condenses away a packet behind the weather law's back.
    fn process_weather(&mut self, x: i32, y: i32, z: i32, phase: u8) {
        match phase {
            crate::world::WEATHER_CLOUD => {
                let left = self.get_data(x, y, z);
                if left > 0 {
                    self.set_data(x, y, z, left - 1);
                    self.enqueue(x, y, z);
                    return;
                }
                if self.set_aux(x, y, z, crate::world::RAIN_AUX) {
                    self.set_data(x, y, z, 0);
                    self.enqueue(x, y, z);
                }
            }
            crate::world::WEATHER_RAIN => self.process_rain(x, y, z),
            _ => {}
        }
    }

    /// Rain that lands above soil also raises its separate growth-water index.
    /// The liquid voxel remains in the mass account; moisture is not a second
    /// copy of that mass.
    fn rain_soil_impact(&mut self, x: i32, y: i32, z: i32) {
        if !matches!(self.get_block(x, y - 1, z), DIRT | GRASS) {
            return;
        }
        let (fertility, moisture) = self.get_soil(x, y - 1, z);
        self.set_soil(
            x,
            y - 1,
            z,
            fertility,
            moisture.saturating_add(crate::world::RAIN_SOIL_MOISTURE),
        );
    }

    /// One whole water-voxel packet falls at most one cell per tick. Rain that
    /// touches flame quenches it and becomes liquid water; rain that reaches
    /// any other occupied cell also becomes liquid water. In particular soil
    /// moisture is a gameplay index, not a second copy of the water mass.
    fn process_rain(&mut self, x: i32, y: i32, z: i32) {
        if self.weather_at(x, y, z) != crate::world::WEATHER_RAIN {
            return;
        }
        let exact_temp = self.thermal((x, y, z)).map(|th| th.temp);
        let flame = neighbors6(x, y, z)
            .into_iter()
            .find(|&(nx, ny, nz)| self.get_block(nx, ny, nz) == FIRE);
        if let Some((fx, fy, fz)) = flame {
            let old_fire = self.transform(fx, fy, fz, AIR, cause::QUENCH);
            let old_rain = self.transform(x, y, z, WATER, cause::RAIN);
            if old_fire == FIRE && old_rain == STEAM {
                if let Some(exact) = exact_temp {
                    self.store_heat((x, y, z), exact);
                }
                self.hot.remove(&(fx, fy, fz));
                self.rain_soil_impact(x, y, z);
                self.enqueue(fx, fy, fz);
                self.enqueue(x, y, z);
                for (nx, ny, nz) in neighbors6(x, y, z) {
                    self.enqueue(nx, ny, nz);
                }
            }
            return;
        }

        let below = self.get_block(x, y - 1, z);
        if below == AIR && y > 0 && self.resident(x, y - 1, z) {
            // Do not overwrite an occupied or malformed destination. The
            // source remains the sole owner of the packet until both writes
            // have succeeded.
            if self.get_aux(x, y - 1, z) != 0 {
                self.enqueue(x, y, z);
                return;
            }
            self.set_block(x, y - 1, z, STEAM);
            // `set_block` intentionally clears data and auxiliary state. Set
            // the weather marker last so the destination cannot lose its phase
            // between the block write and the following weather tick.
            self.set_data(x, y - 1, z, 0);
            if !self.set_aux(x, y - 1, z, crate::world::RAIN_AUX) {
                self.set_block(x, y - 1, z, AIR);
                self.enqueue(x, y, z);
                return;
            }
            self.set_block(x, y, z, AIR);
            self.hot.remove(&(x, y, z));
            if let Some(exact) = exact_temp {
                self.store_heat((x, y - 1, z), exact);
            }
            self.enqueue(x, y - 1, z);
            self.enqueue(x, y, z);
            return;
        }

        // Impact: the rain packet becomes one ordinary water voxel. If the
        // cell below is soil, also raise its declared growth-water index; the
        // liquid voxel remains in the mass account rather than being absorbed
        // into an untracked moisture number.
        let old = self.transform(x, y, z, WATER, cause::RAIN);
        if old != STEAM {
            return;
        }
        if let Some(exact) = exact_temp {
            // A phase change lands at its thermodynamic state, not at the new
            // row's spawn temperature. Preserve the exact falling-packet
            // temperature through the coarse rain-to-liquid transition.
            self.store_heat((x, y, z), exact);
        } else {
            self.set_temp(x, y, z, self.mat(STEAM).freeze);
        }
        self.rain_soil_impact(x, y, z);
        self.enqueue(x, y, z);
        self.enqueue(x, y - 1, z);
        for (nx, ny, nz) in neighbors6(x, y, z) {
            self.enqueue(nx, ny, nz);
        }
    }

    /// Choose a deterministic resident air cell in one coarse vapour key.
    /// Only a cell at or below the steam row's declared saturation temperature
    /// can condense; warm sunny cells leave their packet in the field.
    fn cloud_destination(&self, key: crate::world::VapourKey) -> Option<(i32, i32, i32)> {
        let saturation = self.mat(STEAM).freeze;
        if saturation <= 0 {
            return None;
        }
        for dy in 0..crate::world::VAPOUR_CELL {
            for dz in 0..crate::world::VAPOUR_CELL {
                for dx in 0..crate::world::VAPOUR_CELL {
                    let at = (key.0 + dx, key.1 + dy, key.2 + dz);
                    if !self.resident(at.0, at.1, at.2)
                        || self.get_block(at.0, at.1, at.2) != AIR
                        || self.get_aux(at.0, at.1, at.2) != 0
                        || self.get_temp(at.0, at.1, at.2) > saturation
                    {
                        continue;
                    }
                    return Some(at);
                }
            }
        }
        None
    }

    /// Condense at most one whole packet from each saturated coarse key. The
    /// field is changed only after a cloud cell and its marker have been
    /// installed; a refused write restores the packet and leaves no cloud.
    fn condense_vapour(&mut self) {
        let Some((packet_g, latent_j_kg)) = self.evaporation_properties(WATER) else {
            return;
        };
        let keys: Vec<crate::world::VapourKey> = self.vapour.keys().copied().collect();
        for key in keys {
            let Some(&mass) = self.vapour.get(&key) else { continue };
            // Remove only a whole packet. Any remainder stays in the sparse
            // field, so arbitrary valid HUA7 masses never lose or gain water.
            let saturation_mass = packet_g.max(crate::world::VAPOUR_SATURATION_G);
            if mass < saturation_mass {
                continue;
            }
            let Some((x, y, z)) = self.cloud_destination(key) else { continue };
            if !self.vapour_remove(key, packet_g) {
                continue;
            }
            let old = self.transform(x, y, z, STEAM, cause::CONDENSE);
            if old != AIR || !self.set_aux(x, y, z, crate::world::CLOUD_AUX) {
                // Normal validated writes cannot take this branch. Restore the
                // field and the cell rather than silently dropping a packet.
                if old == AIR {
                    self.set_block(x, y, z, AIR);
                }
                let _ = self.vapour_add(key, packet_g);
                continue;
            }
            self.set_data(x, y, z, crate::world::CLOUD_HOLD_TICKS);
            // Condensation lands on the steam row's declared saturation line,
            // not on the 400 K spawn used by ordinary boiled steam.
            self.set_temp(x, y, z, self.mat(STEAM).freeze);
            let latent_j = (packet_g as f64 / 1000.0) * latent_j_kg;
            if latent_j.is_finite() {
                let _ = self
                    .ledger
                    .book_energy(Books::OPEN, latent_j, Some("condensation"));
            }
            self.enqueue(x, y, z);
        }
    }

    /// Any correction to an exact temperature that must pass through the
    /// plateau law: overshoot past a declared plateau becomes progress on the
    /// latent bill (DECISIONS D28), never free sensible heat. Used by the gas
    /// thinning law to cool condensing cells and by the fire hold to warm a
    /// flame stored below its plateau, both through one mechanism.
    fn store_plateau(&mut self, at: (i32, i32, i32), exact: f64) {
        let Some(th) = self.thermal(at) else { return };
        let folded = self.deposit_latent(at, &th, exact);
        self.store_heat(at, folded);
    }

    // ------------------------------------------------------------ fire
    fn ignite(&mut self, x: i32, y: i32, z: i32) {
        // Kindling a fuel releases chemical potential. The first heat is a
        // closed transfer from chemical to thermal (D32): the same joule is
        // booked on ENERGY and on CHEMICAL with opposite signs, so a burn
        // leaves `net_j + chemical_j == 0` in the account. The newborn flame is
        // a store of joules, not a boundary condition: the store is charged
        // here and depletes as it burns (D29). The charge itself books
        // nothing — unspent fuel potential has not moved; the books account
        // each joule the moment it leaves chemical form.
        let spawn = self.mat(FIRE).spawn_k;
        if let Some(th) = self.thermal((x, y, z)) {
            let delta = (spawn as f64 - self.get_temp(x, y, z) as f64) * th.capacity;
            if delta != 0.0 {
                let _ = self.ledger.book_energy(Books::ENERGY, delta, None);
                let _ = self.ledger.book_energy(Books::CHEMICAL, -delta, None);
            }
        }
        // The newborn flame carries the kindled fuel's declared store (D38):
        // mass per cell (ρ × 1 m³, D35) × declared enthalpy of combustion,
        // scaled to the log anchor. Read BEFORE the transform hides the id.
        let fuel = self.get_block(x, y, z);
        self.transform(x, y, z, FIRE, cause::KINDLE);
        self.set_data(x, y, z, 0);
        self.set_temp(x, y, z, spawn);
        self.set_fuel(x, y, z, crate::thermo::combustion_store_j(&self.mats, fuel));
        self.enqueue(x, y, z);
    }

    /// A flame is a finite store of chemical energy, not an infinite source.
    /// The store depletes every tick it burns — the idle draw (light, shimmer,
    /// flicker) always, plus the joules needed to hold the flame at its own
    /// plateau — through Helicity's FiniteSource law (`thermo::FiniteSource`):
    /// release_j(dt, demand) = min(remaining, max_power·dt, demand·dt). When
    /// the store is empty the fire ends with the same wastes the old age clock
    /// produced (25% ash by declared hash, otherwise air), under `cause::SPENT`.
    /// The `+250 K per tick` neighbour warm is a declared OPEN loss by name;
    /// an entire neighbourhood of voxels cannot be paid from this store, so
    /// the books say so instead of pretending it does not (D29). What the burn
    /// pays into heat is a closed CHEMICAL→ENERGY transfer (D32); what leaves
    /// as light is declared OPEN (`radiated light`).
    fn process_fire(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let fk = self.mat(id).source_k;

        // HUA3 resets the transient store on load; a flame that survives a
        // save/reload is charged one fresh declared store. A reload is not a
        // flow at the ledger boundary, so nothing is booked (D32); the store
        // pays as it burns, like any other flame.
        let mut remaining = self.fuel_at(x, y, z);
        if remaining <= 0.0 {
            // A reload is not a flow at the ledger boundary (D32): one fresh
            // anchor store, declared. The HUA3 save does not carry the fuel's
            // identity, so the reload cannot be per-fuel — and says so.
            remaining = crate::thermo::FIRE_FUEL_J;
            self.set_fuel(x, y, z, remaining);
        }

        // One release law per tick: the store is a single FiniteSource that
        // pays the hold first, then the idle burn. Refusal (a non-finite or
        // negative store) kills the flame once it is noticed — never a zombie.
        let own_t = self.get_temp(x, y, z);
        let own_need = match self.thermal((x, y, z)) {
            Some(th) => (fk as f64 - own_t as f64).max(0.0) * th.capacity,
            None => 0.0,
        };
        let mut store = match crate::thermo::FiniteSource::new(remaining, FIRE_MAX_POWER_W) {
            Ok(store) => store,
            Err(_) => {
                self.set_fuel(x, y, z, 0.0);
                self.transform(x, y, z, AIR, cause::SPENT);
                self.hot.remove(&(x, y, z));
                return;
            }
        };
        // The store cannot give more than it holds; the demand is the full
        // need, capped by the release law and the rate cap.
        let hold_j = store.release_j(HEAT_TICK_S, own_need / HEAT_TICK_S);
        if own_need > 0.0 && hold_j > 0.0 {
            if let Some(th) = self.thermal((x, y, z)) {
                // The hold is chemical potential becoming heat in the flame's
                // own cell: a closed CHEMICAL→ENERGY transfer (D32). The joule
                // is booked on both books with opposite signs.
                let _ = self.ledger.book_energy(Books::ENERGY, hold_j, None);
                let _ = self.ledger.book_energy(Books::CHEMICAL, -hold_j, None);
                let exact = own_t as f64 + hold_j / th.capacity;
                self.store_plateau((x, y, z), exact);
            }
        }

        for (nx, ny, nz) in neighbors6(x, y, z) {
            // A flame cannot make anything hotter than itself.
            let t = self.get_temp(nx, ny, nz);
            if t < fk {
                let raised = (t + 250).min(fk);
                if let Some(th) = self.thermal((nx, ny, nz)) {
                    let delta = (raised - t) as f64 * th.capacity;
                    let _ = self.ledger.book_energy(Books::OPEN, delta, Some("flame"));
                }
                self.set_temp(nx, ny, nz, raised);
            }
            let nid = self.get_block(nx, ny, nz);
            if self.mats[nid as usize].flammable > 0 && self.mat(nid).kind != KIND_FIRE {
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

        // The declared idle burn: the flame spends even in an empty room. The
        // joules leave as light and flicker, which leaves the thermal system;
        // the disappearance is declared open under one name. What the burn
        // pays into heat is booked above, as it moves (D32); the store's
        // remaining joules are not a booking — they are fuel potential, and
        // the books account each joule the moment it leaves chemical form.
        let idle_j = store.release_j(HEAT_TICK_S, FIRE_IDLE_DRAW_W);
        remaining = store.remaining_j();
        if idle_j > 0.0 {
            let _ = self
                .ledger
                .book_energy(Books::OPEN, -idle_j, Some("radiated light"));
        }

        if remaining <= 0.0 {
            let r = hash01(self.seed ^ 0xdddd, x, y, z);
            let remain = if r < 0.25 { ASH } else { AIR };
            self.set_fuel(x, y, z, 0.0);
            self.transform(x, y, z, remain, cause::SPENT);
            self.hot.remove(&(x, y, z));
        } else {
            self.set_fuel(x, y, z, remaining);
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
        let p = &self.mats[id as usize].physical;
        let rho = p.density_kg_m3.value();
        let cp = p.specific_heat_j_kg_k.value();
        // Nonzero legacy rows use their SI conductivity directly. The zero
        // legacy gas rows use a declared small game-scale multiplier so heated
        // gas can still cool into matter without a runaway gas-only front.
        let gas_scale = if self.mats[id as usize].conductivity == 0 {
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
        let dt = HEAT_TICK_S / HEAT_SUBSTEPS as f64;
        let fraction = crate::physics::sim_exchange_fraction(k, rho, cp, dt, HEAT_BLOCK_M);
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
    /// temperature changes plus `q`, the energy per scaled tick that left `a`
    /// and reached `b`; multiplying each temperature change by its cell's
    /// rho*cp gives `q` and `-q` before the integer-kelvin store rounds it.
    /// `q` is what the ledger books, so the account moves exactly what the
    /// solver moved — not a restatement of it.
    fn exchange(a: Thermal, b: Thermal, load_a: f64, load_b: f64) -> Option<(f64, f64, f64)> {
        let mut face = Self::face_conductance(a.conductance, b.conductance)?;
        let endpoint_load = load_a.max(load_b);
        if endpoint_load > HEAT_STABILITY_LIMIT {
            face *= HEAT_STABILITY_LIMIT / endpoint_load;
        }
        let q = face * (a.temp - b.temp);
        Some((-q / a.capacity, q / b.capacity, q))
    }

    fn step_heat(&mut self) {
        // The heat pass substeps HEAT_SUBSTEPS times per tick, each with
        // dt = HEAT_TICK_S / HEAT_SUBSTEPS (D30). Every substep rebuilds the
        // face set from the current state — the explicit exchange and the
        // plateau pin see live neighbours, exactly as a real sub-stepped
        // solver would. The trailing hot re-enqueue stays at tick level.
        for _ in 0..HEAT_SUBSTEPS {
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
                    // rho*cp*DeltaT conservation before integer-K quantisation, and
                    // the ledger books that same q across the face.
                    let Some((da, db, q)) = Self::exchange(a, b, load[i], load[j]) else { continue };
                    if da.abs() < FLOOR && db.abs() < FLOOR {
                        continue;
                    }
                    gain[i] += da;
                    gain[j] += db;
                    self.ledger.book_face(q, a.temp, b.temp);
                }
            }

            for (i, &at) in active.iter().enumerate() {
                let Some(a) = thermal[i] else { continue; };
                if gain[i] == 0.0 {
                    // A cell over its plateau pays nothing in conduction, but the
                    // overshoot enthalpy is still real: fold it into the bill.
                    self.deposit_latent(at, &a, a.temp);
                    continue;
                }
                let exact = self.deposit_latent(at, &a, a.temp + gain[i]);
                self.store_heat(at, exact);
            }
        }

        // The latent bill completes in the queued pass (process_phase), so a
        // cell whose bill was paid this tick is handed over through the worklist.
        let all: Vec<(i32, i32, i32)> = self.hot.iter().cloned().collect();
        for (x, y, z) in all {
            let t = self.get_temp(x, y, z);
            if (t as i32 - AMBIENT_K as i32).abs() <= HOT_BAND_K {
                self.hot.remove(&(x, y, z));
            } else {
                // Warmth needs looking at only where it could change something.
                let id = self.get_block(x, y, z);
                if transition_near(&self.mats, id, t, crate::thermo::boil_adjust_k(y)) || (self.mat(id).flammable > 0 && t >= IGNITION_K) {
                    self.enqueue(x, y, z);
                }
            }
        }
    }

    // ------------------------------------------------------------ phase change
    /// A cell may stand past its declared plateau for reasons the worklist did
    /// not cause — ice laid in warm air, lava at rest above the freeze line.
    /// Fold the overshoot enthalpy into the bill and, if the bill is paid,
    /// make the transition at the threshold temperature. The transformation
    /// conserves energy by construction: nothing crosses the plateau for
    /// free. (DECISIONS D28)
    fn process_phase(&mut self, x: i32, y: i32, z: i32) {
        let id = self.get_block(x, y, z);
        let row = self.mat(id);
        if row.melt == 0 && row.boil == 0 && row.freeze == 0 {
            return;
        }
        let Some(th) = self.thermal((x, y, z)) else { return };
        let folded = self.deposit_latent((x, y, z), &th, th.temp);
        if (folded - th.temp).abs() > 1.0e-9 {
            self.store_heat((x, y, z), folded);
        }
        let t = self.get_temp(x, y, z);
        let lat = self.latent_at(x, y, z);
        let boil_adjust = crate::thermo::boil_adjust_k(y);
        if let Some((to, why, threshold)) = phase_completed(&self.mats, id, t, lat, boil_adjust) {
            self.transform(x, y, z, to, why);
            // set_block restores nature's shape and takes the accumulated
            // bill with it; the cell lands at the threshold, never at the
            // row's spawn temperature.
            self.put_temp(x, y, z, threshold);
            self.enqueue(x, y, z);
        }
    }

    // ------------------------------------------------------------ growth
    /// V5's viable plant temperature band is a declared game bound (0–50 °C),
    /// not a measured tolerance for every species. Light and water are checked
    /// here as well as in `process_plant`, so spread cannot bypass the gate.
    const PLANT_MIN_TEMP_K: i16 = 273;
    const PLANT_MAX_TEMP_K: i16 = 323;
    const PLANT_WATER_UPTAKE: u8 = 16;

    /// Mature neighbours compete for the same daylight. This is a declared
    /// game-scale shade penalty on the growth check, not a second lighting
    /// solver and not a change to the rendered skylight field.
    fn plant_light(&self, x: i32, y: i32, z: i32) -> u8 {
        let competitors = neighbors6(x, y, z)
            .into_iter()
            .filter(|&(nx, ny, nz)| matches!(self.get_block(nx, ny, nz), PLANT1 | PLANT2 | TALLGRASS))
            .count() as u8;
        self.get_light(x, y, z).saturating_sub(competitors.saturating_mul(2))
    }

    fn plant_conditions(&self, x: i32, y: i32, z: i32) -> bool {
        let below = self.get_block(x, y - 1, z);
        if !matches!(below, DIRT | GRASS) || self.plant_light(x, y, z) < 8 {
            return false;
        }
        let temperature = self.get_temp(x, y, z);
        if !(Self::PLANT_MIN_TEMP_K..=Self::PLANT_MAX_TEMP_K).contains(&temperature) {
            return false;
        }
        let (fertility, moisture) = self.get_soil(x, y - 1, z);
        fertility > 0 && (moisture > 0 || self.adjacent_matches(x, y, z, WATER))
    }

    /// A V6 tree is committed only when its complete trunk and crown can be
    /// placed in resident cells. Existing wood may be reused, but unrelated
    /// matter and another living plant are never overwritten. Otherwise the
    /// sapling keeps its counter and retries on a later tick.
    fn tree_growth_ready(&self, x: i32, y: i32, z: i32) -> bool {
        if self.get_block(x, y, z) != TALLGRASS {
            return false;
        }
        let t = self.seed_tree(x, y, z);
        let cells = self.tree_shape(x, y, z, t);
        let root_is_trunk = cells.iter().any(|&(cx, cy, cz, id)| {
            (cx, cy, cz) == (x, y, z) && id == LOG
        });
        root_is_trunk && cells.iter().all(|&(cx, cy, cz, id)| {
            if !self.resident(cx, cy, cz) {
                return false;
            }
            let current = self.get_block(cx, cy, cz);
            current == AIR
                || matches!(current, LOG | LEAVES)
                || ((cx, cy, cz) == (x, y, z) && current == TALLGRASS && id == LOG)
        })
    }

    /// Apply the same shape used by worldgen through the normal law/event
    /// path. Leaves fill air; a trunk may replace leaves, matching `put` in
    /// worldgen. The root tallgrass cell becomes the first log.
    fn grow_tree(&mut self, x: i32, y: i32, z: i32) {
        let t = self.seed_tree(x, y, z);
        let cells = self.tree_shape(x, y, z, t);
        for (cx, cy, cz, id) in cells {
            let current = self.get_block(cx, cy, cz);
            let root = (cx, cy, cz) == (x, y, z);
            let write = current == AIR
                || (id == LOG && current == LEAVES)
                || (root && current == TALLGRASS && id == LOG);
            if write && current != id {
                self.transform(cx, cy, cz, id, cause::GROW);
            }
        }
    }

    /// Return a bounded fertility share to the nearest soil below an organic
    /// cell. This is a nutrient-state transfer, not creation of a soil block.
    fn fertilize_below(&mut self, x: i32, y: i32, z: i32, bonus: u8) {
        if bonus == 0 {
            return;
        }
        for dy in 1..=16 {
            let sy = y - dy;
            if sy < 0 {
                break;
            }
            if matches!(self.get_block(x, sy, z), DIRT | GRASS) {
                let (fertility, moisture) = self.get_soil(x, sy, z);
                self.set_soil(x, sy, z, fertility.saturating_add(bonus), moisture);
                return;
            }
        }
    }

    /// One-for-one decomposition: the old organic cell becomes its declared
    /// ash/matter target, and only the soil index is credited. No bedrock or
    /// additional matter cell is introduced by this law.
    fn decompose(&mut self, x: i32, y: i32, z: i32, to: u16, bonus: u8, why: u8) {
        self.fertilize_below(x, y, z, bonus);
        self.transform(x, y, z, to, why);
    }

    /// Disperse one existing canopy leaf as one falling seed. The root must be
    /// soil-rooted, and the declared fertility cost is paid before the atomic
    /// leaf-to-seed write. Thus reproduction does not mint a matter cell from
    /// nothing; subsequent seed gravity only moves that same cell.
    fn disperse_seed(&mut self, x: i32, y: i32, z: i32, id: u16) -> bool {
        if !matches!(self.get_block(x, y - 1, z), DIRT | GRASS) {
            return false;
        }
        let m = self.mat(id);
        if m.seed_period == 0 {
            return false;
        }
        let (fertility, moisture) = self.get_soil(x, y - 1, z);
        if fertility < m.seed_cost {
            return false;
        }
        let tree = self.seed_tree(x, y, z);
        let cells = self.tree_shape(x, y, z, tree);
        let candidates: Vec<(i32, i32, i32)> = cells
            .into_iter()
            .filter(|&(cx, cy, cz, cid)| {
                cid == LEAVES && self.resident(cx, cy, cz) && self.get_block(cx, cy, cz) == LEAVES
            })
            .map(|(cx, cy, cz, _)| (cx, cy, cz))
            .collect();
        if candidates.is_empty() {
            return false;
        }
        // Do not cast through usize: wasm32 would truncate the hash before
        // the modulo and choose a different leaf than the native target.
        let start = (hash3(self.seed ^ 0x5345_4544, x, y, z) % candidates.len() as u64) as usize;
        let (cx, cy, cz) = candidates[start];
        let next_fertility = fertility - m.seed_cost;
        if !self.set_soil(x, y - 1, z, next_fertility, moisture) {
            return false;
        }
        self.transform(cx, cy, cz, SEED, cause::REPRODUCE);
        if self.get_block(cx, cy, cz) != SEED {
            // The preflight makes this unreachable for a valid resident cell;
            // restore the soil if a future row makes the write fallible.
            self.set_soil(x, y - 1, z, fertility, moisture);
            return false;
        }
        self.set_aux(cx, cy, cz, AUX_DISPERSED_SEED);
        self.enqueue(cx, cy, cz);
        true
    }

    /// Advance the two independent organic ages stored in `aux`: low byte for
    /// decay and high byte for reproduction. A cell is changed only on its due
    /// tick; ordinary queued reads do not accelerate the life cycle.
    fn process_organic(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let m = self.mat(id);
        let phase = self.organic_phase(x, y, z) as u64;
        let epoch_due = self.tick % ORGANIC_EPOCH_TICKS == phase;
        let decay_due = epoch_due && m.decay_period > 0;
        let seed_due = epoch_due && m.seed_period > 0;
        if !decay_due && !seed_due {
            return;
        }
        let packed = self.get_aux(x, y, z);
        let mut decay = packed as u8;
        let mut reproduction = (packed >> 8) as u8;
        if decay_due {
            decay = decay.saturating_add(1);
        }
        if seed_due {
            reproduction = reproduction.saturating_add(1);
        }
        if decay_due && decay >= m.decay_period {
            self.decompose(x, y, z, m.decay_to, m.soil_bonus, cause::DECAY);
            return;
        }
        if seed_due && reproduction >= m.seed_period {
            if self.disperse_seed(x, y, z, id) {
                reproduction = 0;
            } else {
                // Keep the due age saturated; the next declared period retries
                // without scanning or retrying on unrelated ticks.
                reproduction = m.seed_period;
            }
        }
        self.set_aux(x, y, z, (u16::from(reproduction) << 8) | u16::from(decay));
    }

    fn process_plant(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let below = self.get_block(x, y - 1, z);
        // A grown plant goes when the ground is dug from under it. V7 keeps
        // the matter visible as ash rather than silently deleting the cell.
        if id != SEED && below == AIR {
            self.decompose(x, y, z, ASH, 1, cause::THIN);
            return;
        }
        if !matches!(id, SEED | PLANT1 | PLANT2 | TALLGRASS) {
            return;
        }
        // Crowded or deeply shaded mature stands thin deterministically. The
        // conversion enters the same ash/nutrient path as decomposition.
        if matches!(id, PLANT1 | PLANT2 | TALLGRASS) {
            let competitors = neighbors6(x, y, z)
                .into_iter()
                .filter(|&(nx, ny, nz)| matches!(self.get_block(nx, ny, nz), PLANT1 | PLANT2 | TALLGRASS))
                .count();
            let shaded = competitors > 0 && self.get_light(x, y, z) < 4;
            if competitors >= 3 || shaded {
                self.decompose(x, y, z, ASH, 1, cause::THIN);
                return;
            }
        }
        // A young plant stays awake until it is grown, near the player or not.
        self.enqueue(x, y, z);
        // Light, viable temperature, fertile soil and water are all mandatory.
        // In particular, adjacent dirt/water can never make bare stone soil.
        if !self.plant_conditions(x, y, z) {
            // Pause progress without rewriting the plant's growth byte.
            return;
        }
        let (fertility, _) = self.get_soil(x, y - 1, z);
        // Fertility changes the declared growth interval, while remaining a
        // relative index rather than a pretend physical measurement.
        let required = 20u16 + (255u16 - fertility as u16) / 32;
        let counter = self.get_data(x, y, z).saturating_add(1) as u16;
        if counter < required {
            self.set_data(x, y, z, counter as u8);
            return;
        }
        let next = match id {
            SEED => PLANT1,
            PLANT1 => PLANT2,
            PLANT2 => TALLGRASS,
            TALLGRASS => {
                // Do not spend the final water uptake until the whole tree can
                // be placed; an unloaded or obstructed crown simply waits.
                if !self.tree_growth_ready(x, y, z) {
                    return;
                }
                LOG
            }
            _ => return,
        };
        let water = neighbors6(x, y, z)
            .into_iter()
            .find(|&(nx, ny, nz)| self.get_block(nx, ny, nz) == WATER);
        let (_, moisture) = self.get_soil(x, y - 1, z);
        if moisture == 0 && water.is_none() {
            self.set_data(x, y, z, 0);
            return;
        }
        // Uptake is real: an adjacent water voxel is removed and its water is
        // absorbed into the soil, then one unit is spent by this growth stage.
        // Without a neighbouring voxel, growth spends stored soil moisture.
        let next_moisture = if water.is_some() {
            moisture.saturating_add(Self::PLANT_WATER_UPTAKE).saturating_sub(1)
        } else {
            moisture.saturating_sub(1)
        };
        if let Some((wx, wy, wz)) = water {
            self.transform(wx, wy, wz, AIR, cause::GROW);
        }
        self.set_soil(x, y - 1, z, fertility, next_moisture);
        if id == TALLGRASS {
            self.grow_tree(x, y, z);
        } else {
            self.transform(x, y, z, next, cause::GROW);
        }
        self.set_data(x, y, z, 0);
        // Spread only into a cell that independently passes the same gate.
        if next == TALLGRASS {
            let start = (hash01(self.seed ^ 0xeeee, x, y, z) * 4.0) as usize;
            for k in 0..4 {
                let d = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)][(start + k) % 4];
                let nx = x + d.0;
                let nz = z + d.1;
                if self.get_block(nx, y, nz) == AIR
                    && self.get_block(nx, y - 1, nz) == GRASS
                    && self.plant_conditions(nx, y, nz)
                {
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

    #[test]
    fn abi_data_writes_require_resident_information_cells() {
        const SKY: i32 = 80;
        let mut world = World::new(12345);
        world.ensure_chunk(0, 0, 0);
        let ptr = &mut world as *mut World;
        assert_eq!(crate::hua_set_data(ptr, 0, SKY, 0, 1), 0);
        assert_eq!(crate::hua_set_data(ptr, 0, -1, 0, 1), 0);
        assert_eq!(crate::hua_set_data(ptr, 1000, SKY, 1000, 1), 0);
        assert_eq!(crate::hua_set_data(std::ptr::null_mut(), 0, SKY, 0, 1), 0);
        assert_eq!(world.get_data(0, SKY, 0), 0);

        world.set_block(0, SKY, 0, SELECT);
        assert_eq!(crate::hua_set_data(ptr, 0, SKY, 0, 1), 1);
        assert_eq!(world.get_data(0, SKY, 0), 1);
    }

    fn sample(k: f64, rho: f64, cp: f64, temp: f64) -> Thermal {
        let capacity = rho * cp;
        let dt = HEAT_TICK_S / HEAT_SUBSTEPS as f64;
        let conductance = crate::physics::sim_exchange_fraction(k, rho, cp, dt, HEAT_BLOCK_M)
            * capacity;
        Thermal { temp, capacity, conductance }
    }

    #[test]
    fn si_face_exchange_conserves_capacity_weighted_energy() {
        let lava = sample(1.5, 2600.0, 1000.0, 1300.0);
        let stone = sample(2.5, 2700.0, 790.0, 293.0);
        let (da, db, q) = World::exchange(lava, stone, 0.0, 0.0).expect("valid face");
        assert!(da < 0.0 && db > 0.0);
        let energy = lava.capacity * da + stone.capacity * db;
        assert!(energy.abs() < 1.0e-6, "energy residual {energy}");
        // The booked flow is the same q the temperature changes imply.
        assert!((stone.capacity * db - q).abs() < 1.0e-6);
        assert!((lava.capacity * da + q).abs() < 1.0e-6);
    }

    #[test]
    fn six_neighbour_exchange_respects_the_stability_bound() {
        let hot = sample(0.05, 0.5, 1000.0, 900.0);
        let cold = sample(0.026, 1.225, 1005.0, 293.0);
        let face = World::face_conductance(hot.conductance, cold.conductance).unwrap();
        let load_hot = 6.0 * face / hot.capacity;
        let load_cold = 6.0 * face / cold.capacity;
        let (da, db, _) = World::exchange(hot, cold, load_hot, load_cold).unwrap();
        let delta = hot.temp - cold.temp;
        assert!(6.0 * (-da / delta) <= HEAT_STABILITY_LIMIT + 1.0e-12);
        assert!(6.0 * (db / delta) <= HEAT_STABILITY_LIMIT + 1.0e-12);
        assert!(World::face_conductance(f64::NAN, 1.0).is_none());
    }

    #[test]
    fn the_plateau_bill_is_the_gate_for_every_declared_transition() {
        // The arbiter itself, in joules, with the rows' declared masses:
        // water (row-derived: 998.2 kg/m3 x 2.2695e6 J/kg at the valley T_sat,
        // D39), ice at its sourced row density, lava 2600, steam 0.555 (D40)
        // x the same row latent. V15 reads the ice density from the row too;
        // the shared fusion enthalpy itself remains the declared 3.34e5 J/kg.
        let water_row = mat(&BUILTIN_MATS, WATER);
        let ice_row = mat(&BUILTIN_MATS, ICE);
        let vapor_water = water_row.physical.density_kg_m3.value()
            * water_row.physical.latent_vaporisation_j_kg.value();
        let fusion_water = water_row.physical.density_kg_m3.value() * 3.34e5;
        let fusion_ice = ice_row.physical.density_kg_m3.value()
            * ice_row.physical.latent_fusion_j_kg.value();
        let fusion_lava = 2600.0 * 4.2e5;
        let vapor_steam = mat(&BUILTIN_MATS, STEAM).physical.density_kg_m3.value() * water_row.physical.latent_vaporisation_j_kg.value();
        assert!(phase_completed(&BUILTIN_MATS, WATER, 373, vapor_water - 1.0, 0).is_none());
        assert_eq!(phase_completed(&BUILTIN_MATS, WATER, 373, vapor_water, 0).map(|(to, _, _)| to), Some(STEAM));
        // In the valley (1 480 m band, DECISIONS D35) the vaporisation line
        // sits 5 K lower: 368 K, exactly where the steam condense pin rests.
        assert!(phase_completed(&BUILTIN_MATS, WATER, 367, vapor_water, 5).is_none());
        assert_eq!(phase_completed(&BUILTIN_MATS, WATER, 368, vapor_water, 5).map(|(to, _, t)| (to, t)), Some((STEAM, 368)));
        assert!(phase_completed(&BUILTIN_MATS, WATER, 373, -vapor_water, 0).is_none());
        assert_eq!(phase_completed(&BUILTIN_MATS, ICE, 274, fusion_ice, 5).map(|(to, _, _)| to), Some(WATER));
        assert!(phase_completed(&BUILTIN_MATS, ICE, 274, fusion_ice - 1.0, 0).is_none());
        // Heat-out transitions: a negative bill is the mirror image.
        assert_eq!(phase_completed(&BUILTIN_MATS, WATER, 270, -fusion_water, 0).map(|(to, _, _)| to), Some(ICE));
        assert!(phase_completed(&BUILTIN_MATS, WATER, 270, -fusion_water + 1.0, 0).is_none());
        assert_eq!(phase_completed(&BUILTIN_MATS, LAVA, 1150, -fusion_lava, 0).map(|(to, _, _)| to), Some(STONE));
        assert!(phase_completed(&BUILTIN_MATS, LAVA, 1150, -fusion_lava + 1.0, 0).is_none());
        assert_eq!(phase_completed(&BUILTIN_MATS, STEAM, 368, -vapor_steam, 5).map(|(to, _, _)| to), Some(WATER));
        assert!(phase_completed(&BUILTIN_MATS, STEAM, 368, -vapor_steam + 1.0, 0).is_none());
        // A transition never fires the wrong way round or off-plateau.
        assert!(phase_completed(&BUILTIN_MATS, WATER, 374, -vapor_water, 0).is_none());
        assert!(phase_completed(&BUILTIN_MATS, WATER, 373, 0.0, 0).is_none());
    }

    #[test]
    fn a_hot_cell_pins_at_the_boil_instead_of_flipping_for_free() {
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        // A sealed one-block box of water: nowhere to flow, nobody to meet.
        for dx in [-1, 1] {
            w.set_block(dx, SKY, 0, STONE);
        }
        for dz in [-1, 1] {
            w.set_block(0, SKY, dz, STONE);
        }
        w.set_block(0, SKY - 1, 0, STONE);
        w.set_block(0, SKY + 1, 0, STONE);
        w.set_block(0, SKY, 0, WATER);
        // One violent instruction: the heat of 450 K at once. The plateau
        // absorbs it; the transition does not fire for free.
        w.set_temp(0, SKY, 0, 450);
        w.enqueue(0, SKY, 0);
        w.step();
        assert_eq!(w.get_block(0, SKY, 0), WATER);
        // The valley sits at 1 480 m: the vaporisation line is 5 K lower.
        assert_eq!(w.get_temp(0, SKY, 0), 368);
        // The whole overshoot landed in the bill, so the plateau holds on.
        assert!(w.latent_at(0, SKY, 0) > 3.0e8);
    }

    #[test]
    fn a_valley_water_cell_boils_at_the_altitude_adjusted_plateau() {
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in [-1, 1] {
            w.set_block(dx, SKY, 0, STONE);
        }
        for dz in [-1, 1] {
            w.set_block(0, SKY, dz, STONE);
        }
        w.set_block(0, SKY - 1, 0, STONE);
        w.set_block(0, SKY + 1, 0, STONE);
        w.set_block(0, SKY, 0, WATER);
        // 1000 K once: the overshoot past 368 K pays the vaporisation bill
        // in the first pass; the queued pass then lands the flip at the
        // valley plateau, 368 K (DECISIONS D35).
        w.set_temp(0, SKY, 0, 1000);
        w.enqueue(0, SKY, 0);
        w.step();
        w.step();
        assert_eq!(w.get_block(0, SKY, 0), STEAM);
        assert_eq!(w.get_temp(0, SKY, 0), 368);
    }

    #[test]
    fn the_plateau_law_holds_on_reading_out() {
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in [-1, 1] {
            w.set_block(dx, SKY, 0, STONE);
        }
        for dz in [-1, 1] {
            w.set_block(0, SKY, dz, STONE);
        }
        w.set_block(0, SKY - 1, 0, STONE);
        w.set_block(0, SKY + 1, 0, STONE);
        w.set_block(0, SKY, 0, WATER);
        w.set_temp(0, SKY, 0, 200);
        w.enqueue(0, SKY, 0);
        w.step();
        assert_eq!(w.get_block(0, SKY, 0), WATER);
        assert_eq!(w.get_temp(0, SKY, 0), 270);
        assert!(w.latent_at(0, SKY, 0) < 0.0);
    }

    #[test]
    fn a_sealed_ice_block_melts_next_to_lava_and_lands_at_the_threshold() {
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        // A sealed box: stone on the west/north/south/up, lava on the east face.
        w.set_block(0, SKY - 1, 0, STONE);
        w.set_block(0, SKY + 1, 0, STONE);
        w.set_block(-1, SKY, 0, STONE);
        w.set_block(0, SKY, -1, STONE);
        w.set_block(0, SKY, 1, STONE);
        w.set_block(1, SKY, 0, LAVA);
        w.set_block(1, SKY - 1, 0, STONE);
        w.set_block(0, SKY, 0, ICE);
        let mut melted_at = None;
        for tick in 1..=400 {
            w.step();
            if w.get_block(0, SKY, 0) != ICE {
                melted_at = Some(tick);
                break;
            }
        }
        assert!(melted_at.is_some(), "lava must pay ice's fusion bill within 400 ticks");
        assert_eq!(w.get_block(0, SKY, 0), WATER);
        // It lands at the melt threshold (274 K) and warms from there by exactly the heat it pays for.
        let landed = w.get_temp(0, SKY, 0);
        assert!((274..=293).contains(&landed), "landed at {landed} K");
    }

    #[test]
    fn a_sealed_steam_cell_condenses_and_lands_at_the_threshold() {
        // The latent bill of an entire voxel of steam (rho .60 kg/m³ × 1 m³ ×
        // 2.2695e6 J/kg) is ~1.36 MJ — far more than a handful of ticks of
        // ambient cooling pays, which is exactly the point: condensation is a
        // process with a price, not a moment. In a sealed stone room, the
        // thinning law and the faces together pay it within the window here.
        let mut w = World::new(4242);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    w.set_block(dx, SKY + dy, dz, STONE);
                }
            }
        }
        w.set_block(0, SKY, 0, STEAM);
        w.set_temp(0, SKY, 0, mat(&BUILTIN_MATS, STEAM).spawn_k);
        // Steam enters the worklist through the laws that create it (boil flip,
        // lava+water); a direct set_block is the only test entry, so enqueue it
        // exactly as those laws do — otherwise it never starts thinning.
        w.enqueue(0, SKY, 0);
        let mut condensed_at = None;
        for tick in 1..=8000 {
            w.step();
            if w.get_block(0, SKY, 0) != STEAM {
                condensed_at = Some(tick);
                break;
            }
        }
        assert!(condensed_at.is_some(), "steam must condense once its bill is paid; still steam after 8000 ticks");
        assert_eq!(w.get_block(0, SKY, 0), WATER);
        let landed = w.get_temp(0, SKY, 0);
        assert!((360..=375).contains(&landed), "condensed at {landed} K, want ~368 K threshold");
    }

    #[test]
    fn a_flame_ends_when_its_store_runs_out_never_sooner_never_immortal() {
        let mut w = World::new(1313);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        // A bare flame with nothing flammable beside it still ends: the declared
        // store (FIRE_FUEL_J) drains at the declared idle draw, so the clock is
        // the chemistry, not a magic tick count.
        w.set_block(0, SKY, 0, FIRE);
        w.set_temp(0, SKY, 0, mat(&BUILTIN_MATS, FIRE).spawn_k);
        let mut spent_at = None;
        for tick in 1..=80 {
            w.step();
            if w.get_block(0, SKY, 0) != FIRE {
                spent_at = Some(tick);
                break;
            }
        }
        assert!(spent_at.is_some(), "a flame without fuel must never be immortal");
        let spent = spent_at.unwrap();
        assert!(
            (20..=40).contains(&spent),
            "the declared store ended the flame after {spent} ticks (implied {:.1} s of burn at 1/12 s per tick)",
            spent as f64 / 12.0
        );
        let end = w.get_block(0, SKY, 0);
        assert!(end == ASH || end == AIR, "fire leaves ash or air, never a third thing");
        assert_eq!(w.fuel_at(0, SKY, 0), 0.0, "the store is empty at SPENT");
        // The events journal witnessed the spending, not a disappearance.
        let spent_event = w.events.iter().find(|e| e.from == FIRE as u8 && e.to == ASH as u8 || e.from == FIRE as u8 && e.to == AIR as u8);
        assert!(spent_event.is_some(), "the transformation to ash/air must be witnessed");
    }

    #[test]
    fn combustion_books_closed_across_a_full_burn() {
        // A complete life of a flame — kindled by lava, burning out to
        // ash/air — must be payable entirely from chemical potential:
        // every joule the closed books absorbed came out of the CHEMICAL
        // book, and the account nets to zero over the whole burn (D32).
        let mut w = World::new(1313);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        // A sealed stone room: the lava holds the room's heat in, so the
        // flame's chemistry is what the account is asked to explain.
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    w.set_block(dx, SKY + dy, dz, STONE);
                }
            }
        }
        w.set_block(0, SKY, 0, LOG);
        w.set_block(1, SKY, 0, LAVA);
        // Seal the door with the room's own matter so no sea of lava escapes
        // the room; the log ignites from the lava's heat all the same.
        let mut burned_out = false;
        for _ in 1..=2000 {
            w.step();
            if burned_out {
                continue;
            }
            let cell = w.get_block(0, SKY, 0);
            if cell != LOG && cell != FIRE {
                burned_out = true;
            }
        }
        assert!(burned_out, "the flame must burn out inside the window");
        let closed = w.ledger.net_j() + w.ledger.chemical_j();
        assert!(
            closed.abs() <= 1.0e-6,
            "closed books are not zero across a burn: net {} chemical {}",
            w.ledger.net_j(),
            w.ledger.chemical_j()
        );
        assert!(
            w.ledger.chemical_j() < 0.0,
            "combustion must debit chemical potential"
        );
        assert_eq!(w.ledger.refusals, 0, "no term may be refused");
    }

    #[test]
    fn a_leaves_flame_burns_out_before_a_log_flame_in_the_same_room() {
        // The D38 store is fuel-differentiated: dry foliage carries less
        // chemical potential per cell than the log reference. Two identical
        // sealed rooms prove the law end to end — the leaves flame dies
        // strictly before the log flame under identical lava kindling.
        fn burnt_out_ticks(kind: u16) -> u64 {
            let mut w = World::new(777);
            for cz in -1..=1 {
                for cx in -1..=1 {
                    w.ensure_chunk(cx, 0, cz);
                }
            }
            w.set_player(0, 0);
            const SKY: i32 = 80;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        w.set_block(dx, SKY + dy, dz, STONE);
                    }
                }
            }
            w.set_block(0, SKY, 0, kind);
            w.set_block(1, SKY, 0, LAVA);
            for t in 1..=4000u64 {
                w.step();
                // The cell passes fuel → FIRE → spent (ash or air). It starts
                // as the fuel, so "left the FIRE state" must also require
                // having left the fuel — the lava may take a few ticks to
                // reach its neighbour (it flows every 3rd tick).
                let cell = w.get_block(0, SKY, 0);
                if cell != kind && cell != FIRE {
                    return t;
                }
            }
            panic!("the kindled cell never burned out");
        }
        let log = burnt_out_ticks(LOG);
        let leaves = burnt_out_ticks(LEAVES);
        assert!(
            leaves < log,
            "leaves ({leaves} ticks) did not burn out before log ({log} ticks)"
        );
    }

    #[test]
    fn a_live_scenario_books_its_own_faces() {
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in -2..=2 {
            for dz in -2..=2 {
                w.set_block(dx, SKY, dz, STONE);
            }
        }
        w.set_block(-1, SKY + 1, 0, LAVA);
        w.set_block(1, SKY + 1, 0, ICE);
        w.set_block(0, SKY + 1, 1, WATER);
        let before = w.ledger.digest();
        for _ in 0..120 {
            w.step();
        }
        assert!(w.ledger.faces > 0, "conduction must be booked");
        assert_eq!(w.ledger.refusals, 0, "no term may be refused");
        // Closed books: what matter took up equals what it gave up, and the
        // net is zero to the precision of the compensated sum.
        let gross = (w.ledger.absorbed_j() - w.ledger.released_j()).abs();
        assert!(
            gross <= 1.0e-6 * w.ledger.absorbed_j().max(1.0),
            "gross imbalance {gross}"
        );
        assert!(w.ledger.net_j().abs() <= 1.0e-6, "net {}", w.ledger.net_j());
        assert!(
            w.ledger.entropy_j_k() > 0.0,
            "heat crossing a gradient produces entropy"
        );
        assert!(w.ledger.open_terms > 0, "sources must be declared");
        assert!(w.ledger.digest() != before);
    }

    #[test]
    fn a_pulse_runs_thins_and_dies_with_its_source() {
        let mut w = World::new(4242);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in -6..=12 {
            w.set_block(dx, SKY, 0, STONE);
        }
        w.set_block(0, SKY + 1, 0, FIRE);
        for x in 1..=8 {
            w.set_block(x, SKY + 1, 0, SIGNAL);
        }
        w.set_block(9, SKY + 1, 0, LAMP);
        assert_eq!(w.get_data(1, SKY + 1, 0), 0);

        for _ in 0..20 {
            w.step();
        }
        let pulse: Vec<u8> = (1..=8).map(|x| w.get_data(x, SKY + 1, 0)).collect();
        for (i, level) in pulse.iter().enumerate() {
            assert!(*level > 0, "cell {} never carried the pulse", i + 1);
            if i > 0 {
                assert!(pulse[i - 1] >= *level, "the pulse did not thin down the line: {pulse:?}");
            }
        }
        assert_eq!(w.get_data(9, SKY + 1, 0), 1, "the lamp did not answer the pulse");

        w.set_block(0, SKY + 1, 0, AIR);
        for _ in 0..40 {
            w.step();
        }
        assert!((1..=8).all(|x| w.get_data(x, SKY + 1, 0) == 0), "the line did not go quiet");
        assert_eq!(w.get_data(9, SKY + 1, 0), 0, "the lamp stayed lit without a source");
    }

    #[test]
    fn a_latch_toggles_on_rising_edge_and_holds_between_pulses() {
        // A one-bit memory: place a flame beside a 闩 and it flips; the flame
        // dies; the bit holds. A fresh flame flips it back. The clock is the
        // rising edge, never a timeout.
        let mut w = World::new(7171);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    w.set_block(dx, SKY + dy, dz, STONE);
                }
            }
        }
        w.set_block(0, SKY, 0, LATCH);
        w.set_block(1, SKY, 0, FIRE);
        w.set_temp(1, SKY, 0, mat(&BUILTIN_MATS, FIRE).spawn_k);
        w.enqueue(1, SKY, 0);
        w.enqueue(0, SKY, 0);
        let mut flipped_up = false;
        for _ in 1..=10 {
            w.step();
            if w.get_data(0, SKY, 0) & 1 == 1 {
                flipped_up = true;
                break;
            }
        }
        assert!(flipped_up, "a rising edge beside the latch must flip its bit");
        // Let the flame burn out inside the room; the latch must not forget.
        let mut spent = false;
        for _ in 1..=200 {
            w.step();
            let cell = w.get_block(1, SKY, 0);
            if cell != FIRE {
                spent = true;
                break;
            }
        }
        assert!(spent, "the flame must burn out inside the window");
        for _ in 0..40 {
            w.step();
        }
        assert!(w.get_data(0, SKY, 0) & 1 == 1, "the latch forgot once the pulse ended");
        // A fresh flame is a new rising edge: the bit flips back.
        w.set_block(1, SKY, 0, FIRE);
        w.set_temp(1, SKY, 0, mat(&BUILTIN_MATS, FIRE).spawn_k);
        w.enqueue(1, SKY, 0);
        w.enqueue(0, SKY, 0);
        let mut flipped_down = false;
        for _ in 1..=10 {
            w.step();
            if w.get_data(0, SKY, 0) & 1 == 0 {
                flipped_down = true;
                break;
            }
        }
        assert!(flipped_down, "the second rising edge must flip the bit back");
    }

    #[test]
    fn a_latch_drives_a_signal_chain_and_lamp_like_a_source() {
        // The remembered bit is a pulse source: a chain of 脉 beside a flipped
        // 闩 carries 15 from it, thins as usual, and a 灯 at the end answers.
        let mut w = World::new(8181);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in -6..=12 {
            w.set_block(dx, SKY, 0, STONE);
        }
        w.set_block(0, SKY + 1, 0, LATCH);
        w.set_block(-1, SKY + 1, 0, FIRE); // flips the latch once
        w.set_temp(-1, SKY + 1, 0, mat(&BUILTIN_MATS, FIRE).spawn_k);
        w.enqueue(-1, SKY + 1, 0);
        w.enqueue(0, SKY + 1, 0);
        for x in 1..=4 {
            w.set_block(x, SKY + 1, 0, SIGNAL);
        }
        w.set_block(5, SKY + 1, 0, LAMP);
        for _ in 0..30 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY + 1, 0) & 1, 1, "the latch did not flip");
        // Remove the flame; nothing feeds the chain now except the latch.
        w.set_block(-1, SKY + 1, 0, AIR);
        w.enqueue(-1, SKY + 1, 0);
        w.enqueue(0, SKY + 1, 0);
        let mut lit = 0u8;
        for _ in 0..30 {
            w.step();
            if w.get_data(5, SKY + 1, 0) == 1 {
                lit += 1;
                break;
            }
        }
        assert_eq!(lit, 1, "the lamp did not answer the latch");
        assert!(
            w.get_data(1, SKY + 1, 0) > 0,
            "the chain beside a flipped latch must carry its pulse"
        );
    }

    #[test]
    fn a_counter_steps_on_rising_edges_wraps_at_four() {
        // Four flames, four rising edges: the count steps 0 -> 1 -> 2 -> 3 -> 0
        // and never advances while the input merely stands high.
        let mut w = World::new(9911);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    w.set_block(dx, SKY + dy, dz, STONE);
                }
            }
        }
        w.set_block(0, SKY, 0, COUNTER);
        w.enqueue(0, SKY, 0);
        for edge in 1..=4 {
            let before = w.get_data(0, SKY, 0) & 3;
            w.set_block(1, SKY, 0, FIRE);
            w.set_temp(1, SKY, 0, mat(&BUILTIN_MATS, FIRE).spawn_k);
            w.enqueue(1, SKY, 0);
            w.enqueue(0, SKY, 0);
            let mut stepped = false;
            for _ in 1..=20 {
                w.step();
                if w.get_data(0, SKY, 0) & 3 != before {
                    stepped = true;
                    break;
                }
            }
            assert!(stepped, "edge {edge}: the counter did not step");
            let settled = w.get_data(0, SKY, 0) & 3;
            for _ in 0..10 {
                w.step();
            }
            assert_eq!(w.get_data(0, SKY, 0) & 3, settled, "the count advanced without an edge");
            // Spend the flame; the input falls and the count must hold.
            w.set_block(1, SKY, 0, AIR);
            w.enqueue(1, SKY, 0);
            w.enqueue(0, SKY, 0);
            for _ in 0..5 {
                w.step();
            }
        }
        assert_eq!(w.get_data(0, SKY, 0) & 3, 0, "four rising edges must wrap the count to zero");
    }

    #[test]
    fn a_counter_high_bit_holds_for_two_counts_and_drives_a_lamp() {
        // The divider's output: high after the second edge, held through the
        // third, low again after the fourth wraps to zero — and a lamp beside
        // it answers like any full-strength source.
        let mut w = World::new(9922);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    w.set_block(dx, SKY + dy, dz, STONE);
                }
            }
        }
        w.set_block(0, SKY, 0, COUNTER);
        w.set_block(-1, SKY, 0, LAMP);
        w.enqueue(0, SKY, 0);
        w.enqueue(-1, SKY, 0);
        let want_lit = [false, true, true, false];
        for (edge, &want) in want_lit.iter().enumerate() {
            let before = w.get_data(0, SKY, 0) & 3;
            w.set_block(1, SKY, 0, FIRE);
            w.set_temp(1, SKY, 0, mat(&BUILTIN_MATS, FIRE).spawn_k);
            w.enqueue(1, SKY, 0);
            w.enqueue(0, SKY, 0);
            let mut stepped = false;
            for _ in 1..=20 {
                w.step();
                if w.get_data(0, SKY, 0) & 3 != before {
                    stepped = true;
                    break;
                }
            }
            assert!(stepped, "edge {}: the counter did not step", edge + 1);
            for _ in 0..5 {
                w.step();
            }
            assert_eq!(w.get_data(-1, SKY, 0) == 1, want, "the lamp beside the counter is wrong after edge {}", edge + 1);
            w.set_block(1, SKY, 0, AIR);
            w.enqueue(1, SKY, 0);
            w.enqueue(0, SKY, 0);
            for _ in 0..5 {
                w.step();
            }
        }
    }

    #[test]
    fn a_gate_opens_only_where_two_pulses_meet() {
        let mut w = World::new(5150);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        w.set_block(-1, SKY + 1, 0, FIRE);
        w.set_block(1, SKY + 1, 0, SIGNAL);
        w.set_block(0, SKY + 1, 0, GATE);
        // One adjacent pulse: the gate stays shut.
        for _ in 0..12 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY + 1, 0), 0);
        // A second input, on the far side: the gate opens.
        w.set_block(2, SKY + 1, 0, FIRE);
        for _ in 0..4 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY + 1, 0), 1, "the gate did not count two pulses");
    }

    #[test]
    fn information_state_pins_to_the_hash_and_the_save() {
        let mut w = World::new(31337);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        w.set_block(0, SKY + 1, 0, FIRE);
        w.set_block(1, SKY + 1, 0, SIGNAL);
        let before = w.save();
        for _ in 0..6 {
            w.step();
        }
        assert_eq!(w.get_data(1, SKY + 1, 0), 15);
        assert_ne!(w.save(), before, "the pulse is state and must be saved");
        let save = w.save();
        let mut w2 = World::new(1); // the save brings its own seed
        assert!(w2.load(&save));
        assert_eq!(w2.get_data(1, SKY + 1, 0), w.get_data(1, SKY + 1, 0));
        assert_eq!(w2.save(), w.save());
    }

    #[test]
    fn the_account_is_deterministic_for_a_seed() {
        let run = || {
            let mut w = World::new(999);
            for cz in -1..=1 {
                for cx in -1..=1 {
                    w.ensure_chunk(cx, 0, cz);
                }
            }
            w.set_player(0, 0);
            w.set_block(0, 80, 0, LAVA);
            w.set_block(1, 80, 0, STONE);
            for _ in 0..60 {
                w.step();
            }
            (w.ledger.digest(), w.ledger.faces, w.ledger.refusals)
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn a_cold_face_collects_dew_and_the_sun_burns_it_off() {
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        w.set_block(0, SKY, 0, STONE);
        // Pre-dawn-conditioned face: below the dew point of the 293 K air
        // above it (Td ≈ 291.3 K), the film collects, whole grams at a time.
        w.set_temp(0, SKY, 0, 289);
        w.enqueue(0, SKY, 0);
        for _ in 0..40 {
            w.step();
        }
        let filmed = w.get_data(0, SKY, 0);
        assert!(
            filmed >= 20,
            "a 289 K face under 293 K air gathered no dew (film {filmed} g)"
        );
        // Noon conditions: well above the dew point, the film evaporates and
        // the face is chilled by the row's own declared latent heat.
        w.set_temp(0, SKY, 0, 310);
        w.enqueue(0, SKY, 0);
        for _ in 0..400 {
            w.step();
        }
        let after = w.get_data(0, SKY, 0);
        assert_eq!(after, 0, "a 310 K face kept its film ({after} g)");
        // The account carried both directions; nothing was refused.
        let refusals = w.ledger.refusals;
        let terms = w.ledger.open_terms;
        assert_eq!(refusals, 0);
        assert!(terms > 0);
    }

    #[test]
    fn the_kernel_clock_starts_at_dawn_and_wraps_the_day() {
        use crate::world::{scene_tod, DAY_LENGTH_TICKS, START_TOD};
        assert!((scene_tod(0) - START_TOD).abs() < 1.0e-12);
        assert!((scene_tod(DAY_LENGTH_TICKS) - START_TOD).abs() < 1.0e-12);
        assert!((scene_tod(DAY_LENGTH_TICKS / 4) - (START_TOD + 0.25)).abs() < 1.0e-12);
        assert!((scene_tod(DAY_LENGTH_TICKS * 3) - START_TOD).abs() < 1.0e-10);
        // Full cycle: two days later the dawn returns to within float noise.
        assert!((scene_tod(DAY_LENGTH_TICKS * 2) - scene_tod(0)).abs() < 1.0e-10);
    }

    #[test]
    fn a_sky_exposed_face_tracks_the_sun_across_one_committed_day() {
        use crate::world::DAY_LENGTH_TICKS;
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80; // above the declared terrain band in this scenario
        w.set_block(0, SKY, 0, STONE);
        // The tick at which the scene's clock reads noon (0.5): tod(518) is
        // the closest a 1/2880 grid lands to it.
        use crate::world::START_TOD;
        let noon_tick = ((0.5 - START_TOD) * DAY_LENGTH_TICKS as f64).round() as u64;
        let mut peak = f64::NEG_INFINITY;
        let mut trough = f64::INFINITY;
        let mut at_noon = None;
        for t in 0..DAY_LENGTH_TICKS {
            w.step();
            let temp = w.get_temp(0, SKY, 0) as f64;
            peak = peak.max(temp);
            trough = trough.min(temp);
            if t == noon_tick {
                at_noon = Some(temp);
            }
        }
        // The swing is real and visible at the declared calibration — the
        // calibration exists so the noon/night distinction is not dead state.
        assert!(
            peak - trough >= 2.0,
            "the valley barely noticed the sun: peak {peak} K, trough {trough} K"
        );
        // Day 80 spring noon on open dark matter sits ABOVE the 293 K
        // reference the rest of the world shares.
        assert!(
            at_noon.expect("noon tick within the day") > 293.0,
            "the noon face did not warm above the reference"
        );
        // The account carries the exchange: OPEN terms for sun in, sky out
        // and the film, nothing refused (unknown-emissivity matter sits out
        // silently). The signed sum may be negative in a clear-sky valley —
        // the night sky can take more than the noon sun gives on day one —
        // so the honest assertions are terms booked and nothing refused.
        let open_terms = w.ledger.open_terms;
        let refusals = w.ledger.refusals;
        let open_j = w.ledger.open_j.value();
        assert!(open_terms > 0, "the sun/sky books were never written");
        assert!(open_j.is_finite());
        assert_eq!(refusals, 0);
    }

    /// A sealed stone room around (0, SKY, 0) with the given blocks set in it.
    fn inverter_room(seed: u64) -> World {
        let mut w = World::new(seed);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        for dx in -2..=2 {
            for dy in -1..=2 {
                for dz in -2..=2 {
                    w.set_block(dx, 80 + dy, dz, STONE);
                }
            }
        }
        w
    }

    #[test]
    fn an_inverter_is_lit_until_a_pulse_reaches_it() {
        // Truth table on the only pair that is safe to build: a pulse source
        // on one side, a lamp on the other. The lamp is a non-emitter, so the
        // inverter's output cannot feed back into its own input.
        const SKY: i32 = 80;
        let mut w = inverter_room(9931);
        w.set_block(0, SKY, 0, NOT);
        w.set_block(-1, SKY, 0, LAMP);
        w.enqueue(0, SKY, 0);
        w.enqueue(-1, SKY, 0);
        for _ in 0..10 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY, 0) & 1, 1, "an inverter with no pulse beside it is lit");
        assert_eq!(w.get_data(-1, SKY, 0), 1, "the lamp answers the lit inverter");

        // A flame on the source side: the inverter goes dark and the lamp with it.
        w.set_block(1, SKY, 0, FIRE);
        w.set_temp(1, SKY, 0, mat(&BUILTIN_MATS, FIRE).spawn_k);
        w.enqueue(1, SKY, 0);
        w.enqueue(0, SKY, 0);
        for _ in 0..10 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY, 0) & 1, 0, "a pulse beside the inverter darkens it");
        assert_eq!(w.get_data(-1, SKY, 0), 0, "the lamp goes dark with the inverter");

        // The flame is spent; the inverter relights.
        w.set_block(1, SKY, 0, AIR);
        w.enqueue(1, SKY, 0);
        w.enqueue(0, SKY, 0);
        for _ in 0..10 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY, 0) & 1, 1, "with the pulse gone the inverter is lit again");
    }

    /// Run a ring of cells on the room's floor for `ticks` and record the
    /// inverter at (0, SKY, 0): one character per tick, '1' when lit.
    fn trace_inverter(w: &mut World, ticks: usize) -> Vec<u8> {
        const SKY: i32 = 80;
        let mut trace = Vec::with_capacity(ticks);
        for _ in 0..ticks {
            w.step();
            trace.push(w.get_data(0, SKY, 0) & 1);
        }
        trace
    }

    #[test]
    fn an_inverter_loop_with_three_wires_is_a_clock() {
        // One inverter and three wires close a loop. Nothing scripts the
        // cycle: the output feeds back through the wires into the input, and
        // the loop settles into a steady cycle. Measured under the synchronous
        // law (D47): a period of 16 ticks, lit for two of them. The older
        // in-place law gave 8. (Parity is not the cause; see
        // `an_inverter_that_drives_a_wire_it_reads_oscillates`.)
        const SKY: i32 = 80;
        let mut w = inverter_room(9942);
        w.set_block(0, SKY, 0, NOT);
        for (x, z) in [(1, 0), (1, 1), (0, 1)] {
            w.set_block(x, SKY, z, SIGNAL);
        }
        for (x, z) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            w.enqueue(x, SKY, z);
        }
        let trace = trace_inverter(&mut w, 200);
        let settled = &trace[64..];
        let rising = settled.windows(2).filter(|p| p[0] == 0 && p[1] == 1).count();
        assert!(rising >= 8, "the loop must keep switching, got {rising} rising edges");
        for t in 0..settled.len() - 16 {
            assert_eq!(settled[t], settled[t + 16], "the loop must repeat with period 16 (tick {t})");
        }
        let lit = settled[..16].iter().filter(|&&b| b == 1).count();
        assert_eq!(lit, 2, "in one period of 16 ticks the inverter is lit exactly twice");
    }

    #[test]
    fn an_inverter_that_drives_a_wire_it_reads_oscillates() {
        // The grid is undirected, so a wire beside an inverter carries the
        // inverter's own output back into its input: lit -> wire lit -> dark
        // -> wire decays -> lit. Parity does not decide it: this lone pair
        // oscillates just as the loops do. Directed faces (the open rung)
        // are what would let an inverter drive a wire without reading it.
        const SKY: i32 = 80;
        let mut w = inverter_room(9953);
        w.set_block(0, SKY, 0, NOT);
        w.set_block(1, SKY, 0, SIGNAL);
        w.enqueue(0, SKY, 0);
        w.enqueue(1, SKY, 0);
        let trace = trace_inverter(&mut w, 200);
        let rising = trace[64..].windows(2).filter(|p| p[0] == 0 && p[1] == 1).count();
        assert!(rising >= 5, "a self-driven inverter must keep switching, got {rising}");
    }

    /// A sealed stone room spanning x in -4..=7 around the origin, at SKY.
    fn directed_room(seed: u64) -> World {
        let mut w = World::new(seed);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        for dx in -4..=7 {
            for dy in -1..=2 {
                for dz in -2..=2 {
                    w.set_block(dx, 80 + dy, dz, STONE);
                }
            }
        }
        w
    }

    #[test]
    fn a_directed_inverter_drives_a_wire_without_hearing_it() {
        // The undirected pair oscillates (P3.1). Facing the inverter at the
        // wire separates the two: it reads only its back side, which is
        // stone here, so it stays lit and the wire holds its lit level.
        const SKY: i32 = 80;
        let mut w = directed_room(9961);
        w.set_block(0, SKY, 0, NOT);
        w.set_data(0, SKY, 0, not_data(false, [1, 0, 0]));
        w.set_block(1, SKY, 0, SIGNAL);
        w.enqueue(0, SKY, 0);
        w.enqueue(1, SKY, 0);
        let trace = trace_inverter(&mut w, 200);
        assert!(trace[64..].iter().all(|&b| b == 1), "a directed inverter with a quiet back stays lit");
        assert!(w.get_data(1, SKY, 0) > 0, "the wire it drives carries its pulse");
    }

    #[test]
    fn a_chain_of_three_directed_inverters_computes_not_across_wires() {
        // input -> wire -> NOT -> wire -> NOT -> wire -> NOT -> lamp.
        // Three inversions: the lamp is lit exactly when the input is quiet.
        // Every inverter faces down the chain, so no stage hears its own
        // output; the wires carry the pulse between stages.
        const SKY: i32 = 80;
        for input in [false, true] {
            let mut w = directed_room(9970);
            // Lava is a standing heat source, so the input holds for the whole
            // run; a bare flame burns out and would change the answer.
            if input {
                w.set_block(-2, SKY, 0, LAVA);
                w.set_temp(-2, SKY, 0, mat(&BUILTIN_MATS, LAVA).spawn_k);
            }
            w.set_block(-1, SKY, 0, SIGNAL);
            w.set_block(0, SKY, 0, NOT);
            w.set_data(0, SKY, 0, not_data(false, [1, 0, 0]));
            w.set_block(1, SKY, 0, SIGNAL);
            w.set_block(2, SKY, 0, NOT);
            w.set_data(2, SKY, 0, not_data(false, [1, 0, 0]));
            w.set_block(3, SKY, 0, SIGNAL);
            w.set_block(4, SKY, 0, NOT);
            w.set_data(4, SKY, 0, not_data(false, [1, 0, 0]));
            w.set_block(5, SKY, 0, LAMP);
            for x in -2..=5 {
                w.enqueue(x, SKY, 0);
            }
            for _ in 0..80 {
                w.step();
            }
            let lamp = w.get_data(5, SKY, 0) == 1;
            assert_eq!(lamp, !input, "input {input}: the three-inverter chain must compute NOT");
        }
    }

    #[test]
    fn an_inverter_facing_round_trips_through_its_data_byte() {
        for f in FACINGS {
            for lit in [false, true] {
                let d = not_data(lit, f);
                assert_eq!(d & 1 == 1, lit, "the output bit is its own");
                assert_eq!(not_facing(d), Some(f), "the facing survives the byte");
            }
        }
        assert_eq!(not_facing(0), None, "no facing is undirected");
        assert_eq!(not_facing(1), None, "a lone output bit is undirected");
        assert_eq!(not_data(true, [2, 0, 0]), 1, "a non-facing vector is undirected, not a facing");
        assert!(FACINGS.iter().all(|f| not_data(false, *f) >> 1 <= 6), "codes fit in three bits");
    }

    /// Give the room's pulse input a rising edge: a flame beside the cell at
    /// (0, SKY, 0), settled, then spent. Returns whether the cell changed.
    fn pulse_edge(w: &mut World, probe: impl Fn(&World) -> u8, before: u8) -> bool {
        const SKY: i32 = 80;
        w.set_block(1, SKY, 0, FIRE);
        w.set_temp(1, SKY, 0, mat(&BUILTIN_MATS, FIRE).spawn_k);
        w.enqueue(1, SKY, 0);
        w.enqueue(0, SKY, 0);
        let mut changed = false;
        for _ in 0..20 {
            w.step();
            if probe(w) != before {
                changed = true;
                break;
            }
        }
        w.set_block(1, SKY, 0, AIR);
        w.enqueue(1, SKY, 0);
        w.enqueue(0, SKY, 0);
        for _ in 0..6 {
            w.step();
        }
        changed
    }

    #[test]
    fn a_display_showws_the_counter_beside_it_through_a_full_cycle() {
        // The readout gate: at every state of a full cycle the display's
        // value is the counter's count, including the wrap back to zero.
        const SKY: i32 = 80;
        let mut w = directed_room(9991);
        w.set_block(0, SKY, 0, COUNTER);
        w.set_block(-1, SKY, 0, DISPLAY);
        w.enqueue(0, SKY, 0);
        w.enqueue(-1, SKY, 0);
        for _ in 0..4 {
            w.step();
        }
        assert_eq!(w.get_data(-1, SKY, 0), 0, "a fresh counter reads zero");
        for edge in 1..=8 {
            let before = w.get_data(0, SKY, 0) & 3;
            assert!(pulse_edge(&mut w, |w| w.get_data(0, SKY, 0) & 3, before), "edge {edge}: the counter did not step");
            let count = w.get_data(0, SKY, 0) & 3;
            assert_eq!(w.get_data(-1, SKY, 0), count, "after edge {edge} the display reads the count");
            assert_eq!(count, edge % 4, "the counter itself wraps at four");
        }
        // The brightness coding is monotone in value, and zero is dark.
        assert_eq!(row_glow(&BUILTIN_MATS, DISPLAY, 0), 0);
        assert!(row_glow(&BUILTIN_MATS, DISPLAY, 1) < row_glow(&BUILTIN_MATS, DISPLAY, 2));
        assert!(row_glow(&BUILTIN_MATS, DISPLAY, 2) < row_glow(&BUILTIN_MATS, DISPLAY, 3));
    }

    #[test]
    fn a_four_bit_register_counts_to_sixteen_holds_and_reads_out() {
        // Sixteen rising edges: the value steps 1..=15 and wraps to zero; it
        // holds through a long quiet run; its top bit lights a lamp at eight;
        // the display beside it reads the value at every state.
        const SKY: i32 = 80;
        let mut w = directed_room(9992);
        w.set_block(0, SKY, 0, REGISTER);
        w.set_block(-1, SKY, 0, DISPLAY);
        w.set_block(0, SKY, 1, LAMP);
        w.enqueue(0, SKY, 0);
        w.enqueue(-1, SKY, 0);
        w.enqueue(0, SKY, 1);
        for _ in 0..4 {
            w.step();
        }
        for edge in 1..=16u32 {
            let before = w.get_data(0, SKY, 0) & 15;
            assert!(pulse_edge(&mut w, |w| w.get_data(0, SKY, 0) & 15, before), "edge {edge}: the register did not step");
            let value = w.get_data(0, SKY, 0) & 15;
            assert_eq!(u32::from(value), edge % 16, "after edge {edge} the value counts and wraps");
            assert_eq!(w.get_data(-1, SKY, 0) & 15, value, "after edge {edge} the display reads the value");
            assert_eq!(w.get_data(0, SKY, 1) == 1, value >= 8, "the top bit drives the lamp at eight");
        }
        // Hold: no input for a long quiet run, and nothing moves.
        let held = w.get_data(0, SKY, 0);
        for _ in 0..100 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY, 0), held, "the register holds between edges");
        assert_eq!(w.get_data(-1, SKY, 0) & 15, held & 15, "and the display keeps reading it");
    }

    #[test]
    fn a_clock_built_from_inverters_counts_into_a_register_a_display_reads() {
        // The composition gate. No script drives the counting: an inverter
        // ring is a clock; two directed inverters carry its pulse without
        // letting the register feed back (the first stage narrows the pulse,
        // the second widens it back); the register counts its rising edges;
        // the display beside the register reads its value.
        const SKY: i32 = 80;
        let mut w = directed_room(9993);
        w.set_block(0, SKY, 0, NOT);
        for (x, z) in [(1, 0), (1, 1), (0, 1)] {
            w.set_block(x, SKY, z, SIGNAL);
        }
        w.set_block(2, SKY, 0, NOT);
        w.set_data(2, SKY, 0, not_data(false, [1, 0, 0]));
        w.set_block(3, SKY, 0, NOT);
        w.set_data(3, SKY, 0, not_data(false, [1, 0, 0]));
        w.set_block(4, SKY, 0, REGISTER);
        w.set_block(5, SKY, 0, DISPLAY);
        for x in 0..=5 {
            w.enqueue(x, SKY, 0);
        }
        w.enqueue(0, SKY, 1);
        w.enqueue(1, SKY, 1);
        let mut values = Vec::new();
        let mut prev = 0u8;
        for _ in 0..480 {
            w.step();
            let v = w.get_data(4, SKY, 0) & 15;
            if values.last() != Some(&v) {
                values.push(v);
            }
            // The readout is one tick behind its register: every cell reads the
            // start-of-tick state (D47), so the display shows last tick's value.
            assert_eq!(w.get_data(5, SKY, 0) & 15, prev, "the display shows the register one tick earlier");
            prev = v;
        }
        // Every change is one step on, wrapping at sixteen: the machine counts.
        assert!(values.len() >= 20, "the register must keep counting, got {} changes", values.len());
        for pair in values.windows(2) {
            assert_eq!((pair[0] + 1) & 15, pair[1], "each change is exactly one count: {values:?}");
        }
        // It counts once per clock period (16 ticks), so 480 ticks is about 30 counts.
        assert!(values.len() >= 28 && values.len() <= 32, "about one count per 16 ticks, got {}", values.len());
    }

    /// The clock machine of D47 in the directed room at SKY: ring, buffer,
    /// register, display. Returns nothing; the world holds it.
    fn clock_machine(w: &mut World) {
        const SKY: i32 = 80;
        w.set_block(0, SKY, 0, NOT);
        for (x, z) in [(1, 0), (1, 1), (0, 1)] {
            w.set_block(x, SKY, z, SIGNAL);
        }
        w.set_block(2, SKY, 0, NOT);
        w.set_data(2, SKY, 0, not_data(false, [1, 0, 0]));
        w.set_block(3, SKY, 0, NOT);
        w.set_data(3, SKY, 0, not_data(false, [1, 0, 0]));
        w.set_block(4, SKY, 0, REGISTER);
        w.set_block(5, SKY, 0, DISPLAY);
        for x in 0..=5 {
            w.enqueue(x, SKY, 0);
        }
        w.enqueue(0, SKY, 1);
        w.enqueue(1, SKY, 1);
    }

    #[test]
    fn a_machine_survives_save_and_reload_and_keeps_counting() {
        // Persistence on a running machine: save mid-count, reload into a
        // fresh world from the same seed, run both on, and the two worlds
        // must agree tick for tick. The machine must not stop on reload.
        const SKY: i32 = 80;
        let mut a = directed_room(9994);
        clock_machine(&mut a);
        for _ in 0..100 {
            a.step();
        }
        let bytes = a.save();
        let mut b = World::new(9994);
        assert!(b.load(&bytes), "the save must load");
        let before = a.get_data(4, SKY, 0) & 15;
        let mut changed = 0;
        let mut last = before;
        for _ in 0..200 {
            a.step();
            b.step();
            let va = a.get_data(4, SKY, 0) & 15;
            let vb = b.get_data(4, SKY, 0) & 15;
            assert_eq!(va, vb, "the reloaded machine must agree with the original");
            assert_eq!(a.get_data(5, SKY, 0) & 15, b.get_data(5, SKY, 0) & 15, "and its display");
            if va != last {
                changed += 1;
                last = va;
            }
        }
        assert!(changed >= 8, "the reloaded machine must keep counting, got {changed} changes");
    }

    /// Give a register's bottom face one serial clock pulse: lava under the
    /// cell, settled, then spent and settled again. Lava is a liquid and falls
    /// into air, so the clock cell rests on a stone floor.
    fn clock_pulse(w: &mut World, x: i32, y: i32, z: i32) {
        w.set_block(x, y - 2, z, STONE);
        w.set_block(x, y - 1, z, LAVA);
        w.set_temp(x, y - 1, z, mat(&BUILTIN_MATS, LAVA).spawn_k);
        w.enqueue(x, y - 1, z);
        w.enqueue(x, y, z);
        for _ in 0..8 {
            w.step();
        }
        w.set_block(x, y - 1, z, AIR);
        w.enqueue(x, y - 1, z);
        w.enqueue(x, y, z);
        for _ in 0..8 {
            w.step();
        }
    }

    #[test]
    fn a_register_loads_a_nibble_serially_then_counts_and_holds() {
        // The load gate (D51). Four clock pulses on the bottom face, with the
        // bit on the top face before each, load 0b1011 most significant first.
        // Between clock pulses the data face may change and nothing moves; the
        // value then holds through a quiet run, and the horizontal count input
        // counts on from the loaded value.
        const SKY: i32 = 80;
        let mut w = directed_room(9995);
        w.set_block(0, SKY, 0, REGISTER);
        w.set_block(-1, SKY, 0, DISPLAY);
        w.set_block(0, SKY, 1, LAMP);
        w.enqueue(0, SKY, 0);
        w.enqueue(-1, SKY, 0);
        w.enqueue(0, SKY, 1);
        for _ in 0..4 {
            w.step();
        }
        // A data change with the clock low must not load anything.
        w.set_block(0, SKY + 1, 0, LAVA);
        w.set_temp(0, SKY + 1, 0, mat(&BUILTIN_MATS, LAVA).spawn_k);
        w.enqueue(0, SKY + 1, 0);
        w.enqueue(0, SKY, 0);
        for _ in 0..8 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY, 0) & 15, 0, "data alone, with no clock edge, loads nothing");
        w.set_block(0, SKY + 1, 0, AIR);
        w.enqueue(0, SKY + 1, 0);
        w.enqueue(0, SKY, 0);
        for _ in 0..4 {
            w.step();
        }
        // Bits of 0b1011, most significant first: 1, 0, 1, 1.
        for bit in [true, false, true, true] {
            if bit {
                w.set_block(0, SKY + 1, 0, LAVA);
                w.set_temp(0, SKY + 1, 0, mat(&BUILTIN_MATS, LAVA).spawn_k);
            } else {
                w.set_block(0, SKY + 1, 0, AIR);
            }
            w.enqueue(0, SKY + 1, 0);
            w.enqueue(0, SKY, 0);
            for _ in 0..4 {
                w.step();
            }
            clock_pulse(&mut w, 0, SKY, 0);
        }
        assert_eq!(w.get_data(0, SKY, 0) & 15, 0b1011, "four serial pulses load the nibble");
        assert_eq!(w.get_data(-1, SKY, 0) & 15, 0b1011, "the display reads the loaded value");
        assert_eq!(w.get_data(0, SKY, 1), 1, "the loaded top bit lights the lamp");
        // Hold through a quiet run.
        w.set_block(0, SKY + 1, 0, AIR);
        w.enqueue(0, SKY + 1, 0);
        for _ in 0..100 {
            w.step();
        }
        assert_eq!(w.get_data(0, SKY, 0) & 15, 0b1011, "the loaded value holds");
        // Counting continues from the loaded value: five counts wrap 11 to 0.
        for edge in 1..=5u32 {
            let before = w.get_data(0, SKY, 0) & 15;
            assert!(pulse_edge(&mut w, |w| w.get_data(0, SKY, 0) & 15, before), "count {edge} did not step");
        }
        assert_eq!(w.get_data(0, SKY, 0) & 15, 0, "eleven plus five wraps to zero");
    }
    fn growth_fixture() -> World {
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        w.set_block(0, SKY, 0, DIRT);
        w.set_block(0, SKY + 1, 0, SEED);
        w.compute_light_all();
        assert!(w.get_light(0, SKY + 1, 0) >= 8, "growth fixture needs daylight");
        w
    }

    fn set_growth_light(w: &mut World, value: u8) {
        const SKY: i32 = 80;
        let i = crate::world::lidx(0, (SKY + 1).rem_euclid(16) as usize, 0);
        w.chunk_mut(0, (SKY + 1) / 16, 0).unwrap().light[i] = value;
    }

    #[test]
    fn v5_growth_requires_light_soil_water_and_viable_temperature() {
        const SKY: i32 = 80;
        let mut w = growth_fixture();
        assert!(w.set_soil(0, SKY, 0, 200, 100));
        w.set_data(0, SKY + 1, 0, 255);
        set_growth_light(&mut w, 0);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), SEED, "darkness cannot grow a seed");

        set_growth_light(&mut w, 15);
        w.set_temp(0, SKY + 1, 0, 250);
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), SEED, "cold cannot grow a seed");
        w.set_temp(0, SKY + 1, 0, 400);
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), SEED, "heat outside the band cannot grow a seed");

        w.set_temp(0, SKY + 1, 0, 293);
        assert!(w.set_soil(0, SKY, 0, 200, 0));
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), SEED, "dry soil cannot grow without neighbouring water");
        assert!(w.set_soil(0, SKY, 0, 0, 100));
        w.set_block(1, SKY + 1, 0, WATER);
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), SEED, "zero fertility is not soil");

        w.set_block(0, SKY, 0, STONE);
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), SEED, "bare stone never grows a seed");
    }

    #[test]
    fn v5_growth_uptakes_neighbouring_water_and_spends_soil_moisture() {
        const SKY: i32 = 80;
        let mut w = growth_fixture();
        assert!(w.set_soil(0, SKY, 0, 200, 100));
        w.set_block(1, SKY + 1, 0, WATER);
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), PLANT1);
        assert_eq!(w.get_block(1, SKY + 1, 0), AIR, "growth measurably removes neighbouring water");
        assert_eq!(w.get_soil(0, SKY, 0), (200, 115), "water is absorbed, then one unit is spent");

        let mut dry = growth_fixture();
        assert!(dry.set_soil(0, SKY, 0, 200, 1));
        dry.set_data(0, SKY + 1, 0, 255);
        dry.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(dry.get_block(0, SKY + 1, 0), PLANT1);
        assert_eq!(dry.get_soil(0, SKY, 0).1, 0, "stored moisture is consumed without liquid water");
        dry.set_data(0, SKY + 1, 0, 255);
        dry.process_plant(0, SKY + 1, 0, PLANT1);
        assert_eq!(dry.get_block(0, SKY + 1, 0), PLANT1, "the next stage stops when water is exhausted");
    }

    #[test]
    fn v5_mature_plants_compete_for_light() {
        const SKY: i32 = 80;
        let mut w = growth_fixture();
        assert!(w.set_soil(0, SKY, 0, 200, 100));
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            w.set_block(dx, SKY + 1, dz, TALLGRASS);
        }
        w.compute_light_all();
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), SEED, "four mature neighbours shade the seed below the light gate");
        w.set_block(1, SKY + 1, 0, AIR);
        w.compute_light_all();
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(w.get_block(0, SKY + 1, 0), PLANT1, "removing competition restores enough light");
    }

    fn v6_tree_fixture(seed: u64) -> World {
        let mut w = World::new(seed);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;
        // Keep the test independent of any tree or terrain above the platform.
        for dz in -6..=6 {
            for dx in -6..=6 {
                for dy in 1..=14 {
                    w.set_block(dx, SKY + dy, dz, AIR);
                }
            }
        }
        w.set_block(0, SKY, 0, DIRT);
        w.set_block(0, SKY + 1, 0, SEED);
        assert!(w.set_soil(0, SKY, 0, 255, 255));
        w.compute_light_all();
        assert!(w.get_light(0, SKY + 1, 0) >= 8, "growth fixture needs daylight");
        w
    }

    fn v6_advance(w: &mut World, id: u16) {
        const SKY: i32 = 80;
        assert_eq!(w.get_block(0, SKY + 1, 0), id);
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, id);
    }

    #[test]
    fn v6_seed_grows_a_complete_tree_and_sterile_plot_stays_bare() {
        const SKY: i32 = 80;
        // These seeds select different deterministic species at the fixture root.
        for seed in [0, 2] {
            let mut w = v6_tree_fixture(seed);
            let t = w.seed_tree(0, SKY + 1, 0);
            for id in [SEED, PLANT1, PLANT2, TALLGRASS] {
                v6_advance(&mut w, id);
            }
            assert_eq!(w.get_block(0, SKY + 1, 0), LOG, "the sapling becomes a trunk");
            let trunk_top = if t.broad { t.ground + t.height } else { t.ground + t.height - 4 };
            assert_eq!(w.get_block(0, trunk_top, 0), LOG, "the selected species' trunk is complete");
            let mut leaves = 0;
            for dz in -6..=6 {
                for dx in -6..=6 {
                    for dy in 1..=14 {
                        leaves += usize::from(w.get_block(dx, SKY + dy, dz) == LEAVES);
                    }
                }
            }
            assert!(leaves > 0, "a complete tree has a canopy, not just a trunk");
            let expected = w.tree_shape(0, SKY + 1, 0, t);
            for &(cx, cy, cz, id) in &expected {
                // A trunk wins where the shape routines emit both materials;
                // this is the same order and overwrite rule as worldgen's put.
                let planned = if expected.iter().any(|&(x, y, z, other)| {
                    (x, y, z) == (cx, cy, cz) && other == LOG
                }) {
                    LOG
                } else {
                    id
                };
                assert_eq!(w.get_block(cx, cy, cz), planned,
                    "every planned trunk/canopy cell must be committed at ({cx},{cy},{cz})");
            }
        }

        let mut sterile = growth_fixture();
        sterile.set_block(0, SKY, 0, STONE);
        sterile.set_block(0, SKY + 1, 0, SEED);
        for _ in 0..100 {
            sterile.step();
        }
        assert_eq!(sterile.get_block(0, SKY + 1, 0), SEED, "bare stone never grows a tree");
        assert_eq!(sterile.get_soil(0, SKY, 0), (0, 0));
    }

    #[test]
    fn v6_final_tree_stage_uses_the_same_water_uptake() {
        const SKY: i32 = 80;
        let mut w = v6_tree_fixture(0);
        for id in [SEED, PLANT1, PLANT2] {
            v6_advance(&mut w, id);
        }
        assert_eq!(w.get_block(0, SKY + 1, 0), TALLGRASS);
        let t = w.seed_tree(0, SKY + 1, 0);
        let cells = w.tree_shape(0, SKY + 1, 0, t);
        let water = neighbors6(0, SKY + 1, 0).into_iter().find(|&(x, y, z)| {
            !cells.iter().any(|&(cx, cy, cz, _)| (cx, cy, cz) == (x, y, z))
        }).expect("a neighbour outside the crown can supply water");
        w.set_block(water.0, water.1, water.2, WATER);
        assert!(w.set_soil(0, SKY, 0, 200, 100));
        w.set_data(0, SKY + 1, 0, 255);
        w.process_plant(0, SKY + 1, 0, TALLGRASS);
        assert_eq!(w.get_block(0, SKY + 1, 0), LOG);
        assert_eq!(w.get_block(water.0, water.1, water.2), AIR);
        assert_eq!(w.get_soil(0, SKY, 0), (200, 115));
    }

    #[test]
    fn v6_seed_tree_is_deterministic_and_supports_both_species() {
        let w = World::new(12345);
        let mut broad = false;
        let mut spruce = false;
        for x in -8..=8 {
            let t = w.seed_tree(x, 81, 0);
            let again = w.seed_tree(x, 81, 0);
            assert_eq!((t.ground, t.height, t.broad), (again.ground, again.height, again.broad));
            let cells = w.tree_shape(x, 81, 0, t);
            assert!(cells.iter().any(|&(_, _, _, id)| id == LOG));
            assert!(cells.iter().any(|&(_, _, _, id)| id == LEAVES));
            let trunk_top = if t.broad { t.ground + t.height } else { t.ground + t.height - 4 };
            assert!(cells.iter().any(|&(cx, cy, cz, id)| {
                (cx, cz) == (x, 0) && cy == trunk_top && id == LOG
            }));
            if t.broad { broad = true; } else { spruce = true; }
        }
        assert!(broad && spruce, "the seed law must be able to grow both tree shapes");
    }

    #[test]
    fn v6_worldgen_keeps_only_the_seven_composed_roots() {
        const VIEW: [(i32, i32, i32); 7] = [
            (-11, -10, 17), (-2, -17, 11), (1, -21, 9), (-5, -23, 8),
            (15, -15, 7), (19, -24, 9), (-14, -3, 10),
        ];
        let w = World::new(12345);
        let (ax, az) = w.arrival;
        for (dx, dz, height) in VIEW {
            let (x, z) = (ax + dx, az + dz);
            let h = w.height_at(x, z);
            if h > crate::world::SEA + 1 && h < 76 {
                let t = w.tree_at(x, z).expect("a composed arrival root must remain");
                assert_eq!((t.ground, t.height, t.broad), (h, height, false));
            }
        }
        for cx in [-8, -4, 0, 4] {
            for cz in [-8, -4, 0, 4] {
                let (_, roots) = w.column_context(cx, cz);
                for (x, z, _) in roots {
                    assert!(VIEW.iter().any(|(dx, dz, _)| (x, z) == (ax + dx, az + dz)),
                        "worldgen found a non-composed adult root at {x},{z}");
                }
            }
        }
    }

    #[test]
    fn v6_sapling_counter_and_soil_survive_save_load() {
        const SKY: i32 = 80;
        let mut a = growth_fixture();
        assert!(a.set_soil(0, SKY, 0, 200, 100));
        a.set_data(0, SKY + 1, 0, 255);
        a.process_plant(0, SKY + 1, 0, SEED);
        assert_eq!(a.get_block(0, SKY + 1, 0), PLANT1);
        a.set_data(0, SKY + 1, 0, 7);
        let soil = a.get_soil(0, SKY, 0);
        let bytes = a.save();
        assert!(!bytes.is_empty());
        let mut b = World::new(12345);
        assert!(b.load(&bytes));
        assert_eq!(b.get_block(0, SKY + 1, 0), PLANT1);
        assert_eq!(b.get_data(0, SKY + 1, 0), 7, "the persisted growth counter must resume");
        assert_eq!(b.get_soil(0, SKY, 0), soil);
        b.set_data(0, SKY + 1, 0, 255);
        b.process_plant(0, SKY + 1, 0, PLANT1);
        assert_eq!(b.get_block(0, SKY + 1, 0), PLANT2, "growth continues after loading");
    }

    #[test]
    fn v6_tree_waits_for_an_unloaded_crown() {
        let mut w = World::new(12345);
        w.ensure_chunk(0, 0, 0);
        const X: i32 = 15;
        const Y: i32 = 81;
        const Z: i32 = 8;
        let t = w.seed_tree(X, Y, Z);
        let cells = w.tree_shape(X, Y, Z, t);
        assert!(cells.iter().any(|&(x, _, _, _)| x >= 16), "fixture must cross a chunk edge");
        w.set_block(X, Y - 1, Z, DIRT);
        assert!(w.set_soil(X, Y - 1, Z, 255, 255));
        w.set_block(X, Y, Z, TALLGRASS);
        for &(x, y, z, _) in &cells {
            if (x, y, z) != (X, Y, Z) && w.resident(x, y, z) {
                w.set_block(x, y, z, AIR);
            }
        }
        let blocked = cells.iter().find(|&&(x, y, z, _)| {
            (x, y, z) != (X, Y, Z) && w.resident(x, y, z)
        }).copied().expect("the root column contains crown cells");
        w.set_block(blocked.0, blocked.1, blocked.2, STONE);
        let water = (X - 1, Y, Z);
        assert!(!cells.iter().any(|&(x, y, z, _)| (x, y, z) == water));
        w.set_block(water.0, water.1, water.2, WATER);
        assert!(w.set_soil(X, Y - 1, Z, 255, 100));
        w.set_data(X, Y, Z, 255);
        w.compute_light_all();
        assert!(w.plant_conditions(X, Y, Z), "the wait fixture must pass the ordinary growth gates");
        let soil = w.get_soil(X, Y - 1, Z);
        w.process_plant(X, Y, Z, TALLGRASS);
        assert_eq!(w.get_block(X, Y, Z), TALLGRASS, "a blocked crown must not partially commit");
        assert_eq!(w.get_block(blocked.0, blocked.1, blocked.2), STONE);
        assert_eq!(w.get_block(water.0, water.1, water.2), WATER, "a blocked retry must not take up water");
        assert_eq!(w.get_soil(X, Y - 1, Z), soil, "a blocked retry must not spend moisture");
        assert!(!w.tree_growth_ready(X, Y, Z), "unrelated matter must block a crown, not be overwritten");
        w.set_block(blocked.0, blocked.1, blocked.2, AIR);
        w.process_plant(X, Y, Z, TALLGRASS);
        assert_eq!(w.get_block(X, Y, Z), TALLGRASS, "an unloaded crown must not partially commit");
        assert_eq!(w.get_block(water.0, water.1, water.2), WATER);
        assert_eq!(w.get_soil(X, Y - 1, Z), soil);
        assert!(!w.tree_growth_ready(X, Y, Z), "an unloaded crown must wait");
        w.ensure_chunk(1, 0, 0);
        for &(x, y, z, _) in &cells {
            if (x, y, z) != (X, Y, Z) {
                w.set_block(x, y, z, AIR);
            }
        }
        assert!(w.tree_growth_ready(X, Y, Z), "the same plan is ready once its chunks are resident");
        w.grow_tree(X, Y, Z);
        assert_eq!(w.get_block(X, Y, Z), LOG);
    }

    #[test]
    fn declared_solid_fuel_and_signal_rows_use_the_builtin_processors() {
        let mut w = World::new(12345);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        const SKY: i32 = 80;

        let solid = w.declare_matter(
            "name = declared-stone\nkind = solid\nsolid = true\nopaque = true\nhardness = 90\nconductivity = 60\nheat_capacity = 128\n",
        ).unwrap();
        let fuel = w.declare_matter(
            "name = declared-fuel\nkind = solid\nsolid = true\nopaque = true\nhardness = 60\nflammable = 90\n",
        ).unwrap();
        let signal = w.declare_matter(
            "name = declared-signal\nkind = signal\nsolid = true\nopaque = false\nhardness = 4\n",
        ).unwrap();

        // A declared solid has the same face/light behavior as the built-in
        // solid row with the same gameplay flags, and is not a special case.
        w.set_block(0, SKY, 0, solid);
        assert_eq!(w.get_block(0, SKY, 0), solid);
        assert_eq!(w.mat(solid).solid, w.mat(STONE).solid);
        assert_eq!(w.mat(solid).opaque, w.mat(STONE).opaque);
        assert_eq!(w.light_transmits(solid), w.light_transmits(STONE));
        assert_eq!(w.draw_face(solid, AIR), w.draw_face(STONE, AIR));
        w.process_cell(0, SKY, 0);
        assert_eq!(w.get_block(0, SKY, 0), solid);

        // A flammable declared solid kindles through the ordinary adjacency
        // law, just like a built-in fuel, and becomes the ordinary flame row.
        w.set_block(2, SKY, 0, fuel);
        w.set_block(2, SKY - 1, 0, FIRE);
        w.set_temp(2, SKY, 0, 600);
        w.process_cell(2, SKY, 0);
        assert_eq!(w.get_block(2, SKY, 0), FIRE);
        assert!(w.fuel_at(2, SKY, 0) > 0.0);

        // A declared signal uses the same pulse decoder and glow coding as
        // SIGNAL; the fire neighbour supplies the same full-strength pulse.
        w.set_block(0, SKY, 2, signal);
        w.set_block(0, SKY - 1, 2, FIRE);
        assert_eq!(w.pulse_input(signal, 7), w.pulse_input(SIGNAL, 7));
        assert_eq!(w.row_glow(signal, 1), w.row_glow(SIGNAL, 1));
        w.process_information(0, SKY, 2);
        assert_eq!(w.pending_info, vec![(0, SKY, 2, 15)]);
    }

    #[test]
    fn declared_gas_rows_rise_as_their_own_row() {
        let mut w = World::new(12345);
        w.ensure_chunk(0, 5, 0);
        let gas = w.declare_matter("name = declared-gas\nkind = gas\n").unwrap();
        // Give this fixture known thermal provenance so the gas law gets past
        // the intentional unknown-SI refusal; the row id and thresholds remain
        // the declared row's, not STEAM's.
        w.mats[gas as usize].physical = w.mat(STEAM).physical;
        w.set_block(0, 80, 0, gas);
        w.set_temp(0, 80, 0, 400);
        w.set_data(0, 80, 0, 255);
        let tick = (0..128u64)
            .find(|tick| {
                let salt = w.seed ^ tick.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                hash01(salt ^ 0xcccc, 0, 80, 0) < 0.5
            })
            .expect("a deterministic rising branch");
        w.tick = tick;
        w.process_steam(0, 80, 0, gas);
        assert_eq!(w.get_block(0, 81, 0), gas,
            "a declared gas must not be replaced by the built-in steam row");
    }

    #[test]
    fn declared_fire_rows_use_their_own_source_temperature() {
        let mut w = World::new(12345);
        w.ensure_chunk(0, 5, 0);
        let fire = w.declare_matter("name = declared-fire\nkind = fire\n").unwrap();
        w.mats[fire as usize].physical = w.mat(FIRE).physical;
        w.mats[fire as usize].source_k = 400;
        w.set_block(1, 80, 0, fire);
        w.set_block(1, 79, 0, STONE);
        w.set_temp(1, 80, 0, 400);
        w.set_temp(1, 79, 0, 293);
        w.set_fuel(1, 80, 0, crate::thermo::FIRE_FUEL_J);
        w.process_fire(1, 80, 0, fire);
        assert_eq!(w.get_temp(1, 79, 0), 400,
            "a declared fire must not heat toward the built-in FIRE row's source");
    }

    #[test]
    fn block_and_data_writes_keep_emitter_light_bookkeeping_consistent() {
        let mut w = World::new(12345);
        w.ensure_chunk(0, 5, 0);
        const X: i32 = 0;
        const Y: i32 = 80;
        const Z: i32 = 0;
        let idx = crate::world::lidx(0, 0, 0) as u16;

        w.set_block(X, Y, Z, LAMP);
        w.set_data(X, Y, Z, 1);
        assert!(w.chunk(0, 5, 0).unwrap().emitters.contains(&idx));
        w.set_block(X, Y, Z, STONE);
        assert!(!w.chunk(0, 5, 0).unwrap().emitters.contains(&idx),
            "replacing a lit information row must remove its emitter");
        assert_eq!(w.get_data(X, Y, Z), 0);

        w.set_block(X, Y, Z, DISPLAY);
        w.set_data(X, Y, Z, 1);
        let s = crate::world::slot_of(0, 5, 0).unwrap();
        w.relit[s] = false;
        w.stale[s] = false;
        w.set_data(X, Y, Z, 2);
        assert!(w.relit[s], "a lit display becoming brighter must relight its neighbourhood");

        w.set_block(X, Y, Z, LAVA);
        let emitters = &w.chunk(0, 5, 0).unwrap().emitters;
        assert_eq!(emitters.iter().filter(|&&i| i == idx).count(), 1,
            "a block replacement must not duplicate an emitter");
    }

    #[test]
    fn v9_select_covers_the_full_truth_table_on_its_named_faces() {
        // Exhaust the Boolean law itself, then exercise the same law through
        // the world processor with three independently driven source cells.
        for control in [false, true] {
            for input_a in [false, true] {
                for input_b in [false, true] {
                    assert_eq!(
                        select_output(control, input_a, input_b),
                        if control { input_b } else { input_a },
                        "control={control} A={input_a} B={input_b}"
                    );
                }
            }
        }

        const SKY: i32 = 80;
        let mut w = directed_room(12100);
        let select = (0, SKY, 0);
        let control_at = (0, SKY - 1, 0);
        let input_a_at = (1, SKY, 0);
        let input_b_at = (-1, SKY, 0);
        w.set_block(select.0, select.1, select.2, SELECT);
        for at in [control_at, input_a_at, input_b_at] {
            w.set_block(at.0, at.1, at.2, SIGNAL);
        }
        for (control_high, a_high, b_high) in [
            (false, false, false), (false, false, true),
            (false, true, false), (false, true, true),
            (true, false, false), (true, false, true),
            (true, true, false), (true, true, true),
        ] {
            for (at, high) in [(control_at, control_high), (input_a_at, a_high), (input_b_at, b_high)] {
                w.set_data(at.0, at.1, at.2, u8::from(high));
            }
            w.set_data(select.0, select.1, select.2, 0);
            w.pending_info.clear();
            w.process_information(select.0, select.1, select.2);
            let observed = w.pending_info.iter()
                .find(|(x, y, z, _)| (*x, *y, *z) == select)
                .map_or(0, |entry| entry.3);
            assert_eq!(observed, u8::from(select_output(control_high, a_high, b_high)),
                "processor truth-table row control={control_high} A={a_high} B={b_high}");
        }

        // A malformed auxiliary layout must not resurrect the old all-faces
        // interpretation or leave a stale lit output behind.
        w.set_aux(select.0, select.1, select.2, SELECT_AUX_TAG);
        w.set_data(select.0, select.1, select.2, 1);
        w.pending_info.clear();
        w.process_information(select.0, select.1, select.2);
        assert!(w.pending_info.contains(&(select.0, select.1, select.2, 0)));
        assert_eq!(w.info_masks(select.0, select.1, select.2), (0, 0));
    }

    #[test]
    fn v9_select_switches_two_pulse_trains_through_real_ticks() {
        const SKY: i32 = 80;
        let mut w = directed_room(12101);
        let select = (0, SKY, 0);
        let control = (0, SKY - 1, 0);
        let input_a = (1, SKY, 0);
        let input_b = (-1, SKY, 0);
        let lamp = (0, SKY + 1, 0);
        w.set_block(select.0, select.1, select.2, SELECT);
        w.set_block(lamp.0, lamp.1, lamp.2, LAMP);
        // A closed-input latch is a manually pulsed, held-high source. Its
        // output face points at SELECT; no environmental source can leak in.
        for (at, output) in [
            (control, [0, 1, 0]),
            (input_a, [-1, 0, 0]),
            (input_b, [1, 0, 0]),
        ] {
            w.set_block(at.0, at.1, at.2, LATCH);
            assert!(w.set_info_faces(at.0, at.1, at.2, 0, face_bit(output).unwrap()));
        }
        for at in [select, control, input_a, input_b, lamp] {
            w.enqueue(at.0, at.1, at.2);
        }
        for _ in 0..8 {
            w.step();
        }
        assert_eq!(w.get_data(lamp.0, lamp.1, lamp.2), 0);

        // Alternate both trains while control chooses each one in turn. The
        // lamp is observed after the same committed information passes a
        // player would see, not by calling the Boolean helper directly.
        for (control_high, a_high, b_high) in [
            (false, false, true), (false, true, false),
            (true, false, true), (true, true, false),
            (false, true, true), (true, false, false),
        ] {
            w.set_data(control.0, control.1, control.2, u8::from(control_high));
            w.set_data(input_a.0, input_a.1, input_a.2, u8::from(a_high));
            w.set_data(input_b.0, input_b.1, input_b.2, u8::from(b_high));
            for at in [select, control, input_a, input_b, lamp] {
                w.enqueue(at.0, at.1, at.2);
            }
            for _ in 0..8 {
                w.step();
            }
            let expected = u8::from(select_output(control_high, a_high, b_high));
            assert_eq!(w.get_data(select.0, select.1, select.2), expected,
                "SELECT output for control={control_high} A={a_high} B={b_high}");
            assert_eq!(w.get_data(lamp.0, lamp.1, lamp.2), expected,
                "selected pulse reaches the output lamp");
        }
    }

    #[test]
    fn v9_declared_select_custom_faces_compose_all_truth_rows() {
        const SKY: i32 = 80;
        let mut w = directed_room(12102);
        let declared = w.declare_matter("name = declared-select\nkind = select\n").unwrap();
        assert_eq!(declared, 36, "SELECT remains the last built-in row");
        let select = (0, SKY, 0);
        // Deliberately do not use the default down/east/west/up layout.
        let faces = [[0, 0, 1], [0, 0, -1], [1, 0, 0], [0, 1, 0]];
        let control = (0, SKY, 1);
        let input_a = (0, SKY, -1);
        let input_b = (1, SKY, 0);
        let lamp = (0, SKY + 1, 0);
        w.set_block(select.0, select.1, select.2, declared);
        assert!(w.set_select_faces(select.0, select.1, select.2, faces));
        assert_eq!(w.select_faces(select.0, select.1, select.2), Some(faces));
        assert_eq!(
            w.info_masks(select.0, select.1, select.2),
            (face_bit(faces[0]).unwrap() | face_bit(faces[1]).unwrap() | face_bit(faces[2]).unwrap(), face_bit(faces[3]).unwrap())
        );
        w.set_block(lamp.0, lamp.1, lamp.2, LAMP);
        for (at, face) in [(control, faces[0]), (input_a, faces[1]), (input_b, faces[2])] {
            w.set_block(at.0, at.1, at.2, LATCH);
            let output = [-face[0], -face[1], -face[2]];
            assert!(w.set_info_faces(at.0, at.1, at.2, 0, face_bit(output).unwrap()));
        }
        for (control_high, a_high, b_high) in [
            (false, false, false), (false, false, true), (false, true, false), (false, true, true),
            (true, false, false), (true, false, true), (true, true, false), (true, true, true),
        ] {
            for (at, high) in [(control, control_high), (input_a, a_high), (input_b, b_high)] {
                w.set_data(at.0, at.1, at.2, u8::from(high));
            }
            for at in [select, control, input_a, input_b, lamp] {
                w.enqueue(at.0, at.1, at.2);
            }
            for _ in 0..8 {
                w.step();
            }
            let expected = u8::from(select_output(control_high, a_high, b_high));
            assert_eq!(w.get_data(select.0, select.1, select.2), expected,
                "declared SELECT custom layout control={control_high} A={a_high} B={b_high}");
            assert_eq!(w.get_data(lamp.0, lamp.1, lamp.2), expected,
                "custom output face drives the lamp");
        }
    }

    #[test]
    fn v10_program_tables_run_identical_wiring_and_fail_closed() {
        const SKY: i32 = 80;
        let run = |table: &str, seed: u64| {
            let mut w = directed_room(seed);
            let id = w.declare_matter(&format!(
                "name = process\nkind = program\ntable = {table}\n"
            )).unwrap();
            let at = (0, SKY, 0);
            w.set_block(at.0, at.1, at.2, id);
            for source in [(0, SKY - 1, 0), (1, SKY, 0), (-1, SKY, 0)] {
                w.set_block(source.0, source.1, source.2, SIGNAL);
            }
            let mut outputs = Vec::new();
            for (control, input_a, input_b) in [
                (false, false, false), (false, false, true),
                (false, true, false), (false, true, true),
                (true, false, false), (true, false, true),
                (true, true, false), (true, true, true),
            ] {
                for (source, high) in [
                    ((0, SKY - 1, 0), control),
                    ((1, SKY, 0), input_a),
                    ((-1, SKY, 0), input_b),
                ] {
                    w.set_data(source.0, source.1, source.2, u8::from(high));
                }
                w.set_data(at.0, at.1, at.2, 0);
                w.pending_info.clear();
                w.process_information(at.0, at.1, at.2);
                outputs.push(w.pending_info.iter()
                    .find(|(x, y, z, _)| (*x, *y, *z) == at)
                    .map_or(0, |entry| entry.3));
            }
            outputs
        };
        let and = run("0,0,0,0,0,0,0,1", 12103);
        let or = run("0,1,1,1,1,1,1,1", 12104);
        assert_eq!(and, vec![0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(or, vec![0, 1, 1, 1, 1, 1, 1, 1]);
        assert_ne!(and, or, "the same wiring must follow the declared table, not a hard-coded law");
        // Unlike AND/OR, this table distinguishes control, A and B rather than
        // treating all three inputs symmetrically. It is control ? A : B.
        let selected = run("0,1,0,1,0,0,1,1", 12106);
        assert_eq!(selected, vec![0, 1, 0, 1, 0, 0, 1, 1]);

        let mut w = directed_room(12105);
        let id = w.declare_matter("name = hold-process\nkind = program\ntable = 2,2,2,2,2,2,2,2\n").unwrap();
        w.set_block(0, SKY, 0, id);
        w.set_data(0, SKY, 0, 1);
        w.pending_info.clear();
        w.process_information(0, SKY, 0);
        assert!(w.pending_info.is_empty(), "HOLD retains the current output without a write");
        assert_eq!(w.get_data(0, SKY, 0), 1);
        assert!(!w.set_info_faces(0, SKY, 0, FACE_ALL, FACE_ALL),
            "PROGRAM refuses the lossy two-mask interface");
        let faces = [[0, 0, 1], [0, 0, -1], [1, 0, 0], [0, 1, 0]];
        assert!(w.set_program_faces(0, SKY, 0, faces));
        assert_eq!(w.program_faces(0, SKY, 0), Some(faces));
        assert_eq!(w.get_aux(0, SKY, 0), pack_program_faces(faces).unwrap());
        w.set_aux(0, SKY, 0, PROGRAM_AUX_TAG);
        w.set_data(0, SKY, 0, 1);
        w.pending_info.clear();
        w.process_information(0, SKY, 0);
        assert!(w.pending_info.contains(&(0, SKY, 0, 0)));
        assert_eq!(w.info_masks(0, SKY, 0), (0, 0));
    }

    #[test]
    fn v8_facing_api_covers_every_information_primitive() {
        const SKY: i32 = 80;
        let mut w = directed_room(12001);
        for id in [SIGNAL, LAMP, GATE, LATCH, COUNTER, NOT, DISPLAY, REGISTER] {
            w.set_block(0, SKY, 0, id);
            assert!(w.set_facing(0, SKY, 0, [1, 0, 0]), "row {id} accepts a facing");
            assert_eq!(w.facing(0, SKY, 0), Some([1, 0, 0]), "row {id} output face");
            assert_eq!(
                w.info_masks(0, SKY, 0),
                (face_bit([-1, 0, 0]).unwrap(), face_bit([1, 0, 0]).unwrap()),
                "row {id} back-input/front-output masks"
            );
            let input = face_bit([0, 0, 1]).unwrap();
            let output = face_bit([1, 0, 0]).unwrap();
            assert!(w.set_info_faces(0, SKY, 0, input, output), "row {id} accepts independent masks");
            assert_eq!(w.info_masks(0, SKY, 0), (input, output), "row {id} keeps input and output separate");
            assert!(!w.set_facing(0, SKY, 0, [1, 1, 0]), "non-axis faces are refused");
            assert!(w.clear_facing(0, SKY, 0));
            assert_eq!(w.info_masks(0, SKY, 0), (FACE_ALL, FACE_ALL));
        }
        w.set_block(0, SKY, 0, STONE);
        assert!(!w.set_facing(0, SKY, 0, [1, 0, 0]), "matter is not an information primitive");
    }

    #[test]
    fn v8_turning_chain_routes_without_feedback_and_dies_with_its_source() {
        const SKY: i32 = 80;
        let mut w = directed_room(12002);
        let bit = |d| face_bit(d).unwrap();
        // lava -> A east -> B south -> lamp. Each signal has an independent
        // input and output face, so the turn does not require an undirected wire.
        w.set_block(-2, SKY, 0, LAVA);
        w.set_temp(-2, SKY, 0, w.mat(LAVA).spawn_k);
        w.set_block(-1, SKY, 0, SIGNAL);
        assert!(w.set_info_faces(-1, SKY, 0, bit([-1, 0, 0]), bit([1, 0, 0])));
        w.set_block(0, SKY, 0, SIGNAL);
        assert!(w.set_info_faces(0, SKY, 0, bit([-1, 0, 0]), bit([0, 0, 1])));
        w.set_block(0, SKY, 1, LAMP);
        assert!(w.set_facing(0, SKY, 1, [0, 0, 1]));
        for x in -2..=0 {
            w.enqueue(x, SKY, 0);
        }
        w.enqueue(0, SKY, 1);
        for _ in 0..40 {
            w.step();
        }
        assert!(w.get_data(-1, SKY, 0) > 0, "the first directed signal receives the source");
        assert!(w.get_data(0, SKY, 0) > 0, "the turn carries the pulse");
        assert_eq!(w.get_data(0, SKY, 1), 1, "the turned chain lights its lamp");

        // Removing the environmental source must drain the chain. A feedback
        // connection would keep it oscillating or alive after this point.
        w.set_block(-2, SKY, 0, AIR);
        for x in -2..=0 {
            w.enqueue(x, SKY, 0);
        }
        w.enqueue(0, SKY, 1);
        for _ in 0..50 {
            w.step();
        }
        assert_eq!(w.get_data(-1, SKY, 0), 0, "no source feedback remains at A");
        assert_eq!(w.get_data(0, SKY, 0), 0, "no source feedback remains at B");
        assert_eq!(w.get_data(0, SKY, 1), 0, "the lamp goes dark with the source");
    }

    #[test]
    fn v7_decay_is_one_for_one_ash_and_returns_bounded_soil_fertility() {
        const SKY: i32 = 80;
        let mut w = v6_tree_fixture(0);
        w.set_block(0, SKY + 1, 0, LOG);
        assert!(w.set_soil(0, SKY, 0, 100, 100));
        let m = w.mat(LOG);
        let phase = hash3(w.seed ^ 0x564f_5247, 0, SKY + 1, 0) % ORGANIC_EPOCH_TICKS;
        w.tick = phase;
        assert!(w.set_aux(0, SKY + 1, 0, u16::from(m.decay_period - 1)));
        w.process_organic(0, SKY + 1, 0, LOG);
        assert_eq!(w.get_block(0, SKY + 1, 0), ASH, "one log becomes one ash cell");
        assert_eq!(w.get_soil(0, SKY, 0), (112, 100), "the declared fertility share is returned");
        assert_eq!(w.get_aux(0, SKY + 1, 0), 0, "matter replacement resets the old age");
        assert_ne!(w.get_block(0, SKY + 1, 0), BEDROCK, "decay never creates bedrock");
    }

    #[test]
    fn v7_mature_tree_disperses_one_existing_leaf_for_one_seed() {
        const SKY: i32 = 80;
        let mut w = v6_tree_fixture(0);
        for id in [SEED, PLANT1, PLANT2, TALLGRASS] {
            v6_advance(&mut w, id);
        }
        assert_eq!(w.get_block(0, SKY + 1, 0), LOG);
        let count = |w: &World, wanted| {
            let mut n = 0;
            for dz in -6..=6 {
                for dx in -6..=6 {
                    for dy in 1..=14 {
                        n += usize::from(w.get_block(dx, SKY + dy, dz) == wanted);
                    }
                }
            }
            n
        };
        let leaves = count(&w, LEAVES);
        let seeds = count(&w, SEED);
        let fertility = w.get_soil(0, SKY, 0).0;
        let m = w.mat(LOG);
        let phase = hash3(w.seed ^ 0x564f_5247, 0, SKY + 1, 0) % ORGANIC_EPOCH_TICKS;
        w.tick = phase;
        assert!(w.set_aux(0, SKY + 1, 0, u16::from(m.seed_period - 1) << 8));
        w.process_organic(0, SKY + 1, 0, LOG);
        assert_eq!(count(&w, LEAVES) + 1, leaves, "one canopy cell is consumed");
        assert_eq!(count(&w, SEED), seeds + 1, "one seed is dispersed");
        assert_eq!(w.get_soil(0, SKY, 0).0, fertility - m.seed_cost, "seed dispersal pays fertility");
    }

    #[test]
    fn v7_sealed_plot_sustains_bounded_generations_with_accounted_matter() {
        const GROUND: i32 = 60;
        const M: usize = 5000;
        let mut w = World::new(12007);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        // A side-sealed 13x13 plot with an open sky and enough crown room for
        // the deterministic tree shapes. No adult tree is stamped here.
        for dz in -7..=7 {
            for dx in -7..=7 {
                for y in GROUND..=90 {
                    w.set_block(dx, y, dz, AIR);
                }
            }
        }
        for dz in -6..=6 {
            for dx in -6..=6 {
                w.set_block(dx, GROUND, dz, GRASS);
                assert!(w.set_soil(dx, GROUND, dz, 255, 255));
                if dx == -6 || dx == 6 || dz == -6 || dz == 6 {
                    for y in GROUND + 1..=78 {
                        w.set_block(dx, y, dz, STONE);
                    }
                }
            }
        }
        w.set_block(0, GROUND + 1, 0, SEED);
        w.compute_light_all();
        assert!(w.get_light(0, GROUND + 1, 0) >= 8, "the plot needs daylight");
        let bedrock = |w: &World| {
            let mut n = 0;
            for dz in -6..=6 {
                for dx in -6..=6 {
                    for y in GROUND..=78 {
                        n += usize::from(w.get_block(dx, y, dz) == BEDROCK);
                    }
                }
            }
            n
        };
        let bedrock_before = bedrock(&w);
        let mut generations = 0usize;
        let mut reproductions = 0usize;
        let mut decays = 0usize;
        let mut thins = 0usize;
        let mut unaccounted = 0usize;
        let mut peak = 0usize;
        for _ in 0..M {
            w.step();
            for e in w.events.drain(..) {
                let at_plot = (-6..=6).contains(&e.x) && (-6..=6).contains(&e.z)
                    && (GROUND..=78).contains(&e.y);
                if !at_plot {
                    continue;
                }
                match e.cause {
                    cause::REPRODUCE => {
                        reproductions += 1;
                        if e.from != LEAVES as u8 || e.to != SEED as u8 {
                            unaccounted += 1;
                        }
                    }
                    cause::DECAY => {
                        decays += 1;
                        if e.to != ASH as u8 {
                            unaccounted += 1;
                        }
                    }
                    cause::THIN => {
                        thins += 1;
                        if e.to != ASH as u8 {
                            unaccounted += 1;
                        }
                    }
                    cause::GROW if e.from == TALLGRASS as u8 && e.to == LOG as u8 => {
                        generations += 1;
                    }
                    _ => {}
                }
            }
            if w.tick % 16 == 0 {
                let mut occupied = 0usize;
                for dz in -6..=6 {
                    for dx in -6..=6 {
                        for y in GROUND + 1..=78 {
                            occupied += usize::from(matches!(
                                w.get_block(dx, y, dz),
                                LOG | LEAVES | SEED | PLANT1 | PLANT2 | TALLGRASS | ASH
                            ));
                        }
                    }
                }
                peak = peak.max(occupied);
            }
        }
        assert!(generations >= 3, "generations={generations}, reproductions={reproductions}, decays={decays}, thins={thins}");
        assert!(reproductions >= 3, "the plot must disperse multiple descendant seeds");
        assert!(decays > 0, "the nutrient loop must include decomposition");
        assert_eq!(unaccounted, 0, "every V7 event must be a declared one-for-one conversion");
        assert!(peak <= 600, "plot occupancy grew without a bound: peak={peak}");
        assert_eq!(bedrock(&w), bedrock_before, "no bedrock was created in the sealed plot");
    }

    fn sediment_fixture(seed: u64) -> World {
        const Y: i32 = 80;
        let mut w = World::new(seed);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, Y / crate::world::CHUNK, cz);
            }
        }
        w.set_player(0, 0);
        // A solid plane makes the +x route the only possible erosion route.
        for x in -2..=4 {
            for z in -2..=2 {
                w.set_block(x, Y, z, STONE);
            }
        }
        w.set_block(0, Y, 0, WATER);
        w.set_block(1, Y, 0, SAND);
        w.set_block(2, Y, 0, AIR);
        w
    }

    fn sediment_block_count(w: &World, id: u16) -> usize {
        w.chunks
            .iter()
            .flatten()
            .map(|c| c.blocks.iter().filter(|&&block| block == id).count())
            .sum()
    }

    fn raw_cell_thermal(w: &World, x: i32, y: i32, z: i32) -> (i16, u64, u64, u64) {
        let c = w
            .chunk(
                x.div_euclid(crate::world::CHUNK),
                y.div_euclid(crate::world::CHUNK),
                z.div_euclid(crate::world::CHUNK),
            )
            .expect("resident test cell");
        let i = crate::world::lidx(
            x.rem_euclid(crate::world::CHUNK) as usize,
            y.rem_euclid(crate::world::CHUNK) as usize,
            z.rem_euclid(crate::world::CHUNK) as usize,
        );
        (c.temp[i], c.temp_residual[i].to_bits(), c.latent[i].to_bits(), c.fuel[i].to_bits())
    }

    #[test]
    fn v13_erosion_preserves_the_complete_raw_cell_payload() {
        const Y: i32 = 80;
        let mut w = sediment_fixture(13001);
        {
            let c = w.chunk_mut(0, Y / crate::world::CHUNK, 0).unwrap();
            let i = crate::world::lidx(1, Y as usize % crate::world::CHUNK as usize, 0);
            c.data[i] = 7;
            c.aux[i] = 0x1234;
            c.temp[i] = 333;
            // This is a valid store_heat representation: the public integer
            // stayed at 333 while the exact temperature accumulated to 333.6.
            c.temp_residual[i] = 0.6;
            c.latent[i] = 123.5;
            c.fuel[i] = 456.25;
            c.soil_fertility[i] = 91;
            c.soil_moisture[i] = 17;
            c.shaped[i / 64] |= 1 << (i % 64);
        }
        w.hot.insert((1, Y, 0));
        let source_raw = raw_cell_thermal(&w, 1, Y, 0);
        w.tick = 1;
        w.process_liquid(0, Y, 0, WATER);
        assert_eq!(w.get_block(1, Y, 0), AIR);
        assert_eq!(w.get_block(2, Y, 0), SAND);
        assert_eq!(w.get_data(2, Y, 0), 7);
        assert_eq!(w.get_aux(2, Y, 0), 0x1234);
        assert!(!w.shaped(1, Y, 0) && !w.shaped(2, Y, 0),
            "law-driven movement does not carry hand-shaped provenance");
        assert_eq!(w.get_soil(1, Y, 0), (0, 0));
        assert_eq!(w.get_soil(2, Y, 0), (0, 0), "soil remains a location property");
        assert_eq!(raw_cell_thermal(&w, 2, Y, 0), source_raw,
            "the raw temperature/residual pair and transient enthalpy must move together");
        assert!(!w.hot.contains(&(1, Y, 0)), "the eroded source is no longer hot");
        assert!(w.hot.contains(&(2, Y, 0)), "the deposited cell retains its heat index");
    }

    #[test]
    fn v13_move_rollback_restores_cells_events_and_wake_bookkeeping() {
        const Y: i32 = 80;
        let mut w = sediment_fixture(13005);
        let source_at = (1, Y, 0);
        let destination_at = (2, Y, 0);
        {
            let c = w.chunk_mut(0, Y / crate::world::CHUNK, 0).unwrap();
            let source = crate::world::lidx(1, Y as usize % crate::world::CHUNK as usize, 0);
            let destination = crate::world::lidx(2, Y as usize % crate::world::CHUNK as usize, 0);
            c.data[source] = 7;
            c.aux[source] = 0x1234;
            c.temp[source] = 333;
            c.temp_residual[source] = 0.6;
            c.latent[source] = 123.5;
            c.fuel[source] = 456.25;
            c.soil_fertility[source] = 91;
            c.soil_moisture[source] = 17;
            c.shaped[source / 64] |= 1 << (source % 64);
            c.data[destination] = 9;
            c.aux[destination] = 0x4321;
            c.temp[destination] = 301;
            c.temp_residual[destination] = -0.25;
            c.latent[destination] = 88.5;
            c.fuel[destination] = 99.75;
            c.shaped[destination / 64] |= 1 << (destination % 64);
        }
        w.hot.insert(source_at);
        w.hot.insert(destination_at);
        let source = w.cell_state(source_at).unwrap();
        let destination = w.cell_state(destination_at).unwrap();
        let state_before = w.state_hash();
        let rollback = w.cell_move_rollback(source_at, destination_at, source, destination);
        let queued_before = w.queued.clone();
        let hot_before = w.hot.clone();
        let events_before = w.events.len();
        let shade_before = w.shade.clone();
        let dirty_before = w.dirty.clone();
        let stale_before = w.stale.clone();
        let relit_before = w.relit.clone();
        let modified_before = w.modified.clone();

        // Simulate the two writes and their derived side effects. The rollback
        // helper is tested directly because validated resident writes cannot
        // be forced to fail without a production-only fault-injection hook.
        w.transform(destination_at.0, destination_at.1, destination_at.2, SAND, cause::DEPOSIT);
        w.transform(source_at.0, source_at.1, source_at.2, AIR, cause::ERODE);
        w.set_data(destination_at.0, destination_at.1, destination_at.2, 99);
        w.hot.remove(&source_at);
        w.hot.remove(&destination_at);
        assert!(w.rollback_cell_move(rollback));
        assert_eq!(w.cell_state(source_at), Some(source));
        assert_eq!(w.cell_state(destination_at), Some(destination));
        assert_eq!(w.state_hash(), state_before);
        assert_eq!(w.queued, queued_before);
        assert_eq!(w.hot, hot_before);
        assert_eq!(w.events.len(), events_before);
        assert_eq!(w.shade, shade_before);
        assert_eq!(w.dirty, dirty_before);
        assert_eq!(w.stale, stale_before);
        assert_eq!(w.relit, relit_before);
        assert_eq!(w.modified, modified_before);
    }

    #[test]
    fn declared_solids_keep_zero_gravity_and_sediment_defaults() {
        const Y: i32 = 80;
        let mut w = sediment_fixture(13004);
        let id = w.declare_matter("name = declared-slab\nkind = solid\n").unwrap();
        assert!(!w.mat(id).gravity);
        assert!(!w.granular_row(id));
        w.set_block(1, Y, 0, id);
        w.set_block(1, Y - 1, 0, AIR);
        w.set_block(2, Y, 0, AIR);
        w.set_data(0, Y, 0, 0);
        w.tick = 1;
        assert!(!w.try_erode_sediment(0, Y, 0, WATER));
        w.process_cell(1, Y, 0);
        assert_eq!(w.get_block(1, Y, 0), id, "a declared solid must not inherit gravity");
        assert_eq!(w.get_block(1, Y - 1, 0), AIR);
    }

    #[test]
    fn v13_strong_flow_moves_one_granular_cell_and_preserves_save_state() {
        const Y: i32 = 80;
        let mut w = sediment_fixture(13001);
        w.set_data(1, Y, 0, 7);
        w.set_temp(1, Y, 0, 333);
        let sand_before = sediment_block_count(&w, SAND);
        w.tick = 1;
        w.process_liquid(0, Y, 0, WATER);
        assert_eq!(w.get_block(0, Y, 0), WATER);
        assert_eq!(w.get_block(1, Y, 0), AIR, "the bank was carved");
        assert_eq!(w.get_block(2, Y, 0), SAND, "the cell was transported");
        assert_eq!(w.get_data(2, Y, 0), 7, "cell data travels with the block");
        assert_eq!(w.get_temp(2, Y, 0), 333, "thermal state travels too");
        assert_eq!(sediment_block_count(&w, SAND), sand_before);
        assert!(w.events.iter().any(|e| e.cause == cause::ERODE));
        assert!(w.events.iter().any(|e| e.cause == cause::DEPOSIT));

        let bytes = w.save();
        assert!(!bytes.is_empty());
        let mut loaded = World::new(13001);
        assert!(loaded.load(&bytes), "the transported whole-cell state must load");
        loaded.ensure_chunk(0, Y / crate::world::CHUNK, 0);
        assert_eq!(loaded.get_block(1, Y, 0), AIR);
        assert_eq!(loaded.get_block(2, Y, 0), SAND);
    }

    #[test]
    fn v13_weak_flow_and_bedrock_do_not_erode_and_transport_is_bounded() {
        const Y: i32 = 80;
        let mut w = sediment_fixture(13002);
        let sand_before = sediment_block_count(&w, SAND);
        let water_before = sediment_block_count(&w, WATER);
        w.set_data(0, Y, 0, crate::world::SEDIMENT_SHEAR_THRESHOLD);
        assert!(!w.try_erode_sediment(0, Y, 0, WATER));
        assert_eq!(w.get_block(1, Y, 0), SAND);
        assert_eq!(w.get_block(2, Y, 0), AIR);

        w.set_data(0, Y, 0, 0);
        w.set_block(1, Y, 0, BEDROCK);
        assert!(!w.try_erode_sediment(0, Y, 0, WATER));
        assert_eq!(w.get_block(1, Y, 0), BEDROCK);
        assert_eq!(w.get_block(2, Y, 0), AIR);

        // Open a longer downstream route. Repeating the same whole-cell law
        // transports the same sand cell, then stops at the solid wall.
        w.set_block(1, Y, 0, SAND);
        w.set_block(3, Y, 0, AIR);
        w.set_block(4, Y, 0, AIR);
        w.set_block(5, Y, 0, STONE);
        for (water_x, sand_x) in [(0, 2), (1, 3), (2, 4)] {
            assert!(w.try_erode_sediment(water_x, Y, 0, WATER));
            assert_eq!(w.get_block(sand_x, Y, 0), SAND);
            w.set_block(water_x + 1, Y, 0, WATER);
            w.set_block(water_x, Y, 0, AIR);
            w.set_data(water_x + 1, Y, 0, 1);
        }
        assert!(!w.try_erode_sediment(3, Y, 0, WATER));
        assert_eq!(w.get_block(4, Y, 0), SAND, "the fan remains deposited");
        assert_eq!(w.get_block(3, Y, 0), WATER);
        assert_eq!(sediment_block_count(&w, SAND), sand_before);
        assert_eq!(sediment_block_count(&w, WATER), water_before);
    }

    #[test]
    fn v13_entrained_cell_settles_into_a_deposit_without_creating_matter() {
        const Y: i32 = 80;
        let mut w = sediment_fixture(13003);
        let sand_before = sediment_block_count(&w, SAND);
        let water_before = sediment_block_count(&w, WATER);
        let bedrock_before = sediment_block_count(&w, BEDROCK);
        w.set_block(2, Y - 1, 0, AIR);
        w.set_block(2, Y - 2, 0, STONE);
        w.tick = 1;
        assert!(w.try_erode_sediment(0, Y, 0, WATER));
        assert_eq!(w.get_block(2, Y, 0), SAND);

        // The entrained cell is now an ordinary falling block. One hop into
        // the open channel and one supported landing make the deposit explicit.
        w.process_cell(2, Y, 0);
        assert_eq!(w.get_block(2, Y, 0), AIR);
        assert_eq!(w.get_block(2, Y - 1, 0), SAND);
        w.process_cell(2, Y - 1, 0);
        assert_eq!(w.get_block(2, Y - 1, 0), SAND);
        assert_eq!(w.get_block(2, Y - 2, 0), STONE);
        assert_eq!(sediment_block_count(&w, SAND), sand_before);
        assert_eq!(sediment_block_count(&w, WATER), water_before);
        assert_eq!(sediment_block_count(&w, BEDROCK), bedrock_before);
    }

}

#[cfg(test)]
mod vapour_tests {
    use super::*;
    use crate::world::{DAY_LENGTH_TICKS, VAPOUR_CELL, WCY, CHUNK};

    const SKY: i32 = 80;

    /// The V12 closed water account: ordinary liquid voxels, coarse vapour,
    /// and whole packets in cloud/rain cells. Soil moisture and ordinary steam
    /// are deliberately not silently assigned a water mass.
    fn water_account(w: &World) -> u64 {
        let packet = w.evaporation_properties(WATER).unwrap().0;
        let liquid = w.chunks.iter().flatten().fold(0u64, |total, c| {
            total + c.blocks.iter().filter(|&&id| id == WATER).count() as u64
        });
        liquid * packet + w.vapour_total_g() + w.weather_total_packets() * packet
    }

    /// A sealed, sky-open pool isolates V11 from the ordinary flow and phase
    /// laws. Resident natural water is cleared only in this test fixture.
    fn pool_world() -> World {
        let mut w = World::new(1107);
        w.set_player(0, 0);
        for cz in -1..=1 {
            for cx in -1..=1 {
                for cy in 0..WCY {
                    w.ensure_chunk(cx, cy, cz);
                }
            }
        }
        for chunk in w.chunks.iter_mut().flatten() {
            for id in &mut chunk.blocks {
                if *id == WATER {
                    *id = AIR;
                }
            }
        }
        for dz in -1..=2 {
            for dx in -1..=2 {
                for y in 79..=90 {
                    w.set_block(dx, y, dz, AIR);
                }
            }
        }
        for dz in -1..=2 {
            for dx in -1..=2 {
                w.set_block(dx, 79, dz, STONE);
                if dx == -1 || dx == 2 || dz == -1 || dz == 2 {
                    for y in 80..=83 {
                        w.set_block(dx, y, dz, STONE);
                    }
                }
            }
        }
        for dz in 0..=1 {
            for dx in 0..=1 {
                for y in 80..=83 {
                    w.set_block(dx, y, dz, WATER);
                    w.set_temp(dx, y, dz, 350);
                }
            }
        }
        w
    }

    #[test]
    fn warm_pool_transfers_mass_and_wind_carries_it_downwind_and_up() {
        let mut w = pool_world();
        let (mass_g, _) = w.evaporation_properties(WATER).unwrap();
        let initial_water = (0..=1)
            .flat_map(|dx| (0..=1).flat_map(move |dz| (80..=83).map(move |y| (dx, y, dz))))
            .filter(|&(x, y, z)| w.get_block(x, y, z) == WATER)
            .count();
        assert_eq!(initial_water, 16);
        let open_before = w.ledger.open_terms;
        for _ in 0..256 {
            w.step();
        }
        assert_eq!(w.vapour_total_g(), mass_g * 4, "the first exposed layer transfers exactly its mass");
        assert!(w.vapour_at(VAPOUR_CELL, 80 + VAPOUR_CELL, 0) > 0,
            "wind and buoyancy must produce a downwind, higher vapour cell");
        assert!(w.ledger.open_terms > open_before, "evaporation must book an OPEN term");
        let remaining = (0..=1)
            .flat_map(|dx| (0..=1).flat_map(move |dz| (80..=83).map(move |y| (dx, y, dz))))
            .filter(|&(x, y, z)| w.get_block(x, y, z) == WATER)
            .count();
        assert_eq!(remaining, 12, "one of four pool layers evaporated");
        assert_eq!(w.vapour_total_g(), (initial_water - remaining) as u64 * mass_g);
    }

    #[test]
    fn cold_covered_water_and_over_bound_vapour_are_refused() {
        let mut w = World::new(1108);
        w.ensure_chunk(0, SKY / CHUNK, 0);
        let at = (0, SKY, 0);
        w.set_block(0, SKY - 1, 0, STONE);
        w.set_block(0, SKY + 1, 0, STONE);
        w.set_block(at.0, at.1, at.2, WATER);
        let cells = vec![at];
        w.tick = crate::world::EVAPORATION_PERIOD_TICKS;

        w.set_temp(at.0, at.1, at.2, AMBIENT_K);
        w.step_vapour(&cells);
        assert_eq!(w.get_block(at.0, at.1, at.2), WATER, "cold water stays liquid");
        assert!(w.vapour.is_empty());

        w.set_temp(at.0, at.1, at.2, 350);
        w.step_vapour(&cells);
        assert_eq!(w.get_block(at.0, at.1, at.2), WATER, "a covered face stays liquid");
        assert!(w.vapour.is_empty());

        w.set_block(0, SKY + 1, 0, AIR);
        w.step_vapour(&cells);
        assert_eq!(w.get_block(at.0, at.1, at.2), AIR, "the same warm face evaporates when opened");
        assert_eq!(w.vapour_total_g(), w.evaporation_properties(WATER).unwrap().0);

        let mut bounded = World::new(1109);
        assert!(!bounded.vapour_add((1, SKY, 0), 1), "unaligned keys are refused");
        assert!(!bounded.vapour_add((0, SKY, 0), 0), "empty packets are refused");
        assert!(bounded.vapour_add((0, SKY, 0), crate::world::MAX_VAPOUR_TOTAL_G));
        assert!(!bounded.vapour_add((8, SKY, 0), 1), "the total mass cap is fail-closed");
        assert_eq!(bounded.vapour_total_g(), crate::world::MAX_VAPOUR_TOTAL_G);
    }

    #[test]
    fn non_packet_vapour_condenses_only_whole_packets_and_keeps_remainder() {
        let mut w = World::new(1114);
        w.ensure_chunk(0, SKY / CHUNK, 0);
        let packet = w.evaporation_properties(WATER).unwrap().0;
        let key = (0, SKY, 0);
        w.set_block(0, SKY, 0, AIR);
        assert!(w.set_aux(0, SKY, 0, 0));
        w.set_temp(0, SKY, 0, AMBIENT_K);
        assert!(w.vapour_add(key, packet + 1));
        let before = w.water_account_g();
        w.condense_vapour();
        assert_eq!(w.weather_at(0, SKY, 0), crate::world::WEATHER_CLOUD);
        assert_eq!(w.weather_total_packets(), 1);
        assert_eq!(w.vapour_total_g(), 1, "the non-packet remainder stays in the field");
        assert_eq!(w.water_account_g(), before, "the whole packet plus remainder is conserved");
    }

    #[test]
    fn a_committed_day_loses_pool_mass_without_creating_matter() {
        let mut w = pool_world();
        let (mass_g, _) = w.evaporation_properties(WATER).unwrap();
        let count_pool = |w: &World| {
            (0..=1)
                .flat_map(|dx| (0..=1).flat_map(move |dz| (80..=83).map(move |y| (dx, y, dz))))
                .filter(|&(x, y, z)| w.get_block(x, y, z) == WATER)
                .count()
        };
        let initial = count_pool(&w);
        let initial_account = water_account(&w);
        // The fixture starts warm; no per-tick temperature writes are used.
        for _ in 0..DAY_LENGTH_TICKS {
            w.step();
        }
        let remaining = count_pool(&w);
        assert!(remaining < initial, "a pool must lose mass over one committed day");
        assert_eq!(water_account(&w), initial_account,
            "liquid, vapour, cloud and rain packets conserve the declared water account");
        assert!(w.vapour.iter().any(|((x, y, _), _)| *x > 0 && *y >= 80)
            || w.weather_total_packets() > 0,
            "the day's water includes downwind, rising transport or a cloud packet");
        // Keep the packet value live in this regression test: the old
        // vapour-only equality is intentionally replaced by the closed account.
        assert!(mass_g > 0);
    }

    #[test]
    fn sunny_basin_to_cool_ridge_is_a_closed_water_cycle() {
        let mut w = World::new(1112);
        w.set_player(0, 0);
        w.ensure_chunk(0, SKY / CHUNK, 0);
        for chunk in w.chunks.iter_mut().flatten() {
            for id in &mut chunk.blocks {
                if *id == WATER {
                    *id = AIR;
                }
            }
        }
        let basin = (0, SKY, 0);
        w.set_block(0, SKY - 1, 0, STONE);
        w.set_block(basin.0, basin.1, basin.2, WATER);
        w.set_temp(basin.0, basin.1, basin.2, 350);
        w.tick = crate::world::EVAPORATION_PERIOD_TICKS;
        w.step_vapour(&[basin]);
        let packet = w.evaporation_properties(WATER).unwrap().0;
        assert_eq!(w.get_block(basin.0, basin.1, basin.2), AIR);
        assert_eq!(w.vapour_total_g(), packet);
        assert_eq!(water_account(&w), packet);

        // The sunny basin remains above the steam saturation threshold. Even
        // after evaporation resets the source cell, every air cell in its
        // coarse key is warm, so no cloud may be created here.
        for dy in 0..crate::world::VAPOUR_CELL {
            for dz in 0..crate::world::VAPOUR_CELL {
                for dx in 0..crate::world::VAPOUR_CELL {
                    let at = (dx, SKY + dy, dz);
                    if w.resident(at.0, at.1, at.2) {
                        w.set_temp(at.0, at.1, at.2, 400);
                    }
                }
            }
        }
        w.tick = crate::world::CONDENSATION_PERIOD_TICKS * 2;
        w.condense_vapour();
        assert_eq!(w.weather_total_packets(), 0, "warm basin does not condense");
        assert_eq!(w.vapour_total_g(), packet);

        // Use the existing deterministic rise and +x wind laws to reach the
        // cool ridge's coarse key, then make its origin the only candidate.
        w.advect_vapour(crate::world::VAPOUR_RISE);
        w.advect_vapour(crate::world::VAPOUR_WIND);
        assert_eq!(w.vapour_at(8, 88, 0), packet);
        for y in SKY..=88 {
            w.set_block(8, y, 0, AIR);
        }
        w.set_block(8, SKY - 1, 0, GRASS);
        let initial_moisture = w.get_soil(8, SKY - 1, 0).1;
        for dy in 0..crate::world::VAPOUR_CELL {
            for dz in 0..crate::world::VAPOUR_CELL {
                for dx in 0..crate::world::VAPOUR_CELL {
                    let at = (8 + dx, 88 + dy, dz);
                    if w.resident(at.0, at.1, at.2) {
                        w.set_temp(at.0, at.1, at.2, AMBIENT_K);
                    }
                }
            }
        }
        w.set_block(8, 88, 0, AIR);
        w.set_temp(8, 88, 0, AMBIENT_K);
        w.condense_vapour();
        assert_eq!(w.weather_at(8, 88, 0), crate::world::WEATHER_CLOUD);
        assert_eq!(w.get_temp(8, 88, 0), w.mat(crate::blocks::STEAM).freeze,
            "a new cloud starts at saturation, not steam's spawn temperature");
        assert_eq!(w.vapour_total_g(), 0);
        assert_eq!(water_account(&w), packet);

        let mut saw_cloud = false;
        let mut saw_rain = false;
        for _ in 0..48 {
            w.step();
            saw_cloud |= w.weather_at(8, 88, 0) == crate::world::WEATHER_CLOUD;
            saw_rain |= (SKY..=88).any(|y| w.weather_at(8, y, 0) == crate::world::WEATHER_RAIN);
            if w.get_soil(8, SKY - 1, 0).1 > initial_moisture {
                break;
            }
        }
        assert!(saw_cloud, "the condensed packet was visible as a cloud");
        assert!(saw_rain, "the loaded cloud became falling rain");
        assert!(w.get_soil(8, SKY - 1, 0).1 > initial_moisture,
            "rain wets the ridge soil");
        assert_eq!(water_account(&w), packet,
            "evaporation, cloud, rain and liquid impact conserve one packet");
    }

    #[test]
    fn rain_quenches_fire_without_losing_its_packet() {
        let mut w = World::new(1113);
        w.ensure_chunk(0, SKY / CHUNK, 0);
        for chunk in w.chunks.iter_mut().flatten() {
            for id in &mut chunk.blocks {
                if *id == WATER {
                    *id = AIR;
                }
            }
        }
        let at = (0, SKY, 0);
        w.set_block(at.0, at.1, at.2, STEAM);
        assert!(w.set_aux(at.0, at.1, at.2, crate::world::RAIN_AUX));
        w.set_data(at.0, at.1, at.2, 0);
        w.set_block(0, SKY - 1, 0, FIRE);
        let before = water_account(&w);
        assert_eq!(before, w.evaporation_properties(WATER).unwrap().0);
        w.tick = 1;
        w.step();
        assert_eq!(w.get_block(0, SKY - 1, 0), AIR, "rain extinguishes the flame");
        assert_eq!(w.get_block(at.0, at.1, at.2), WATER,
            "the quenched rain packet remains as liquid water");
        assert_eq!(w.weather_total_packets(), 0);
        assert_eq!(water_account(&w), before);

        // Quenching above soil has the same wetting boundary as an ordinary
        // rain impact; it does not skip the soil index when flame is adjacent.
        let mut soil_world = World::new(1115);
        soil_world.ensure_chunk(0, SKY / CHUNK, 0);
        for chunk in soil_world.chunks.iter_mut().flatten() {
            for id in &mut chunk.blocks {
                if *id == WATER {
                    *id = AIR;
                }
            }
        }
        soil_world.set_block(0, SKY, 0, STEAM);
        assert!(soil_world.set_aux(0, SKY, 0, crate::world::RAIN_AUX));
        soil_world.set_block(0, SKY - 1, 0, GRASS);
        soil_world.set_block(1, SKY, 0, FIRE);
        let initial_moisture = soil_world.get_soil(0, SKY - 1, 0).1;
        let before = water_account(&soil_world);
        soil_world.tick = 1;
        soil_world.step();
        assert_eq!(soil_world.get_block(1, SKY, 0), AIR);
        assert_eq!(soil_world.get_block(0, SKY, 0), WATER);
        assert_eq!(soil_world.get_soil(0, SKY - 1, 0).1,
            initial_moisture.saturating_add(crate::world::RAIN_SOIL_MOISTURE));
        assert_eq!(water_account(&soil_world), before);
    }
}
