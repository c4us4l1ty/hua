// Save = seed + tick + player + the deltas of modified chunks. The world is
// regenerated from the seed; only what the player changed is stored.

use crate::blocks::BLOCK_COUNT;
use crate::world::{lidx, Chunk, World, CHUNK, CHUNK_VOL, WCX, WCZ, WORLD_H};
use std::collections::BTreeMap;

// HUA3: the landforms changed, so deltas saved against older worldgen are void.
const MAGIC: &[u8; 4] = b"HUA3";
const HEADER: usize = 40;
/// A chunk's coordinates, then its cells.
const RECORD: usize = 12 + CHUNK_VOL * 2;

// A saved cell: id in the low byte, then five bits of age or pressure, whether
// the laws were still at work on it, one spare, and whether hands shaped it.
const AGE: u16 = 0x1f00;
const AWAKE: u16 = 0x2000;
const HAND: u16 = 0x8000;

impl World {
    pub fn save(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + 8192 * 16);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(self.seed as u32).to_le_bytes());
        out.extend_from_slice(&self.tick.to_le_bytes());
        out.extend_from_slice(&self.px.to_le_bytes());
        out.extend_from_slice(&self.pz.to_le_bytes());
        out.extend_from_slice(&self.spawn.0.to_le_bytes());
        out.extend_from_slice(&self.spawn.1.to_le_bytes());
        out.extend_from_slice(&self.spawn.2.to_le_bytes());

        let mut modified: Vec<(i32, i32, i32)> = Vec::new();
        for (s, m) in self.modified.iter().enumerate() {
            if *m && self.chunks[s].is_some() {
                modified.push(self.slot_coords(s));
            }
        }
        // What is falling, flowing or burning must still be doing so on return.
        let mut awake: BTreeMap<usize, [u64; CHUNK_VOL / 64]> = BTreeMap::new();
        for &(x, y, z) in self.queued.iter().chain(self.hot.iter()) {
            if let Some(s) = slot_index(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)) {
                let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
                awake.entry(s).or_insert([0; CHUNK_VOL / 64])[i / 64] |= 1 << (i % 64);
            }
        }

        out.extend_from_slice(&(modified.len() as u32).to_le_bytes());
        for (cx, cy, cz) in modified {
            out.extend_from_slice(&cx.to_le_bytes());
            out.extend_from_slice(&cy.to_le_bytes());
            out.extend_from_slice(&cz.to_le_bytes());
            let c = self.chunk(cx, cy, cz).unwrap();
            let woke = slot_index(cx, cy, cz).and_then(|s| awake.get(&s));
            for i in 0..CHUNK_VOL {
                let bit = |set: &[u64]| set[i / 64] >> (i % 64) & 1 == 1;
                let mut cell = c.blocks[i] | ((c.data[i] as u16) << 8 & AGE);
                if woke.is_some_and(|w| bit(w)) {
                    cell |= AWAKE;
                }
                if bit(&c.shaped) {
                    cell |= HAND;
                }
                out.extend_from_slice(&cell.to_le_bytes());
            }
        }
        out
    }

    fn slot_coords(&self, slot: usize) -> (i32, i32, i32) {
        let wcy = crate::world::WCY as usize;
        let wcx = crate::world::WCX as usize;
        let ly = slot % wcy;
        let r = slot / wcy;
        let lx = r % wcx;
        let lz = r / wcx;
        (
            lx as i32 - (wcx as i32) / 2,
            ly as i32,
            lz as i32 - (crate::world::WCZ as i32) / 2,
        )
    }

    /// Load a save. Returns true on success; a save that does not read whole
    /// leaves the world as it was.
    pub fn load(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() < HEADER || &bytes[0..4] != MAGIC {
            return false;
        }
        let word = |b: &[u8], at: usize| i32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let count = word(bytes, 36) as u32 as usize;
        if (bytes.len() - HEADER) / RECORD < count {
            return false;
        }
        let records = bytes[HEADER..HEADER + count * RECORD].chunks_exact(RECORD);
        // Every cell must be of a kind this world knows.
        if !records.clone().all(|r| r[12..].chunks_exact(2).all(|cell| (cell[0] as usize) < BLOCK_COUNT)) {
            return false;
        }
        // The player and spawn must lie inside the world: respawning at a torn
        // header's y of two billion leaves the player fall-less in the sky.
        let (px, pz) = (word(bytes, 16), word(bytes, 20));
        let spawn = (word(bytes, 24), word(bytes, 28), word(bytes, 32));
        let (bx, bz) = (WCX * CHUNK / 2, WCZ * CHUNK / 2);
        let inside = |x: i32, z: i32, xlim: i32, zlim: i32| x >= -xlim && x < xlim && z >= -zlim && z < zlim;
        if !inside(px, pz, bx, bz) || !inside(spawn.0, spawn.2, bx, bz) || !(0..WORLD_H).contains(&spawn.1) {
            return false;
        }

        self.seed = word(bytes, 4) as u32 as u64;
        self.tick = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        self.px = px;
        self.pz = pz;
        self.spawn = spawn;
        for s in 0..self.chunks.len() {
            self.chunks[s] = None;
            self.modified[s] = false;
            self.dirty[s] = false;
            self.stale[s] = false;
            self.relit[s] = false;
        }
        self.queued.clear();
        self.hot.clear();
        self.shape_land();

        for record in records {
            let (cx, cy, cz) = (word(record, 0), word(record, 4), word(record, 8));
            // Records from elsewhere in a torn save are skipped whole, awake
            // cells and all, rather than queued at their bogus coordinates.
            let Some(s) = slot_index(cx, cy, cz) else { continue };
            let mut c = Chunk::new();
            for (i, cell) in record[12..].chunks_exact(2).enumerate() {
                let cell = u16::from_le_bytes([cell[0], cell[1]]);
                c.blocks[i] = cell & 0xff;
                c.data[i] = ((cell & AGE) >> 8) as u8;
                c.shaped[i / 64] |= ((cell & HAND != 0) as u64) << (i % 64);
                c.temp[i] = crate::world::block_default_temp(c.blocks[i]);
                if cell & AWAKE != 0 {
                    let (lx, ly, lz) = (i as i32 % CHUNK, i as i32 / (CHUNK * CHUNK), i as i32 / CHUNK % CHUNK);
                    self.enqueue(cx * CHUNK + lx, cy * CHUNK + ly, cz * CHUNK + lz);
                }
            }
            self.ensure_chunk(cx, cy, cz);
            c.find_emitters();
            self.chunks[s] = Some(c);
            self.modified[s] = true;
        }
        for cz in -(crate::world::WCZ / 2)..crate::world::WCZ / 2 {
            for cx in -(crate::world::WCX / 2)..crate::world::WCX / 2 {
                if (0..crate::world::WCY).any(|cy| slot_index(cx, cy, cz).is_some_and(|s| self.modified[s])) {
                    self.shade_column(cx, cz);
                }
            }
        }
        self.compute_light_all();
        true
    }
}

#[inline]
fn slot_index(cx: i32, cy: i32, cz: i32) -> Option<usize> {
    let wcx = crate::world::WCX;
    let wcz = crate::world::WCZ;
    let wcy = crate::world::WCY;
    if cx < -(wcx / 2) || cx >= wcx / 2 || cz < -(wcz / 2) || cz >= wcz / 2 || cy < 0 || cy >= wcy {
        return None;
    }
    let lx = (cx + wcx / 2) as usize;
    let lz = (cz + wcz / 2) as usize;
    let ly = cy as usize;
    Some((lz * wcx as usize + lx) * wcy as usize + ly)
}
