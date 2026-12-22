# Hua — engine

Status: **plan.** The technical layer under [`GENESIS.md`](GENESIS.md) and
[`GAME-DESIGN.md`](GAME-DESIGN.md). Concrete modules, data layouts and the boundary. No code.

## 1. Constraints inherited, not chosen

| Constraint | Consequence |
| --- | --- |
| Zero external crates (crates.io unreachable) | All math, noise, RNG, serialisation are hand-written and small. |
| `wasm32-unknown-unknown`, `std` | `Vec`/`String`/`Box` available; no threads, no fs, no net. |
| No `wasm-bindgen` | The JS boundary is hand-written `extern "C"` functions over wasm linear memory. |
| Determinism (Law 8) | Seeded RNG; integer tick; no `HashMap` iteration in the kernel; no wall clock. |
| Potato-first (Law 6) | Only the active bubble simulates; mesh only dirty chunks. |
| Zero binary assets (R1) | The atlas is generated at boot; no textures shipped. |

## 2. The dependency graph

```
L0 math · rng · noise · blocks · material table
 └─ L1 world · chunk store · clock · save/load
     └─ L2 worldgen · mesher
         └─ L3 simulation (heat · fire · flow · gravity · growth)
             └─ L4 ABI (C-ABI exports)
web/ (TS) is a separate tree; it imports only the ABI.
```

A layer may only import from below. The kernel never draws; the renderer never simulates.

## 3. Data layout

### 3.1 World and chunks

- World height **128**; chunk footprint **16 × 16**; chunk height **16** → 8 chunk-columns tall.
- A chunk is a struct of flat arrays (no per-block objects):

```rust
pub struct Chunk {
    pub blocks: [u16; 16*16*16],   // block id, 0 = air
    pub light:  [u8;  16*16*16],   // 0..15
    pub temp:   [i16; 16*16*16],   // temperature in K, offset by 1024
    pub data:   [u8;  16*16*16],   // per-id payload (water level, fire age, growth stage, …)
    pub dirty:  bool,
}
```

- The world is a fixed-capacity map from `ChunkPos` to `Chunk`, indexed by a deterministic hash of
  the coordinates (no address-ordered iteration). Resident radius is a runtime setting.
- Block ids are `u16`; air is 0. The material table is a `static` array of `Material` rows.

### 3.2 Material table

One `Material` per block id (see [`GENESIS.md`](GENESIS.md) §2). `static MATERIALS: [Material; N]`.
A new block is a new row — never a new code path.

## 4. Determinism

| Rule | Enforcement |
| --- | --- |
| Seeded RNG only | One counter-based RNG (e.g. Philox4x32 or a splitmix64 stream), seed in the world state. |
| No hash-order dependence | No `HashMap` in the kernel; indexed structures only. |
| Time is an argument | `tick: u64`; no `Instant::now`. |
| Fixed tick | Simulation advances in whole ticks; rendering presents the last state. |
| Same seed + same inputs ⇒ same world | Gate: generate a world twice from one seed and compare a hash. |

Post-slice, this becomes a golden hash (native vs wasm) as in odderon.

## 5. Worldgen

Deterministic from the seed, in this order:

1. **Heightmap** — value/fBm noise over the chunk footprint; continents, hills, plains, oceans.
2. **Strata** — stone below, dirt, sand near water, bedrock at the bottom.
3. **Caves** — 3-D noise threshold; carved air.
4. **Ores** — noise-seeded veins by depth band.
5. **Water** — fill below sea level.
6. **Flora** — trees and plants by biome + moisture + light, grown from the growth rule (not placed).

A chunk is generated on demand when it enters the resident radius; generation is pure from
`(seed, chunk pos)`.

## 6. Mesher

Per chunk, on demand, into an interleaved vertex buffer:

```
[ px, py, pz,  nx, ny, nz,  u, v,  r, g, b, a ]   // 12 × f32 = 48 B/vertex
```

1. For each non-air cell, for each of the 6 faces: if the neighbour is air or transparent (and not
   the same transparent block), emit a quad (4 vertices, 6 indices).
2. **UV** from the material's atlas tile and the face direction.
3. **Colour** = baked AO × light level × material tint.
4. **AO**: for each vertex, sample side1/side2/corner occupancy and apply the standard 0..3 darkening.
5. **Light**: combine skylight (per-column flood from above) and block light (BFS from emissive
   cells within a radius), 4 bits each.

Output is written into a caller-provided buffer (see §8) and uploaded with one `gl.bufferData` per
chunk. Transparent blocks (water) go into a second buffer/pass.

**Reserve lever:** greedy meshing (merge coplanar same-material faces) if per-face misses budget.

## 7. Simulation systems

All systems are transitions over the active bubble, evaluated on the fixed tick. Each is a function
of a cell and its neighbours; none is scripted and none knows about a player.

| System | State | Transition |
| --- | --- | --- |
| **Gravity** | granular solids (sand, gravel) | If the cell below is air or liquid, move down. |
| **Flow** | water, lava | Move down; else spread sideways up to N cells. Lava is slower and hotter. |
| **Heat** | `temp[]` | Double-buffered diffusion: `T' = T + k·Σ(Tn − T)`; sources add, space/sky removes. |
| **Phase** | block id + temp | Cross `boil_point` → steam; cross `melt_point` → liquid; cool → solid. |
| **Fire** | FIRE id + `data[]` age | Ignite flammable neighbours; consume fuel; emit heat + light; die without fuel or in water. |
| **Growth** | seed/plant id + `data[]` stage | Given light + water + soil, advance a stage; at the last stage, spread a seed. |

The active bubble is the set of chunks within `SIM_RADIUS` of the player; everything else is frozen.
This is the hierarchical-simulation principle: *compute the right things at the right resolution.*

## 8. The JS↔WASM boundary

The kernel exports a flat C ABI. No callbacks; TS calls Rust, Rust returns scalars or writes into a
caller buffer.

```rust
#[no_mangle] pub extern "C" fn hua_alloc(n: usize) -> *mut u8;
#[no_mangle] pub extern "C" fn hua_free(p: *mut u8, n: usize);
#[no_mangle] pub extern "C" fn hua_world_new(seed: u32) -> *mut World;   // opaque
#[no_mangle] pub extern "C" fn hua_world_free(w: *mut World);
#[no_mangle] pub extern "C" fn hua_tick(w: *mut World, ticks: u32);
#[no_mangle] pub extern "C" fn hua_get_block(w: *mut World, x: i32, y: i32, z: i32) -> u16;
#[no_mangle] pub extern "C" fn hua_set_block(w: *mut World, x: i32, y: i32, z: i32, id: u16);
#[no_mangle] pub extern "C" fn hua_mesh_chunk(w: *mut World, cx: i32, cy: i32, cz: i32,
                                              out: *mut u8, cap: usize) -> usize;
#[no_mangle] pub extern "C" fn hua_save(w: *mut World, out: *mut u8, cap: usize) -> usize;
#[no_mangle] pub extern "C" fn hua_load(w: *mut World, ptr: *const u8, len: usize);
#[no_mangle] pub extern "C" fn hua_world_hash(w: *mut World) -> u64;
```

Pattern for buffers:

```
ptr = hua_alloc(cap)
len = hua_mesh_chunk(w, cx, cy, cz, ptr, cap)
view = new Uint8Array(wasm.memory.buffer, ptr, len)   // create immediately
copy = view.slice()                                    // detach from wasm memory
gl.bufferData(gl.ARRAY_BUFFER, copy, gl.STATIC_DRAW)
hua_free(ptr, cap)
```

Because `hua_alloc` may grow wasm memory (detaching old `ArrayBuffer`s), the view is created
immediately after the call that returns the pointer and before any other allocation.

## 9. Renderer (web/)

- **One terrain shader**: interleaved attribute layout above; samples the atlas; applies fog and a
  small grade; outputs sRGB-ish colour.
- **One sky shader**: full-screen; gradient + sun/moon + cloud deck.
- **One water shader**: transparent pass, simple animated normal/foam.
- **One particle shader**: GL points.
- **Camera**: perspective; frustum; chunk AABB culling.
- **Atlas**: generated at boot on a canvas; one 1024² texture; NEAREST filtering (crisp texels) with
  a small margin to avoid bleeding.

## 10. Player and input

- AABB (0.6 × 1.8 × 0.6) with swept collision against the voxel grid, axis by axis.
- Walk, jump, gravity; creative fly on double-tap.
- Voxel raycast (Amanatides–Woo DDA) up to ~6 m for break/place.
- Pointer Lock on desktop; touch joystick + look-drag + buttons on mobile.

## 11. Persistence

- Save = `seed` + `tick` + player state + the deltas of every modified chunk (not the whole world).
- Stored in IndexedDB; the world is reconstructed by regenerating from the seed and applying deltas,
  which keeps saves small and exact.
- A save is a reading of the state, not a dump of it — the same principle as odderon's kilobyte saves.

## 12. Tests (what proves the engine)

| Test | Instrument |
| --- | --- |
| Same seed ⇒ identical world | `hua_world_hash` equality. |
| Mesher emits only exposed faces | quad count vs a brute-force reference. |
| AO is symmetric | swap two chunks; AO unchanged. |
| Fire spreads and dies | a controlled box of wood; assert burnout. |
| Water finds its level | a controlled basin; assert equal level. |
| Phase change | heat water to steam; cool lava to stone. |
| Save/load round-trip | `hua_world_hash` before == after. |
