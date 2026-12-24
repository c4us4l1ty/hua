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
| The look: the reference, light, air and materials | [`ART-DIRECTION.md`](ART-DIRECTION.md) |
| Process, toolchain, schedule | [`BUILD-PLAN.md`](BUILD-PLAN.md) |
| Provenance of ideas | [`REFERENCE.md`](REFERENCE.md) |
| Disagreements | this file |

## 2. Closed decisions (verified or chosen)

| # | Decision | Why / evidence |
| --- | --- | --- |
| D1 | **Rust is the simulation language.** The kernel is `wasm32-unknown-unknown`. | Determinism, `no_std`-style discipline, auditable source; the user's explicit request; odderon's precedent. |
| D2 | **Zero external crates.** | `crates.io` is unreachable from the sandbox (verified). The JS boundary is hand-written. Also odderon's position. |
| D3 | **Local compile via `@rustbin` is the compiler of record.** | Verified 2026-12-22: `rustc 1.88.0`, `cargo 1.88.0`, `rust-std` for `wasm32-unknown-unknown`; a module was built and executed in Node. |
| D4 | **The renderer is raw WebGL2, no engine**, with the calls made from TypeScript. | A voxel renderer needs ~4 shaders; a scene graph is dead weight. No `three.js`. |
| D5 | **Zero binary assets; textures are generated at boot.** Brush characters are committed as SVG path text. | Potato memory budget; odderon's R1. `paint.rs`; `glyphs.ts` is generated from Ma Shan Zheng (OFL 1.1, licence shipped in `web/public/`). |
| D6 | **The slice is the scope.** The full vision is not attempted. | Three days; the ladder in [`GAME-DESIGN.md`](GAME-DESIGN.md) §2 is the scope. |
| D7 | **Outcomes are never authored.** Trees grow; fire spreads; water flows. | The thesis. An outcome that fails to emerge is a bug in the kit. |
| D8 | **The wasm artifact is build output and is git-ignored.** | A checkout rebuilds it with `npm run rust:install && npm run build:wasm`. |
| D9 | **The look follows the user's reference image**: a hazy, low-sun voxel valley with spruce, blue ridges and a snow range. The words stay Hua's own (brush characters, the 化书). | The user supplied the image on 2026-12-22. It replaces a painted look the agent had proposed, which was never confirmed. |
| D10 | **The kernel never makes matter from nothing.** A cell that moved or changed gets no further laws from its old id; flame heats no hotter than 900 K. | Before the fix 100 steam condensed into 124 water and a flame turned stone to lava; `tools/kernel-smoke.mjs` now checks both. |
| D11 | **Natural land is rounded; what the player places or digs keeps its cut edges** until a law moves or remakes it. | Smoke tests: a placed block is 0.87 wide against 0.37 as land; a dug hole is 0.89 deep against a 0.49 dimple. |
| D12 | **Saves are format HUA3.** Saves from the first build are rejected; temperatures reset on load. | The landforms changed, so old deltas no longer fit. `save.rs`. |
| D13 | **No screen passes. Edges are multisampled**, and leaves and flame use alpha-to-coverage — except on the baseline GPUs (PERFORMANCE §0), where multisampling is off. | Without it foliage edges shimmer. It is about 30% of a phone frame on the software rasterizer; a potato device reported 20 fps with it on, and at the resolutions those chips run there is little edge left to save. |
| D14 | **Beyond the walkable square lies a drawn backdrop** with no blocks and no laws: ridges, forests and a snow range, 1152 blocks each way. | The reference's depth does not fit in 256 × 256 blocks, and the player is held inside them. `far.rs`. See §4. |
| D15 | **The first view is composed**: worldgen plants seven spruces, one of them great, and a worn track at the arrival. Elsewhere land and trees come from the seeded rules. | So the game opens on the reference's composition. Laws treat these trees as any other wood. `world.rs`. |
| D16 | **Saves store deltas between a chunk and the land the seed grows, not the chunk.** Changed cells at 4 bytes each under a tag word; a chunk over a quarter changed writes the old dense record. The pristine form is cached per modified chunk at its first save and cleared on load. | Dense wrote 8 KB per touched chunk: 402 KB for ~50 chunks measured in the browser. Sparse wrote 2.4 KB for the same world, and re-saving costs milliseconds. Old dense saves still load. `save.rs`. |
| D17 | **Budget Adreno 6xx (610-629) is baseline, and the ladder has a basement.** Detection widened from Adreno 5xx only; Q10 (no grass, 0.4 DPR) sits below the Q8-Q9 floor for the governor to find. The `?fps` overlay prints the GPU name so the next report names its chip. | A device still reported 20-23 fps after the floor: a 619-class chip the narrow pattern waved through as strong kept multisampling on. `tools/gpu-smoke.mjs` holds the corpus so the pattern cannot narrow again unnoticed. |
| D16 | **Rust does the computing; TypeScript drives the browser.** The player, streaming, culling and draw order, the day's light, particles, textures and sound samples are in the kernel. | The user's instruction of 2026-12-22. Same draw calls at 8 viewpoints and same 4,000-step walks as the TypeScript it replaced; boot painting 109 → 37 ms. [`ENGINE.md`](ENGINE.md) §8. |
| D18 | **Determinism is proven, not asserted.** The golden scenario (`crates/hua-core/src/golden.rs`: seed 12345, scripted edits, 600 ticks) runs as identical Rust natively and in wasm; `tools/golden.mjs` compares both sides with the committed `tools/golden.txt`. `ci/kernel-policy.sh` enforces ENGINE §4/§8 by grep (R1–R6), and `.github/workflows/ci.yml` mirrors the local record (`npm run gate`). Kernel floats are classified STATE / PRESENTATION / BORDERLINE ([`ENGINE.md`](ENGINE.md) §4); only STATE is bit-locked. Closes Q8; supersedes Q4. | 2026-12-24: `67a5db64c87343ac` — native == wasm == golden.txt on first bootstrap. Negative tests: tampered golden.txt, injected `HashMap`, injected `sin()` in `noise.rs` each fail their gate. The @rustbin rustc package ships no host std, so `tools/rust-toolchain.mjs` now also installs and copies the host `rust-std` package. |
| D19 | **The material table drives the laws (S1).** Phase transitions (`melt`/`boil`/`freeze` + targets, hysteresis in the rows), heat sources and spawn temperatures (`source_k`/`spawn_k`), liquid pacing and spread (`flow_period`/`spread`), sim dispatch (`kind`) and heat exchange (`conductivity` × `heat_capacity`, energy exchanged not temperature) are all read from `Mat` rows. The two liquid processors merge into one `process_liquid`; dispatch no longer matches on block id. `Mat::name` is deleted (never read; names live in the client). Policy R7 (field list derived from the struct) fails any dead table field. The one remaining id-keyed law is the water↔lava meet pair. | 2026-12-24: kernel-smoke 87/87, including the heat-capacity ordering pin (stone 1255 K out-warms water 917 K beside lava — reversed under conductivity-only heat) and the glass-never-melts row pin. Compiler warning "fields melt, boil are never read" gone. Golden re-bootstrapped `67a5db64c87343ac` → `d7181c2d705d9161` (heat path + liquid merge). Ice/snow melt rows corrected 273→274 K to match shipped behaviour and the laws panel. Found en route: `tools/golden.mjs` printed signed i64 — a hash with the top bit set never matched native; now `BigInt.asUintN(64, …)`. |
| D20 | **Closure is generated, not hand-listed (S3).** `hua_material_rows` (stride 24) exports the `Mat` table and `hua_set_temp` is a tool-facing write for exact threshold probes; neither is wrapped in `web/`. `tools/closure-smoke.mjs` derives spawn (27), phase-at-threshold (16), inert-solid (36) and source (2) expectations from the rows and drives the real world, then soaks a seeded random edit script twice (900 edits, 1200 ticks each): hashes must match, ids/temperatures stay in bounds, the event stream stays well-formed, and no bedrock is created in the edited volume. Adding a row or threshold extends the battery with no new test code. | 2026-12-24: 88 generated cases + soak PASS (soak hash `95732b7c93688052`, 455 witnessed transformations); kernel-smoke 88/88. Negative probe: bypassing ICE in `phase()` fails the battery naming the row's prediction. The battery's first run caught steam's pre-phase 1 K cooling (369 K condenses in the same tick at the 368 K threshold) — modelled in the predictor; sim behaviour unchanged, golden untouched. |
| D21 | **A session is a proof: the transformation scroll (S4).** The game records its whole input stream — seed; per-frame steps (packed keys, look deltas quantized to µrad, dt to µs, and the ticks run that frame: recorded, never re-derived from the float accumulator); digs/places stamped with tick+frame and the *resulting* id (a dig records 0); per-frame view-stream calls and reach (residency is part of hashed state, so it is part of the scroll); fly/respawn ops — sealed with two new folds: `hua_state_hash` (every resident chunk's blocks, light, glow, temperature, per-id data and hand-shaped bits, plus seed and tick; resident-set dependent by design, like `hua_world_hash`) and `hua_player_state_hash` (position, velocity, gaze, flags, timers). The Book of Transformations exports the seal as a shareable `.hus` file (HUS1 container, `web/src/scroll-codec.js` — one implementation shared by game and verifier, so exported bytes are exactly replayable bytes); `npm run check:replay` replays headlessly on the same kernel and demands both hashes. Replay applies ops/edits before their frame's step (the live order), asserts each edit's tick stamp against the replay tick count, and applies post-last-frame edits/ops after the loop. A mid-session save *load* is unrecorded and breaks the scroll — honestly, by hash mismatch. | 2026-12-24: a scripted 600-frame session (253 ticks, 39 hand edits including 2 poured lava, fly on/off, respawn, reach changes 2→3→2) encodes to 20,212 bytes and replays in ~1 s to identical state `f99ba3fcafa6ae63` and player `900f7a07eeec6228` hashes; golden untouched. Negative probes: a flipped scroll byte and a tampered final look both diverge the player hash, truncation fails the length check, and mutating the `source_k` pin in `sim::step` (+1 K) diverges the state hash. Two probes that could not bite were found and discarded en route — an ICE bypass (no ice in this seed's spawn residency) and pinning inside `process_liquid` (`step()`'s hot-set pin runs after it and overwrites) — which is what probing is for. |
| D22 | **The Book asks: progression by knowledge (S7).** The Book of Transformations gains asks — six witnessed transformations (from→to by cause) that complete on first witness and put new matter in the hand. Rules are pure and shared (`web/src/asks.js`, pinned by `tools/asks-smoke.mjs`): starter matter is dirt, stone, sand, water, log, seed, planks; asks unlock fire (stone from the sea, MEET), lava (it catches, KINDLE), ice (a garden, GROW), glass (glass from sand, HEAT), cobble (it boils, HEAT); the capstone (quenched, QUENCH) unlocks nothing. Completion is order-free and once-only; the hotbar dims locked slots and refuses them. Every ask is achievable with starter matter plus the natural world (lava lakes are the wild heat source). Persistence extends the Book's `localStorage` save to `{entries, asks.done}`; legacy entry-only saves migrate by entry-proven completion (`mergeAskState`) so existing players keep earned unlocks. Kernel change: the sand row now declares `melt 1100 → GLASS` — lava-class heat only (fire's 900 K source cannot reach it) — so glass becomes a transformation the world can perform, not only a block the hand can place. | 2026-12-24: asks-smoke 46 checks PASS, in gate + CI. Closure battery auto-grew 88→90 cases (sand's new melt probes at 1099/1100 K); golden unchanged (the scenario never heats sand). Sand melt probed before choosing: at 1200 K a single lava neighbour equilibrates at 1161 K (unreachable) while sand *in* lava melts — 1100 K chosen and verified (glass beside one lava cell at tick 31). Kernel-smoke sand pins unaffected. |

## 3. Decisions closed 2026-12-22 (user selection)

| # | Question | Decision | Evidence |
| --- | --- | --- | --- |
| **Q1** | **Stack.** | **A — Rust core + TypeScript/WebGL2.** Rust kernel → `wasm32-unknown-unknown`; TS for the browser (raw WebGL2 calls, UI, input, audio, storage; D16); zero external crates; one-way pointer boundary. | User selected `rust_ts`. Toolchain verified locally. |
| **Q2** | **Scope.** | **Full slice H0–H9.** Worldgen, FPS controls, mining/building, fire/water/heat/phase/gravity, plant growth, day/night, saving, mobile + menus. | User selected `full`. |
| **Q3** | **Art.** | **Painterly**, muted; zero binary assets. Now defined by the reference image (D9). | User selected `painterly`, then supplied the reference. |
| **Q4** | **CI.** | **Local `@rustbin` only, for now.** No GitHub Actions gate during the 3-day window; revisit after the slice ships. **Superseded 2026-12-24 by D18:** the workflow exists (`.github/workflows/ci.yml`); local `npm run gate` remains the fast record. | User selected `local`. |
| **Q5** | **Save location.** | **IndexedDB** for chunks/world, **localStorage** for settings. | Chosen by the agent (minor); recorded for completeness. |

## 3b. Open decisions (non-blocking)

| # | Question | Note |
| --- | --- | --- |
| Q6 | Render distance default | 4 chunks (9×9 columns); adjustable in settings. |
| Q7 | World height | 96 (6 chunks of 16). |

## 4. Contradictions left open on purpose

- **"DLSS5-level graphics" vs Intel UHD.** DLSS requires RTX; it is not attainable on the baseline.
  The honest target is the reference's soft, hazy look: baked shadows and AO, light and haze per
  vertex, textures generated at boot, no screen passes. **60 fps on the baseline hardware is
  unmeasured, and the look costs several times the first build's frame time**
  ([`PERFORMANCE.md`](PERFORMANCE.md) §7). Recorded rather than pretended.
- **Full simulation vs three days.** The vision is a multi-year project; the slice is ~1 % of it.
  The slice is what ships; the vision is what guides it.
- **"Nothing drawn is inert" (law 9) vs the backdrop (D14).** The far ridges are drawn and no law
  touches them. They are out of reach, so this changes no play, but it is an exception to the law.

## 5. Adding to this page

One row per decision, with the evidence. A decision without evidence is a wish. When a document and
this page disagree, this page wins and the document is corrected in the same commit.
