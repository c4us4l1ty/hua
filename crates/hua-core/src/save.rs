// Save = seed + tick + player + the deltas of modified chunks. The world is
// regenerated from the seed; only what the player changed is stored.
//
// Two record shapes share one header. The dense record (12-byte coords, then
// all 4096 cells) is what HUA3 wrote and is read here unchanged. The sparse
// record stores only the cells that differ from the land the seed generates —
// a hand-built tunnel is a handful of cells, not a full chunk — with a dense
// fallback when a quarter of the chunk moved. Sparse records carry a magic
// in place of cx, so the two shapes can never be mistaken for one another.

use crate::blocks::BLOCK_COUNT;
use crate::world::{lidx, Chunk, Pristine, Tree, World, CHUNK, CHUNK_VOL, WCX, WCZ, WORLD_H};
use std::collections::BTreeMap;

// HUA3: the landforms changed, so deltas saved against older worldgen are void.
const MAGIC: &[u8; 4] = b"HUA3";
const HEADER: usize = 40;
/// A dense record: coordinates, then every cell.
const RECORD: usize = 12 + CHUNK_VOL * 2;
/// Sparse records begin with this in place of cx. cx is an i32, so the word is
/// far outside the world and reads as a tag, never as a coordinate.
const SPARSE: i32 = 0x5341_5250; // "SARP"
/// Above this many changed cells a chunk writes dense; below it, sparse.
const SPARSE_MAX: usize = 1024;

// A saved cell: id in the low byte, then five bits of age or pressure, whether
// the laws were still at work on it, one spare, and whether hands shaped it.
const AGE: u16 = 0x1f00;
const AWAKE: u16 = 0x2000;
const HAND: u16 = 0x8000;

impl World {
    pub fn save(&mut self) -> Vec<u8> {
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

        // Records are counted as written: a chunk that diffs empty against
        // the land is not written at all.
        let records_at = out.len();
        let mut gen_ctx: ((i32, i32), [[i32; 18]; 18], Vec<(i32, i32, Tree)>) =
            ((i32::MIN, i32::MIN), [[0; 18]; 18], Vec::new());
        out.extend_from_slice(&[0u8; 4]);
        let mut written = 0u32;
        for (cx, cy, cz) in modified {
            let woke = slot_index(cx, cy, cz).and_then(|s| awake.get(&s));
            let cell_at = |i: usize, c: &Chunk| {
                let mut cell = c.blocks[i] | ((c.data[i] as u16) << 8 & AGE);
                if woke.is_some_and(|w| w[i / 64] >> (i % 64) & 1 == 1) {
                    cell |= AWAKE;
                }
                if c.shaped[i / 64] >> (i % 64) & 1 == 1 {
                    cell |= HAND;
                }
                cell
            };
            // The chunk as the seed grows it, kept from the first save that
            // needed it: regenerating the land to diff every save made even a
            // quiet autosave cost a fifth of a second. Modified chunks arrive
            // grouped by column (slot order), so one context serves a column.
            let s = slot_index(cx, cy, cz).unwrap();
            if self.pristine[s].is_none() {
                if gen_ctx.0 != (cx, cz) {
                    let (heights, roots) = self.column_context(cx, cz);
                    gen_ctx = ((cx, cz), heights, roots);
                }
                let gen = self.generate_chunk(cx, cy, cz, &gen_ctx.1, &gen_ctx.2);
                let mut blocks = Box::new([0u16; CHUNK_VOL]);
                blocks.copy_from_slice(&gen.blocks);
                let mut data = Box::new([0u8; CHUNK_VOL]);
                data.copy_from_slice(&gen.data);
                self.pristine[s] = Some(Box::new(Pristine { blocks, data }));
            }
            let c = self.chunk(cx, cy, cz).unwrap();
            let pristine = self.pristine[s].as_ref().unwrap();
            let mut diffs: Vec<(u16, u16)> = Vec::new();
            for i in 0..CHUNK_VOL {
                let cell = cell_at(i, c);
                let pure = pristine.blocks[i] | ((pristine.data[i] as u16) << 8 & AGE);
                if cell != pure {
                    diffs.push((i as u16, cell));
                }
            }
            if diffs.is_empty() {
                // Changed and changed back: the land itself is the save.
                continue;
            }
            if diffs.len() <= SPARSE_MAX {
                written += 1;
                out.extend_from_slice(&SPARSE.to_le_bytes());
                out.extend_from_slice(&cx.to_le_bytes());
                out.extend_from_slice(&cy.to_le_bytes());
                out.extend_from_slice(&cz.to_le_bytes());
                out.extend_from_slice(&(diffs.len() as u16).to_le_bytes());
                for (i, cell) in diffs {
                    out.extend_from_slice(&i.to_le_bytes());
                    out.extend_from_slice(&cell.to_le_bytes());
                }
            } else {
                written += 1;
                out.extend_from_slice(&cx.to_le_bytes());
                out.extend_from_slice(&cy.to_le_bytes());
                out.extend_from_slice(&cz.to_le_bytes());
                for i in 0..CHUNK_VOL {
                    out.extend_from_slice(&cell_at(i, c).to_le_bytes());
                }
            }
        }
        out[records_at..records_at + 4].copy_from_slice(&written.to_le_bytes());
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
        // Parse and validate every record before touching the world. A torn
        // or alien save leaves the world as it was.
        let mut pos = HEADER;
        let mut records: Vec<(i32, i32, i32, Vec<(u16, u16)>)> = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            if pos + 4 > bytes.len() {
                return false;
            }
            if word(bytes, pos) == SPARSE {
                if pos + 18 > bytes.len() {
                    return false;
                }
                let (cx, cy, cz) = (word(bytes, pos + 4), word(bytes, pos + 8), word(bytes, pos + 12));
                let n = u16::from_le_bytes(bytes[pos + 16..pos + 18].try_into().unwrap()) as usize;
                if n == 0 || n > CHUNK_VOL || pos + 18 + n * 4 > bytes.len() {
                    return false;
                }
                let mut cells = Vec::with_capacity(n);
                for k in 0..n {
                    let at = pos + 18 + k * 4;
                    let i = u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
                    let cell = u16::from_le_bytes(bytes[at + 2..at + 4].try_into().unwrap());
                    if i as usize >= CHUNK_VOL || (cell & 0xff) as usize >= BLOCK_COUNT {
                        return false;
                    }
                    cells.push((i, cell));
                }
                pos += 18 + n * 4;
                records.push((cx, cy, cz, cells));
            } else {
                if pos + RECORD > bytes.len() {
                    return false;
                }
                let (cx, cy, cz) = (word(bytes, pos), word(bytes, pos + 4), word(bytes, pos + 8));
                let cells: Vec<(u16, u16)> = (12..RECORD)
                    .step_by(2)
                    .map(|at| {
                        let cell = u16::from_le_bytes(bytes[pos + at..pos + at + 2].try_into().unwrap());
                        (((at - 12) / 2) as u16, cell)
                    })
                    .collect();
                if cells.iter().any(|&(_, cell)| (cell & 0xff) as usize >= BLOCK_COUNT) {
                    return false;
                }
                pos += RECORD;
                records.push((cx, cy, cz, cells));
            }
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
            self.pristine[s] = None;
        }
        self.queued.clear();
        self.hot.clear();
        self.shape_land();

        for (cx, cy, cz, cells) in records {
            // Records from elsewhere in a torn save are skipped whole, awake
            // cells and all, rather than queued at their bogus coordinates.
            let Some(s) = slot_index(cx, cy, cz) else { continue };
            self.ensure_chunk(cx, cy, cz);
            // Sparse records patch the generated chunk in place; dense ones
            // replace it whole. They are the same list of cells.
            let mut c = self.chunks[s].take().unwrap();
            if cells.len() == CHUNK_VOL {
                // A dense record replaces the chunk whole, as HUA3 loaded it.
                c.shaped = [0; CHUNK_VOL / 64];
            }
            for (i, cell) in cells {
                let i = i as usize;
                c.blocks[i] = cell & 0xff;
                c.data[i] = ((cell & AGE) >> 8) as u8;
                c.shaped[i / 64] |= ((cell & HAND != 0) as u64) << (i % 64);
                c.temp[i] = crate::world::block_default_temp(c.blocks[i]);
                c.temp_residual[i] = 0.0;
                c.latent[i] = 0.0;
                c.fuel[i] = 0.0;
                if cell & AWAKE != 0 {
                    let (lx, ly, lz) = (i as i32 % CHUNK, i as i32 / (CHUNK * CHUNK), i as i32 / CHUNK % CHUNK);
                    self.enqueue(cx * CHUNK + lx, cy * CHUNK + ly, cz * CHUNK + lz);
                }
            }
            // A sparse record may name a cell twice; the later write is the
            // world's truth, and its bit already landed above.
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
