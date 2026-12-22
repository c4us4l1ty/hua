# Hua — performance

Status: **authoritative for all performance claims.** Any number here without a unit and a test is
decoration.

## 0. The baseline (the design constraint, not an afterthought)

| Target | Chip | RAM envelope | Consequence |
| --- | --- | --- | --- |
| Desktop | Intel UHD / HD 520-class (24 EU, shared DDR3L/DDR4) | ~350 MB usable of 4 GB | Bandwidth is the #1 killer. |
| Mobile | Android 8+, Mali-G51-class (TBDR) or similar | ~250 MB usable | Tile-based: avoid overdraw and bandwidth. |

**The golden rule (from odderon, and it applies verbatim): trade memory bandwidth for ALU.** On both
chips, reading a texel from system memory costs roughly two orders of magnitude more than evaluating
an expression in a register.

**Target: 60 fps** at a 1280×720-ish internal resolution, with a frame budget of **16.6 ms**.

## 1. The frame budget

| Stage | Budget | Notes |
| --- | --- | --- |
| Sim tick (10–20 Hz, amortised) | ≤ 2 ms/tick | Only the active bubble; not per frame. |
| Mesh build (dirty chunks) | ≤ 1 ms/chunk | Off the frame path if possible; one chunk per frame max. |
| Draw (terrain) | ≤ 8 ms | One draw call per visible chunk. |
| Sky + fog | ≤ 1 ms | Full-screen pass. |
| Water/transparent | ≤ 2 ms | One extra pass. |
| UI (DOM/Canvas2D) | off the GPU budget | The browser compositor draws it. |
| **Total** | **≤ 16.6 ms** | |

## 2. The techniques that buy it (in order of gain per line)

1. **Chunked meshing with face culling.** A 16³ chunk emits only the faces adjacent to air/transparent.
   Typical solid terrain chunk: a few hundred quads, not 4096×6.
2. **One draw call per chunk.** No per-block draws. A 12-chunk radius is ~1–2 k chunks; only a few
   hundred are visible.
3. **Frustum culling per chunk.** Cheap AABB test; skip the rest.
4. **Baked ambient occlusion + light into vertex colours.** No shadow maps, no SSAO, no per-pixel
   global illumination.
5. **Capped active-simulation radius.** Only chunks within N of the player tick the CA rules; the
   rest are frozen. This is the hierarchical-simulation principle from the brief: *local
   interactions get high resolution; distant systems get reduced resolution; inactive systems are
   event-driven.*
6. **Throttled sim tick.** The simulation runs at 10–20 Hz, not per frame; rendering interpolates or
   simply presents the last state.
7. **Zero allocation in the frame path.** Typed arrays, pooled buffers, no per-frame `new`.
8. **Procedural texture atlas, one texture.** No texture fetches beyond one small atlas; no binary
   assets (see [`ART-DIRECTION.md`](ART-DIRECTION.md)).
9. **Greedy meshing (reserve).** If per-face meshing misses the budget, merge coplanar same-material
   faces. This is the pre-decided lever.
10. **Resolution governor (last resort).** Reduce internal resolution and upscale; the UI stays
    crisp. Pre-decided in [`BUILD-PLAN.md`](BUILD-PLAN.md) §6.

## 3. Memory budget

| Subsystem | Allocation | How it stays small |
| --- | --- | --- |
| WASM binary | ≤ 2 MB | Pure Rust, no framework. |
| World chunks (resident) | ≤ 64 MB | Only the active radius is resident; LRU eviction. |
| Mesh buffers | ≤ 32 MB | One buffer per resident chunk, pooled. |
| Texture atlas | ≤ 1 MB | One 1024² RGBA atlas, procedural. |
| Framebuffers | ≤ 24 MB | Colour + depth at internal resolution. |
| **Total** | **≤ 120 MB mobile / ≤ 180 MB desktop** | |

## 4. Falsifiable tests

| Test | Pass condition |
| --- | --- |
| **Idle** | No simulation tick and no mesh rebuild when nothing changed for 250 ms. |
| **Static camera** | Frame cost < 1.5 ms after settling. |
| **Moving** | 60 fps at the target render distance on the baseline hardware. |
| **Sim cost** | A tick over the active bubble ≤ 2 ms. |
| **Memory** | Resident set under the budget above. |
| **Zero allocation** | No growth in wasm heap across 1000 frames of movement. |

## 5. What we refuse

- Shadow maps, SSAO, bloom, TAA, deferred shading, and any post chain beyond fog + a grade.
- Simulating chunks the player cannot see.
- Per-block entities (a block is a cell in a typed array, never an object).
- Per-frame allocation in the hot path.

## 6. Measurement doctrine

Any budget not expressed in the units the hardware charges in is decoration. Measure frame time in
milliseconds, draw calls by counting them at runtime, bandwidth in bytes per pixel, and memory in
megabytes. A number that has not been measured is a hypothesis, and a hypothesis does not carry
weight. The instrument is the on-screen debug overlay (H0).
