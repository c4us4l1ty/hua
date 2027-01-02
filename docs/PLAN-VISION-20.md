# Hua — the 20% push (7-day plan of record)

Status: **plan, active.** Written 2027-01-02 at the owner's instruction: complete ~20% of the
multi-year vision within a week, working one gated step per owner "next". Where this plan disagrees
with an existing document, [`DECISIONS.md`](DECISIONS.md) wins; every deliberate hash movement made
by this plan gets a decision row there in the same step.

## 0. What "20%" means (honesty first)

[`PLAN-PHASE-3.md`](PLAN-PHASE-3.md) §0 refuses a percentage of a vision that has no completion
criterion. So "20%" is **not** a claimed measurement. It is a scope contract: deliver a *working,
gated version of every mechanism the vision calls non-negotiable*, at a small scale, not 20% more
blocks or 20% more pixels. Specifically, at the end of these 20 steps the slice must contain:

1. **Player-extensible laws** — declared matter rows are real, saved, hashed, simulated by the same
   processors as built-ins, and authorable in the browser (READTHIS §5, Vision Law 4).
2. **Emergent life** — trees and forests are grown from seeds and conditions by the CA rules, with
   competition, reproduction and decomposition, not planted as adult objects (Vision Law 2,
   GENESIS §5).
3. **Programmable information** — directed composition for all primitives, a conditional/branching
   primitive, and a data-only player-defined process row (Vision Law 4, civilization rung).
4. **Systemic physics** — a closed water cycle (evaporation → transport → precipitation → runoff)
   and sediment erosion/deposition, with matter accounted (READTHIS §2–3).
5. **Provenance** — all bulk material rows sourced and pinned or honestly `Unknown` under the
   existing `Measured` guard (Vision Law 10, P3.6).
6. **A universe that remembers** — a hash-chained chronicle of witnessed transformations in the
   save and portable across worlds (Vision Law 5).
7. **Potato-first** — a measured triangle/cost lever on the 91.8% natural surface (D48), and an
   honest browser/device status report.

Not claimed: the full law-modification language, emergent civilization, AI organisms, measured
60 fps on baseline hardware, or photoreal graphics. Those remain the remaining ~80%.

## 1. Rules of execution (one "next" = one step)

1. **Gate first.** Each step has a falsifiable gate (native test, ABI smoke, or measurement) written
   before or with the code.
2. **`npm run gate` stays green** after every step. A moved golden/ledger/soak/replay hash is
   allowed **only** if the step's law intentionally changed that state, and must be re-baselined
   with the old hash, the new hash and the cause in `DECISIONS.md` and the progress log here.
3. **Policy R1–R7 holds** at every step (`ci/kernel-policy.sh`). The dynamic material table (V1)
   keeps R7 meaningful: every `Mat` field stays read outside `blocks.rs`.
4. **No new external crates, no binary assets, no screen passes, no wall clock or ambient RNG.**
5. **Each step is one owner "next"**: implement → gate → record one decision row if warranted →
   report the result and the next step. No step depends on approval mid-way.

## 2. The ladder (20 steps over 7 days; Day 1 has 4)

### Day 1 — Extensibility: the player becomes an engineer

| Step | What it adds | Pillar | Gate |
| --- | --- | --- | --- |
| **V1** | **Dynamic material registry.** Move `static MATS` into `World::mats: Vec<Mat>`; route every lookup (`blocks`, `sim`, `mesh`, `world`, `player`, `shade`, `lib`) through it. No behaviour change. | Compositionality | Golden `5c2f3b7dfaad16b5`, ledger `e54a8d894ee92d78`, soak, replay, closure, asks unchanged; new native test: two worlds can hold different tables. Policy R1–R7 green. |
| **V2** | **Declare → register (kernel).** `hua_declare_matter` validates with `declare.rs`, appends a `Mat` row with honest `Unknown` SI quantities and Assumed-class declared gameplay constants (the legacy gameplay fields carry no SI provenance), dispatches by `Mat::kind` (no new code path), refuses unknown kinds/duplicate names/full table. | Extensibility | Native tests: a declared solid, flammable solid, and signal row behave like their built-in counterparts; bad declarations refused atomically. |
| **V3** | **Declared rows are real state.** Persist declarations in saves (old HUA3 still loads), include the declared table in `hua_state_hash`, refuse unknown ids on load and in replay. | Persistence, causality | Declare → place → save → load → same state hash; tampered declaration fails load; `replay-smoke` still green. |
| **V4** | **The Forge (client).** A "造" declaration panel in the Book of Transformations, live palette/glyph/matter entries for declared rows, and declarations carried in `.hus` scrolls. | Extensibility | `npm run typecheck`, `vite build`, asks-smoke green; new smoke test: client authoring text passes the same kernel validator and reaches the palette. |

*(V1–V4 is the single largest leap toward the vision: READTHIS §5 calls modifiable laws "the most important feature".)*

### Day 2 — Emergence: forests that grow themselves

| Step | What it adds | Pillar | Gate |
| --- | --- | --- | --- |
| **V5** | **Soil, moisture & competition.** Per-cell soil fertility/moisture state with declared meaning, water uptake, light competition and temperature bounds in `process_plant`. | Causality, emergence | A seed grows only with light + water + soil + viable temperature; a grown plant measurably depletes neighbouring water; none grows on bare stone. |
| **V6** | **Seed → sapling → tree law.** The CA grows a full trunk-and-canopy tree from a `SEED` over N ticks; worldgen's composed arrival is allowed to remain (D15), but no *new* adult tree is placed by worldgen. | Emergence | A planted seed becomes a complete spruce/broadleaf under conditions; a sterile plot stays bare; seeded determinism (golden/soak re-baselined only if worldgen changes). |
| **V7** | **Reproduction & decomposition.** Mature trees disperse seeds; crowding and shade thin stands; dead wood and leaves decay into soil fertility/ash, closing the nutrient loop. | Emergence, causality | A sealed fertile plot with one seed sustains multiple generations over M ticks without unbounded growth or created bedrock; matter accounted. |

### Day 3 — Information: programmable composition

| Step | What it adds | Pillar | Gate |
| --- | --- | --- | --- |
| **V8** | **Directed faces for all information primitives.** Generalize `feeds()` and hand-set facing so every info row can drive/read one face, not just `非` (D44). | Causality, compositionality | A chain with turns routes without unintended feedback; all existing D43/D44/D47 tests still pass. |
| **V9** | **Branching primitive `择` (SELECT/MUX).** Four explicit, distinct control/A/B/output faces; control low chooses A and high chooses B; malformed layouts fail closed. Native/WASM data and face APIs, HUA6 persistence, narrow legacy declaration-id migration, palette/starter/glyph support. | Compositionality | Full truth table over control + two inputs; a machine selects between two pulse trains; atomic face writes and HUA6 reload; row/glyph/palette/asks and legacy-id refusal pinned. |
| **V10** | **Player-defined process `序` (PROGRAM).** A constrained, data-only transition/truth table declared like matter, executed by one new `KIND_*` processor — new *processes*, no engine access. | Extensibility | Same wiring computes two different functions when its declared table changes; table is saved and hashed; unknown opcodes refused; no `unsafe`, no code eval. |

### Day 4 — Systemic physics: the water cycle and the land

| Step | What it adds | Pillar | Gate |
| --- | --- | --- | --- |
| **V11** | **Evaporation & vapour transport.** Warm water/sky-facing wet faces evaporate into a deterministic coarse humidity/vapour field with declared wind advection; ledger books OPEN `evaporation`. | Causality | A pool loses mass over a committed day as downwind vapour rises; no matter created; provenance of the gas model declared. |
| **V12** | **Clouds & precipitation.** Vapour condenses at saturation into cloud cells that rain when loaded; rain wets soil and extinguishes fire. | Emergence | A basin evaporates on the sunny slope and rains on the cool ridge; closed-cycle test with mass conserved to the declared account. |
| **V13** | **Erosion & deposition.** Flowing water picks up granular matter above a declared shear threshold, transports it, and deposits when flow slows, carving channels and building fans. | Emergence, causality | A stream on a sand slope carves a measurable channel and deposits a delta; no bedrock created; transported cells conserved. |

### Day 5 — Realism: provenance for the whole table

| Step | What it adds | Pillar | Gate |
| --- | --- | --- | --- |
| **V14** | **Sourced rocks & earth (audited).** Pin source + revision + σ only where the material and dry state match; retain the original `Assumed` calibration for ambiguous DIRT/GRAVEL/COBBLE/GLASS quantities. Obsidian requires a separate block-id/save/UI/gameplay decision. | Realism | Every `Measured`/`Derived` row carries a non-empty pinned source; no invented uncertainty; `physics-smoke` asserts the final values and provenance. |
| **V15** | **Sourced organics & atmosphere.** Same treatment for wood, leaves, planks, snow/ice, air (ISA-derived), and fuel rows where a defensible source exists; retain `Assumed` or `Unknown` otherwise. | Realism | Full material provenance table asserted by ABI; zero unlabelled numbers; global no-unpinned-measurement guard intact. |

### Day 6 — Persistence: an accumulating history

| Step | What it adds | Pillar | Gate |
| --- | --- | --- | --- |
| **V16** | **The world chronicle.** A bounded, hash-chained log of witnessed transformations (tick, position, from→to, cause) in world state, persisted in saves, exposed by ABI and visible in the Book. | Persistence, causality | Chronicle survives save/load and replay bit-for-bit; a tampered entry is detected; bounded memory with declared cap policy. |
| **V17** | **Heritage across worlds.** Export/import declarations + chronicle in a `.hus` container; a fresh world can inherit a people's declared matter and history. | Persistence, extensibility | Export → fresh world → import → identical declared table and chronicle hash; corrupt or unknown declarations refused. |

### Day 7 — Integration, performance, and the honest report

| Step | What it adds | Pillar | Gate |
| --- | --- | --- | --- |
| **V18** | **Surface cost lever (P3.5 / D48).** A render-only near-LOD or natural-surface quad reduction for the 91.8% of triangles that are land, gated by measured counts. | Potato-first | ≥30% fewer triangles at the fixed `perf-smoke` views; `?fps` overlay / SwiftShader numbers recorded; golden, ledger and sim untouched. |
| **V19** | **The vision scenario.** One headless end-to-end gate (`tools/vision-smoke.mjs`) that declares matter, grows a tree, builds a program-driven information machine, runs a rain event, and replays the whole scroll to identical hashes. | All five | `node tools/vision-smoke.mjs` passes; all existing gates green. |
| **V20** | **Browser + documentation close-out.** Verify the live preview/UI with no console errors, record honest frame numbers, and close out `DECISIONS.md`, `ENGINE.md`, `GENESIS.md`, `PLAN-PHASE-3.md` and this log. | Honesty | `npm run gate` + `npm run typecheck` + `npm run build` green; every moved hash has a reason row; 20% scope contract evaluated item by item. |

## 3. Dependencies and risk

- **V1 → V2 → V3 → V4** is a hard chain; it is the critical path and the highest-value work. If the
  dynamic table proves invasive (it touches ~20 lookup sites), finish V1–V3 before any UI work.
- **V5 → V6 → V7** depends on the per-cell `data` byte budget: plants use a growth counter, dew uses
  a film in grams (D37). V5 resolves that budget explicitly with separate `soil_fertility[]` and
  `soil_moisture[]` chunk arrays, conditional HUA5 persistence, and soil included in state/golden
  hashes; no plant, dew, liquid, or information byte is shared silently. V6 reuses the existing plant
  stage/counter and adds the final tree shape without another persisted growth field.
- **V8 → V9 → V10** depends on the six-face budget that already blocked D50: a program row needs
  control + two inputs + output on four faces, which fits, but the program table needs its own state
  storage. No silent byte-sharing.
- **V11 → V12 → V13** introduces the first macroscopic atmospheric state; it must be declared as an
  approximation with provenance and booked OPEN in the ledger, not smuggled in as exact physics.
- **Hash churn**: declaration-aware hashing and any worldgen/growth change can move golden, ledger, soak or replay.
  V3 deliberately preserves built-in-only hashes by folding declarations only when present; any later move must carry the old value, new value and mechanical cause.
- **Performance**: every new per-cell array or global field costs wasm memory and tick time.
  `tools/perf-smoke.mjs` is part of every gate; a step that doubles tick time is not done.

## 4. Progress log (updated one line per "next")

| Step | Date | Result | Hashes moved | Decision |
| --- | --- | --- | --- | --- |
| V1 | 2027-01-02 | Dynamic `World::mats` registry; all lookups routed through the world; new gate test passes; `npm run gate` green (native 88/88). | none (refactor) | D55 |
| V2 | 2027-01-02 | `hua_declare_matter` registers validated rows atomically; world-scoped material exports include declarations; solid/fuel/signal behavior and refusal gates pass; `npm run gate` green (native 91/91). | none | D56 |
| V3 | 2027-01-02 | HUA4 declaration persistence with old HUA3 loading; canonical declaration state hash; atomic tamper/unknown-id refusal; WASM round trip and replay refusal pass; `npm run gate` green (native 97/97). | none for built-in-only baselines; declared tables are newly hashed | D57 |
| V4 | 2027-01-02 | Book Forge authoring, canonical declaration reads, live palette/glyph/matter entries, and declaration-aware HUS2 scroll/replay; built-in-only HUS1 remains byte-compatible. `npm run typecheck`, Vite build, Forge/replay/asks smoke and full `npm run gate` green (native 97/97). | none for built-in-only baselines; separate declaration fixture hashes recorded in D58 | D58 |
| V5 | 2027-01-02 | Explicit per-cell fertility/moisture, water uptake and mature-plant light competition; HUA5 soil persistence with HUA3/HUA4 compatibility. Native 101/101 and the V5 kernel/WASM round trip pass. | golden `5c2f3b7dfaad16b5` → `1c28803133668883`; soak `287ea1e8ce3afd6c` → `ba11afcd3bdd1f57`; replay `6a63a154cf37a4f8` → `23abcdf0f1117a93`; ledger unchanged | D59 |
| V6 | 2027-01-02 | Seed → sapling → complete spruce/broadleaf growth with the V5 gates and water accounting; only the seven composed arrival trees remain in worldgen. Native 107/107, real-WASM tree/determinism/worldgen smoke, full gate and production build. | golden `1c28803133668883` → `b9c4f9fdbfa30fdf`; ledger `e54a8d894ee92d78` → `df893d89527a6fb8`; soak `ba11afcd3bdd1f57` → `50d8d10c774c15eb`; replay `23abcdf0f1117a93` → `ac07576a5af67a88` | D60 |
| V7 | 2027-01-02 | Deterministic phase-bucketed decay/reproduction, one-for-one leaf→seed dispersal and ash/nutrient decomposition; sealed 5,000-tick plot and native 120/120 pass. | Combined V7/V8 golden `b9c4f9fdbfa30fdf` → `b7d24f8315b18f3b`; soak `50d8d10c774c15eb` → `ac87e8c1e5a8689a`; replay `ac07576a5af67a88` → `10f8592a7d856875`; ledger/player unchanged | D62 |
| V8 | 2027-01-02 | Directed input/output faces for all eight information primitives, turning/no-feedback routing, generic hand placement, and HUA6 aux round trips; full gate green. | Framed declaration state `bac4a6998adb1cf4` → `6487360206168170`; zero-frame declaration and players unchanged; other movements recorded in D62 | D62 |
| V9 | 2027-01-02 | SELECT/MUX four-face conditional composition, native/WASM APIs, HUA6 layout/output persistence, narrow legacy declaration migration, HUS2 layout/seal compatibility, palette/starter/glyph and `P` slot integration. Native 131/131 (including declared custom-face routing, dense legacy migration and refused data writes), closure 99, full gate and production build green. | Established golden/ledger/soak/replay unchanged; declaration zero-frame `3c7b51c04f3160b1` → `830f4aa10ab808a8`, framed `6487360206168170` → `25dce36eef989c34`, framed player `b90291f67947efa9` → `b71b2b3dd01efc03`; legacy unmarked HUS2 seals `3c7b51c04f3160b1`/`71141cfcaf692a1f` and `6487360206168170`/`b90291f67947efa9` remain reproducible | D63 |
| V10 | 2027-01-02 | Player-defined `序` PROGRAM: validated eight-entry data tables (`0` low, `1` high, `2` hold), one `KIND_PROGRAM` processor, strict four-face ABI, HUA6 table/wiring/output persistence and declaration hashing, legacy refusal, HUS2 replay, Forge hint and `序` glyph. Native 137/137, real-WASM PROGRAM smoke 51 checks (including asymmetric control/A/B rows) plus PROGRAM HUS2 tamper/refusal, full gate and production build green. | Established golden `b7d24f8315b18f3b`, ledger `df893d89527a6fb8`, then-current soak `ac87e8c1e5a8689a`, and replay `10f8592a7d856875`/`f63ccaaf8260ac6f` unchanged; final tick ×600 117.0 ms | D64 |
| V11 | 2027-01-02 | Warm exposed liquid water transfers exact voxel mass into a bounded sparse 8 m field; deterministic +x wind and upward rise, OPEN `evaporation` booking, declared gas-model provenance, HUA7 persistence and real-WASM ABI/client cause disclosure. Cold/covered water, invalid keys and over-cap writes are refused. Native 141/141, V11 WASM smoke 26 checks, closure 99, full gate and production build green; post-load transport is deterministic. | Soak `ac87e8c1e5a8689a` → `b94d93fa31713c14` (V11 is live in the seeded soak); golden `b7d24f8315b18f3b`, ledger `df893d89527a6fb8`, and established replay `10f8592a7d856875`/`f63ccaaf8260ac6f` unchanged; vapour-only fixture state `da4277ccc2440025` → `c10c41f9dcc590fc`; final tick ×600 106.9 ms | D65 |
| V12 | 2027-01-02 | Bounded cloud/rain cycle: exact whole-packet condensation, 24-tick cloud hold, one-cell rain fall, fire quenching, soil wetting, thermal-state preservation, HUA6/HUA7 weather persistence, read-only ABI and client disclosure. Native 146/146, real-WASM smoke 46 checks, closure 99, full gate and production build green; conservation, malformed-record atomicity and remainder preservation are covered. The coarse weather representation was not separately user-approved; no real-browser/device/real-legacy-file audit is claimed. | Soak `b94d93fa31713c14` → `b73fd23354932397` (716 witnessed transformations); golden `b7d24f8315b18f3b`, ledger `df893d89527a6fb8`, and replay `10f8592a7d856875`/`f63ccaaf8260ac6f` unchanged; isolated vapour pair `da4277ccc2440025` → `c10c41f9dcc590fc` unchanged; tick ×600 111.8 ms; WASM 483,679 bytes, SHA-256 `60662ea44e544b7d56100817cd90306f27d2f5526da16a3f09d57a68a2af1e02` | D66 |
| V13 | 2027-01-02 | Whole-cell erosion/deposition: strong water entrains sand/gravel/ash into resident downstream air, preserving data/aux/thermal state; weak flow stops transport and ordinary gravity settles it. Bedrock excluded; no new save field. Native 149/149, closure 99, real-WASM smoke 46 checks, full gate, typecheck and production build green; conservation, shear cutoff, repeated bounded transport, gravity settling/deposition and save/load covered. | Soak `b73fd23354932397` → `4657b4983eeb7a97` (762 witnessed transformations); golden `b7d24f8315b18f3b`, ledger `df893d89527a6fb8`, replay `10f8592a7d856875`/`f63ccaaf8260ac6f` unchanged; tick ×600 110.8 ms; WASM 486,324 bytes, SHA-256 `224f1903bf48692de2aa711f1ddf974d86b6d9373f6a1ae2ba77021b071729fb` | D67 |
| V14 | 2027-01-02 | Audited rocks & earth: STONE and DIRT conductivity sourced; SAND's 43-row density/cp/conductivity summaries derived with archived CSV and reproducible script; ambiguous DIRT density/cp and all GRAVEL bulk values restored to Assumed; COBBLE/GLASS unchanged and obsidian left open. Native 150/150, real-WASM source ABI, full gate, typecheck and production build green; dist WASM matches. | Golden `b7d24f8315b18f3b` → `f510bc3406deb5b4` intentionally; ledger `df893d89527a6fb8` → `ab7ffa9fda6065b6`; soak `4657b4983eeb7a97` (762) and replay `10f8592a7d856875`/`f63ccaaf8260ac6f` unchanged; tick ×600 144.0 ms; WASM 488,325 bytes, SHA-256 `793da2b214f22f9e79a555bf0108faf90dd906fb8dd86c6da61c625dbd7df52a` | D68 |
| V15 | 2027-01-02 | Sourced organics & atmosphere audit: AIR stays on the ISA convention; ICE-Ih density/cp are derived from IAPWS R10-06(2009) and conductivity from the NIST/Harvey table with a declared 5% band; generic wood, leaf, snow and fuel values remain explicitly Assumed/Unknown where no unique state match exists. Native 158/158, real-WASM source ABI, full gate, typecheck and production build green; dist WASM matches. | Golden `f510bc3406deb5b4` → `9ca985d7d7b1b840` intentionally; ledger `ab7ffa9fda6065b6` → `ae120dc275d205d6`; soak `4657b4983eeb7a97` (762) and replay `10f8592a7d856875`/`f63ccaaf8260ac6f` unchanged; tick ×600 132.7 ms; WASM 502,642 bytes, SHA-256 `2cf08c84478a925f33fb45ca70a485a4385b805d211414a0eb89dc3cd2a2bdca` | D69 |
