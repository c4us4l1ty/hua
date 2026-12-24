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
| Sim tick (10–20 Hz, amortised) | ≤ 2 ms/tick | Only listed cells (§2); not per frame. |
| Mesh build (dirty chunks) | ≤ 1 ms/chunk | Off the frame path if possible; one chunk per frame max. |
| Draw (terrain) | ≤ 8 ms | One draw call per visible chunk. |
| Sky + haze | ≤ 1 ms | Haze per vertex; sky where nothing covered it. |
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
5. **Simulate only what may change.** A tick works through a list: changed cells, warm cells, and
   the few blocks round the player. Nothing is swept. This is the brief's *inactive systems are
   event-driven*.
6. **Throttled sim tick.** The simulation runs at 10–20 Hz, not per frame; rendering interpolates or
   simply presents the last state.
7. **Zero allocation in the frame path.** Typed arrays, pooled buffers, no per-frame `new`.
8. **Small generated textures, few fetches.** Textures are generated at boot (see
   [`ART-DIRECTION.md`](ART-DIRECTION.md)). A pixel of land reads the grain once or twice, mip
   mapped; ore and moss read it once more.
9. **Shade per vertex.** Light, baked shadow and haze are settled per vertex; colours are
   `mediump`.
10. **Greedy meshing (reserve).** If per-face meshing misses the budget, merge coplanar same-material
    faces. This is the pre-decided lever.
11. **Quality governor.** Q0–Q9: view distance, resolution and grass fall together; the far
    forest's share thins at Q3–Q5 (0.75 / 0.6 / 0.5 of each tile's trees, shuffled at build so a
    tile's prefix thins evenly — at the cost of one draw call per tile instead of merged runs);
    Q6+ drops the far forests beyond the walkable world and draws the far land flat, with no
    texture reads (Q8–Q9, the potato floor, go further on pixels). Touch devices start at Q5,
    devices on the baseline GPUs at Q4 (Q6 if touch). The governor checks every second and
    drops two levels at a time below ~29 fps. The `?fps` overlay also shows draws and triangles.
12. **Pixel budget.** Each level caps the drawing buffer (2.1 MP at Q0 down to 0.35 MP at Q9, and
    DPR 1.5 → 0.5); the browser scales the image up. Taken from
    [`odderon`](REFERENCE.md), which found frame cost nearly linear in pixels. On the baseline
    GPUs (§0, recognised by renderer name at boot, or forced with `?potato`) the context is
    made without multisampling (D13): it is about 30% of those chips' frames.

## 3. Memory budget

| Subsystem | Allocation | How it stays small |
| --- | --- | --- |
| WASM binary | ≤ 2 MB | Pure Rust, no framework. |
| World chunks (resident) | ≤ 64 MB | No eviction yet. The wasm heap is 28 MB at view distance 5. |
| Mesh buffers | ≤ 32 MB | 22 MB at view distance 5. No eviction yet: the whole world would hold about 40 MB (estimate). |
| Generated textures | ≤ 3 MB | 2.1 MB: two 256² and one 512² RGBA, with mips. |
| Framebuffers | ≤ 24 MB | **Over on large screens:** with 4× multisampling about 75 MB at Q0 (2.1 MP) and 22 MB at Q7 (0.6 MP) (computed). Without multisampling (the potato path) Q9's 0.35 MP is a few MB. |
| **Total** | **≤ 120 MB mobile / ≤ 180 MB desktop** | |

## 4. Falsifiable tests

| Test | Pass condition |
| --- | --- |
| **Idle** | No simulation tick and no mesh rebuild when nothing changed for 250 ms. |
| **Static camera** | Frame cost < 1.5 ms after settling. |
| **Moving** | 60 fps at the target render distance on the baseline hardware. |
| **Sim cost** | A tick ≤ 2 ms. |
| **Memory** | Resident set under the budget above. |
| **Zero allocation** | No growth in wasm heap across 1000 frames of movement. |

## 5. What we refuse

- Shadow maps, SSAO, bloom, TAA, deferred shading and screen passes
  ([`DECISIONS.md`](DECISIONS.md) D13).
- Sweeping chunks the player cannot see. (What is already in motion there goes on.)
- Per-block entities (a block is a cell in a typed array, never an object).
- Per-frame allocation in the hot path.

## 6. Measurement doctrine

Any budget not expressed in the units the hardware charges in is decoration. Measure frame time in
milliseconds, draw calls by counting them at runtime, bandwidth in bytes per pixel, and memory in
megabytes. A number that has not been measured is a hypothesis, and a hypothesis does not carry
weight. The instrument is the on-screen debug overlay (H0).

## 7. Measured (software rasterizer only)

To measure on a device, open the game with `?fps` added to the URL (or press the backquote key).
The overlay shows frames per second, GPU time per frame where the browser allows it, and the
drawing size.

SwiftShader WebGL2 on a 2-core sandbox, 2026-12-22, the same seed, the lowest of 7 frames. These
compare builds on one machine; they say nothing about frames per second on any GPU. **No run on
Intel UHD or an Android device has been made.** Milliseconds per frame, standing at the start /
overlooking from 14 blocks up:

| Test | First build (`9f9e406`) | This build |
| --- | --- | --- |
| Desktop, 960 × 540, view distance 5 | 165 / 187 | 914 / 885 |
| Phone emulation, 844 × 390, starting quality (Q5) | 68 / 70 | 497 / 539 |
| Phone emulation, lowest quality (Q7, 633 × 292) | 29 / 24 | 247 / 234 |
| Triangles drawn, desktop | 241 k / 287 k | 225 k / 246 k |

So this build is about **5× slower on desktop, 7.5× on a phone at the starting level and 9× at the
lowest**, with a similar triangle count.

Parts switched off one at a time at the lowest level (230 ms): without the far field's land,
148 ms; without multisampling, 161 ms; without solid surfaces, 191 ms; without cut-outs, 195 ms;
without far trees, 211 ms. Grass and sky are a few milliseconds.

The pixel budget (§2 item 12) does not touch the sizes above. On large screens it does:

| Test | Without | With |
| --- | --- | --- |
| 1920 × 1080, Q7 | 1.17 MP, 629 ms | 0.60 MP, 395 ms |
| 1920 × 1080, Q3 | 2.07 MP, 1243 ms | 1.30 MP, 978 ms |
| 1536 × 730 at 125 % scaling, Q3 | 1.75 MP, 1184 ms | 1.30 MP, 1026 ms |

Moving the computing from TypeScript into Rust left the draw calls identical at 8 viewpoints, so
the frame times above stand. It cut the painting of textures at boot from 109 ms to 37 ms. The
game's own code costs about 1 ms of CPU a frame with the draws stubbed, before and after.

A software rasterizer charges far more for small triangles and multisampling than a GPU does,
tile-based mobile GPUs especially, so the gap may be smaller on hardware. **Only a device run
settles it.** If it misses, the levers are multisampling off, a coarser far field and fewer far
trees.

First device report, 2026-12-22: **20 fps on a potato device** (chip and settled quality level
not reported). In response: multisampling off on the baseline GPUs, a Q8–Q9 potato floor with a
flat far field, lower starting levels on those chips, and a governor that drops two levels a
second below ~29 fps.

Second batch (same report, pre-measurement): far-forest density at Q3–Q5, flat far land from
Q6, the sky's sun disc and glow without `acos`/`pow`, water's fresnel/glitter without `pow`,
and the terrain's secondary grain and ore fetches skipped beyond ~48 blocks. Same
SwiftShader protocol as above (844×390, fixed seed and poses, manual renders, best of 3×5):

| Pose / settings | Before | After |
| --- | --- | --- |
| Spawn, Q5 settings (forest full → 0.5) | 428 ms, 167 draws | 341 ms, 348 draws, 96k tris |
| Spawn, Q7 settings (flat far added) | 205 ms | 183 ms, 59k tris |
| Spawn, Q9 settings | 213 ms | 178 ms, 56k tris |
| Overlook, Q5 settings (forest full → 0.5) | 362 ms, 191 draws | 303 ms, 377 draws, 118k tris |
| Overlook, Q7 settings (flat far added) | 161 ms | 133 ms, 67k tris |
| Overlook, Q9 settings | 127 ms | 131 ms, 65k tris |

So 10–20% on this rasterizer where the changed stages dominate, within noise where they do not;
the doubled draw calls at Q3–Q5 are the concern on a real CPU, and only the device arbitrates.

Third batch: solid terrain drawn without its grain fetch at Q8–Q9 (`flatTerrain`). Measured
neutral here (spawn 178.5 → 180.7 ms, overlook 143.5 → 143.9 ms, same build toggled), so it is
kept only where the baseline (§0) is explicitly bandwidth-bound; the device arbitrates that too.
`?q=N` pins a quality level and stops the governor, for measuring one level at a time.

Save size and cost, measured for the H10 rung: a developed world built in the browser (platform,
pillar, dug hole, a fire burnt out, 49 scattered blocks, 120 ticks) saved at 2,390 bytes across
49 sparse records where dense wrote 402,036, and after an IndexedDB round-trip and a page reload
every built thing read back. Kernel probe at 810 modified chunks: 14,004 bytes against 6,645,280
dense, world hash equal after load; the first save took 190 ms regenerating pristine chunks, the
next 8 ms diffing against the cache. The cache clears on load, when the seed changes.

Device report after the floor landed: still ~20-23 fps. Causes found and fixed: budget Adreno
6xx (610-629) was not recognised as a baseline chip, so multisampling stayed on (detection
widened, corpus in `tools/gpu-smoke.mjs`); and the ladder grew Q10 below the floor — grass off,
0.4 DPR, 0.25 far scale — for the governor to reach when Q9 still misses budget. The `?fps`
overlay now prints the GPU renderer name, so the next device report names its chip. Whether
that closes the gap is the re-measurement still owed.

**Whether the potato now holds a playable rate is still unmeasured** — the `?fps` overlay line
(fps, GPU ms, drawing size, chunks, draws, tris, Q level) from that device is the evidence needed.
