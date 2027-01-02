# Hua — game design (the playable slice)

Status: **plan.** This is the design of record for gameplay and build order. The full vision is in
[`VISION.md`](VISION.md); this document is the 3-day slice that proves it.

## 0. The slice, in one page

A first-person voxel sandbox in the browser. The player spawns in a procedurally generated world,
can mine and place blocks, and can start fires, divert water, and watch heat, phase change, gravity
and plant growth propagate from the material rules. The world is saved and reloads exactly.

The slice proves, at ~1 % of final scope:

- **Compositionality** — blocks combine through the rules, not through recipes.
- **Emergence** — fire, water, heat, phase change and growth are never scripted.
- **Causality** — every change is a state transition the player can trace.
- **Persistence** — the world remembers.
- **Potato-first** — 60 fps on Intel UHD / Android 8.

## 1. The loop, and the five pillars with falsifiable tests

| Pillar | Falsifiable test (pass/fail) |
| --- | --- |
| **P1 Compositionality** | Place wood next to fire; it burns. Place water on lava; it becomes stone + steam. No recipe is involved. |
| **P2 Emergence** | A fire started in a forest spreads, burns out, and leaves ash/char — with no script. |
| **P3 Causality** | A flood fills a basin to the same level regardless of when it is observed; the state is a function of the tick. |
| **P4 Extensibility** | The player can build a working contraption (e.g. a water channel, a furnace) from primitives alone. |
| **P5 Persistence** | Save, reload the page, and the world is bit-identical (same seed + same deltas). |

## 2. The block ladder (the build order)

Adapted from odderon's discipline: **each rung is playable, on the branch, and judged by playing it.**
No rung may be skipped; a rung is not "done" until its gate passes.

| Rung | What it adds | Gate (falsifiable) |
| --- | --- | --- |
| **H0 — Boot** | Project scaffold; wasm loads; a flat test world renders; a debug overlay shows fps + tick. | Page renders a chunk at ≥ 30 fps in the preview; wasm is the state source. |
| **H1 — Terrain** | Procedural worldgen: heightmap, stone/dirt/sand, water, caves, ores, and the seven composed arrival spruces; other adult trees grow from seeds. | A fresh seed produces a varied world; the same seed reproduces it exactly. |
| **H2 — Body** | First-person controller: walk, jump, gravity, AABB collision, mouse look. | The player can walk, jump, and not fall through the floor. |
| **H3 — Hand** | Raycast break/place, hotbar inventory, block highlight. | Mine a block → it enters the hotbar; place it → it appears in the world. |
| **H4 — Meshing** | Chunked, face-culled, AO-baked meshing; one draw call per chunk; frustum culling. | Frame time within budget at the target render distance. |
| **H5 — Elements** | Fire, water flow, lava, heat diffusion, phase change, gravity. | The P1/P2 tests above pass. |
| **H6 — Light** | Sun + block light, day/night cycle, sky, fog. | Night is dark; lava and fire emit light; the sun moves. |
| **H7 — Life** | Plant growth under effective light + water/stored moisture + fertile soil + viable temperature; mature-plant competition, spread, and seed → sapling → complete tree growth. | A seed planted in the right conditions grows a trunk-and-canopy tree and depletes neighbouring water; dry, dark, hot/cold, or bare-stone plots do not grow. |
| **H8 — Persistence** | Save/load (seed + chunk deltas) to IndexedDB; player state. | P5 passes. |
| **H9 — Polish** | Particles, procedural audio, mobile touch controls, menus, settings. | Playable on a phone-sized viewport; a first-time player can start without instructions. |
| **H10 — Sparse saves** | A save stores only the cells that differ from the land the seed grows; explicit non-default soil has sparse HUA5 records, while the dense record remains as fallback and for backward compatibility. | A built-upon world (~50 touched chunks) saves in kilobytes through IndexedDB and reads back whole after a reload. Measured: 2,390 bytes where dense wrote 402,036. |

**H0–H4 are Day 1. H5–H7 are Day 2. H8–H9 are Day 3. H10 followed when the save audit demanded it.** See [`BUILD-PLAN.md`](BUILD-PLAN.md).

## 3. The first five minutes (onboarding, no tutorial popup)

1. Spawn at dawn in a valley. The sun is rising; the world is quiet.
2. The player walks, jumps, breaks a block (it pops into the hotbar) and places it.
3. The player finds wood and starts a fire; the fire spreads to dry grass and burns out.
4. The player diverts a stream and watches it fill a hole.
5. The player opens the save menu and sees the world seed and tick.

No tooltip teaches any of this. The world teaches it. (Odderon's rule: *the game teaches its input
model with physical objects.*)

## 4. Interaction grammar

| Gesture | Meaning |
| --- | --- |
| Left click / tap | Break targeted block. |
| Right click / second tap | Place selected block. |
| Scroll, or 1–9 0 - = | Choose matter. |
| WASD / left stick | Move. |
| Space / jump button | Jump (double-tap toggles fly in creative). |
| Mouse / right half drag | Look. |
| B | The Book of Transformations (化书). |
| L | The laws so far. |
| F / fly button | Fly. |
| E / save button | Save. |
| Esc | Release the mouse; the title returns. |

## 5. Progression without XP

There is no tech tree and no level. What gates the player is **knowledge of the rules**, which is
exactly the fantasy. The slice's "progression" is the player learning that water flows, fire spreads,
heat diffuses, and plants need light and water — and then using those facts to build.

The **Book of Transformations (化书)** records that knowledge: the first time each kind of change
happens near the player, a line is written (what became what, and why). It lists only what was seen,
never what remains to be found.

## 6. Content strategy: systems, not levels

Every feature must be a **system** that combines with the others. A block is a row in the table; a
tree is a consequence of growth; a furnace is the player's arrangement of fire + stone. Nothing is a
level, a quest, or a scripted set-piece.

## 7. Metrics we measure, and what we refuse to

Measure: frame time (ms), draw calls, simulated cells per tick, mesh build time, wasm memory, and
the tick rate. Refuse to measure: "fun", "immersion", or any adjective that has no instrument.

See [`PERFORMANCE.md`](PERFORMANCE.md) for the budgets and [`DECISIONS.md`](DECISIONS.md) for what
is authoritative.

## 8. Phase 2 opening (current state, 2027-01-01)

The slice ladder is complete at ~1% of the vision; the climb after it has started. Fourteen Phase-2
increments exist today:

1. The heat solver's energy/entropy account is wired and gated (`tools/ledger-smoke.mjs`): it
   moves exactly what the law moves; fire/lava source terms and the known approximations are
   named OPEN declarations, not hidden exceptions.
2. Information starts as three declared control rows in the hand: `脉` carries a pulse level, `灯`
   answers one pulse, `门` opens where two meet. They are dispatched by the material table, saved,
   hashed and replayable. They are not "redstone for Hua" and not yet memory/computation; they are
   the smallest primitive set that makes information a thing in the world.
3. The fire and heat arc (D28–D31): phase change pays its latent bill at pinned plateaus, a flame is
   a finite chemical store that ends under `SPENT`, the heat pass is honestly substepped, and the
   steam thinning law is real rather than a no-op.
4. Combustion chemical energy is booked closed (D32): every joule a burn pays into heat is a closed
   CHEMICAL→ENERGY transfer, the books net to zero across a full burn, and the leftover losses are
   named declarations, not hidden exceptions.
5. Information memory has its first cell (D33): `闩`, a rising-edge flip-flop. One pulse flips it,
   the bit holds between pulses, and it drives honest circuits of the existing pulse machinery.
   Registers, branching composition and automation are open rungs.
6. The surface-environment readings exist (D34): local gravity by place and altitude (Somigliana
   normal gravity plus free-air), water's boiling point at the ISA pressure, the Magnus humidity
   ceiling and dew point at the ISA temperature, all exposed tool-side against altitude.
7. The first reading has earned its law (D35): the scene declares its absolute altitude (the
   valley bowl at 1 400 m, 1 voxel = 1 m — the same declared location/date calibration as the
   sun), and water's vaporisation line now rides the water Clausius–Clapeyron slope against the
   ISA pressure at the cell's altitude. In this valley water boils at 368 K — exactly where the
   steam condense pin already sat, so in the valley both branches read the one saturation line.
8. The valley breathes (D36): the kernel owns the clock — the time of day is derived from the
   world's tick counter and the client renders the sun the laws feel, not a second, drifting
   clock. Clear-sky sunlight warms the one sky-facing face of each column in the gameplay
   neighbourhood; every exposed face pays the blackbody exchange with the effective night sky.
   Both terms are booked OPEN, one named entry per side per tick. A dark stone face under the
   day-80 sun swings through a committed game day — 293 K at dawn to a ~305 K afternoon plateau
   and back to ~297 K by the next dawn at the declared calibration — and matter finally has a
   thermal rhythm the laws and the books can feel.
9. The valley's dew (D37): faces open to the pre-dawn sky cool below the valley's dew point and
   take on a film of water, gram by gram; their evaporation at noon pays the water row's own
   latent heat and chills the face. The film is real state (whole grams in the cell's `data`
   byte on non-plant solid rows, saved and hashed), the mass is booked OPEN
   (`atmospheric moisture (declared)` — the air's humidity is not the world's), and the wet face
   glistens. Frost cannot form here — nothing in the committed scene gets near 273 K — and the
   laws panel says so. Fusion stays pressure-independent and un-shifted.
10. The flame knows what it burns (D38): the valley declares 1 voxel = 1 m (D35), so a kindled
   cell carries its row's declared density in kilograms; multiplied by a declared per-row
   enthalpy of combustion (Assumed-class literature ballpark — dry pine 18 MJ/kg, dry foliage/
   grass 17, oily seed 19) and scaled to the D29 log anchor, a torch of tall grass flashes out in
   fewer ticks than a log, and a plank outburns the log it was sawn from. The books, the plateau
   hold, the 24-tick reference clock and the reload rule are all unchanged; the anchor remains
   the anchor.
11. The water row stops being an approximation (D39): its density, specific heat, thermal
   conductivity and vaporisation enthalpy are derived from a cited, checkable equation of state
   (CoolProp 8.2.0, default `Water` EOS) at a declared state point — and the latent enthalpy is
   derived at the valley's altitude-adjusted boiling point (368.15 K), not the sea-level
   reference. The fusion enthalpy and the surface emissivity stay honestly `Assumed` (the method
   has no solid phase; no EOS supplies emissivity). Provenance is now part of the law: one row
   derived, guarded by test, and no row anywhere may claim measurement without a pinned source.
12. The rest of the thermal trio follows (D40): the steam row is derived at its declared
   400 K / 1 atm spawn point (0.555 kg/m³, 2009.3 J/kg/K, 0.0268 W/m/K) with emissivity kept
   `Unknown` by construction, and the ice row's density is corrected to the quoted convention
   (916.7 kg/m³).
13. The Book asks for a seventh transformation (D41): `It condenses` — hold steam against cold
   stone and witness the valley's own D31/D35 physics: a voxel of steam pays its latent bill and
   lands as water (cause COLD). Completing the ask puts `汽` steam in the hand; the hotbar
   palette grows by exactly that one matter. The capstone remains `Quenched`.
14. The Information rung grows a second bit (D42): `计` — a two-bit counter. A rising edge
   steps its count; the high bit holds for two counts (counts 2 and 3) and divides a full
   input cycle by four — and two cascaded counters divide by sixteen, which is composition,
   not automation. Starter matter; palette 18 ids; glyph `计` regenerates into the committed
   brush outlines.

The Book still asks for the seven natural transformations it always asked; the control rows are
starter matter so they are discoverable objects rather than hidden quest rewards. The progression
principle remains knowledge, not levels.
