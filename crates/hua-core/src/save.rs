// Save = seed + tick + player + the deltas of modified chunks. The world is
// regenerated from the seed; only what the player changed is stored.

use crate::world::{Chunk, World, CHUNK_VOL};

// HUA3: the landforms changed, so deltas saved against older worldgen are void.
const MAGIC: &[u8; 4] = b"HUA3";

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
        out.extend_from_slice(&(modified.len() as u32).to_le_bytes());
        for (cx, cy, cz) in modified {
            out.extend_from_slice(&cx.to_le_bytes());
            out.extend_from_slice(&cy.to_le_bytes());
            out.extend_from_slice(&cz.to_le_bytes());
            let c = self.chunk(cx, cy, cz).unwrap();
            // The top bit of a saved cell marks matter shaped by hand.
            for i in 0..CHUNK_VOL {
                let hand = (c.shaped[i / 64] >> (i % 64) & 1) as u16;
                out.extend_from_slice(&(c.blocks[i] | hand << 15).to_le_bytes());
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

    /// Load a save. Returns true on success.
    pub fn load(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() < 40 || &bytes[0..4] != MAGIC {
            return false;
        }
        let seed = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as u64;
        let tick = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        let px = i32::from_le_bytes(bytes[16..20].try_into().unwrap());
        let pz = i32::from_le_bytes(bytes[20..24].try_into().unwrap());
        let sx = i32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let sy = i32::from_le_bytes(bytes[28..32].try_into().unwrap());
        let sz = i32::from_le_bytes(bytes[32..36].try_into().unwrap());
        let count = u32::from_le_bytes(bytes[36..40].try_into().unwrap()) as usize;

        self.seed = seed;
        self.tick = tick;
        self.px = px;
        self.pz = pz;
        self.spawn = (sx, sy, sz);
        for s in 0..self.chunks.len() {
            self.chunks[s] = None;
            self.modified[s] = false;
            self.dirty[s] = false;
        }
        self.queued.clear();
        self.hot.clear();
        self.shape_land();

        let mut off = 40;
        for _ in 0..count {
            if off + 12 > bytes.len() {
                return false;
            }
            let cx = i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
            let cy = i32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap());
            let cz = i32::from_le_bytes(bytes[off + 8..off + 12].try_into().unwrap());
            off += 12;
            let mut c = Chunk::new();
            if off + CHUNK_VOL * 2 > bytes.len() {
                return false;
            }
            for i in 0..CHUNK_VOL {
                let cell = u16::from_le_bytes([bytes[off + i * 2], bytes[off + i * 2 + 1]]);
                c.blocks[i] = cell & 0x7fff;
                c.shaped[i / 64] |= ((cell >> 15) as u64) << (i % 64);
                c.temp[i] = crate::world::block_default_temp(c.blocks[i]);
            }
            off += CHUNK_VOL * 2;
            self.ensure_chunk(cx, cy, cz);
            let slot = slot_index(cx, cy, cz);
            if let Some(s) = slot {
                self.chunks[s] = Some(c);
                self.modified[s] = true;
            }
        }
        self.compute_light_all();
        for cz in -(crate::world::WCZ / 2)..crate::world::WCZ / 2 {
            for cx in -(crate::world::WCX / 2)..crate::world::WCX / 2 {
                if (0..crate::world::WCY).any(|cy| slot_index(cx, cy, cz).is_some_and(|s| self.modified[s])) {
                    self.shade_column(cx, cz);
                }
            }
        }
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
