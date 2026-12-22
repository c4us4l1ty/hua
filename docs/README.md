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
| 6 | [`ART-DIRECTION.md`](ART-DIRECTION.md) | The look: the ArdaCraft reference, palette, light ratios, and the zero-asset rule. | The visual target. |
| 7 | [`BUILD-PLAN.md`](BUILD-PLAN.md) | The toolchain, the Day 1–3 milestones, the increment loop, and the risks. | Process & schedule. |
| 8 | [`DECISIONS.md`](DECISIONS.md) | The authority table and the register of closed/open contradictions. | Resolves disagreements. |
| 9 | [`REFERENCE.md`](REFERENCE.md) | Odderon's lessons, the ArdaCraft reference, and other sources. | Provenance of ideas. |

## Status

**Planning. No game code exists yet.** The branch is `arena/ec93b648-hua`, base `main` at
`18485f2`. Today is 2026-12-22; the target is a playable slice by 2026-12-25.

**Verified this session (2026-12-22):**

- A local Rust→WASM toolchain **is** installable from npm (`@rustbin/*`), and it compiles, tests and
  builds for `wasm32-unknown-unknown` with **no network access to crates.io**. A built module was
  executed in Node. See [`BUILD-PLAN.md`](BUILD-PLAN.md) §2.
- `crates.io` and `static.rust-lang.org` are **unreachable** from this sandbox. Consequence:
  **zero external crates** in the Rust core (this is also odderon's position).
- GitHub Actions: no workflow exists in this repo yet, and the available token cannot read the
  Actions settings. CI is therefore **unverified** — see [`BUILD-PLAN.md`](BUILD-PLAN.md) §2.2.

## Open decisions (blocking the first commit)

Recorded in [`DECISIONS.md`](DECISIONS.md) §3. The short list:

1. **Stack** — Rust core (WASM) + TypeScript/WebGL2 renderer, zero external crates (recommended),
   versus a pure-TypeScript build.
2. **Scope** — the "full slice" (world + FPS + mining/building + fire/water/heat/phase + day/night +
   saving) versus a minimal world-builder.
3. **Art** — warm painterly (ArdaCraft-like) via a runtime-generated texture atlas, versus flat
   vertex colours.
4. **CI** — whether to add a GitHub Actions compile/lint gate (the user's experience is that a run
   can take ~30 min).
