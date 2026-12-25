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
| Zero binary assets (R1) | Textures are generated at boot; none are shipped. |

## 2. The dependency graph

```
L0 math · rng · noise · blocks · material table
 └─ L1 world · chunk store · clock · save/load
     └─ L2 worldgen · mesher · far field · paintings · sounds
         └─ L3 simulation (heat · fire · flow · gravity · growth)
             └─ L4 play: player · view (streaming, culling, sky) · particles
                 └─ L5 ABI (C-ABI exports)
web/ (TS) is a separate tree; it imports only the ABI.
```

A layer may only import from below. The kernel never draws; the renderer never simulates.
`physics.rs` contains provenance types and arithmetic thermal helpers used by STATE, plus
solar/atmosphere/display reference models used by the ABI. STATE may reference the provenance
types and `thermal_diffusivity`/`sim_exchange_fraction`, but not the solar, atmosphere or display
models (the additional R1 guard in `ci/kernel-policy.sh`).

## 3. Data layout

### 3.1 World and chunks

- **256 × 256** blocks, **96** tall: 16 × 16 columns of 6 chunks of 16³ (`world.rs`).
- A chunk is flat arrays (no per-block objects): block id, light, integer temperature, a fractional
  heat residual, a per-id byte, and one bit per cell for matter the player shaped by hand.
- A column is generated and lit the first time it is needed, and stays resident.
- Block ids are `u16`; air is 0. The material table is a `static` array of `Mat` rows.

### 3.2 Material table

One `Mat` per block id (see [`GENESIS.md`](GENESIS.md) §2 for the fields as built).
`static MATS: [Mat; N]` in `blocks.rs`. A new block is a new row — never a new code
path: the sim dispatches on the row's `kind`, and phase change, heat sources, spawn
temperatures and liquid pacing/spread are all read from the row ([`DECISIONS.md`](DECISIONS.md)
D19). Each row also has `physical`: four SI `Quantity` values with units, uncertainty and
provenance. `hua_material_physics_rows` is a separate read-only export; the legacy 24-i32 gameplay
row is unchanged. The heat solver uses the SI density, specific heat and conductivity for nonzero
legacy-conductivity rows; zero-conductivity gas rows use the explicitly declared game-scale gas
multiplier described in §7. Policy R7 fails the build if any field stops being read, so the table
cannot silently rot back into decoration.

## 4. Determinism

| Rule | Enforcement |
| --- | --- |
| Seeded RNG only | One counter-based RNG (e.g. Philox4x32 or a splitmix64 stream), seed in the world state. |
| No hash-order dependence | No `HashMap` in the kernel; indexed structures only. |
| Time is an argument | `tick: u64`; no `Instant::now`. |
| Fixed tick | Simulation advances in whole ticks; rendering presents the last state. |
| Same seed + same inputs ⇒ same world | Gate: generate a world twice from one seed and compare a hash (`tools/kernel-smoke.mjs`). |
| Native and wasm agree bit-for-bit on the state path | Golden gate: `tools/golden.mjs` runs `golden::scenario_hash` natively (`crates/hua-core/examples/golden.rs`) and in wasm (`hua_golden_hash`, same Rust code), and compares both with the committed `tools/golden.txt`. Bootstrapped 2026-12-24 at `67a5db64c87343ac`; re-bootstrapped for S1
(table-driven laws, [`DECISIONS.md`](DECISIONS.md) D19) at `d7181c2d705d9161`, and for the
SI heat/gravity/solar integration (D25) at `480997ddec6f82d4`. |
| Table and behaviour agree, and the sim is closed under its laws | Closure battery: `tools/closure-smoke.mjs` (`npm run check:closure`) generates spawn/phase/inert/source expectations from `hua_material_rows` and drives the real world; a seeded soak must reproduce its hash with ids, temperatures and events in bounds and no created bedrock ([`DECISIONS.md`](DECISIONS.md) D20). |
| A played session replays to the same world | Proof-of-Transformation: `tools/replay-smoke.mjs` (`npm run check:replay`) records a scripted session through the real step/hand/stream/tick path, seals it as a HUS1 scroll (quantized steps with per-frame tick counts, tick+frame-stamped edits, per-frame stream calls+reach, fly/respawn ops) under `hua_state_hash` + `hua_player_state_hash`, and replays it headlessly in a fresh world demanding both hashes; a tampered step and a mutated kernel law must both diverge. The Book of Transformations exports the same scroll from live play ([`DECISIONS.md`](DECISIONS.md) D21). |
| Knowledge becomes new matter | The Book's asks: `tools/asks-smoke.mjs` (`npm run check:asks`) pins the progression rules in `web/src/asks.js` — the starter set, six ask triples (from→to by cause) with their unlocks, once-only order-free completion, legacy-save migration by entry-proven completion, and starter ∪ unlockable = the hotbar palette exactly. The client dims locked slots; the kernel is untouched except the sand row's declared `melt 1100 → GLASS` ([`DECISIONS.md`](DECISIONS.md) D22). |
| The rules above are grep-enforced | `ci/kernel-policy.sh`, rules R1–R7 (R7: no dead `Mat` field), run locally (`npm run check:policy`) and in CI ([`DECISIONS.md`](DECISIONS.md) D18, D19). |

**Floats, classified (2026-12-24, D18).** Only code that can change stored state must agree
bit-for-bit across targets; everything else may differ in the last ulp harmlessly.

- **STATE** — worldgen, sim, light, save (`blocks.rs`, `noise.rs`, `save.rs`, `sim.rs`,
  `world.rs`): no host transcendentals and no `mul_add` (policy R1/R5), seeded integer
  hashing, `BTreeSet`-ordered worklists (R3). One grandfathered exception: the arrival
  track's `(dz * 0.45).sin()` in `world.rs`. Replacing it changes generated land, which
  breaks HUA3 saves ([`DECISIONS.md`](DECISIONS.md) D12); it must go away at the next
  worldgen/save-format change. Policy R1 exempts exactly that line and nothing else.
- **PRESENTATION / READ-ONLY PHYSICS** — `paint.rs`, `mesh.rs`, `view.rs`, `sky.rs`,
  `particles.rs`, and the solar/atmosphere/display functions in `physics.rs`: libm freely;
  deliberately not golden-covered. A differing last ulp changes pixels or a reference reading,
  not stored state. The provenance data and arithmetic thermal helpers are the only physics
  helpers allowed to be referenced from STATE.
- **BORDERLINE** — `player.rs` (f64 `sin`/`cos` over yaw/pitch): not exercised by the
  golden scenario. The transformation scroll (D21) logs quantized inputs (look to µrad,
  dt to µs) plus the tick count each frame ran, so a same-kernel replay reproduces the
  player bit-for-bit; cross-target agreement *through the player* is still not gated —
  golden covers the pure sim, replay covers the session, on one target at a time.

An intentional worldgen/sim/light change — or a change to the scenario in
`crates/hua-core/src/golden.rs` — changes the golden hash. Update `tools/golden.txt`
(`node tools/golden.mjs --update`) and say why in the same commit. An unintentional
change is a bug with a number attached.

## 5. Worldgen

As built (`world.rs`, `noise.rs`). Deterministic from the seed:

1. **Relief:** a river valley winding west to east, a long ridge to the south and a range to the
   north whose faces step into cliff bands, with spurs and a headland.
2. **The arrival:** a spot on the southern ridge, shaped into a meadow, with the composed first
   view ([`DECISIONS.md`](DECISIONS.md) D15).
3. **Columns:** bedrock, stone, dirt; turf, sand or gravel on top; bare rock where a drop
   exposes a face; caves kept underground; ore by depth; water to sea level 34.
4. **Trees:** spruces on a jittered 4-block grid, thinned by moisture, broadleaf in low groves;
   none on steep ground.

A column is generated purely from `(seed, column)`.

## 6. Mesher and far field

As built; the layouts are documented at the top of `mesh.rs` (vertex 20 B, grass tuft 12 B) and
`far.rs`.

- Per chunk, from a 20³ neighbour cache: exposed faces, with baked skylight, ambient occlusion,
  fire and lava glow, and the sun's horizons (`shade.rs`) per vertex.
- Light is two values a cell. Daylight is full above each column's highest opaque block and
  spreads two cells into covered space; fire and lava light loses a level with each block. Both
  cross chunk borders, and are worked out when a mesh first needs them.
- Natural matter is rounded (surface nets); collision and picking keep the plain grid. Crafted
  matter, matter set down by hand and holes dug by hand keep their edges.
- Foliage, plants and vapour are cards that face the camera; a flame is those plus two fixed
  crossed planes nested inside the billboard, so it has extent from the side; turf grows tufts.
- Solid indices list whole surfaces first, then cut-outs, so only the cut-out shader discards.
  Water, glass and vapour go in a second, blended buffer.
- **The far field** is built once per world: a coarse heightfield with a flat tree standing for
  each tree. Inside the walkable square it mirrors the voxels, column by column; beyond it is
  backdrop (D14).

**Reserve lever:** greedy meshing (merge coplanar same-material faces) if per-face misses budget.

## 7. Simulation systems

All systems are transitions over the active bubble, evaluated on the fixed tick. Each is a function
of a cell and its neighbours; none is scripted and none knows about a player.

| System | State | Transition |
| --- | --- | --- |
| **Gravity** | granular solids (sand, gravel) | If the cell below is air or liquid, move down. |
| **Flow** | water, lava | Move down; else spread sideways up to N cells. Lava is slower and hotter. |
| **Heat** | `temp[]` + `temp_residual[]` | SI finite-volume face exchange using `rho*cp` heat capacity and harmonic face conductance, with a six-neighbour stability limit. Equal and opposite energy is exchanged; a fractional residual accumulates small exchanges while the public temperature remains integer kelvin. Fire and lava hold their declared source temperature. |
| **Phase** | block id + temp | Water boils at 373 K; steam condenses at 368; ice and snow melt at 274; stone melts at 1500 and lava sets at 1150. |
| **Fire** | FIRE id + `data[]` age | Ignite flammable neighbours; consume fuel; emit heat + light; die without fuel or in water. |
| **Growth** | seed/plant id + `data[]` stage | Given light + water + soil, advance a stage; at the last stage, spread a seed. |

**Realism status — SI heat and standard-gravity movement are integrated; solar presentation remains
explicitly approximate.** `physics.rs` provides provenance types, exact SI definitions, sourced
measured constants, ISA-1976 atmosphere readings, solar geometry, a declared clear-sky approximation,
radiation, thermal-diffusivity helpers and a minimal conservation ledger. `Mat::physical` carries four
SI quantities per material, and native plus WASM tests cover their contracts.

The heat solver uses SI `rho*cp` capacity and conductivity in an energy-conserving face law. Its
`HEAT_TIME_SCALE` and voxel size are declared game calibrations, not a claim that one tick is a real
second or one voxel is a calibrated physical sample. The public state still rounds to integer kelvin;
the fractional residual is retained for accumulation and included in full-state/golden hashes, but
HUA3 deliberately resets temperature and residual on load. Rows whose legacy conductivity is zero
(air and steam) use a declared `GAS_HEAT_CONDUCTIVITY_SCALE` of `0.0004`; their SI conductivity
readings remain unchanged and the multiplier is a game approximation, not a measurement. The scene
uses latitude/day solar geometry and packed cardinal horizons with clear-sky/display approximations,
not local weather. The player uses standard gravity and a gravity-derived jump.

Plant growth is a rules model, not a biological simulator. The remaining integration work is:

1. replace bulk `Assumed` material values with sourced measurements where available, retaining
   `Unknown` where no defensible value exists;
2. wire the conservation ledger into actual transitions rather than leaving it as unused machinery;
3. replace the declared gas multiplier and integer-kelvin presentation with a finer, sourced model
   if the game budget and measurements justify it.

A tick works through a list, not the world: cells that changed and their neighbours, warm cells,
and the few blocks round the player. Whatever runs on a clock (lava, fire, steam, young plants)
puts itself back on the list, so it carries on wherever the player goes. The rest is at rest.
This is the hierarchical-simulation principle: *compute the right things at the right resolution.*

## 8. The JS↔WASM boundary

**Rust computes; TypeScript drives the browser.** The kernel holds the world and its laws, meshes,
light and saves, the player (`player.rs`), what the camera sees (`view.rs`: streaming, culling,
draw order and the light of the hour), particles, textures and sound samples. `web/` issues the
WebGL2 calls and owns the page, input, WebAudio playback and storage.

The boundary is a flat C ABI (`lib.rs`) with no callbacks. TypeScript calls Rust; Rust answers with
a scalar, writes into a caller's buffer, or returns a pointer into its own memory that is valid
until the next call.

```rust
hua_player_step(p, w, keys, look_dx, look_dy, dt) -> *const i32  // landed, stepped or splashed
hua_view_stream(v, w, x, z, reach) -> *const u32                 // next mesh to upload, or null
hua_view_frame(v, p, width, height, tod, reach, grass, forest_permille) -> *const u32  // what to draw
```

A frame is one block of words: matrices, camera and light, then the chunks to draw, nearest first,
and the far land's runs (layout at the top of `view.rs`). Meshes and textures go to the GPU straight
from wasm memory:

```
gl.bufferData(gl.ARRAY_BUFFER, heap.u8, gl.STATIC_DRAW, offset, length)
```

A call that allocates may grow wasm memory and detach the old views, so a view is taken after the
call that returns its pointer (`HuaKernel.heap` renews them).

## 9. Renderer (web/)

As built; all GLSL is in `web/src/shaders.ts`.

- One light and one air: sun, shadow and haze are settled per vertex.
- **Order:** voxel surfaces nearest first, cut-outs (alpha-to-coverage), grass (thinned with
  distance), the far field wherever no voxel column is drawn, the sky where nothing covered it,
  water/glass/vapour far to near, then particles. No screen pass.
- **Textures:** painted at boot by `paint.rs` (ground grain, sprite sheet, cloud), mipmapped,
  nearest-filtered up close.
- **Camera:** perspective; chunks and far tiles outside the frustum are skipped (`view.rs`).
- Multisampled default framebuffer.

## 10. Player and input

- AABB (0.6 × 1.8 × 0.6) with swept collision against the voxel grid, axis by axis (`player.rs`).
- Walk, jump, swim, gravity, a one-block step up; creative fly on F or its button.
- Voxel raycast (Amanatides–Woo DDA) up to 6 m for break/place.
- Pointer Lock on desktop; touch joystick + look-drag + buttons on mobile.

## 11. Persistence

- Save = `seed` + `tick` + player state + the deltas of every modified chunk (not the whole world).
- Format `HUA3`, stored in IndexedDB (localStorage if that fails); the world is reconstructed by
  regenerating from the seed and applying deltas, which keeps saves small and exact.
- A modified chunk is diffed against the chunk the seed grows. A quarter or less changed: a sparse
  record — a tag word where the coordinates would sit, the count, then `(index, cell)` pairs at
  4 bytes each. More than that: the dense record, unchanged since HUA3, so saves written before
  sparse deltas load exactly as written. A chunk changed and changed back writes nothing.
- The pristine chunk is regenerated once per modified chunk and then kept in memory (`pristine`):
  generation is seed-true, so it cannot go stale until a load reseeds the world, which clears it.
  The first save of a heavily built world pays the regeneration (190 ms at 810 chunks in a kernel
  probe); every save after diffs against memory (8 ms).
- A cell is 16 bits: its id, its age or pressure, whether the laws were still at work on it (so
  falling and burning resume), and whether hands shaped it.
- A save that does not read whole is refused and the world left as it was: cut short, of unknown
  matter, or with its player or spawn outside the world. Setting matter of an unknown kind is
  refused the same way. The page sets such a save aside before writing a new one, and says so at
  boot when storage will not answer at all. Saves happen on demand (`E`), when the tab hides or
  unloads, and automatically every 120 s if the world changed since the last one.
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
