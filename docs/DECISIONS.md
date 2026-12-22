# Hua — resolved contradictions and open decisions

**The single register of decisions.** When two documents disagree, the authority column decides and
the loser is corrected in the same commit. Do not add a reconciliation paragraph — delete the loser.

## 1. Authority by topic

| Topic | Authority |
| --- | --- |
| The vision, philosophy, non-negotiables | [`VISION.md`](VISION.md) |
| The minimum kit; what may be authored | [`GENESIS.md`](GENESIS.md) |
| Gameplay, loop, pillars, block ladder | [`GAME-DESIGN.md`](GAME-DESIGN.md) |
| Renderer, mesher, simulation, ABI | [`ENGINE.md`](ENGINE.md) |
| All performance claims and budgets | [`PERFORMANCE.md`](PERFORMANCE.md) |
| The look: palette, light ratios, atlas | [`ART-DIRECTION.md`](ART-DIRECTION.md) |
| Process, toolchain, schedule | [`BUILD-PLAN.md`](BUILD-PLAN.md) |
| Provenance of ideas | [`REFERENCE.md`](REFERENCE.md) |
| Disagreements | this file |

## 2. Closed decisions (verified or chosen)

| # | Decision | Why / evidence |
| --- | --- | --- |
| D1 | **Rust is the simulation language.** The kernel is `wasm32-unknown-unknown`. | Determinism, `no_std`-style discipline, auditable source; the user's explicit request; odderon's precedent. |
| D2 | **Zero external crates.** | `crates.io` is unreachable from the sandbox (verified). The JS boundary is hand-written. Also odderon's position. |
| D3 | **Local compile via `@rustbin` is the compiler of record.** | Verified 2026-12-22: `rustc 1.88.0`, `cargo 1.88.0`, `rust-std` for `wasm32-unknown-unknown`; a module was built and executed in Node. |
| D4 | **The renderer is TypeScript + raw WebGL2, no engine.** | A voxel renderer needs ~4 shaders; a scene graph is dead weight. No `three.js`. |
| D5 | **Zero binary assets; the texture atlas is generated at boot.** | Potato memory budget; odderon's R1; also avoids licence risk. |
| D6 | **The slice is the scope.** The full vision is not attempted. | Three days; the ladder in [`GAME-DESIGN.md`](GAME-DESIGN.md) §2 is the scope. |
| D7 | **Outcomes are never authored.** Trees grow; fire spreads; water flows. | The thesis. An outcome that fails to emerge is a bug in the kit. |
| D8 | **The wasm artifact is build output and is git-ignored.** | A checkout rebuilds it with `npm run rust:install && npm run build:wasm`. |

## 3. Decisions closed 2026-12-22 (user selection)

| # | Question | Decision | Evidence |
| --- | --- | --- | --- |
| **Q1** | **Stack.** | **A — Rust core + TypeScript/WebGL2.** Rust kernel (worldgen, materials, simulation, meshing) → `wasm32-unknown-unknown`; TS + raw WebGL2 renderer/UI/input; zero external crates; one-way pointer+length boundary. | User selected `rust_ts`. Toolchain verified locally. |
| **Q2** | **Scope.** | **Full slice H0–H9.** Worldgen, FPS controls, mining/building, fire/water/heat/phase/gravity, plant growth, day/night, saving, mobile + menus. | User selected `full`. |
| **Q3** | **Art.** | **Cool painterly, procedural atlas.** Procedural atlas generated at boot; slate-blue atmosphere, deep green life, one warm accent; baked AO + fog; zero binary assets. | User selected `painterly`; reference frame measured (see [`ART-DIRECTION.md`](ART-DIRECTION.md) §0). |
| **Q4** | **CI.** | **Local `@rustbin` only, for now.** No GitHub Actions gate during the 3-day window; revisit after the slice ships. | User selected `local`. |
| **Q5** | **Save location.** | **IndexedDB** for chunks/world, **localStorage** for settings. | Chosen by the agent (minor); recorded for completeness. |

## 3b. Open decisions (non-blocking)

| # | Question | Note |
| --- | --- | --- |
| Q6 | Render distance default | 4 chunks (9×9 columns); adjustable in settings. |
| Q7 | World height | 96 (6 chunks of 16). |
| Q8 | Whether to add a golden-hash determinism gate | Post-slice, if replay sharing is wanted. |

## 4. Contradictions left open on purpose

- **"DLSS5-level graphics" vs Intel UHD.** DLSS requires RTX; it is not attainable on the baseline.
  The honest target is the ArdaCraft *look* (warm painterly) at 60 fps, reached with baked AO, a
  procedural atlas and a small grade. Recorded rather than pretended.
- **Full simulation vs three days.** The vision is a multi-year project; the slice is ~1 % of it.
  The slice is what ships; the vision is what guides it.

## 5. Adding to this page

One row per decision, with the evidence. A decision without evidence is a wish. When a document and
this page disagree, this page wins and the document is corrected in the same commit.
