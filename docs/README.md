# Hua — documentation index

**Hua** is a browser voxel universe in which a *finite set of material primitives* generates an
*effectively unbounded* set of emergent behaviours. The original brainstorm is
[`READTHIS.md`](../READTHIS.md); the reference project whose discipline we borrow is
[`c4us4l1ty/odderon`](https://github.com/c4us4l1ty/odderon) (see [`REFERENCE.md`](REFERENCE.md)).

This folder is the **plan of record**. It is written in the odderon house style: a document may not
describe a file as existing unless it is tracked; a number without a unit and a test is decoration;
and when two documents disagree, [`DECISIONS.md`](DECISIONS.md) decides.

## Reading order

| # | Document | What it is | Authority |
| --- | --- | --- | --- |
| 1 | [`VISION.md`](VISION.md) | The thesis, the flywheel, Hua's laws, the architecture shape. | Vision & non-negotiables. |
| 2 | [`GENESIS.md`](GENESIS.md) | The minimum kit: the primitives, the material ontology, and **what may be authored at all**. | What the engine is allowed to contain. |
| 3 | [`GAME-DESIGN.md`](GAME-DESIGN.md) | The playable slice, the loop, the pillars, and the 3-day block ladder. | Gameplay & build order. |
| 4 | [`ENGINE.md`](ENGINE.md) | The renderer, the mesher, the simulation systems, and the Rust↔TS boundary. | How the world computes and draws. |
| 5 | [`PERFORMANCE.md`](PERFORMANCE.md) | The potato/Android baseline, the frame budget, and the techniques that buy it. | All performance claims. |
| 6 | [`ART-DIRECTION.md`](ART-DIRECTION.md) | The look as built: the reference image, light, air and the zero-asset rule. | The look. |
| 7 | [`BUILD-PLAN.md`](BUILD-PLAN.md) | The toolchain, the Day 1–3 milestones, the increment loop, and the risks. | Process & schedule. |
| 8 | [`DECISIONS.md`](DECISIONS.md) | The authority table and the register of closed/open contradictions. | Resolves disagreements. |
| 9 | [`REFERENCE.md`](REFERENCE.md) | Odderon's lessons and other sources. | Provenance of ideas. |
| 10 | [`PLAN-PHASE-3.md`](PLAN-PHASE-3.md) | The rung ladder for the climb past Phase 2, each rung with a gate. | Next-phase plan of record. |

## Status

**The slice is playable**: the Rust kernel in `crates/hua-core`, the TypeScript/WebGL2 client in
`web/`. The target date is 2026-12-25. The vision is **generative power with realism**; the current
kernel is a physically grounded slice with explicitly recorded discretisation and game calibrations,
not yet an exact real-world simulator (see [`ENGINE.md`](ENGINE.md) §7).

- Build: `npm ci`, `npm run rust:install`, `npm run build:wasm`, then `npm run dev` or `npm run build`.
- Gates: `npm run typecheck`, `npm run check:policy`, `npm run check:native` (native physics,
  material, ledger, declaration and simulation tests), `npm run build:wasm`, `npm run check:physics`
  (physics ABI and reference readings), `npm run check:ledger` (conservation account books heat's
  energy/entropy and combustion's chemical potential), `node tools/kernel-smoke.mjs`,
  `node tools/closure-smoke.mjs` (table-generated closure battery + soak), `node tools/select-smoke.mjs`
  (SELECT/MUX), `npm run check:program` (V10 data-table PROGRAM execution and persistence),
  `node tools/replay-smoke.mjs` (Proof-of-Transformation: record → seal → replay → same hash),
  `node tools/asks-smoke.mjs` (the Book's asks: progression rules), `node tools/perf-smoke.mjs`, and
  `node tools/golden.mjs` (native == wasm determinism) — all under `npm run gate`, and in CI
  (`.github/workflows/ci.yml`; [`DECISIONS.md`](DECISIONS.md) D18, D20–D32).
- **Not verified:** frame rate on the baseline hardware. Frames cost several times the first
  build's on the software rasterizer ([`PERFORMANCE.md`](PERFORMANCE.md) §7).
