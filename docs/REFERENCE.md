# Hua — reference and provenance

Status: **provenance of ideas.** What was taken from where, and what was verified first-hand.

## 1. `c4us4l1ty/odderon` (Helicity) — the discipline we borrow

A browser aerospace simulator: Rust→WASM kernel, zero external crates, deterministic, with a large
design-document set. Read in this session: `docs/README.md`, `AGENT-BRIEFING.md`, `GENESIS.md`,
`PERFORMANCE.md`, `ART-DIRECTION.md`, `ART-DIRECTION-ADVICE.md`, `REFERENCE-PROJECTS.md`,
`IMPLEMENTATION.md`, `VISION.md`, `DETERMINISM.md`, `GRAPHICS.md`, `DECISIONS.md`, `BUILD-PLAN.md`,
`ROADMAP.md`, `GAME-DESIGN-BIBLE.md` (§17), `IMPORTANT-1.md`/`IMPORTANT-2.md` (headers).

What Hua takes from it:

| Idea | How Hua uses it |
| --- | --- |
| **One state, many readings.** A player-visible number is a reading of the state, or it does not exist. | The kernel owns the world; the renderer only reads it. |
| **Provenance is a type, not a comment.** `Measured`, `Defined`, `Derived`, `Assumed`, `Unknown`, with uncertainty and source metadata. | Implemented in `physics.rs`; `Mat::physical` carries the same categories for material rows. Current bulk values are labelled `Assumed`, not measurements. |
| **The 1976 U.S. Standard Atmosphere layer model.** Hydrostatic pressure, ideal-gas density and a declared validity range. | Implemented as read-only `hua_standard_atmosphere`; native tests pin sea level, layer boundaries and the upper limit. It is not local weather. |
| **Thermal quantities in SI.** `α = k/(ρ·cp)`, Stefan–Boltzmann radiation and heat capacity. | Arithmetic thermal helpers and read-only exports are implemented; the heat solver uses SI density, specific heat and conductivity in an energy-conserving face law. The legacy zero-conductivity gas rows retain a separately declared game-scale multiplier. |
| **Earth's surface environment.** Somigliana normal gravity on WGS 84 plus the free-air correction; boiling and saturation lines from integrated Clausius–Clapeyron; the Magnus humidity ceiling, dew point and ice under pressure. | Implemented as read-only `hua_surface_env` (stride 6, altitude-declared 0–5 km) and standalone `surface_gravity_ms2`/`boiling_point_k`/`humidity_saturation_pressure_pa`/`relative_humidity`/`dew_point_k`/`ice_melting_k`, each with declared ranges and refusals. **The boiling line is consumed by the game (D35):** the scene declares 1 voxel = 1 m and an absolute altitude of 1 400 m, and the vaporisation plateaus (`deposit_latent`/`phase_completed`/`transition_near`) ride the water Clapeyron slope through the committed `BOIL_WATER_K` band table (re-derived from the live ISA + Clapeyron functions by a native test); in the valley water boils at 368 K. Fusion lines are pressure-independent and un-shifted; Magnus/dew-point meanwhile have no consumer — wiring them is a law's decision, not decoration. Sun geometry, irradiance and colour deliberately stay at the D25 readings. It is not local weather. |
| **Conservation books and compensated sums.** Energy/mass/entropy books, with named causes for open terms. | The heat solver's face exchange books `+q`/`-q` and entropy; combustion books closed (ENERGY +q / CHEMICAL -q, `net + chemical == 0`, D32); lava's `declared source`, the flame's neighbour warm and `radiated light`, the declared gas step and the numerical clamps are OPEN under named causes (`ledger.rs`, `tools/ledger-smoke.mjs`). Latent heat is in the rows (D28); per-row combustion enthalpy is not and is named as future work blocked on a declared voxel mass. |
| **Closure against published values.** Compare the kernel with an independent reference and print misses. | Native reference tests and `tools/physics-smoke.mjs` cover atmosphere, solar, thermal and radiation readings alongside the existing table closure battery. |
| **The block ladder.** Each rung is playable and judged by playing it. | [`GAME-DESIGN.md`](GAME-DESIGN.md) §2. |
| **Zero external crates; hand-written boundary.** | [`BUILD-PLAN.md`](BUILD-PLAN.md) §2, [`ENGINE.md`](ENGINE.md) §8. |
| **`@rustbin` supplies Rust from npm.** | Verified locally; the compiler of record. |
| **Determinism rules** (seeded RNG, no hash order, time as argument). | [`ENGINE.md`](ENGINE.md) §4. |
| **Trade bandwidth for ALU; no shadow maps; no post chain.** | [`PERFORMANCE.md`](PERFORMANCE.md). |
| **Grade to the reference histogram, not to taste.** | [`ART-DIRECTION.md`](ART-DIRECTION.md) §6. |
| **A document may not describe a file as existing.** | This folder's house rule. |
| **"A number that has not been measured is a hypothesis."** | [`BUILD-PLAN.md`](BUILD-PLAN.md) §3. |
| **A pixel budget:** frame cost is nearly linear in pixels (from its old renderer, in git history). | `Renderer.setResolution`, [`PERFORMANCE.md`](PERFORMANCE.md) §2. |
| **GPU frame timing without `gl.finish()`** (same source). | `web/src/gpu-timer.ts`, the `?fps` overlay. |

Hua **does take the physical discipline**, because the corrected vision is generative power *with*
realism: units and provenance, measured constants, standard atmosphere, thermal laws and conservation
checks are applicable at voxel scale. It does **not** take odderon's QED/periodic-table solver,
orbital mechanics, zero-UI doctrine (a browser game needs a hotbar), or renderer drawing method
(analytical reconstruction is a different paradigm from a voxel mesher). Those exclusions are about
scope and architecture, not a rejection of physics.

## 2. ArdaCraft — the first visual reference (superseded)

<https://modrinth.com/modpack/ardacraft/gallery> (gallery), <https://modrinth.com/modpack/ardacraft>
(page). Read from the page text only:

- A Lord of the Rings Middle-earth recreation in Minecraft.
- Content mods: **Conquest Reforged** (high-detail realistic blocks) and **Create**.
- Shader: **Bliss**, edited for saturation and shading.
- The look: warm, saturated, painterly, lush, lived-in.

Hua no longer follows it: see [`DECISIONS.md`](DECISIONS.md) D9 and [`ART-DIRECTION.md`](ART-DIRECTION.md).

## 3. Other references worth keeping

| Project | What it demonstrates |
| --- | --- |
| `MatthewJBarnett/cosmos` | 1:1-scale universe in WebGL2, zero dependencies, no build step. |
| `SurceBeats/Atlas` | Procedural universe from one seed; "nothing is stored… always the same when you come back". |
| Kitten Space Agency | The material-readability floor: structure + real specular. |
| Ghost of Yōtei | The "living painting" stretch target (limited palette, dramatic light, constant ambient motion). |
| Minecraft / redstone | The substrate-not-content thesis. |

## 4. Physical reference records

| Quantity / model | Record used by `physics.rs` | Scope and caution |
| --- | --- | --- |
| SORCE/TIM total solar irradiance | Kopp & Lean (2011), DOI `10.1029/2010GL045777`: 1360.8 ± 0.5 W m⁻² during the 2008 solar minimum | A solar-minimum reference at 1 AU, not a current or annual-mean measurement. The preserved draft's “Kopp 2016” label was wrong and has been corrected. |
| IAU nominal solar values | IAU 2015 Resolution B3 / Prša et al. (2016): luminosity 3.828e26 W, radius 6.957e8 m, effective temperature 5772 K | Nominal conversion values, not new SI defining constants or a substitute for an ephemeris. |
| 1976 U.S. Standard Atmosphere | Geopotential layer model, dry air, hydrostatic pressure and ideal-gas density | Valid only through 84.852 km geopotential; it is a reference atmosphere, not weather. |
| Material bulk properties | Current rows in `blocks.rs` | Mostly declared `Assumed` game bulk calibrations with uncertainty; they are not represented as a sourced measurement dataset. |

## 5. Verification log (historical, 2026-12-22)

| Claim | Method | Result |
| --- | --- | --- |
| `@rustbin` provides a working `rustc` | `npm install @rustbin/rustc-1.88.0-…`; `rustc --version` | `rustc 1.88.0 (6b00bc388 2025-06-23)` |
| `cargo` works | `npm install @rustbin/cargo-1.88.0-…`; `cargo --version` | `cargo 1.88.0 (873a06493 2025-05-10)` |
| `wasm32-unknown-unknown` target builds | `cargo build --release --target wasm32-unknown-unknown` | success, 594 B wasm |
| The wasm executes | Node `WebAssembly.instantiate` | `add(2,3) = 5`; exports `memory, add, bump` |
| `crates.io` is reachable | `cargo build` with a dependency | **fails** (TLS error) |
| `static.rust-lang.org` is reachable | `curl` | **fails** (TLS error) |
| GitHub Actions exists for this repo | `gh api …/contents/.github/workflows` | 404 (no workflow yet); settings unreadable by the token |

## 6. Phase-2 increment verification (2027-01-01, on top of the 2026-12-25 physics work)

| Claim | Method | Result |
| --- | --- | --- |
| Provenance and physical reference models | `npm run check:native` | 66 native tests pass, including ISA boundaries, solar quadrants, radiation, thermal ordering, SI face conservation/stability, ledger refusals, latent-heat plateau tests, the surface-environment readings and the committed boil table vs live physics. |
| Material SI table | Native table tests + `npm run check:physics` | All 30 rows have explicit provenance; the control rows are named `game-control-primitive-*-approximation`, not measurements. |
| Read-only WASM readings | Release build + `tools/physics-smoke.mjs` | Atmosphere, solar, material, thermal and radiation ABI checks pass. |
| SI heat integration | Native conservation/stability tests + kernel/closure smoke | Equal-and-opposite capacity-weighted exchange, six-neighbour stability, sub-kelvin accumulation and HUA3 temperature reset pass. |
| Conservation account | `npm run check:ledger` (in gate + CI) | Golden scenario native==wasm: `df893d89527a6fb8`, 1,013,379 faces (4 substeps booked), 2,050 OPEN terms, 0 refusals; closed-book net +897.6 MJ balanced by chemical -897.6 MJ (`net + chemical == 0` bitwise in both targets). |
| Information primitives | Native pulse/gate/latch/counter tests + closure table battery | `脉` pulse level thins per cell, `灯` answers one, `门` opens at two, `闩` holds its bit across pulses (D33), `计` divides the pulse rate by four (D42); the level is saved/hashed; closure 95 cases; current soak `50d8d10c774c15eb`. |
| Latent-heat phase change | Native plateau/bill tests + closure battery | Phase flips are billed and pinned at the plateau; a lava cell pays an ice block's fusion bill (end-to-end test); STONE-dropped-lava cannot slide for free. |
| Finite fire store | Native flame-lifetime test + release-law tests + gate | A flame charged 6.0e5 J ends as SPENT once its store is empty — never sooner, never immortal; the burn's heat is a closed CHEMICAL→ENERGY transfer since D32 (the open `fire store` lens is gone; light leaves as declared OPEN `radiated light`). |
| Combustion chemical energy, closed | Native full-burn test + ledger smoke | `kindle` first heat and the flame's own plateau hold books ENERGY +q / CHEMICAL -q; a lava-kindled flame burns out inside a sealed stone room with `net + chemical == 0` to 1e-6 J and zero refusals (D32). Named leftovers: `radiated light`, neighbour `flame` warm, lava `declared source`. |
| Substepped heat | Native suite + gate | The heat pass runs 4 substeps/tick with dt/4; stiffer faces behave honestly; the declared 1e5 time-scale stays a named `Assumed` (σ 5e4), not a measurement (D30). |
| Steam, exact | Native sealed-steam end-to-end test + gate | Its 1 K/tick thinning cools the exact temperature (the old path was a silent no-op); saturated steam condenses at 368 K once its bill is paid; dispersal above the plateau is booked (D31). Golden re-baselined `97b163fd1468c2e6` → `b03fbe0812306db1` for the day/night breath (D36); `b03fbe0812306db1` → `3afa7b5da3331a7b` for the albedo sun term and the filmed `data` bytes (D37); `3afa7b5da3331a7b` → `3b3afc7bc9472e6e` for per-fuel stores (D38); `3b3afc7bc9472e6e` → `11728459cacbe245` for the derived water row (D39); `11728459cacbe245` → `5c2f3b7dfaad16b5` for the derived steam row (D40). |
| Deterministic world behavior | `npm run gate` | TypeScript, R1–R7, 107 native tests, WASM build, physics ABI smoke, ledger smoke, kernel/tree smoke, closure (95), replay, asks, performance and golden all pass. Current golden is `b9c4f9fdbfa30fdf`; soak is `50d8d10c774c15eb`; replay state/player are `ac07576a5af67a88`/`f63ccaaf8260ac6f`. |
| Soil, moisture and competition (V5, D59) | Native growth gates + real-WASM soil ABI/HUA5 round trip | Separate fertility/moisture arrays; light/water/soil/temperature gate; adjacent-water uptake; bare stone refused; HUA3/HUA4 compatibility and HUS1 bytes preserved. Golden moved `5c2f3b7dfaad16b5` → `1c28803133668883`; ledger unchanged `e54a8d894ee92d78`. |
| Seed → complete tree (V6, D60) | Native growth/save/chunk-edge tests + real-WASM tree/determinism/worldgen smoke | Both deterministic spruce and broadleaf shapes grow through the persisted plant stages; sterile plots stay bare, unloaded/blocked crowns wait, and only the seven composed arrival trees are generated. HUA3/HUA4/HUA5 and HUS1/HUS2 remain readable; old sparse deltas use the V6 baseline (D60). |
