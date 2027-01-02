//! Save = seed + tick + player + declarations + the deltas of modified chunks.
//! The world is regenerated from the seed; only what the player changed is stored.
//!
//! HUA3 is the legacy format: a 40-byte header followed by dense or sparse chunk
//! records. HUA4 is used when a world has declared material rows. It keeps the
//! HUA3 header fields and chunk count, then adds a declaration count, a
//! length-delimited canonical declaration section, and an integrity digest.
//! HUA5 is used only when explicit V5 soil state differs from deterministic
//! generation; it retains the HUA4 declaration layout and adds sparse soil
//! records. HUA6 additionally persists V7–V10 auxiliary face/age/layout state when it
//! differs from the zero default. Ordinary built-in-only and declared saves
//! therefore remain byte-for-byte HUA3/HUA4/HUA5 as appropriate. All readers
//! are supported, and every record is validated before the destination world
//! changes. V9 adds a built-in SELECT row at id 35; V11 adds HUA7 for nonempty
//! vapour state. V12 cloud/rain markers reuse HUA6/HUA7 auxiliary records; no
//! new header or material-id boundary is introduced. New declaration sections
//! carry `DECLARATION_LAYOUT_V2`; an unmarked HUA4/HUA5/HUA6 section is the
//! legacy 35-row layout, whose declared cell ids are translated by one on load.
//! Legacy names `select` and `mux` are accepted only on that compatibility
//! path (or when explicitly marked on a subsequent save).

use crate::blocks::{BLOCK_COUNT, Mat, MAX_MATERIALS, DIRT, GRASS, LEGACY_BUILTIN_COUNT, SELECT};
use crate::declare::{declare, Declared};
use crate::world::{default_soil, lidx, Chunk, Pristine, Tree, World, CHUNK, CHUNK_VOL, WCX, WCZ, WORLD_H};
use std::collections::BTreeMap;

// HUA3: the landforms changed, so deltas saved against older worldgen are void.
const MAGIC: &[u8; 4] = b"HUA3";
/// HUA4 adds declarations; its common fields retain the HUA3 offsets.
const DECLARED_MAGIC: &[u8; 4] = b"HUA4";
/// HUA5 adds explicit sparse soil state only when it differs from generation.
/// Its common header and declaration section retain the HUA4 layout.
const SOIL_MAGIC: &[u8; 4] = b"HUA5";
/// HUA6 adds sparse V7–V9 auxiliary state (face masks, organic ages and SELECT layouts).
const AUX_MAGIC: &[u8; 4] = b"HUA6";
/// HUA7 adds the V11 sparse coarse vapour field; it also carries HUA5/HUA6 records.
const VAPOUR_MAGIC: &[u8; 4] = b"HUA7";
const HEADER: usize = 40;
/// HUA4 header: common fields through byte 35, chunk count at 36, declaration
/// count at 40, section length (u64) at 44, section digest (u64) at 52.
const DECLARED_HEADER: usize = 60;
/// High bits of the declaration-count word are format metadata, not counts.
/// V2 means declaration ids use the current 36-row built-in table. The second
/// bit preserves the narrow legacy-name exception when such a row is re-saved.
pub const DECLARATION_LAYOUT_V2: u32 = 0x8000_0000;
pub const DECLARATION_LEGACY_NAMES: u32 = 0x4000_0000;
const DECLARATION_FLAGS: u32 = DECLARATION_LAYOUT_V2 | DECLARATION_LEGACY_NAMES;
const DECLARATION_COUNT_MASK: u32 = !DECLARATION_FLAGS;
/// A dense record: coordinates, then every cell.
const RECORD: usize = 12 + CHUNK_VOL * 2;
/// Sparse records begin with this in place of cx. cx is an i32, so the word is
/// far outside the world and reads as a tag, never as a coordinate.
const SPARSE: i32 = 0x5341_5250; // "SARP"
/// A HUA5-only record: index, fertility and moisture for changed soil cells.
const SOIL_SPARSE: i32 = 0x534f_4952; // "SOIR"
/// A HUA6-only record: index and auxiliary value for changed cells.
const AUX_SPARSE: i32 = 0x4155_5850; // "AUXP"
/// A HUA7-only atmospheric record: one aligned coarse key and its u64 grams.
const VAPOUR_SPARSE: i32 = 0x5250_4156; // little-endian bytes "VAPR"
const VAPOUR_RECORD: usize = 24;
/// Above this many changed cells a chunk writes dense; below it, sparse.
const SPARSE_MAX: usize = 1024;

// A saved cell: id in the low byte, then five bits of age or pressure, whether
// the laws were still at work on it, one spare, and whether hands shaped it.
const AGE: u16 = 0x1f00;
const AWAKE: u16 = 0x2000;
const HAND: u16 = 0x8000;

type CellRecord = (i32, i32, i32, Vec<(u16, u16)>);
type SoilRecord = (i32, i32, i32, Vec<(u16, u8, u8)>);
type AuxRecord = (i32, i32, i32, Vec<(u16, u16)>);
type VapourRecord = (crate::world::VapourKey, u64);

#[inline]
fn i32_at(bytes: &[u8], at: usize) -> Option<i32> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(i32::from_le_bytes(b.try_into().ok()?))
}

#[inline]
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(b.try_into().ok()?))
}

#[inline]
fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let b = bytes.get(at..at.checked_add(8)?)?;
    Some(u64::from_le_bytes(b.try_into().ok()?))
}

/// A small deterministic integrity digest for the declaration section. This is
/// a corruption check, not authentication: a hostile writer can recompute it.
/// The state hash remains the replay/tamper evidence for a sealed session.
fn declaration_digest(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        h ^= byte as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Encode declarations in id order. Each record is a u64 source length followed
/// by canonical UTF-8 source. Canonical source makes save/load/hash independent
/// of the original whitespace, comments, key order, or omitted defaults.
fn encode_declarations(declarations: &[Declared]) -> Vec<u8> {
    let mut out = Vec::new();
    for declaration in declarations {
        let source = declaration.canonical_source();
        out.extend_from_slice(&(source.len() as u64).to_le_bytes());
        out.extend_from_slice(source.as_bytes());
    }
    out
}

/// Parse and validate a declaration section without touching a world. The
/// section digest has already been checked by the caller. Requiring canonical
/// source also makes a semantically valid but differently formatted edit fail
/// closed instead of silently changing the declaration's persisted meaning.
fn parse_declarations(
    bytes: &[u8],
    start: usize,
    section_len: usize,
    count: usize,
    allow_legacy_names: bool,
) -> Option<(Vec<Declared>, Vec<Mat>)> {
    if count > MAX_MATERIALS - BLOCK_COUNT {
        return None;
    }
    let end = start.checked_add(section_len)?;
    if end > bytes.len() {
        return None;
    }
    let section = &bytes[start..end];
    let mut pos = 0usize;
    let mut declarations: Vec<Declared> = Vec::with_capacity(count);
    for _ in 0..count {
        let len = u64_at(section, pos)?;
        pos = pos.checked_add(8)?;
        let len = usize::try_from(len).ok()?;
        let source_end = pos.checked_add(len)?;
        let source_bytes = section.get(pos..source_end)?;
        pos = source_end;
        let source = std::str::from_utf8(source_bytes).ok()?;
        // `mux` is an authoring alias for SELECT; canonical storage always uses
        // `select`. On the marked legacy path, normalize that one exact line
        // only for the reserved `select`/`mux` declaration names. Ordinary
        // noncanonical legacy source remains refused. The normalized form is
        // what gets persisted on the next save.
        let normalized = if allow_legacy_names {
            source.replace("kind = mux\n", "kind = select\n")
        } else {
            source.to_string()
        };
        let parse_source = normalized.as_str();
        let declaration = declare(parse_source).ok()?;
        let legacy_name = allow_legacy_names
            && matches!(declaration.name.as_str(), "select" | "mux");
        let legacy_alias = parse_source != source;
        if legacy_alias && !legacy_name {
            return None;
        }
        let canonical = declaration.canonical_source();
        if source != canonical.as_str() && !(legacy_alias && parse_source == canonical.as_str()) {
            return None;
        }
        if (crate::declare::is_builtin_name(&declaration.name) && !legacy_name)
            || declarations.iter().any(|old| old.name == declaration.name)
        {
            return None;
        }
        declarations.push(declaration);
    }
    if pos != section.len() {
        return None;
    }
    let mut mats = crate::blocks::builtin_mats();
    for declaration in &declarations {
        mats.push(declaration.to_mat());
    }
    if mats.len() != BLOCK_COUNT + count {
        return None;
    }
    Some((declarations, mats))
}

#[inline]
fn known_cell(cell: u16, mats_len: usize) -> bool {
    let id = (cell & 0xff) as usize;
    id < mats_len && id < MAX_MATERIALS
}

#[inline]
fn is_legacy_declaration_name(name: &str) -> bool {
    matches!(name, "select" | "mux")
}

/// Validate a cell against the table that wrote it, then translate the old
/// declaration id space to the V2 table. Only the low byte is an id; age,
/// awake and hand-shaped bits remain untouched.
fn migrate_cell(
    cell: u16,
    legacy_layout: bool,
    declaration_count: usize,
    new_mats_len: usize,
) -> Option<u16> {
    let old_len = if legacy_layout {
        LEGACY_BUILTIN_COUNT.checked_add(declaration_count)?
    } else {
        new_mats_len
    };
    if !known_cell(cell, old_len) {
        return None;
    }
    if legacy_layout && declaration_count > 0 && (cell & 0xff) as usize >= LEGACY_BUILTIN_COUNT {
        let id = (cell & 0xff) as usize + 1;
        if id >= new_mats_len || id >= MAX_MATERIALS {
            return None;
        }
        Some((cell & 0xff00) | id as u16)
    } else {
        Some(cell)
    }
}

/// Weather markers are interpreted only on steam in the current declaration
/// layout. Validate them against the final block records before committing any
/// destination state; an aux-only or legacy marker is refused rather than
/// allowing a crafted save to invent a water packet.
fn weather_records_valid(
    legacy_layout: bool,
    records: &[CellRecord],
    aux_records: &[AuxRecord],
) -> bool {
    // Records are applied in order, and a dense record replaces the whole
    // chunk. Validate the cell that will actually own each auxiliary value,
    // not merely some earlier record for the same chunk.
    let mut final_cells: BTreeMap<(i32, i32, i32), BTreeMap<u16, u16>> = BTreeMap::new();
    for (cx, cy, cz, cells) in records {
        let by_index = final_cells.entry((*cx, *cy, *cz)).or_default();
        if cells.len() == CHUNK_VOL {
            by_index.clear();
        }
        for (index, cell) in cells {
            by_index.insert(*index, cell & 0xff);
        }
    }
    // Auxiliary overlays are also last-write-wins. Validate the value that
    // will actually be committed, not an earlier overwritten malformed one.
    let mut final_aux: BTreeMap<(i32, i32, i32, u16), u16> = BTreeMap::new();
    for (cx, cy, cz, aux) in aux_records {
        for (index, value) in aux {
            final_aux.insert((*cx, *cy, *cz, *index), *value);
        }
    }
    for ((cx, cy, cz, index), value) in final_aux {
        if value & crate::world::WEATHER_AUX_MASK == 0 {
            continue;
        }
        let final_cell = final_cells
            .get(&(cx, cy, cz))
            .and_then(|cells| cells.get(&index))
            .copied();
        match final_cell {
            Some(crate::blocks::STEAM) => {
                if slot_index(cx, cy, cz).is_none()
                    || legacy_layout
                    || !crate::world::valid_weather_aux(value)
                {
                    return false;
                }
            }
            Some(_) => {
                // High bits also belong to legacy information/organic
                // layouts. They are not weather on a non-steam cell.
            }
            None => {
                // Aux-only records are valid legacy state. Generated
                // chunks never contain steam, so there is no weather
                // packet to inject without an explicit final cell record.
            }
        }
    }
    true
}

impl World {
    pub fn save(&mut self) -> Vec<u8> {
        // A row without its declaration cannot be reconstructed on load. Do
        // not emit a save that silently loses that row; normal worlds always
        // satisfy this invariant through `declare_matter`.
        let builtin_count = if self.legacy_layout { LEGACY_BUILTIN_COUNT } else { BLOCK_COUNT };
        if self.mats.len() != builtin_count + self.declarations.len() {
            return Vec::new();
        }
        // A legacy replay table must never acquire the new atmospheric state.
        // Weather markers are likewise current-layout-only, and malformed
        // markers must never be emitted as an unloadable save.
        if !self.weather_state_valid()
            || (self.legacy_layout
                && (!self.vapour.is_empty() || self.weather_total_packets() != 0))
        {
            return Vec::new();
        }
        let has_declarations = !self.declarations.is_empty();
        let mut modified: Vec<(i32, i32, i32)> = Vec::new();
        for (s, m) in self.modified.iter().enumerate() {
            if *m && self.chunks[s].is_some() {
                modified.push(self.slot_coords(s));
            }
        }
        // HUA3 predates SELECT. A declaration-free world containing the new
        // built-in row still needs a V2-marked declaration section so a legacy
        // reader cannot mistake id 35 for an undeclared row. Worlds without
        // SELECT keep their original HUA3 bytes exactly.
        let v2_required = !self.legacy_layout && (has_declarations || modified.iter().any(|&(cx, cy, cz)| {
            let Some(s) = slot_index(cx, cy, cz) else { return false };
            self.chunks[s].as_ref().is_some_and(|c| c.blocks.iter().any(|&id| id == SELECT))
        }));
        // Legacy formats remain byte-for-byte sufficient while soil agrees
        // with the seed. A changed moisture/fertility value needs HUA5; never
        // hide that state in the plant/information `data` byte.
        let soil_aware = modified.iter().any(|&(cx, cy, cz)| {
            let Some(s) = slot_index(cx, cy, cz) else { return false };
            let Some(c) = self.chunks[s].as_ref() else { return false };
            (0..CHUNK_VOL).any(|i| {
                let x = cx * CHUNK + (i % CHUNK as usize) as i32;
                let y = cy * CHUNK + (i / (CHUNK as usize * CHUNK as usize)) as i32;
                let z = cz * CHUNK + (i / CHUNK as usize % CHUNK as usize) as i32;
                let (fertility, moisture) = default_soil(self.seed, x, y, z, c.blocks[i]);
                c.soil_fertility[i] != fertility || c.soil_moisture[i] != moisture
            })
        });
        let aux_aware = modified.iter().any(|&(cx, cy, cz)| {
            let Some(s) = slot_index(cx, cy, cz) else { return false };
            self.chunks[s].as_ref().is_some_and(|c| c.aux.iter().any(|&v| v != 0))
        });
        // A legacy replay world still needs an unmarked declaration section;
        // only the layout flag, not the section itself, is suppressed.
        let declaration_section = has_declarations || soil_aware || aux_aware || v2_required || !self.vapour.is_empty();
        let mut out = Vec::with_capacity(64 + 8192 * 16);
        out.extend_from_slice(if !self.vapour.is_empty() {
            VAPOUR_MAGIC
        } else if aux_aware {
            AUX_MAGIC
        } else if soil_aware {
            SOIL_MAGIC
        } else if declaration_section {
            DECLARED_MAGIC
        } else {
            MAGIC
        });
        out.extend_from_slice(&(self.seed as u32).to_le_bytes());
        out.extend_from_slice(&self.tick.to_le_bytes());
        out.extend_from_slice(&self.px.to_le_bytes());
        out.extend_from_slice(&self.pz.to_le_bytes());
        out.extend_from_slice(&self.spawn.0.to_le_bytes());
        out.extend_from_slice(&self.spawn.1.to_le_bytes());
        out.extend_from_slice(&self.spawn.2.to_le_bytes());
        // What is falling, flowing or burning must still be doing so on return.
        let mut awake: BTreeMap<usize, [u64; CHUNK_VOL / 64]> = BTreeMap::new();
        for &(x, y, z) in self.queued.iter().chain(self.hot.iter()) {
            if let Some(s) = slot_index(x.div_euclid(CHUNK), y.div_euclid(CHUNK), z.div_euclid(CHUNK)) {
                let i = lidx(x.rem_euclid(CHUNK) as usize, y.rem_euclid(CHUNK) as usize, z.rem_euclid(CHUNK) as usize);
                awake.entry(s).or_insert([0; CHUNK_VOL / 64])[i / 64] |= 1 << (i % 64);
            }
        }

        // The chunk count keeps its HUA3 offset in both formats.
        let records_at = out.len();
        out.extend_from_slice(&[0u8; 4]);
        if declaration_section {
            let section = encode_declarations(&self.declarations);
            let legacy_names = self.declarations.iter().any(|d| is_legacy_declaration_name(&d.name));
            let count_word = self.declarations.len() as u32
                | if self.legacy_layout { 0 } else { DECLARATION_LAYOUT_V2 }
                | if !self.legacy_layout && legacy_names { DECLARATION_LEGACY_NAMES } else { 0 };
            out.extend_from_slice(&count_word.to_le_bytes());
            out.extend_from_slice(&(section.len() as u64).to_le_bytes());
            out.extend_from_slice(&declaration_digest(&section).to_le_bytes());
            out.extend_from_slice(&section);
        }

        let mut gen_ctx: ((i32, i32), [[i32; 18]; 18], Vec<(i32, i32, Tree)>) =
            ((i32::MIN, i32::MIN), [[0; 18]; 18], Vec::new());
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
            let mut soil_diffs: Vec<(u16, u8, u8)> = Vec::new();
            let mut aux_diffs: Vec<(u16, u16)> = Vec::new();
            for i in 0..CHUNK_VOL {
                let cell = cell_at(i, c);
                let pure = pristine.blocks[i] | ((pristine.data[i] as u16) << 8 & AGE);
                if cell != pure {
                    diffs.push((i as u16, cell));
                }
                let x = cx * CHUNK + (i % CHUNK as usize) as i32;
                let y = cy * CHUNK + (i / (CHUNK as usize * CHUNK as usize)) as i32;
                let z = cz * CHUNK + (i / CHUNK as usize % CHUNK as usize) as i32;
                let (default_fertility, default_moisture) = default_soil(self.seed, x, y, z, c.blocks[i]);
                if c.soil_fertility[i] != default_fertility || c.soil_moisture[i] != default_moisture {
                    soil_diffs.push((i as u16, c.soil_fertility[i], c.soil_moisture[i]));
                }
                if c.aux[i] != 0 {
                    aux_diffs.push((i as u16, c.aux[i]));
                }
            }
            if diffs.is_empty() && soil_diffs.is_empty() && aux_diffs.is_empty() {
                // Changed and changed back: the land itself is the save.
                continue;
            }
            if !soil_diffs.is_empty() && !soil_aware {
                return Vec::new(); // never silently discard non-default soil
            }
            if !aux_diffs.is_empty() && !aux_aware {
                return Vec::new(); // never silently discard face/age state
            }
            if !diffs.is_empty() {
                written += 1;
                if diffs.len() <= SPARSE_MAX {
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
                    out.extend_from_slice(&cx.to_le_bytes());
                    out.extend_from_slice(&cy.to_le_bytes());
                    out.extend_from_slice(&cz.to_le_bytes());
                    for i in 0..CHUNK_VOL {
                        out.extend_from_slice(&cell_at(i, c).to_le_bytes());
                    }
                }
            }
            if !soil_diffs.is_empty() {
                written += 1;
                out.extend_from_slice(&SOIL_SPARSE.to_le_bytes());
                out.extend_from_slice(&cx.to_le_bytes());
                out.extend_from_slice(&cy.to_le_bytes());
                out.extend_from_slice(&cz.to_le_bytes());
                out.extend_from_slice(&(soil_diffs.len() as u16).to_le_bytes());
                for (i, fertility, moisture) in soil_diffs {
                    out.extend_from_slice(&i.to_le_bytes());
                    out.extend_from_slice(&[fertility, moisture]);
                }
            }
            if !aux_diffs.is_empty() {
                written += 1;
                out.extend_from_slice(&AUX_SPARSE.to_le_bytes());
                out.extend_from_slice(&cx.to_le_bytes());
                out.extend_from_slice(&cy.to_le_bytes());
                out.extend_from_slice(&cz.to_le_bytes());
                out.extend_from_slice(&(aux_diffs.len() as u16).to_le_bytes());
                for (i, value) in aux_diffs {
                    out.extend_from_slice(&i.to_le_bytes());
                    out.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
        for (&(x, y, z), &mass) in &self.vapour {
            out.extend_from_slice(&VAPOUR_SPARSE.to_le_bytes());
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
            out.extend_from_slice(&z.to_le_bytes());
            out.extend_from_slice(&mass.to_le_bytes());
            written += 1;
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
    /// leaves the world as it was. HUA3 loads with the built-in table and
    /// regenerated default soil; HUA4 reconstructs its declarations; HUA5 also
    /// restores explicit soil records. Every cell id is validated against the
    /// reconstructed table before any destination state is changed.
    pub fn load(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() < HEADER {
            return false;
        }
        let is_hua3 = &bytes[..4] == MAGIC;
        let is_hua4 = &bytes[..4] == DECLARED_MAGIC;
        let is_hua5 = &bytes[..4] == SOIL_MAGIC;
        let is_hua6 = &bytes[..4] == AUX_MAGIC;
        let is_hua7 = &bytes[..4] == VAPOUR_MAGIC;
        if !is_hua3 && !is_hua4 && !is_hua5 && !is_hua6 && !is_hua7
            || ((is_hua4 || is_hua5 || is_hua6 || is_hua7) && bytes.len() < DECLARED_HEADER)
        {
            return false;
        }

        let record_count = match u32_at(bytes, 36) {
            Some(count) => count as usize,
            None => return false,
        };
        // Parse declarations and all chunk records into local state first.
        // Nothing below this point mutates `self` until every check passes.
        let (declarations, mats, mut pos, declaration_count, legacy_layout) =
            if is_hua4 || is_hua5 || is_hua6 || is_hua7 {
                let count_word = match u32_at(bytes, 40) {
                    Some(count) => count,
                    None => return false,
                };
                let layout_v2 = count_word & DECLARATION_LAYOUT_V2 != 0;
                let legacy_names = count_word & DECLARATION_LEGACY_NAMES != 0;
                let declaration_count = (count_word & DECLARATION_COUNT_MASK) as usize;
                let legacy_layout = !layout_v2;
                // HUA7 is a current-format atmospheric record and cannot be
                // used to inject V11 state into an unmarked legacy table.
                if is_hua7 && legacy_layout {
                    return false;
                }
                // An unmarked section is the old 35-row declaration layout.
                // The explicit flag lets a migrated row survive another save.
                let allow_legacy_names = legacy_layout || legacy_names;
                let section_len = match u64_at(bytes, 44).and_then(|n| usize::try_from(n).ok()) {
                    Some(len) => len,
                    None => return false,
                };
                let expected_digest = match u64_at(bytes, 52) {
                    Some(digest) => digest,
                    None => return false,
                };
                let section_end = match DECLARED_HEADER.checked_add(section_len) {
                    Some(end) if end <= bytes.len() => end,
                    _ => return false,
                };
                let section = &bytes[DECLARED_HEADER..section_end];
                if declaration_digest(section) != expected_digest {
                    return false;
                }
                let (declarations, mats) = match parse_declarations(
                    bytes,
                    DECLARED_HEADER,
                    section_len,
                    declaration_count,
                    allow_legacy_names,
                ) {
                    Some(parsed) => parsed,
                    None => return false,
                };
                // V10 did not exist in the pre-V9 declaration language. Never
                // let a crafted legacy-layout section acquire PROGRAM later.
                if legacy_layout && declarations.iter().any(|d| d.kind == crate::blocks::KIND_PROGRAM) {
                    return false;
                }
                (declarations, mats, section_end, declaration_count, legacy_layout)
            } else {
                (Vec::new(), crate::blocks::builtin_mats(), HEADER, 0, true)
            };

        let mut records: Vec<CellRecord> = Vec::with_capacity(record_count.min(4096));
        let mut soil_records: Vec<SoilRecord> = Vec::new();
        let mut aux_records: Vec<AuxRecord> = Vec::new();
        let mut vapour_records: Vec<VapourRecord> = Vec::new();
        let mut vapour_total = 0u64;
        for _ in 0..record_count {
            let tag = match i32_at(bytes, pos) {
                Some(tag) => tag,
                None => return false,
            };
            if tag == VAPOUR_SPARSE {
                if !is_hua7 {
                    return false;
                }
                let header_end = match pos.checked_add(VAPOUR_RECORD) {
                    Some(end) if end <= bytes.len() => end,
                    _ => return false,
                };
                let key = match (
                    i32_at(bytes, pos + 4),
                    i32_at(bytes, pos + 8),
                    i32_at(bytes, pos + 12),
                ) {
                    (Some(x), Some(y), Some(z)) => (x, y, z),
                    _ => return false,
                };
                let mass = match u64_at(bytes, pos + 16) {
                    Some(mass) => mass,
                    None => return false,
                };
                if mass == 0
                    || !crate::world::valid_vapour_key(key)
                    || vapour_records.len() >= crate::world::MAX_VAPOUR_CELLS
                    || vapour_records.iter().any(|(old, _)| *old == key)
                {
                    return false;
                }
                vapour_total = match vapour_total.checked_add(mass) {
                    Some(total) if total <= crate::world::MAX_VAPOUR_TOTAL_G => total,
                    _ => return false,
                };
                vapour_records.push((key, mass));
                pos = header_end;
            } else if tag == SOIL_SPARSE {
                if !is_hua5 && !is_hua6 && !is_hua7 {
                    return false;
                }
                let Some(header_end) = pos.checked_add(18) else { return false };
                if header_end > bytes.len() {
                    return false;
                }
                let (cx, cy, cz) = match (i32_at(bytes, pos + 4), i32_at(bytes, pos + 8), i32_at(bytes, pos + 12)) {
                    (Some(cx), Some(cy), Some(cz)) => (cx, cy, cz),
                    _ => return false,
                };
                let n = u16::from_le_bytes([bytes[pos + 16], bytes[pos + 17]]) as usize;
                if n == 0 || n > CHUNK_VOL {
                    return false;
                }
                let record_end = match header_end.checked_add(n.checked_mul(4).unwrap_or(usize::MAX)) {
                    Some(end) if end <= bytes.len() => end,
                    _ => return false,
                };
                let mut soil = Vec::with_capacity(n);
                for k in 0..n {
                    let at = header_end + k * 4;
                    let i = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
                    if i as usize >= CHUNK_VOL {
                        return false;
                    }
                    soil.push((i, bytes[at + 2], bytes[at + 3]));
                }
                pos = record_end;
                soil_records.push((cx, cy, cz, soil));
            } else if tag == AUX_SPARSE {
                if !is_hua6 && !is_hua7 {
                    return false;
                }
                let Some(header_end) = pos.checked_add(18) else { return false };
                if header_end > bytes.len() {
                    return false;
                }
                let (cx, cy, cz) = match (i32_at(bytes, pos + 4), i32_at(bytes, pos + 8), i32_at(bytes, pos + 12)) {
                    (Some(cx), Some(cy), Some(cz)) => (cx, cy, cz),
                    _ => return false,
                };
                let n = u16::from_le_bytes([bytes[pos + 16], bytes[pos + 17]]) as usize;
                if n == 0 || n > CHUNK_VOL {
                    return false;
                }
                let record_end = match header_end.checked_add(n.checked_mul(4).unwrap_or(usize::MAX)) {
                    Some(end) if end <= bytes.len() => end,
                    _ => return false,
                };
                let mut aux = Vec::with_capacity(n);
                for k in 0..n {
                    let at = header_end + k * 4;
                    let i = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
                    let value = u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]);
                    if i as usize >= CHUNK_VOL {
                        return false;
                    }
                    aux.push((i, value));
                }
                pos = record_end;
                aux_records.push((cx, cy, cz, aux));
            } else if tag == SPARSE {
                let Some(header_end) = pos.checked_add(18) else { return false };
                if header_end > bytes.len() {
                    return false;
                }
                let (cx, cy, cz) = match (i32_at(bytes, pos + 4), i32_at(bytes, pos + 8), i32_at(bytes, pos + 12)) {
                    (Some(cx), Some(cy), Some(cz)) => (cx, cy, cz),
                    _ => return false,
                };
                let n = u16::from_le_bytes([bytes[pos + 16], bytes[pos + 17]]) as usize;
                if n == 0 || n > CHUNK_VOL {
                    return false;
                }
                let record_end = match header_end.checked_add(n.checked_mul(4).unwrap_or(usize::MAX)) {
                    Some(end) if end <= bytes.len() => end,
                    _ => return false,
                };
                let mut cells = Vec::with_capacity(n);
                for k in 0..n {
                    let at = header_end + k * 4;
                    let i = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
                    let cell = u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]);
                    if i as usize >= CHUNK_VOL {
                        return false;
                    }
                    let Some(cell) = migrate_cell(cell, legacy_layout, declaration_count, mats.len()) else {
                        return false;
                    };
                    cells.push((i, cell));
                }
                pos = record_end;
                records.push((cx, cy, cz, cells));
            } else {
                let record_end = match pos.checked_add(RECORD) {
                    Some(end) if end <= bytes.len() => end,
                    _ => return false,
                };
                let (cx, cy, cz) = match (i32_at(bytes, pos), i32_at(bytes, pos + 4), i32_at(bytes, pos + 8)) {
                    (Some(cx), Some(cy), Some(cz)) => (cx, cy, cz),
                    _ => return false,
                };
                let mut cells: Vec<(u16, u16)> = Vec::with_capacity(CHUNK_VOL);
                for at in (12..RECORD).step_by(2) {
                    let cell = u16::from_le_bytes([bytes[pos + at], bytes[pos + at + 1]]);
                    let Some(cell) = migrate_cell(cell, legacy_layout, declaration_count, mats.len()) else {
                        return false;
                    };
                    cells.push((((at - 12) / 2) as u16, cell));
                }
                pos = record_end;
                records.push((cx, cy, cz, cells));
            }
        }
        if !weather_records_valid(legacy_layout, &records, &aux_records) {
            return false;
        }

        // HUA4/HUA5/HUA6/HUA7 are length-delimited end to end; HUA3 retains its
        // historical tolerance of trailing bytes for existing saves.
        if (is_hua4 || is_hua5 || is_hua6 || is_hua7) && pos != bytes.len() {
            return false;
        }

        // The player and spawn must lie inside the world: respawning at a torn
        // header's y of two billion leaves the player fall-less in the sky.
        let seed = match u32_at(bytes, 4) {
            Some(seed) => seed as u64,
            None => return false,
        };
        let tick = match u64_at(bytes, 8) {
            Some(tick) => tick,
            None => return false,
        };
        let (px, pz) = match (i32_at(bytes, 16), i32_at(bytes, 20)) {
            (Some(px), Some(pz)) => (px, pz),
            _ => return false,
        };
        let spawn = match (i32_at(bytes, 24), i32_at(bytes, 28), i32_at(bytes, 32)) {
            (Some(x), Some(y), Some(z)) => (x, y, z),
            _ => return false,
        };
        let (bx, bz) = (WCX * CHUNK / 2, WCZ * CHUNK / 2);
        let inside = |x: i32, z: i32, xlim: i32, zlim: i32| x >= -xlim && x < xlim && z >= -zlim && z < zlim;
        if !inside(px, pz, bx, bz) || !inside(spawn.0, spawn.2, bx, bz) || !(0..WORLD_H).contains(&spawn.1) {
            return false;
        }

        // All validation is complete. Commit the reconstructed table and header
        // together, then regenerate and apply the validated records.
        self.seed = seed;
        self.tick = tick;
        self.px = px;
        self.pz = pz;
        self.spawn = spawn;
        self.mats = mats;
        self.declarations = declarations;
        // Loading always reconstructs the current 36-row table; legacy cell
        // ids have already been migrated above.
        self.legacy_layout = false;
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
        for epoch in &mut self.organic_epochs {
            epoch.clear();
        }
        self.pending_info.clear();
        self.events.clear();
        // The ledger belongs to the previous world's history. HUA saves do not
        // carry it, and retaining it would mix two seeds and two thermal
        // histories into one conservation account.
        self.ledger = crate::ledger::Ledger::ZERO;
        self.vapour = vapour_records.into_iter().collect();
        self.shape_land();

        // Keep the final awake overlay separate from the worklist. A duplicate
        // chunk record is last-write-wins for cells, so an earlier record must
        // not leave a cell queued after a later record clears its AWAKE bit.
        let mut awake_records: BTreeMap<(i32, i32, i32), [u64; CHUNK_VOL / 64]> = BTreeMap::new();
        for (cx, cy, cz, cells) in records {
            // Records from elsewhere in a torn save are skipped whole, awake
            // cells and all, rather than queued at their bogus coordinates.
            let Some(s) = slot_index(cx, cy, cz) else { continue };
            self.ensure_chunk(cx, cy, cz);
            // Sparse records patch the generated chunk in place; dense ones
            // replace it whole. They are the same list of cells.
            let mut c = self.chunks[s].take().unwrap();
            let key = (cx, cy, cz);
            if cells.len() == CHUNK_VOL {
                // A dense record replaces the chunk whole, as HUA3 loaded it.
                c.shaped = [0; CHUNK_VOL / 64];
                c.aux.fill(0);
                awake_records.insert(key, [0; CHUNK_VOL / 64]);
            }
            let awake = awake_records.entry(key).or_insert([0; CHUNK_VOL / 64]);
            for (i, cell) in cells {
                let i = i as usize;
                c.blocks[i] = cell & 0xff;
                c.data[i] = ((cell & AGE) >> 8) as u8;
                c.shaped[i / 64] |= ((cell & HAND != 0) as u64) << (i % 64);
                c.temp[i] = crate::world::block_default_temp(&self.mats, c.blocks[i]);
                c.temp_residual[i] = 0.0;
                c.latent[i] = 0.0;
                c.fuel[i] = 0.0;
                let bit = 1u64 << (i % 64);
                if cell & AWAKE != 0 {
                    awake[i / 64] |= bit;
                } else {
                    awake[i / 64] &= !bit;
                }
            }
            // Rebuild the deterministic soil baseline after the final block
            // ids are known. HUA5 soil records are applied below as an overlay;
            // legacy HUA3/HUA4 saves therefore load with fresh default soil.
            for i in 0..CHUNK_VOL {
                let x = cx * CHUNK + (i % CHUNK as usize) as i32;
                let y = cy * CHUNK + (i / (CHUNK as usize * CHUNK as usize)) as i32;
                let z = cz * CHUNK + (i / CHUNK as usize % CHUNK as usize) as i32;
                let (fertility, moisture) = default_soil(self.seed, x, y, z, c.blocks[i]);
                c.soil_fertility[i] = fertility;
                c.soil_moisture[i] = moisture;
            }
            // A sparse record may name a cell twice; the later write is the
            // world's truth, and its bit already landed above.
            c.find_emitters(&self.mats);
            self.chunks[s] = Some(c);
            self.modified[s] = true;
        }
        for (cx, cy, cz, soil) in soil_records {
            let Some(s) = slot_index(cx, cy, cz) else { continue };
            self.ensure_chunk(cx, cy, cz);
            let mut c = self.chunks[s].take().unwrap();
            for (i, fertility, moisture) in soil {
                let i = i as usize;
                // Soil state is meaningful only on the two soil rows. The
                // plant gate checks the row too, so a malformed record can
                // never turn stone into fertile ground.
                if matches!(c.blocks[i], DIRT | GRASS) {
                    c.soil_fertility[i] = fertility;
                    c.soil_moisture[i] = moisture;
                }
            }
            c.find_emitters(&self.mats);
            self.chunks[s] = Some(c);
            self.modified[s] = true;
        }
        for (cx, cy, cz, aux) in aux_records {
            let Some(s) = slot_index(cx, cy, cz) else { continue };
            self.ensure_chunk(cx, cy, cz);
            let mut c = self.chunks[s].take().unwrap();
            for (i, value) in aux {
                c.aux[i as usize] = value;
            }
            c.find_emitters(&self.mats);
            self.chunks[s] = Some(c);
            self.modified[s] = true;
        }
        // Commit the worklist only after every cell record has been applied.
        // This is the same final-state rule as the block writes above and keeps
        // duplicate records from resurrecting stale awake cells.
        self.queued.clear();
        for ((cx, cy, cz), bits) in awake_records {
            for i in 0..CHUNK_VOL {
                if bits[i / 64] >> (i % 64) & 1 == 0 {
                    continue;
                }
                let lx = (i % CHUNK as usize) as i32;
                let ly = (i / (CHUNK as usize * CHUNK as usize)) as i32;
                let lz = (i / CHUNK as usize % CHUNK as usize) as i32;
                self.enqueue(cx * CHUNK + lx, cy * CHUNK + ly, cz * CHUNK + lz);
            }
        }
        self.rebuild_organic_cells();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::{AIR, STONE};

    const SKY: i32 = 80;

    /// A fixed residency fixture makes the resident-set-dependent full-state
    /// hash comparable after a save/load, without changing that hash's public
    /// residency semantics.
    fn fixture(seed: u64) -> World {
        let mut w = World::new(seed);
        for s in 0..w.chunks.len() {
            w.chunks[s] = None;
            w.modified[s] = false;
            w.dirty[s] = false;
            w.stale[s] = false;
            w.relit[s] = false;
            w.pristine[s] = None;
        }
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        w.compute_light_all();
        w
    }

    fn settle(w: &mut World) {
        for cz in -1..=1 {
            for cx in -1..=1 {
                for cy in 0..crate::world::WCY {
                    if w.chunk(cx, cy, cz).is_some() {
                        w.relight(cx, cy, cz);
                    }
                }
            }
        }
    }

    fn align_residency(w: &mut World) {
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        settle(w);
    }

    /// A declaration-only HUA4 fixture with no chunk records. Zeroed common
    /// fields are a valid arrival at the origin; this isolates declaration
    /// validation from cell-id migration.
    fn declaration_only_save(source: &str, count_flags: u32) -> Vec<u8> {
        let mut section = Vec::new();
        section.extend_from_slice(&(source.len() as u64).to_le_bytes());
        section.extend_from_slice(source.as_bytes());
        let mut bytes = vec![0; DECLARED_HEADER + section.len()];
        bytes[..4].copy_from_slice(DECLARED_MAGIC);
        bytes[40..44].copy_from_slice(&count_flags.to_le_bytes());
        bytes[44..52].copy_from_slice(&(section.len() as u64).to_le_bytes());
        bytes[52..60].copy_from_slice(&declaration_digest(&section).to_le_bytes());
        bytes[DECLARED_HEADER..].copy_from_slice(&section);
        bytes
    }

    /// Turn a current V2 declaration save into the old 35-row id space. This
    /// is a test fixture generator, not a loader shortcut: it rewrites only
    /// cell ids and clears the two layout flags, leaving the declaration
    /// section and its digest untouched.
    fn legacy_declaration_bytes(bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        let count = u32_at(&out, 40).unwrap() & DECLARATION_COUNT_MASK;
        out[40..44].copy_from_slice(&count.to_le_bytes());
        let section_len = u64_at(&out, 44).unwrap() as usize;
        let record_count = u32_at(&out, 36).unwrap() as usize;
        let mut pos = DECLARED_HEADER + section_len;
        for _ in 0..record_count {
            let tag = i32_at(&out, pos).unwrap();
            if tag == SPARSE || tag == SOIL_SPARSE || tag == AUX_SPARSE {
                let n = u16::from_le_bytes([out[pos + 16], out[pos + 17]]) as usize;
                if tag == SPARSE {
                    for k in 0..n {
                        let at = pos + 18 + k * 4 + 2;
                        let cell = u16::from_le_bytes([out[at], out[at + 1]]);
                        let id = (cell & 0xff) as usize;
                        assert_ne!(id, LEGACY_BUILTIN_COUNT, "the legacy fixture cannot contain built-in SELECT");
                        let migrated = if id > LEGACY_BUILTIN_COUNT { id - 1 } else { id };
                        let cell = (cell & 0xff00) | migrated as u16;
                        out[at..at + 2].copy_from_slice(&cell.to_le_bytes());
                    }
                }
                pos += 18 + n * 4;
            } else {
                for i in 0..CHUNK_VOL {
                    let at = pos + 12 + i * 2;
                    let cell = u16::from_le_bytes([out[at], out[at + 1]]);
                    let id = (cell & 0xff) as usize;
                    assert_ne!(id, LEGACY_BUILTIN_COUNT, "the legacy fixture cannot contain built-in SELECT");
                    let migrated = if id > LEGACY_BUILTIN_COUNT { id - 1 } else { id };
                    let cell = (cell & 0xff00) | migrated as u16;
                    out[at..at + 2].copy_from_slice(&cell.to_le_bytes());
                }
                pos += RECORD;
            }
        }
        assert_eq!(pos, out.len());
        out
    }

    #[test]
    fn declared_rows_round_trip_save_and_full_state_hash() {
        let mut a = fixture(12345);
        let id = a.declare_matter(
            "name = roundtrip-row\nkind = solid\nsolid = true\nopaque = true\nhardness = 90\nconductivity = 60\nheat_capacity = 128\n",
        ).unwrap();
        a.set_block(0, SKY, 0, id);
        settle(&mut a);
        let hash = a.state_hash();
        let bytes = a.save();
        assert_eq!(&bytes[..4], b"HUA4");

        let mut b = World::new(12345);
        assert!(b.load(&bytes), "the declared HUA4 save must load");
        align_residency(&mut b);
        assert_eq!(b.get_block(0, SKY, 0), id);
        assert_eq!(b.declarations, a.declarations);
        assert_eq!(b.mats.len(), a.mats.len());
        assert_eq!(b.state_hash(), hash, "declaration and resident state must survive exactly");
        assert_eq!(b.save(), bytes, "a loaded declaration save is stable");
    }

    #[test]
    fn legacy_declaration_ids_migrate_through_hua4_hua5_and_hua6() {
        for version in 4..=6 {
            let mut source = fixture(12345);
            let id = source.declare_matter(
                "name = legacy-row\nkind = solid\nsolid = true\nopaque = true\nhardness = 90\n",
            ).unwrap();
            assert_eq!(id, 36, "SELECT occupies the new built-in id 35");
            source.set_block(0, SKY, 0, id);
            if version >= 5 {
                source.set_block(2, SKY, 0, DIRT);
                assert!(source.set_soil(2, SKY, 0, 201, 77));
            }
            if version >= 6 {
                source.set_block(1, SKY, 0, crate::blocks::LATCH);
                assert!(source.set_facing(1, SKY, 0, [0, 0, 1]));
            }
            settle(&mut source);
            let current = source.save();
            let expected_magic: &[u8] = match version {
                4 => b"HUA4",
                5 => b"HUA5",
                _ => b"HUA6",
            };
            assert_eq!(&current[..4], expected_magic);
            let legacy = legacy_declaration_bytes(&current);
            assert_eq!(&legacy[..4], expected_magic);
            let mut loaded = World::new(12345);
            assert!(loaded.load(&legacy), "legacy HUA{version} declaration ids must migrate");
            align_residency(&mut loaded);
            assert_eq!(loaded.get_block(0, SKY, 0), id,
                "legacy declaration id 35 becomes current declaration id 36");
            assert_eq!(loaded.declarations, source.declarations);
            if version >= 5 {
                assert_eq!(loaded.get_soil(2, SKY, 0), source.get_soil(2, SKY, 0));
            }
            if version >= 6 {
                assert_eq!(loaded.get_aux(1, SKY, 0), source.get_aux(1, SKY, 0));
            }
        }
    }

    #[test]
    fn legacy_dense_records_migrate_only_declared_ids() {
        let mut source = fixture(12345);
        let id = source.declare_matter(
            "name = dense-legacy-row\nkind = solid\nsolid = true\nopaque = true\nhardness = 90\n",
        ).unwrap();
        let slot = crate::world::slot_of(0, 0, 0).unwrap();
        {
            let chunk = source.chunks[slot].as_mut().unwrap();
            // 1,025 changed cells force the dense record path. The declared
            // row has no default soil, so this isolates cell-id migration from
            // HUA5 soil records as well.
            for i in 0..=1024 {
                chunk.blocks[i] = id;
                chunk.data[i] = 0;
                chunk.aux[i] = 0;
                chunk.soil_fertility[i] = 0;
                chunk.soil_moisture[i] = 0;
            }
        }
        source.modified[slot] = true;
        let current = source.save();
        assert_eq!(&current[..4], b"HUA4");
        assert_eq!(u32_at(&current, 36), Some(1));
        let section_len = u64_at(&current, 44).unwrap() as usize;
        let records_at = DECLARED_HEADER + section_len;
        assert_eq!(i32_at(&current, records_at), Some(0), "the fixture must emit a dense record");

        let legacy = legacy_declaration_bytes(&current);
        assert_eq!(i32_at(&legacy, records_at), Some(0));
        let mut loaded = World::new(12345);
        assert!(loaded.load(&legacy), "dense legacy declaration ids must migrate");
        align_residency(&mut loaded);
        assert_eq!(loaded.get_block(0, 0, 0), id);
        assert_eq!(loaded.get_block(0, 4, 0), id, "the last changed cell is migrated too");
        assert_eq!(loaded.get_block(15, 0, 0), source.get_block(15, 0, 0),
            "an untouched built-in cell must not be shifted");
        assert_eq!(loaded.declarations, source.declarations);
    }

    #[test]
    fn legacy_reserved_names_and_mux_alias_are_narrow() {
        let fields = "solid = true\nopaque = true\nhardness = 90\nconductivity = 60\nheat_capacity = 128\nemissive = 0\nflammable = 0\n";
        let reserved = format!("name = select\nkind = select\n{fields}");
        let alias = format!("name = mux\nkind = mux\n{fields}");
        for source in [reserved.clone(), alias.clone()] {
            let mut loaded = World::new(1);
            assert!(loaded.load(&declaration_only_save(&source, 1)),
                "the legacy reserved-name path must accept {source:?}");
            assert_eq!(loaded.declarations.len(), 1);
            assert_eq!(loaded.declarations[0].kind, crate::blocks::KIND_SELECT);
            assert!(loaded.declarations[0].canonical_source().contains("kind = select\n"),
                "a legacy alias is canonicalized on the next save");
            let saved = loaded.save();
            assert_ne!(u32_at(&saved, 40).unwrap() & DECLARATION_LEGACY_NAMES, 0,
                "the reserved-name exception must survive a canonical re-save");
            let mut reloaded = World::new(1);
            assert!(reloaded.load(&saved), "a canonical legacy-name row must load again");
            assert_eq!(reloaded.declarations, loaded.declarations);
        }

        let ordinary_alias = format!("name = ordinary\nkind = mux\n{fields}");
        let mut destination = World::new(1);
        assert!(!destination.load(&declaration_only_save(&ordinary_alias, 1)),
            "the mux alias cannot authorize an unrelated declaration name");
        assert!(!destination.load(&declaration_only_save(&reserved, DECLARATION_LAYOUT_V2 | 1)),
            "V2 declaration validation does not inherit the legacy name exception");

        let mut fresh = World::new(1);
        assert!(fresh.declare_matter(&reserved).is_err(), "new reserved names remain refused");
        assert!(fresh.declare_matter(&alias).is_err(), "the reserved mux name remains refused");
        let ordinary = fresh.declare_matter(&ordinary_alias).unwrap();
        assert_eq!(ordinary, 36);
        assert!(fresh.declarations[0].canonical_source().contains("kind = select\n"),
            "new mux authoring canonicalizes to select without making id 35 a declaration");
    }

    #[test]
    fn replay_legacy_world_saves_an_unmarked_migratable_layout() {
        let mut source = World::new_legacy(12345);
        assert_eq!(source.mats.len(), LEGACY_BUILTIN_COUNT);
        let id = source.declare_matter(
            "name = select\nkind = solid\nsolid = true\nopaque = true\nhardness = 90\n",
        ).unwrap();
        assert_eq!(id, LEGACY_BUILTIN_COUNT as u16);
        assert!(source.declare_matter("name = old-select-kind\nkind = select\n").is_err(),
            "an old replay cannot acquire the new SELECT kind");
        source.ensure_chunk(0, SKY / CHUNK, 0);
        source.set_block(0, SKY, 0, id);
        settle(&mut source);
        let bytes = source.save();
        assert_eq!(&bytes[..4], b"HUA4");
        let flags = u32_at(&bytes, 40).unwrap();
        assert_eq!(flags & (DECLARATION_LAYOUT_V2 | DECLARATION_LEGACY_NAMES), 0,
            "a legacy replay save remains in the old layout");

        let mut loaded = World::new(999);
        assert!(loaded.load(&bytes));
        assert!(!loaded.legacy_layout);
        assert_eq!(loaded.get_block(0, SKY, 0), id + 1,
            "the old declared cell moves behind built-in SELECT");
        assert_eq!(loaded.declarations[0].name, "select");
        let current = loaded.save();
        assert_ne!(u32_at(&current, 40).unwrap() & DECLARATION_LAYOUT_V2, 0);
        assert_ne!(u32_at(&current, 40).unwrap() & DECLARATION_LEGACY_NAMES, 0);
        let mut reloaded = World::new(999);
        assert!(reloaded.load(&current));
        assert_eq!(reloaded.get_block(0, SKY, 0), id + 1);
    }

    #[test]
    fn an_undeclared_legacy_id_35_is_not_silently_builtin_select() {
        let mut source = fixture(12345);
        source.set_block(0, SKY, 0, STONE);
        let mut bytes = source.save();
        assert_eq!(&bytes[..4], b"HUA3");
        let first = if i32_at(&bytes, HEADER) == Some(SPARSE) {
            HEADER + 18 + 2
        } else {
            HEADER + 12
        };
        let cell = u16::from_le_bytes([bytes[first], bytes[first + 1]]);
        let cell = (cell & 0xff00) | 35;
        bytes[first..first + 2].copy_from_slice(&cell.to_le_bytes());

        let mut destination = fixture(999);
        destination.set_block(1, SKY, 1, STONE);
        let before = (destination.mats.len(), destination.declarations.len(), destination.state_hash());
        assert!(!destination.load(&bytes), "old id 35 has no built-in SELECT meaning");
        assert_eq!(destination.get_block(1, SKY, 1), STONE);
        assert_eq!((destination.mats.len(), destination.declarations.len(), destination.state_hash()), before);
    }

    #[test]
    fn tampered_declarations_and_unknown_ids_leave_the_destination_untouched() {
        let mut a = fixture(12345);
        let id = a.declare_matter(
            "name = tamper-row\nkind = solid\nsolid = true\nopaque = true\nhardness = 90\n",
        ).unwrap();
        a.set_block(0, SKY, 0, id);
        let bytes = a.save();

        let mut destination = fixture(999);
        destination.set_block(1, SKY, 1, STONE);
        let before = (destination.mats.len(), destination.declarations.len(), destination.state_hash());

        let mut tampered = bytes.clone();
        let needle = b"hardness = 90";
        let at = tampered.windows(needle.len()).position(|w| w == needle).unwrap();
        tampered[at + needle.len() - 1] = b'1'; // 90 -> 91, same length, stale digest
        assert!(!destination.load(&tampered));
        assert_eq!(destination.get_block(1, SKY, 1), STONE);
        assert_eq!((destination.mats.len(), destination.declarations.len(), destination.state_hash()), before);

        // A valid declaration section does not make an undeclared cell id valid.
        let section_len = u64_at(&bytes, 44).unwrap() as usize;
        let records_at = DECLARED_HEADER + section_len;
        let first_cell = if i32_at(&bytes, records_at) == Some(SPARSE) {
            records_at + 18 + 2
        } else {
            records_at + 12
        };
        let mut unknown = bytes.clone();
        unknown[first_cell] = (id + 1) as u8;
        assert!(!destination.load(&unknown));
        assert_eq!(destination.get_block(1, SKY, 1), STONE);
        assert_eq!((destination.mats.len(), destination.declarations.len(), destination.state_hash()), before);
    }

    #[test]
    fn the_last_byte_id_survives_save_load_and_mesh_encoding() {
        let mut w = fixture(12345);
        while w.mats.len() < MAX_MATERIALS {
            let n = w.mats.len();
            w.declare_matter(&format!(
                "name = boundary-{n}\nkind = solid\nsolid = true\nopaque = true\n"
            )).unwrap();
        }
        assert_eq!(w.mats.len(), MAX_MATERIALS);
        let id = (MAX_MATERIALS - 1) as u16;
        assert_eq!(id, 255);
        w.set_block(0, SKY, 0, id);
        let bytes = w.save();
        assert_eq!(&bytes[..4], b"HUA4");

        let mut loaded = World::new(12345);
        assert!(loaded.load(&bytes));
        assert_eq!(loaded.get_block(0, SKY, 0), id);
        let mesh = crate::mesh::mesh_chunk(&loaded, 0, SKY / CHUNK, 0);
        let solid_vertices = u32::from_le_bytes(mesh[0..4].try_into().unwrap()) as usize;
        assert!(solid_vertices > 0);
        assert!((0..solid_vertices).any(|i| mesh[24 + i * crate::mesh::VERTEX_STRIDE + 11] == 255));
    }

    #[test]
    fn soil_state_round_trips_in_hua5_and_legacy_saves_use_declared_defaults() {
        let mut a = fixture(12345);
        a.set_block(0, SKY, 0, DIRT);
        assert!(a.set_soil(0, SKY, 0, 201, 77));
        settle(&mut a);
        let bytes = a.save();
        assert_eq!(&bytes[..4], b"HUA5", "changed soil must not be silently lost in HUA3/HUA4");
        let hash = a.state_hash();
        let mut b = World::new(12345);
        assert!(b.load(&bytes), "the soil-aware save must load");
        align_residency(&mut b);
        assert_eq!(b.get_soil(0, SKY, 0), (201, 77));
        assert_eq!(b.state_hash(), hash, "soil is part of the complete resident state");

        let mut legacy = fixture(12345);
        legacy.set_block(0, SKY, 0, DIRT);
        let old_bytes = legacy.save();
        assert_eq!(&old_bytes[..4], b"HUA3");
        let mut old_loaded = World::new(12345);
        assert!(old_loaded.load(&old_bytes));
        assert_eq!(old_loaded.get_soil(0, SKY, 0), default_soil(12345, 0, SKY, 0, DIRT));

        // A moisture-only delta has no cell record at all; HUA5 must still
        // carry the chunk through its soil record.
        let mut only = fixture(12345);
        let mut at = None;
        'soil: for y in 1..WORLD_H {
            for x in -16..16 {
                for z in -16..16 {
                    if matches!(only.get_block(x, y, z), DIRT | GRASS) {
                        at = Some((x, y, z));
                        break 'soil;
                    }
                }
            }
        }
        let (x, y, z) = at.expect("the fixture contains natural soil");
        let (fertility, moisture) = only.get_soil(x, y, z);
        assert!(only.set_soil(x, y, z, fertility, moisture.saturating_sub(1)));
        let only_bytes = only.save();
        assert_eq!(&only_bytes[..4], b"HUA5");
        let mut only_loaded = World::new(12345);
        assert!(only_loaded.load(&only_bytes));
        assert_eq!(only_loaded.get_soil(x, y, z), (fertility, moisture.saturating_sub(1)));

        // HUA5 retains the HUA4 declaration section when both are present.
        let mut declared = fixture(12345);
        declared.declare_matter("name = soil-declared-row\nkind = solid\nsolid = true\n").unwrap();
        declared.set_block(0, SKY, 0, DIRT);
        assert!(declared.set_soil(0, SKY, 0, 202, 78));
        let declared_bytes = declared.save();
        assert_eq!(&declared_bytes[..4], b"HUA5");
        let mut declared_loaded = World::new(12345);
        assert!(declared_loaded.load(&declared_bytes));
        assert_eq!(declared_loaded.declarations.len(), 1);
        assert_eq!(declared_loaded.get_soil(0, SKY, 0), (202, 78));
    }

    #[test]
    fn old_hua3_still_loads_and_replaces_a_declared_table() {
        let mut old = fixture(12345);
        old.set_block(0, SKY, 0, STONE);
        let bytes = old.save();
        assert_eq!(&bytes[..4], b"HUA3");

        let mut destination = fixture(999);
        destination.declare_matter("name = temporary\nkind = solid\n").unwrap();
        assert!(destination.load(&bytes));
        assert!(destination.declarations.is_empty());
        assert_eq!(destination.mats.len(), BLOCK_COUNT);
        assert_eq!(destination.get_block(0, SKY, 0), STONE);
        assert_eq!(destination.get_block(1, SKY, 1), AIR);
    }

    #[test]
    fn a_successful_load_starts_a_fresh_ledger_and_a_failed_load_preserves_it() {
        let mut source = fixture(12345);
        source.set_block(0, SKY, 0, STONE);
        let bytes = source.save();
        let mut destination = fixture(999);
        destination
            .ledger
            .book_energy(crate::ledger::Books::OPEN, 12.0, Some("load regression"))
            .unwrap();
        let before = destination.ledger;

        assert!(!destination.load(&[]));
        assert_eq!(destination.ledger, before, "a rejected load is atomic");
        assert!(destination.load(&bytes));
        assert_eq!(destination.ledger, crate::ledger::Ledger::ZERO,
            "a loaded world must not inherit the previous world's account");
    }

    #[test]
    fn v8_faces_and_v7_ages_round_trip_through_hua6() {
        let mut a = fixture(12345);
        a.set_block(0, SKY, 0, crate::blocks::LATCH);
        assert!(a.set_facing(0, SKY, 0, [0, 0, 1]));
        let faces = a.get_aux(0, SKY, 0);
        a.set_block(1, SKY, 0, crate::blocks::LOG);
        assert!(a.set_aux(1, SKY, 0, 0x0203));
        settle(&mut a);
        let hash = a.state_hash();
        let bytes = a.save();
        assert_eq!(&bytes[..4], b"HUA6", "nonzero auxiliary state needs HUA6");

        let mut b = World::new(12345);
        assert!(b.load(&bytes), "the HUA6 save must load");
        align_residency(&mut b);
        assert_eq!(b.get_aux(0, SKY, 0), faces);
        assert_eq!(b.info_masks(0, SKY, 0), a.info_masks(0, SKY, 0));
        assert_eq!(b.get_aux(1, SKY, 0), 0x0203, "the organic age survives");
        assert_eq!(b.state_hash(), hash, "auxiliary state is part of the full hash");
        assert_eq!(b.save(), bytes, "a loaded HUA6 save is stable");

        // The load rebuilds the derived phase index, not just the bytes. Make
        // the next step land on this log's phase and verify both ages advance.
        let phase = b.organic_phase(1, SKY, 0) as u64;
        b.tick = phase.wrapping_sub(1);
        b.step();
        assert_eq!(b.get_aux(1, SKY, 0), 0x0304, "loaded organic state resumes on its due tick");
    }

    #[test]
    fn v9_select_layout_and_output_round_trip_through_hua6() {
        // The zero auxiliary word is a valid default layout, not a reason to
        // write an old HUA3 file containing an ambiguous id 35.
        let mut plain = fixture(12345);
        plain.set_block(0, SKY, 0, crate::blocks::SELECT);
        plain.set_data(0, SKY, 0, 1);
        settle(&mut plain);
        let plain_hash = plain.state_hash();
        let plain_bytes = plain.save();
        assert_eq!(&plain_bytes[..4], b"HUA4");
        let mut plain_loaded = World::new(12345);
        assert!(plain_loaded.load(&plain_bytes));
        align_residency(&mut plain_loaded);
        assert_eq!(plain_loaded.get_block(0, SKY, 0), crate::blocks::SELECT);
        assert_eq!(plain_loaded.get_data(0, SKY, 0), 1);
        assert_eq!(plain_loaded.state_hash(), plain_hash);

        let mut a = fixture(12345);
        a.set_block(0, SKY, 0, crate::blocks::SELECT);
        let faces = [[0, 0, -1], [0, 0, 1], [1, 0, 0], [-1, 0, 0]];
        assert!(a.set_select_faces(0, SKY, 0, faces));
        a.set_data(0, SKY, 0, 1);
        settle(&mut a);
        let hash = a.state_hash();
        let bytes = a.save();
        assert_eq!(&bytes[..4], b"HUA6");

        let mut b = World::new(12345);
        assert!(b.load(&bytes));
        align_residency(&mut b);
        assert_eq!(b.select_faces(0, SKY, 0), Some(faces));
        assert_eq!(b.get_data(0, SKY, 0), 1);
        assert_eq!(b.state_hash(), hash, "SELECT layout and output are state, not render metadata");
        settle(&mut b);
        assert_eq!(b.state_hash(), hash, "reload must not itself advance the output");

        // A malformed auxiliary word is persisted as data, but it must not
        // acquire a legacy all-face meaning when it is loaded.
        let mut malformed = fixture(12345);
        malformed.set_block(0, SKY, 0, crate::blocks::SELECT);
        malformed.set_aux(0, SKY, 0, crate::blocks::SELECT_AUX_TAG);
        malformed.set_data(0, SKY, 0, 1);
        settle(&mut malformed);
        let malformed_bytes = malformed.save();
        assert_eq!(&malformed_bytes[..4], b"HUA6");
        let mut malformed_loaded = World::new(12345);
        assert!(malformed_loaded.load(&malformed_bytes));
        align_residency(&mut malformed_loaded);
        assert_eq!(malformed_loaded.select_faces(0, SKY, 0), None);
        assert_eq!(malformed_loaded.info_masks(0, SKY, 0), (0, 0));
        malformed_loaded.enqueue(0, SKY, 0);
        malformed_loaded.step();
        assert_eq!(malformed_loaded.get_data(0, SKY, 0), 0,
            "the first processed tick clears a stale malformed output");
    }

    #[test]
    fn v10_program_table_wiring_output_and_hash_round_trip() {
        let mut a = fixture(12345);
        let id = a.declare_matter(
            "name = saved-process\nkind = program\ntable = 0,0,0,0,0,0,0,1\n",
        ).unwrap();
        a.set_block(0, SKY, 0, id);
        let faces = [[0, 0, 1], [0, 0, -1], [1, 0, 0], [0, 1, 0]];
        assert!(a.set_program_faces(0, SKY, 0, faces));
        a.set_data(0, SKY, 0, 1);
        settle(&mut a);
        let hash = a.state_hash();
        let bytes = a.save();
        assert_eq!(&bytes[..4], b"HUA6");
        assert!(String::from_utf8_lossy(&bytes).contains("table = 0,0,0,0,0,0,0,1"));

        let mut b = World::new(12345);
        assert!(b.load(&bytes));
        align_residency(&mut b);
        assert_eq!(b.declarations, a.declarations);
        assert_eq!(b.program(id).unwrap().canonical(), "0,0,0,0,0,0,0,1");
        assert_eq!(b.program_faces(0, SKY, 0), Some(faces));
        assert_eq!(b.get_data(0, SKY, 0), 1);
        assert_eq!(b.state_hash(), hash);
        assert_eq!(b.save(), bytes);

        // Identical resident wiring with a different declared table is a
        // different program and therefore a different sealed state.
        let mut other = fixture(12345);
        let other_id = other.declare_matter(
            "name = saved-process\nkind = program\ntable = 0,1,1,1,1,1,1,1\n",
        ).unwrap();
        other.set_block(0, SKY, 0, other_id);
        assert!(other.set_program_faces(0, SKY, 0, faces));
        other.set_data(0, SKY, 0, 1);
        settle(&mut other);
        assert_ne!(other.state_hash(), hash);

        // A valid digest does not make an unknown opcode acceptable.
        let canonical = a.declarations[0].canonical_source();
        let invalid = canonical.replace(
            "table = 0,0,0,0,0,0,0,1",
            "table = 0,0,0,0,0,0,0,3",
        );
        let bad = declaration_only_save(&invalid, DECLARATION_LAYOUT_V2);
        let mut destination = fixture(777);
        let before = destination.state_hash();
        assert!(!destination.load(&bad));
        assert_eq!(destination.state_hash(), before, "a refused table is atomic");
    }

    #[test]
    fn duplicate_records_leave_the_final_awake_queue() {
        let mut source = fixture(12345);
        source.set_block(0, SKY, 0, STONE);
        let mut bytes = source.save();
        assert_eq!(&bytes[..4], b"HUA3");
        let record_at = HEADER;
        assert_eq!(i32::from_le_bytes(bytes[record_at..record_at + 4].try_into().unwrap()), SPARSE);
        let n = u16::from_le_bytes([bytes[record_at + 16], bytes[record_at + 17]]) as usize;
        let record_end = record_at + 18 + n * 4;
        let mut duplicate = bytes[record_at..record_end].to_vec();
        for k in 0..n {
            let at = 18 + k * 4 + 2;
            let cell = u16::from_le_bytes([duplicate[at], duplicate[at + 1]]) & !AWAKE;
            duplicate[at..at + 2].copy_from_slice(&cell.to_le_bytes());
        }
        bytes.extend_from_slice(&duplicate);
        let count = u32::from_le_bytes(bytes[36..40].try_into().unwrap()) + 1;
        bytes[36..40].copy_from_slice(&count.to_le_bytes());

        let mut loaded = World::new(1);
        assert!(loaded.load(&bytes));
        assert!(loaded.queued.is_empty(), "an earlier awake record must not survive the final record");
    }

    #[test]
    fn data_only_writes_are_included_in_the_next_save() {
        let mut w = fixture(12345);
        let s = slot_index(0, 0, 0).unwrap();
        assert!(!w.modified[s], "the fixture starts with an untouched chunk");
        let before = w.save();
        w.set_data(0, 1, 0, 1);
        assert!(w.modified[s], "a data-only write must dirty the chunk");
        let bytes = w.save();
        assert_ne!(bytes, before, "the data delta must not disappear");
        let mut loaded = World::new(1);
        assert!(loaded.load(&bytes));
        assert_eq!(loaded.get_data(0, 1, 0), 1, "the saved data byte survives");
    }

    #[test]
    fn weather_aux_round_trips_and_refuses_malformed_or_legacy_markers() {
        let mut source = fixture(12346);
        source.set_block(0, 1, 0, crate::blocks::STEAM);
        assert!(source.set_aux(0, 1, 0, crate::world::CLOUD_AUX));
        source.set_data(0, 1, 0, crate::world::CLOUD_HOLD_TICKS);
        source.set_block(1, 1, 0, crate::blocks::STEAM);
        assert!(source.set_aux(1, 1, 0, crate::world::RAIN_AUX));
        settle(&mut source);
        let hash = source.state_hash();
        assert_eq!(source.weather_total_packets(), 2);
        let bytes = source.save();
        assert_eq!(&bytes[..4], b"HUA6");

        let mut loaded = World::new(999);
        assert!(loaded.load(&bytes));
        align_residency(&mut loaded);
        assert_eq!(loaded.weather_at(0, 1, 0), crate::world::WEATHER_CLOUD);
        assert_eq!(loaded.weather_at(1, 1, 0), crate::world::WEATHER_RAIN);
        assert_eq!(loaded.weather_total_packets(), 2);
        assert_eq!(loaded.state_hash(), hash);
        assert_eq!(loaded.save(), bytes);

        // Even an unchanged malformed value must be refused; the early
        // unchanged-value return must not bypass weather validation.
        let mut malformed_writer = fixture(12347);
        malformed_writer.set_block(0, 1, 0, crate::blocks::STEAM);
        let slot = slot_index(0, 0, 0).unwrap();
        let index = lidx(0, 1, 0);
        malformed_writer.chunks[slot].as_mut().unwrap().aux[index] = 0xc001;
        assert!(!malformed_writer.set_aux(0, 1, 0, 0xc001));

        // Change the cloud marker to an invalid two-phase value. The block
        // record is still steam, so this must be refused before destination
        // state is touched.
        let cloud = crate::world::CLOUD_AUX.to_le_bytes();
        let at = bytes.windows(2).position(|window| window == cloud).unwrap();
        let mut malformed = bytes.clone();
        malformed[at..at + 2].copy_from_slice(&0xc001u16.to_le_bytes());
        let mut destination = fixture(777);
        let before = destination.state_hash();
        assert!(!destination.load(&malformed));
        assert_eq!(destination.state_hash(), before);

        // Clearing the current-layout flag makes this an unmarked legacy
        // declaration section. Weather is not allowed to inject into that
        // 35-row compatibility path.
        let legacy = legacy_declaration_bytes(&bytes);
        assert!(!destination.load(&legacy));
        assert_eq!(destination.state_hash(), before);
    }

    #[test]
    fn weather_validation_uses_the_final_cell_record() {
        // The last chunk record does not mention index 7. It must not hide the
        // earlier final STEAM record when the auxiliary overlay is applied.
        let records = vec![
            (0, 0, 0, vec![(7, crate::blocks::STEAM)]),
            (0, 0, 0, vec![(8, AIR)]),
        ];
        let cloud = vec![(0, 0, 0, vec![(7, crate::world::CLOUD_AUX)])];
        assert!(!weather_records_valid(true, &records, &cloud));
        let malformed = vec![(0, 0, 0, vec![(7, 0xc001)])];
        assert!(!weather_records_valid(false, &records, &malformed));
        let superseded = vec![
            (0, 0, 0, vec![(7, 0xc001)]),
            (0, 0, 0, vec![(7, crate::world::CLOUD_AUX)]),
        ];
        assert!(weather_records_valid(false, &records, &superseded));
        let invalid_final = vec![
            (0, 0, 0, vec![(7, crate::world::CLOUD_AUX)]),
            (0, 0, 0, vec![(7, 0xc001)]),
        ];
        assert!(!weather_records_valid(false, &records, &invalid_final));
        let outside = crate::world::WCX / 2;
        let outside_records = vec![(outside, 0, 0, vec![(7, crate::blocks::STEAM)])];
        let outside_cloud = vec![(outside, 0, 0, vec![(7, crate::world::CLOUD_AUX)])];
        assert!(!weather_records_valid(false, &outside_records, &outside_cloud));
    }

    #[test]
    fn vapour_state_round_trips_in_hua7_and_refuses_malformed_records() {
        let mut source = fixture(12345);
        // Keep the atmospheric destination resident as well as the source
        // voxel, so the post-load ticks exercise actual rise/wind transport.
        source.ensure_chunk(0, SKY / CHUNK, 0);
        source.set_block(8, SKY, 0, STONE);
        source.set_block(0, SKY, 0, crate::blocks::WATER);
        let key = (0, SKY, 0);
        settle(&mut source);
        let hash_without_vapour = source.state_hash();
        assert!(source.vapour_add(key, 998_207));
        let hash = source.state_hash();
        assert_ne!(hash_without_vapour, hash, "a nonempty vapour field is state, not decoration");
        let bytes = source.save();
        assert_eq!(&bytes[..4], b"HUA7");

        let mut loaded = World::new(12345);
        assert!(loaded.load(&bytes), "HUA7 must carry atmospheric state");
        align_residency(&mut loaded);
        assert_eq!(loaded.vapour, source.vapour);
        assert_eq!(loaded.state_hash(), hash);
        assert_eq!(loaded.save(), bytes, "a HUA7 load/re-save is stable");

        // The field is not a one-shot save payload: both sides continue the
        // same deterministic rise/wind schedule after the reload.
        for _ in 0..64 {
            source.step();
            loaded.step();
        }
        assert_eq!(loaded.vapour, source.vapour, "post-load atmospheric transport is deterministic");
        assert_eq!(loaded.state_hash(), source.state_hash(), "post-load full state remains aligned");

        // A zero-mass atmospheric record is malformed, and refusal must not
        // erase a destination world's existing field.
        let tag = VAPOUR_SPARSE.to_le_bytes();
        let at = bytes.windows(4).position(|window| window == tag).unwrap();
        let mut malformed = bytes.clone();
        malformed[at + 16..at + 24].fill(0);
        let mut destination = fixture(777);
        assert!(destination.vapour_add((8, 88, 0), 42));
        let before = destination.vapour.clone();
        let before_state = destination.state_hash();
        assert!(!destination.load(&malformed));
        assert_eq!(destination.vapour, before, "a refused HUA7 is atomic");
        assert_eq!(destination.state_hash(), before_state, "refusal leaves the whole world unchanged");
    }
}
