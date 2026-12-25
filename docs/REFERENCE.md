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
| **Conservation books and compensated sums.** Energy/mass/entropy books, with named causes for open terms. | Minimal ledger and compensated sum are implemented and tested, but not wired into every simulation transition. |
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

## 6. Physics increment verification (2026-12-25)

| Claim | Method | Result |
| --- | --- | --- |
| Provenance and physical reference models | `npm run check:native` | 19 native tests pass, including ISA boundaries, solar quadrants, radiation, thermal ordering, SI face conservation/stability and ledger refusals. |
| Material SI table | Native table tests + `npm run check:physics` | All 27 rows have explicit provenance; legacy gameplay rows remain unchanged. |
| Read-only WASM readings | Release build + `tools/physics-smoke.mjs` | Atmosphere, solar, material, thermal and radiation ABI checks pass. |
| SI heat integration | Native conservation/stability tests + kernel/closure smoke | Equal-and-opposite capacity-weighted exchange, six-neighbour stability, sub-kelvin accumulation and HUA3 temperature reset pass; the intentional golden is `480997ddec6f82d4`. |
| Deterministic world behavior | `npm run gate` | TypeScript, R1–R7, 19 native tests, WASM build, kernel smoke, closure (90), replay, asks, performance and golden all pass. Current soak is `97749fd239b705ef`; replay state/player are `45b8f84b0dd5d944`/`f63ccaaf8260ac6f`. |
