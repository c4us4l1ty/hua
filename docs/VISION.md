# Hua — vision

Status: **the vision of record.** Adapted from [`READTHIS.md`](../READTHIS.md). Nothing here is a
promise about code; it is the target the code is judged against.

## 0. One sentence

> **Don't give players a universe containing an infinite number of things to build. Give them a
> universe containing a finite set of sufficiently powerful primitives from which an effectively
> unbounded number of things can emerge.**

The measure of success is **generative power with realism**: how much previously unanticipated
possibility the rules produce, *and* how faithfully those rules are grounded in physical science.
Realism here means the state is required to obey measured constants and explicit physical laws — not
a painted look. A beautiful simulation whose sun, materials, heat and light are invented is not Hua's goal.
Likewise, realism is not an excuse to simulate everything: the kernel uses the right resolution and
names every approximation instead of hiding it.

### The realism contract

Every physical quantity has a provenance, not just a number:

- **Defined** — exact SI definitions and other declared constants.
- **Measured** — a published value with its dataset, revision and uncertainty.
- **Derived** — computed from those values by a named law or model.
- **Assumed** — a declared game calibration, with its basis and uncertainty published.
- **Unknown** — not known; it is never replaced by a convenient placeholder.

The first implementation is a **physically grounded vertical slice**, not a claim that a voxel
cell can reproduce every process in nature. The slice must make its discretisation and omitted
processes explicit. In particular, a cellular-automaton tick is not a continuous-time solution,
a 1 m voxel is not a molecule, and a clear-sky approximation is not weather. Those limits are
engineering facts to test and disclose, not reasons to invent a more realistic-looking number.

## 1. The thesis Notch actually found

Minecraft's genius was not blocks. It was an unusually powerful combination of properties:

1. **Composability** — simple elements combine into enormously complex structures.
2. **Emergence** — players create things the developer never designed.
3. **Procedural generation** — the world is larger than its handcrafted content.
4. **Persistence** — the world remembers what players did.
5. **Systemic freedom** — no predefined progression.
6. **Low-dimensional interaction** — a small action set generates an enormous possibility space.

Redstone is the proof: the developer did not ship a calculator, a clock or a computer. He shipped
a **substrate** from which players built them.

> **Designed possibilities → emergent possibilities.** The most interesting games are those where
> the second vastly exceeds the first.

## 2. The flywheel (the gameplay loop)

```
observe → hypothesize → experiment → discover → construct → transform
```

The player is not a consumer of content but an **investigator of a machine**. The fantasy is not
"become the strongest character"; it is "become capable of understanding and manipulating
increasingly fundamental aspects of reality".

## 3. Hua's laws, and how each is enforced

A design principle that is not enforced is a wish. Each law gets a mechanism.

| # | Law | Enforcement mechanism |
| --- | --- | --- |
| 1 | **Compositionality** — primitives combine without bespoke implementations. | One material table; one rule set; no per-recipe code. A new block is a row, not a module. |
| 2 | **Emergence** — outcomes are never authored. | No block spawns another block except through the CA rules. A tree is not placed; it is grown from a seed + conditions. |
| 3 | **Causality** — changes have consistent, traceable consequences. | Every state change is a transition of one global state; no event is special-cased. |
| 4 | **Extensibility** — players construct new systems from primitives. | The slice exposes the primitive set; later, a constrained definition language. |
| 5 | **Persistence** — the universe remembers. | World is saved (seed + deltas); loading reconstructs it exactly. |
| 6 | **Potato-first** — 60 fps on Intel UHD 4 GB / Android 8 is a constraint, not an afterthought. | Budgets in [`PERFORMANCE.md`](PERFORMANCE.md); render distance and sim radius are the levers. |
| 7 | **Browser-native** — runs in a browser, no install, desktop + mobile. | WebGL2 + WASM; touch controls; responsive UI. |
| 8 | **Determinism** — same seed + same inputs ⇒ same world. | Seeded RNG, integer tick, no wall clock, no hash-order dependence. Enables sharing and replay. |
| 9 | **Nothing drawn is inert** — every block participates in the simulation. | Every block id has material properties; no purely decorative block. |
| 10 | **Physical claims carry provenance** — measured, defined, derived, assumed and unknown are different things. | Provenance types and source metadata; native/WASM reference tests compare published values, and approximations are labelled rather than hidden. |

## 4. The honest scope (read this before asking for features)

The full vision — modifiable laws of physics, emergent civilization, player-defined organisms — is a
multi-year project. It is **not** what we build in three days. What we build is a **vertical slice
that proves the thesis at ~1 % of final scope**: a small world where a handful of material primitives
produce fire, flowing water, heat, phase change, gravity and growth, and where the player can mine,
place, and watch the consequences propagate.

The slice is judged by **playing it**, not by reading this document.

## 5. Architecture shape (one engine, two layers)

```
┌──────────────────────────────────────────────────────────────┐
│  hua-core  (Rust → wasm32-unknown-unknown, zero external crates) │
│  world state · material table · worldgen · simulation · mesher │
│  save/load · deterministic clock · C-ABI exports               │
└───────────────────────────┬──────────────────────────────────┘
                            │  pointers + lengths over wasm memory
┌───────────────────────────▼──────────────────────────────────┐
│  web  (TypeScript + WebGL2, no engine, no framework)           │
│  renderer · input · UI · audio · JS↔WASM boundary             │
└──────────────────────────────────────────────────────────────┘
```

The boundary is the whole design. The kernel never draws; the renderer never simulates. Every
player-visible number is either a reading of the kernel state or it does not exist.

## 6. What Hua refuses to be

| Not this | Because |
| --- | --- |
| Minecraft with more blocks | Feature accumulation, not a different abstraction. |
| A tech tree | Progression is a branching space, not a ladder. |
| A physics simulator that simulates everything | Cost ∝ resolution × interactions × frequency; simulate the right things at the right resolution. |
| Photorealism as a substitute for physics | Visual fidelity never defines the simulation state; measured and computed laws do. |
| A game with an intended ending | The universe is an accumulating history of player-created realities. |

## 7. Non-negotiables

1. **Compositionality, emergence, causality, extensibility, persistence** — the five design
   requirements from the brief, in that order.
2. **The developer defines the laws; the player discovers the consequences.**
3. **Make generative power with realism the objective.** Physical claims must be measured,
   computed from those claims, or explicitly labelled as assumptions or unknown; they must not be
   invented to make a scene look right.
4. **The slice must run at 60 fps on Intel UHD 4 GB and Android 8+, in a browser.**
