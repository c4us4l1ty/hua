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

What Hua does **not** take: its physics (unnecessary for a voxel game), its zero-UI doctrine (a
browser game needs a hotbar), and its renderer's drawing method (analytical reconstruction is a
different paradigm from a voxel mesher).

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

## 4. Verification log (this session, 2026-12-22)

| Claim | Method | Result |
| --- | --- | --- |
| `@rustbin` provides a working `rustc` | `npm install @rustbin/rustc-1.88.0-…`; `rustc --version` | `rustc 1.88.0 (6b00bc388 2025-06-23)` |
| `cargo` works | `npm install @rustbin/cargo-1.88.0-…`; `cargo --version` | `cargo 1.88.0 (873a06493 2025-05-10)` |
| `wasm32-unknown-unknown` target builds | `cargo build --release --target wasm32-unknown-unknown` | success, 594 B wasm |
| The wasm executes | Node `WebAssembly.instantiate` | `add(2,3) = 5`; exports `memory, add, bump` |
| `crates.io` is reachable | `cargo build` with a dependency | **fails** (TLS error) |
| `static.rust-lang.org` is reachable | `curl` | **fails** (TLS error) |
| GitHub Actions exists for this repo | `gh api …/contents/.github/workflows` | 404 (no workflow yet); settings unreadable by the token |
