// Hua kernel — the simulation and world state, compiled to wasm32-unknown-unknown.
//
// The JS boundary is a flat C ABI: TypeScript calls Rust, Rust returns scalars or
// writes into a caller-provided buffer. No callbacks, no objects, no external crates.

mod blocks;
mod mesh;
mod noise;
mod save;
mod sim;
mod world;

use blocks::MATS;
use std::alloc::{alloc, dealloc, Layout};
use std::slice;
use world::{World, CHUNK, WCY, WCX, WCZ, WORLD_H};

const VERSION: i32 = 1;

// ------------------------------------------------------------ memory

#[no_mangle]
pub extern "C" fn hua_alloc(n: usize) -> *mut u8 {
    let n = n.max(1);
    let layout = match Layout::from_size_align(n, 16) {
        Ok(l) => l,
        Err(_) => return std::ptr::null_mut(),
    };
    unsafe { alloc(layout) }
}

#[no_mangle]
pub extern "C" fn hua_free(p: *mut u8, n: usize) {
    if p.is_null() {
        return;
    }
    let n = n.max(1);
    if let Ok(layout) = Layout::from_size_align(n, 16) {
        unsafe { dealloc(p, layout) };
    }
}

#[no_mangle]
pub extern "C" fn hua_version() -> i32 {
    VERSION
}

#[no_mangle]
pub extern "C" fn hua_chunk_size() -> i32 {
    CHUNK
}

#[no_mangle]
pub extern "C" fn hua_world_height() -> i32 {
    WORLD_H
}

#[no_mangle]
pub extern "C" fn hua_world_chunks_x() -> i32 {
    WCX
}

#[no_mangle]
pub extern "C" fn hua_world_chunks_z() -> i32 {
    WCZ
}

#[no_mangle]
pub extern "C" fn hua_world_chunks_y() -> i32 {
    WCY
}

// ------------------------------------------------------------ material table

#[no_mangle]
pub extern "C" fn hua_block_count() -> i32 {
    blocks::BLOCK_COUNT as i32
}

#[no_mangle]
pub extern "C" fn hua_block_colors(ptr: *mut u8, n: i32) {
    if ptr.is_null() {
        return;
    }
    let n = (n as usize).min(blocks::BLOCK_COUNT);
    unsafe {
        let s = slice::from_raw_parts_mut(ptr, n * 3);
        for i in 0..n {
            s[i * 3] = MATS[i].color[0];
            s[i * 3 + 1] = MATS[i].color[1];
            s[i * 3 + 2] = MATS[i].color[2];
        }
    }
}

#[no_mangle]
pub extern "C" fn hua_block_tiles(ptr: *mut u8, n: i32) {
    if ptr.is_null() {
        return;
    }
    let n = (n as usize).min(blocks::BLOCK_COUNT);
    unsafe {
        let s = slice::from_raw_parts_mut(ptr, n * 3);
        for i in 0..n {
            s[i * 3] = MATS[i].tile_top;
            s[i * 3 + 1] = MATS[i].tile_side;
            s[i * 3 + 2] = MATS[i].tile_bottom;
        }
    }
}

#[no_mangle]
pub extern "C" fn hua_block_emissive(ptr: *mut u8, n: i32) {
    if ptr.is_null() {
        return;
    }
    let n = (n as usize).min(blocks::BLOCK_COUNT);
    unsafe {
        let s = slice::from_raw_parts_mut(ptr, n);
        for i in 0..n {
            s[i] = MATS[i].emissive;
        }
    }
}

/// One flag byte per block: 1 solid, 2 opaque, 4 blend, 8 liquid, 16 gravity, 32 plant.
#[no_mangle]
pub extern "C" fn hua_block_flags(ptr: *mut u8, n: i32) {
    if ptr.is_null() {
        return;
    }
    let n = (n as usize).min(blocks::BLOCK_COUNT);
    unsafe {
        let s = slice::from_raw_parts_mut(ptr, n);
        for i in 0..n {
            let m = &MATS[i];
            let mut f = 0u8;
            if m.solid {
                f |= 1;
            }
            if m.opaque {
                f |= 2;
            }
            if m.blend {
                f |= 4;
            }
            if m.liquid {
                f |= 8;
            }
            if m.gravity {
                f |= 16;
            }
            if m.plant {
                f |= 32;
            }
            s[i] = f;
        }
    }
}

// ------------------------------------------------------------ world lifecycle

#[no_mangle]
pub extern "C" fn hua_world_new(seed: u32) -> *mut World {
    let w = Box::new(World::new(seed as u64));
    Box::into_raw(w)
}

#[no_mangle]
pub extern "C" fn hua_world_free(w: *mut World) {
    if !w.is_null() {
        unsafe { drop(Box::from_raw(w)) };
    }
}

#[no_mangle]
pub extern "C" fn hua_world_set_player(w: *mut World, x: i32, z: i32) {
    if let Some(w) = unsafe { w.as_mut() } {
        w.set_player(x, z);
    }
}

#[no_mangle]
pub extern "C" fn hua_spawn(w: *mut World, out: *mut i32) {
    if let Some(w) = unsafe { w.as_ref() } {
        if !out.is_null() {
            unsafe {
                *out = w.spawn.0;
                *out.add(1) = w.spawn.1;
                *out.add(2) = w.spawn.2;
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn hua_height(w: *mut World, x: i32, z: i32) -> i32 {
    match unsafe { w.as_ref() } {
        Some(w) => w.height_at(x, z),
        None => 0,
    }
}

// ------------------------------------------------------------ accessors

#[no_mangle]
pub extern "C" fn hua_get_block(w: *mut World, x: i32, y: i32, z: i32) -> u16 {
    match unsafe { w.as_ref() } {
        Some(w) => w.get_block(x, y, z),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_set_block(w: *mut World, x: i32, y: i32, z: i32, id: u16) -> u16 {
    match unsafe { w.as_mut() } {
        Some(w) => w.set_block(x, y, z, id),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_get_light(w: *mut World, x: i32, y: i32, z: i32) -> u8 {
    match unsafe { w.as_ref() } {
        Some(w) => w.get_light(x, y, z),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_get_temp(w: *mut World, x: i32, y: i32, z: i32) -> i32 {
    match unsafe { w.as_ref() } {
        Some(w) => w.get_temp(x, y, z) as i32,
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_ensure_chunk(w: *mut World, cx: i32, cy: i32, cz: i32) {
    if let Some(w) = unsafe { w.as_mut() } {
        w.ensure_chunk(cx, cy, cz);
    }
}

#[no_mangle]
pub extern "C" fn hua_relight(w: *mut World, cx: i32, cy: i32, cz: i32) {
    if let Some(w) = unsafe { w.as_mut() } {
        w.ensure_chunk(cx, cy, cz);
        w.compute_light_chunk(cx, cy, cz);
        if let Some(s) = slot_index_pub(cx, cy, cz) {
            w.dirty[s] = true;
        }
    }
}

#[no_mangle]
pub extern "C" fn hua_chunk_dirty(w: *mut World, cx: i32, cy: i32, cz: i32) -> i32 {
    match unsafe { w.as_ref() } {
        Some(w) => match slot_index_pub(cx, cy, cz) {
            Some(s) => w.dirty[s] as i32,
            None => 0,
        },
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn hua_clear_dirty(w: *mut World, cx: i32, cy: i32, cz: i32) {
    if let Some(w) = unsafe { w.as_mut() } {
        if let Some(s) = slot_index_pub(cx, cy, cz) {
            w.dirty[s] = false;
        }
    }
}

#[no_mangle]
pub extern "C" fn hua_tick(w: *mut World, n: u32) {
    if let Some(w) = unsafe { w.as_mut() } {
        for _ in 0..n {
            w.step();
        }
    }
}

// ------------------------------------------------------------ meshing

/// Mesh a chunk into `out`. Returns the required byte count. If `cap` is smaller,
/// only `cap` bytes are written and the caller should retry with a larger buffer.
#[no_mangle]
pub extern "C" fn hua_mesh_chunk(w: *mut World, cx: i32, cy: i32, cz: i32, out: *mut u8, cap: usize) -> usize {
    let w = match unsafe { w.as_mut() } {
        Some(w) => w,
        None => return 0,
    };
    w.ensure_chunk(cx, cy, cz);
    let data = mesh::mesh_chunk(w, cx, cy, cz);
    let n = data.len();
    if !out.is_null() {
        let m = n.min(cap);
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), out, m);
        }
    }
    n
}

// ------------------------------------------------------------ persistence

#[no_mangle]
pub extern "C" fn hua_save(w: *mut World, out: *mut u8, cap: usize) -> usize {
    let w = match unsafe { w.as_ref() } {
        Some(w) => w,
        None => return 0,
    };
    let data = w.save();
    let n = data.len();
    if !out.is_null() {
        let m = n.min(cap);
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), out, m) };
    }
    n
}

#[no_mangle]
pub extern "C" fn hua_load(w: *mut World, ptr: *const u8, len: usize) -> i32 {
    let w = match unsafe { w.as_mut() } {
        Some(w) => w,
        None => return 0,
    };
    if ptr.is_null() {
        return 0;
    }
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    if w.load(bytes) {
        1
    } else {
        0
    }
}

/// A deterministic hash of the resident world (for save/load verification).
#[no_mangle]
pub extern "C" fn hua_world_hash(w: *mut World) -> u64 {
    let w = match unsafe { w.as_ref() } {
        Some(w) => w,
        None => return 0,
    };
    let mut h: u64 = 0xcbf29ce484222325;
    for c in w.chunks.iter().flatten() {
        for i in 0..world::CHUNK_VOL {
            h ^= c.blocks[i] as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

#[inline]
fn slot_index_pub(cx: i32, cy: i32, cz: i32) -> Option<usize> {
    let lx = cx + WCX / 2;
    let lz = cz + WCZ / 2;
    if lx < 0 || lx >= WCX || lz < 0 || lz >= WCZ || cy < 0 || cy >= WCY {
        return None;
    }
    Some(((lz as usize) * (WCX as usize) + (lx as usize)) * (WCY as usize) + (cy as usize))
}
