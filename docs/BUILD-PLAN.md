# Hua — build plan

Status: **plan.** The process and schedule of record. Today is 2026-12-22; the target is a playable
slice by 2026-12-25.

## 0. The three facts that shape the plan

1. **Three days.** The scope is a vertical slice, not the vision. The ladder in
   [`GAME-DESIGN.md`](GAME-DESIGN.md) §2 is the scope.
2. **The baseline hardware is weak.** Intel UHD 4 GB and Android 8+ at 60 fps. Every design decision
   is checked against [`PERFORMANCE.md`](PERFORMANCE.md).
3. **The toolchain is unusual but working.** Rust is supplied by npm (`@rustbin`), not by a system
   install, and the project has **zero external crates**. See §2.

## 1. The shape of the build

One engine, two layers, and the boundary is the whole design:

```
hua-core (Rust → wasm32-unknown-unknown, std only, zero external crates)
   world state · material table · worldgen · simulation · mesher · save/load
web (TypeScript + WebGL2, no engine, no framework)
   renderer · input · UI · audio · JS↔WASM boundary
```

A layer may only import from the side below it. The kernel never draws; the renderer never
simulates. Every player-visible number is a reading of kernel state.

## 2. The toolchain

### 2.1 Local Rust via npm (verified 2026-12-22)

`static.rust-lang.org` and `crates.io` are unreachable from this sandbox. The npm registry — which
*is* reachable — carries the official toolchain as packages:

| Package | Provides |
| --- | --- |
| `@rustbin/rustc-1.88.0-x86_64-unknown-linux-gnu` | `rustc` + `librustc_driver` |
| `@rustbin/cargo-1.88.0-x86_64-unknown-linux-gnu` | `cargo` |
| `@rustbin/rust-std-1.88.0-wasm32-unknown-unknown` | `core`/`std` rlibs for the wasm target |
| `@rustbin/rust-std-1.88.0-x86_64-unknown-linux-gnu` | host std |
| `@rustbin/clippy-…`, `@rustbin/rustfmt-…` | lints / formatter (optional) |

**Verified:** assembled into one prefix and pointed at with `PATH`/`RUSTC`, this compiles, tests and
builds a `cdylib` for `wasm32-unknown-unknown` with no network. The built module was instantiated
in Node and its exports returned correct results. (This is exactly how odderon's
[`BUILD-PLAN.md` §2.1](https://github.com/c4us4l1ty/odderon/blob/main/docs/BUILD-PLAN.md) describes
doing it — the discovery is recorded there too.)

Consequences:

- **Zero external crates.** No `wasm-bindgen`, no `serde`, no `glam`, no `noise`. The JS boundary is
  hand-written `#[no_mangle] pub extern "C"` functions over wasm linear memory. This is also
  odderon's position, so it is a discipline we can copy rather than a limitation we suffer.
- The wasm target's `std` is available; `Vec`/`String`/`Box` work. No threads, no filesystem.

### 2.2 CI (added 2026-12-24, DECISIONS D18)

`.github/workflows/ci.yml` runs two jobs: kernel policy + typecheck (fast, no toolchain), then
wasm build + kernel-smoke + perf-smoke + golden. It mirrors the local record, `npm run gate`;
local `@rustbin` remains the compiler of record for iteration, since developing against a
remote queue is how a 3-day budget dies. This closes Q4's "no CI during the window" stance.
Historical note, kept honest: when §2.2 first said this (2026-12-22), no workflow existed and
the token could not read Actions settings — a workflow has to be pushed to be tested. First run
observed 2026-12-24: run `51619671187` **green** on push, both jobs — including the golden hash
agreeing with the local bootstrap on GitHub's runner, a second machine.

### 2.3 Repository layout (planned)

```
hua/
  crates/hua-core/        Rust kernel → wasm
  web/                    TypeScript + WebGL2 + Vite
  tools/                  build + perf harness (JS)
  docs/                   this folder
  package.json            scripts: rust:install, build:wasm, dev, build
  .gitignore              node_modules, dist, target, *.wasm
```

The wasm artifact is build output and is git-ignored; a fresh checkout runs `npm run rust:install`
then `npm run build:wasm`.

## 3. The increment loop (four steps, never skip step 4)

| Step | Who | What | Artefact |
| --- | --- | --- | --- |
| 1. Build | agent | The smallest playable/measurable thing, on the branch. | Code |
| 2. Instrument | agent | The read-out that makes the claim checkable (fps, tick, draw calls, mesh ms). | On-screen debug overlay |
| 3. Measure | user | Run it on the target hardware, report the number, including when it is bad. | A number + screenshot |
| 4. Correct | agent | If the number contradicts [`PERFORMANCE.md`](PERFORMANCE.md), fix the document and the code together; record what was learned. | [`DECISIONS.md`](DECISIONS.md) entry |

## 4. The three days

### Day 1 — 2026-12-22: foundation (H0–H4)

- Scaffold: `package.json`, Vite, TS config, `.gitignore`, `rust:install` script.
- `hua-core`: chunk storage (typed arrays), block ids, material table, deterministic RNG, worldgen
  (heightmap + caves + ores + trees), mesher (face-culled, AO-baked), C-ABI.
- `web`: WebGL2 bootstrap, shader, generated textures, chunk renderer, camera.
- Player: pointer lock, WASD, jump, gravity, AABB collision.
- Hand: voxel raycast, break/place, hotbar.
- **Gate:** a generated world renders and can be walked through and edited at ≥ 30 fps.

### Day 2 — 2026-12-23: emergence (H5–H7)

- Simulation: temperature field, heat diffusion, phase change, fire, water/lava flow, gravity.
- Lighting: skylight + block light propagation, day/night cycle, sky + fog.
- Life: growth rules.
- Particles + procedural audio (if the core lands early).
- **Gate:** the P1/P2/P3 tests in [`GAME-DESIGN.md`](GAME-DESIGN.md) §1 pass.

### Day 3 — 2026-12-24: ship (H8–H9)

- Save/load (seed + chunk deltas) to IndexedDB; player state.
- Performance pass: greedy meshing if needed, render/sim radius tuning, zero per-frame allocation.
- Mobile touch controls, responsive UI, menus, settings.
- Build, deploy to the preview, measure, fix. **Buffer for integration.**
- **Gate:** a first-time player can spawn, mine, place, burn, flood, save and reload on desktop and
  a phone-sized viewport, at 60 fps on the baseline hardware.

### 2026-12-25: release the slice.

## 5. Risks specific to this plan

| Risk | Severity | Mitigation |
| --- | --- | --- |
| Scope: the vision is 100+ person-years | **Fatal if unmanaged** | The ladder is the scope; each rung is demoable; never start a subsystem without a slice that consumes it. |
| The Rust↔TS ABI is hand-written | High | One direction only (TS calls Rust); pointers + lengths; no callbacks; a smoke test at H0. |
| Three days is not enough for H5–H7 | High | Cut ruthlessly: if a system is not needed for the P1–P3 tests, it is deferred. |
| Potato frame rate | Medium | Budget first; render/sim radius are the levers; greedy meshing is the reserve. |
| Look judged only from software-rendered screenshots | Medium | Compare the same views before and after ([`ART-DIRECTION.md`](ART-DIRECTION.md) §6); play it on real hardware. |
| Toolchain fragility | Low | `@rustbin` verified; the wasm is committed-adjacent build output and can be rebuilt. |
| CI latency (~30 min) | Medium | Local `npm run gate` is the record; CI mirrors it and stays fast deterministic gates only (D18). |

## 6. What "done" means for the slice

Five measurable claims:

1. The page renders a generated world and the wasm is the state source (no JS-side world copy).
2. The player can walk, jump, mine and place, with collision.
3. Fire spreads, water flows, heat diffuses and phase changes occur — with no script.
4. Save and reload reproduces the world.
5. Frame time is within the [`PERFORMANCE.md`](PERFORMANCE.md) budget on the baseline hardware.

If claim 5 fails, the pre-decided lever is: **reduce render distance, then reduce resolution**, in
that order. That is decided now so a bad measurement produces a design change, not a rationalisation.

## 7. Status log

### 2026-12-22 (Day 1, H0 vertical slice)

- Rust kernel builds to `web/public/hua_core.wasm` (81 KB release) via
  `node tools/build-wasm.mjs`; TypeScript typechecks and `vite build` succeeds.
- `node tools/kernel-smoke.mjs`: **27/27 checks pass** — ABI shape, determinism (same seed → same
  hash), material flags, spawn validity, mesh header/size consistency, set/sky-light, save/load
  round trip, quiet-world tick stability, fire spread, water flow.
- WebGL2 renderer + player + input + HUD + touch controls written; dev server serves the page
  and kernel. Browser-side fps confirmation pending (no GPU in the build sandbox).
- Bugs found and fixed while proving H0 (the slice earns its keep):
  - Block-light flood expanded into ungenerated neighbours forever (queue overflow panic).
    Now a bounded in-chunk relaxation; light entering from neighbours arrives via bleed passes.
  - `compute_light_all` generated the whole 256×256×96 world at startup (~14 s). Now relights
    resident chunks only; `ensure_chunk` lights each chunk as it generates.
  - Placed blocks never woke the simulation unless within ±2 of the analytic terrain surface.
    `set_block` now enqueues the cell + neighbours; the player-area scan band widened.
  - Save header length check read past the buffer on truncated saves (panic = aborted wasm).
- Known slice limitations (accepted, recorded): a chunk's light is not refreshed when a later
  neighbour generates above it; `hua_world_hash` covers resident chunks only, so it is a
  same-residency determinism check, not a save-identity check.

### 2026-12-22 (Day 1, playability fix)

The first browser playtest reported "cannot move". No browser/GPU exists in the build sandbox, so
the fix hardens every failure mode that can make the embedded preview feel dead, and verifies the
controller logic headlessly:

- Pointer lock is now optional. If the browser/embedding page refuses it, drag-to-look engages
  (a stationary click still breaks/places). Enter is handled in `main.ts` with a real button that
  enables only once the kernel and renderer are ready; the canvas is focusable and focused on entry.
- Save loading races a 1.2 s timeout — a blocked IndexedDB can no longer stall startup.
- The frame loop schedules the next `requestAnimationFrame` first and isolates player/sim/render
  errors, so one bad frame (or a halted sim tick) never freezes input. Chunk streaming budget is
  adaptive (1–4/frame by frame time), and the per-frame whole-world hash in the debug line is gone.
- Player: substepped axis collision, proper ground probe, one-block step-up assist, and an
  `ensureFree` unstick (lift/spiral/respawn) so spawning inside foliage or a restored save can
  never permanently trap the player. `R` respawns.
- Verified with a fake-kernel harness (esbuild bundle + Node): walk, strafe, jump/land, step-up,
  2-high wall blocking, unstick, look yaw — all pass. Kernel smoke still 27/27.
- Also completed from the limitation list: targeted-block outline is drawn, and plants/seeds render
  as diagonal cross-quads (both windings) in the blend pass instead of textured cubes.

### 2026-12-22 (Day 1 close-out: H5–H7 proofs, H9 polish, performance measurement)

- Kernel smoke now **31/31**, adding the ladder gates: heat diffusion (stone above lava
  293 K → 449 K), phase change (ice beside lava melts), plant growth (seed on soil grows;
  seed floating without soil/water does not). H5 (elements), H6 (light/day-night), H7 (life)
  are implemented and proven headlessly.
- H9 polish: CPU particle pool (break debris, place puffs, fire/lava embers, splashes,
  landing dust) drawn as one GL POINTS pass; fully procedural WebAudio SFX (per-material
  break/place/step recipes, splash, landing thud; `M` mutes); swimming (buoyant sink,
  hold-jump stroke) — verified headlessly; night sky gets stars + moon; mobile gets a
  lower default view distance/DPR and safe-area insets.
- Adaptive quality governor (the pre-decided lever order): if the frame-time EMA stays
  under ~43 fps, it steps down view distance 5→4→3, then pixel-ratio cap 2→1.5→1.25→1,
  one notch per ~2 s, announced by toast and shown as `Q<n>` in the debug line.
- Performance measured (`node tools/perf-smoke.mjs`, sandbox CPU): `world_new` 172 ms,
  generate+mesh 150 chunks 327 ms (160k tris; ~2.2 ms/chunk → ~1.6 s to stream r=5 cold,
  spread over frames by the streaming budget), 600 sim ticks 30 ms (0.05 ms/tick),
  save <1 ms (40 B fresh: seed + empty deltas), load 174 ms, single edit
  (set+relight+mesh) 0.33 ms. GPU fps on the baseline Intel UHD / Android hardware remains
  the one number only the player's machine can give — the debug overlay + governor are the
  instruments; if `Q` climbs past 2 on the potato, the next lever is greedy meshing.

### 2026-12-22 (Day 1 close-out, continued: Android 8 performance + identity guardrail)

Playtest on an Android 8 potato: lag. Re-reading [`READTHIS.md`](../READTHIS.md) also
sharpened a design guardrail: blocks are only the substrate — Hua's identity is primitives
and laws ("the developer defines the laws, the player discovers the consequences"), so the
roadmap must not drift into Minecraft feature-cloning (no hunger/health/mobs/recipes).
Generative power and potato performance outrank feature accumulation.

- Fill-rate cuts (the mobile bottleneck): opaque terrain renders first and the sky pass
  runs afterwards with `LEQUAL` depth, so the sky fragment shader only executes on pixels
  no terrain covered — previously it shaded the full screen and terrain painted over it.
  Sky sun/moon `pow()` discs replaced with `smoothstep` + squared glow; stars/moon gated
  behind a night branch with a cheaper hash; terrain fragment drops both `normalize()`s
  (unit axis normals, pre-normalized sun). Empty chunks skip their draw calls entirely;
  the transparent pass is distance-culled before the fog far plane.
- Touch devices now start at Q4 (view distance 3, DPR 1.25×) instead of near-max, mesh
  budget capped at 2/frame, sim at 10 Hz. The governor is bidirectional: it climbs back
  toward Q2 only after two consecutive ~60 fps checks, so a strong phone still gets
  quality, and a potato stays smooth instead of starting in a hole.
- Identity in-game: `L` (or the LAWS touch button) opens “the laws so far” — the kernel’s
  then-current constants (293 K ambient, freeze/melt/boil/condense thresholds, 1500 K stone
  melt, 520 K ignition, plant light ≥ 8) presented as discoverable laws. The later realism
  audit records these as discretised/game calibrations, not measured physics; see
  [`ENGINE.md`](ENGINE.md) §7. Watch item: if Q5 still lags on the target Android device,
  greedy meshing is next.

### 2026-12-22 (Android 8 at ~30 fps: second performance pass)

Target device reported ~30 fps after the first pass. Remaining costs, attacked in order:

- Chunk generation+lighting on a slow ARM core: `compute_light_chunk`’s sky scan did a
  world-space `get_block` per cell from y=95 down for every column. It now scans resident
  chunks by direct local indexing (absent = air, same semantics; smoke suite still
  31/31). Touch mesh budget drops to 1 chunk/frame whenever frame time exceeds 25 ms.
- Texture sampling: the atlas had no mipmaps, so distant terrain sampled full-resolution
  texels with huge footprints (Mali cache thrash + shimmer). Mipmaps are generated at
  upload (`LINEAR_MIPMAP_LINEAR`); the existing UV inset limits tile bleed.
- View distance floor: the ladder gained Q6 (view distance 2, DPR 1×), and touch devices
  now start at Q5 (rd 3, DPR 1×) instead of Q4 — the governor reaches the floor within
  seconds if the device needs it, and still climbs back toward Q2 only on proven headroom.
- Minor: blend pass sets the terrain program once instead of per chunk.

If the device still cannot hold ~60 fps at Q6, the frame is vertex/CPU-bound in meshing
and greedy meshing becomes the next build (recorded lever, not yet needed on desktop).

### 2026-12-22 (identity pass + third performance pass)

Distinct identity, per [`READTHIS.md`](../READTHIS.md) (“a discovery medium, not a
construction medium”): the aimed-at material now has an **inspector** (bottom-right)
showing its name, live temperature in kelvin, light level, and its governing law —
the *Observe* step of Hua’s loop, which block-clone games don’t have. Verbs renamed
to match: blocks are **unmade** and **formed**, the hotbar is labelled **MATTER**
(a palette of substances, not an inventory). Together with the `L` laws panel this
frames play as experimenting on a law-governed world rather than mining/building.

Performance, round three:

- Chunk streaming is now **time-sliced** (millisecond deadline, ≥1 chunk guaranteed)
  instead of count-based, so expensive chunks on a slow CPU cannot spike a frame.
- The mesher builds a 20³ neighbour cache once per chunk (interior copied from the
  chunk, only the halo shell pays world lookups; all-air chunks early-out), replacing
  up to ~25k `get_block` calls per solid chunk with array reads. Triangle output is
  unchanged (160,572 tris on the perf fixture) — smoke suite still 31/31.
- Quality ladder gains Q7 (rd 2, DPR 0.75×) as the floor below Q6.

### 2026-12-22 (the reference look, and a fix batch)

- The look now follows the user's reference image ([`DECISIONS.md`](DECISIONS.md) D9): new
  landforms, a composed first view (D15), a far field with a snow range (D14), baked sun shadows,
  brush characters for matter and the 化书, a record of the changes the player has witnessed.
- Fixed: matter appearing from vacated cells, flame melting stone, dug holes barely showing under
  the new rounding, and a slow save store letting a new world overwrite the old one.
- Saves are format HUA3; saves from the first build are not read.
- Frame time rose severalfold on the software rasterizer ([`PERFORMANCE.md`](PERFORMANCE.md) §7).
  The open risk is frame rate on the Intel UHD and Android 8 baseline: **measure there next.**

### 2026-12-24 (S2: determinism proven — golden hash, kernel policy, CI)

- Sophistication rung S2 ([`DECISIONS.md`](DECISIONS.md) D18, [`ENGINE.md`](ENGINE.md) §4):
  the golden scenario (seed 12345, scripted edits, 600 ticks across gravity, flow, fire,
  heat, phase change, meet and growth) hashes identically natively and in wasm —
  `67a5db64c87343ac`, committed in `tools/golden.txt`, checked by `tools/golden.mjs`.
  `ci/kernel-policy.sh` enforces R1–R6 by grep; `.github/workflows/ci.yml` mirrors
  `npm run gate`. Kernel-smoke grows by one check (golden export present): 85/85 PASS.
- Float classification recorded in ENGINE §4. One grandfathered state-path hazard: the
  arrival track's `.sin()` in `world.rs` — replacing it changes generated land and breaks
  HUA3 saves (D12), so policy R1 exempts exactly that line until the next worldgen change.
- Found en route: the @rustbin rustc package ships **no host std** (empty
  `lib/rustlib/<host>/lib`), so `tools/rust-toolchain.mjs` now installs and copies the host
  `rust-std` package as well; without it the native golden example cannot build.
- The compiler states the next rung's debt plainly: `melt`/`boil` are never read (the phase
  table in `sim.rs` is hard-coded) — S1 makes the material table drive the laws.
- Gates all pass locally (`npm run gate`: typecheck, policy, wasm, kernel-smoke 85/85,
  perf-smoke, golden). First GitHub Actions run `51619671187`: **green**, both jobs — the
  golden hash agreed with the local bootstrap on a second machine.

### 2026-12-24 (S1: the material table drives the laws)

- Sophistication rung S1 ([`DECISIONS.md`](DECISIONS.md) D19): `melt`/`boil` were dead
  fields (compiler-confirmed) while `phase()` hard-coded six transitions and heat
  sources were a hard-coded match. Now phase change, `source_k`/`spawn_k`, liquid
  `flow_period`/`spread`, dispatch `kind` and heat-capacity-weighted exchange are all
  read from `Mat` rows; `process_water`+`process_lava` merge into one `process_liquid`;
  `Mat::name` deleted. Ice/snow melt rows corrected 273→274 K (the shipped behaviour
  and the laws panel always said 274; the row was stale).
- Behaviour genuinely changes in one place, on purpose: water (capacity 255) now warms
  about half as fast beside lava as stone (128) — kernel-smoke pins the ordering
  (stone 1255 K vs water 917 K after 120 ticks; conductivity-only heat reversed it).
  Everything else pinned by the 85 prior checks is unchanged: **87/87**.
- Golden re-bootstrapped `67a5db64c87343ac` → `d7181c2d705d9161` (D18 protocol: same
  commit, reason recorded). Policy gains R7 (derived field list; a synthetic dead
  field fails the gate). Also fixed: `tools/golden.mjs` printed the u64 hash as signed
  i64, so any future hash with the top bit set would have failed spuriously.
- Gates all pass locally (`npm run gate`). CI run `51620736997` for this commit:
  **green**, both jobs — golden `d7181c2d705d9161` agreed on GitHub's runner.

### 2026-12-24 (S3: closure battery + soak)

- Sophistication rung S3 ([`DECISIONS.md`](DECISIONS.md) D20): expectations are
  generated from the kernel's own table (`hua_material_rows`, stride 24) instead of
  hand-listed in JS — spawn temperatures for all 27 ids, phase predictions at
  threshold−1/threshold for every melt/boil/freeze row, inert solids at 200/373/2000 K,
  and heat sources holding `source_k`. A seeded soak (900 random edits + 1200 ticks,
  run twice) must reproduce its world hash (`95732b7c93688052`) with in-range ids and
  temperatures, well-formed events, and no bedrock created in the edited volume.
- The battery caught a real interaction on its first run: steam cools 1 K in its
  processor *before* phase runs, so 369 K condenses in the same tick at the 368 K
  threshold. Modelled in the predictor (sim behaviour unchanged — golden untouched),
  and recorded in D20 rather than papered over.
- Negative probe (ICE bypassed in `phase()`): battery fails naming the row's
  prediction; restored green. Kernel-smoke gains the two export-presence checks: 88/88.
- S3 adds no sim behaviour — two tool-facing exports (`hua_material_rows`,
  `hua_set_temp`), neither wrapped in `web/`. Gates: `npm run gate` (now incl. closure)
  all pass locally; CI run `51622568693` for this commit **green**, both jobs.

### 2026-12-24 (S4: proof-of-transformation scroll)

- Sophistication rung S4 ([`DECISIONS.md`](DECISIONS.md) D21): a Hua session is now a
  proof. The client records seed + per-frame steps (keys, look quantized to µrad, dt to
  µs, ticks run that frame), tick+frame-stamped digs/places with resulting ids, per-frame
  view-stream calls+reach, and fly/respawn ops; two new kernel folds seal it —
  `hua_state_hash` (resident blocks/light/glow/temp/data/shaped + seed + tick) and
  `hua_player_state_hash`. The Book of Transformations exports the sealed HUS1 scroll
  (`.hus`); `tools/replay-smoke.mjs` (`npm run check:replay`, in gate + CI) replays it
  headlessly in a fresh world and demands both hashes. The codec is a single shared
  implementation (`web/src/scroll-codec.js`) between game and verifier.
- Design points the audit forced: tick counts are *recorded* per frame (the live float
  accumulator is not re-derived — µs quantization drift would flip boundary ticks);
  stream calls are recorded because residency is hashed state and the live call count is
  a wall-clock budget; edits apply through `hua_place_block` + `relight` (the hand's own
  path — `shaped` bits differ from `set_block`); post-last-frame edits/ops (an export
  clicked between frames) apply after the replay loop.
- Evidence: scripted session (600 frames, 253 ticks, 39 edits incl. 2 hand-poured lava,
  fly/respawn, reach 2→3→2) → 20,212-byte scroll → identical state/player hashes in ~1 s.
  Negatives: flipped byte / tampered look diverge the player hash; truncated file fails
  the length check; `source_k` pin +1 K in `sim::step` diverges the state hash. Two
  probes discarded as unable to bite (ICE bypass — no ice near this seed's spawn;
  `process_liquid` pin — overwritten by `step()`'s hot-set pin): recorded in D21.
  Kernel-smoke 89/89 (scroll-export checks); golden untouched at `d7181c2d705d9161`.
- Gates: `npm run gate` (now incl. replay) all pass locally; CI run `51624692332` for
  this commit **green**, both jobs.
- **Post-S4 end-to-end audit (same day)** — one critical catch: the recorder stamped
  edits/ops/streams/seal with main.ts's `frames` counter, which the FPS meter resets
  every 500 ms — every live scroll from a session over ~1 s had wrapping frame indices
  (the headless tool never used that counter, so CI stayed green). The recorder now uses
  its own monotonic `scrollFrame`. Also fixed: replay boot now mirrors the game's
  pre-frame `unstick` (spawn-inside-foliage parity); the export blob URL is revoked after
  a grace period (immediate revoke can cancel the download in Firefox); exports from a
  restored save now warn at export time that replay-from-seed cannot match; the codec
  rejects structurally impossible scrolls at decode (steps≠frames, zero stream calls,
  out-of-range stamps); the tool gained a zero-frame (empty) scroll self-check. Verified
  by a cold `npm run gate` (wiped target + wasm) and a 200-case codec round-trip fuzz.
  CI run `51625355850` **green**, both jobs.

### 2026-12-24 (S7: the Book asks — progression by knowledge)

- The playable loop Hua always described: the Book of Transformations now *asks* for six
  transformations (stone from the sea, it catches, a garden, glass from sand, it boils,
  quenched). First witness completes an ask and puts new matter in the hand — fire, lava,
  ice, glass, cobble were free in the palette; now they are earned. Starter hand: dirt,
  stone, sand, water, log, seed, planks. Rules are pure (`web/src/asks.js`, shared with
  `tools/asks-smoke.mjs`: 46 checks in gate + CI); completion is order-free, once-only;
  legacy Book saves migrate by entry-proven completion so existing players lose nothing.
- Kernel change (one row): sand declares `melt 1100 → GLASS`. Chosen by probe: at 1200 K
  sand *in* lava melts but sand beside one lava cell equilibrates at 1161 K — unreachable;
  at 1100 K both paths work (glass at tick 31 beside a single lava cell) and fire (900 K)
  still cannot reach it. The closure battery auto-grew 88 → 90 cases from the row change;
  golden unchanged (its scenario never heats sand). Laws panel updated to teach it.
- Client: Book panel renders the asks with hints and completion state; hotbar dims locked
  slots and refuses selection with a pointer to the Book; completion announces + toasts
  the unlock by name. No kernel behaviour changes beyond the sand row.
- Gates: `npm run gate` (now incl. asks) all pass locally; CI run `51626919412` for this
  commit **green**, both jobs.

### 2027-01-01 (Phase 2 increment 1–2: conservation account, first Information primitives)

- **Increment 1 — the conservation account moved from shelf to STATE path.** `ledger.rs`
  now holds the compensated books separately from `physics.rs`'s reference models, and the
  heat solver books every face it moves: closed ENERGY `+q`/`-q`, entropy production
  `q·(1/T_to − 1/T_from)`, and the named OPEN declarations (fire/lava source hold, kindled
  first heat, the flame's warm-up of a neighbour, the declared gas model's 1 K step, and the
  final numerical clamps). The account never blocks a transition — refusals are counted, so it
  is an audit, not a hidden veto. `tools/ledger-smoke.mjs` is in `npm run gate` and CI:
  digest `0c7decd4472c07e1`, 206,759 faces, 735 OPEN terms, 0 refusals, closed-book net 0 J.
  `ci/kernel-policy.sh` now lists `ledger.rs` as STATE and no longer exempts the books by
  accident. Golden unchanged at `480997ddec6f82d4`; HUA3 behaviour unchanged.
- **Increment 2 — the first Information primitive is three declared rows, not fake matter.**
  `脉` `SIGNAL` stores level 0..15 in `data[]`; sources feed it 15 and each cell thins it by
  one. `灯` `LAMP` answers one pulse. `门` `GATE` opens where two pulses meet it. The rows
  dispatch by `Mat::kind`, glow through the same tracked emitter set as fire (binary quiet/lit
  emission), and their `data` bytes are part of full-state/golden/save — a pulse cannot be
  invented or lost by reload/replay. The bulk fields are labeled
  `game-control-primitive-*-approximation` in the SI table; they are not measurements and not
  minerals. All three are starter matter (`PALETTE` and starter unlocks), and the laws panel
  states the rule. This is the first rung of Information, not a language: memory, registers,
  composable logic and automation are still not built.
- Closure battery auto-grew from the table (spawn 27→30 cases, phase 16→18) to **93** total;
  soak hash is `64e510df7ecf62bd`, witnessed 338 transformations. Native tests are now **29**
  (ledger wiring, face conservation, source declaration, pulse run/attenuation/de-energize,
  gate threshold and save/hash behaviour). Asks/PAL palette updated; asks-smoke still passes.
  Golden unchanged. wasm is 293.1 KB.
- **Honest meter:** these are two rungs of the Phase-2 climb toward the multi-year version, not
  ~20% of it. `Assumed`→measured material data, latent/chemical closed books, and memory/
  automation remain open; 60 fps on baseline hardware is *still* not device-measured.

### 2027-01-01 (Phase 2 increment 3 — "Wire Hua to Helicity": latent heat, finite fire, substeps and the steam fix landed)

Helicity's validated latent-heat primitives are being ported into hua-core as STATE-path
code, provenance-labelled, with no helicity dependency (R1/zero-dep kept). The Fire port
(FiniteSource) and the time-scale/substep accounting are not landed yet.

- **Latent-heat phase change is the law now, not an instant flip.** `thermo.rs` carries the
  `PhaseCell` enthalpy method ported from Helicity (specific-enthalpy state, pinned transition
  temperatures, sensible-vs-apparent capacity, equalisation-limited explicit exchange, lattice
  internal zero at 273.15 K for solids) with Helicity provenance. `world.rs` gains a fractional
  `Chunk.latent` accumulator, saved with HUA3 (hashes), reset by HUA3 load exactly like
  temperature/residual. `sim.rs` pins a cell at its plateau once it stands at/past the threshold
  and folds every joule past the plateau into the latent bill (`deposit_latent`); the transition
  fires exactly when the bill is paid — never before, never at the row's spawn temperature — so no
  joule crosses the plateau for free. `process_steam` routes its thinning law through the same
  plateau (through `store_plateau`) rather than draining around it. `blocks.rs` rows carry fusion and
  vaporisation heats, declared `Assumed` with σ and standard enthalpy table provenance:
  water fusion 3.34e5 (σ1e3), water vaporisation 2.257e6 (σ5e3, 373 K), basalt/lava class 4.2e5
  (σ1e5), silica 1.5e5 (σ5e4); every other row is `Unknown` and never flips on latent energy
  alone. `ledger.rs` books latent heat now — it is in the conservation account, not hidden in a
  special case. Closure battery got a declared carve-out: a live `source_k` row (lava, fire) never
  reaches its freeze line while the source holds — the hold outranks the phase law, the same way
  the closure model already held it for steam.
- **The lava–ice test changed, the physics did not.** The end-to-end test demanded the ice cell land
  on exactly 274 K after melting; the enthalpy law pays the fusion bill from the overshoot first, so
  the cell lands where its bill and its remaining sensible heat put it (276 K recorded). The
  assertion is now a range (274..=293 K) and the sealed liquid box has a STONE floor so the lava
  cannot fall away and cool for free. No budget or tolerance was moved to force a green.
- **Golden re-baselined twice in this increment, deliberately, in both cases with the reason
  recorded in the decision log, not silently.** First for the latent phase-change law
  (`480997ddec6f82d4` → `bf93b75249d26e3c`): transition temperatures now pin at
  plateaus, not at spawn temperatures. Second for the finite fire store (`bf93b75249d26e3c` →
  `0217afcd0a5dfeed`): fire cells now carry transient fuel state folded into the hash and end by
  chemical depletion. Ledger digest moved `0c7decd4472c07e1` → `0af1fd4b7bfd391f` (latent) →
  `3270a7b9a55e53a3` (fire store: 237,325 faces, 801 named OPEN terms, still 0 refusals, net 0 J).
  Soak `d5077cd4f87a694d` (272) → `c5054e692d7e0f0b` (271 witnessed transformations); replay
  state/player `bc3844fd8aad9b52`/`f63ccaaf8260ac6f` → `e357854849540271`/`f63ccaaf8260ac6f`;
  closure still 93 cases; native suite **41/41** (new fire-store test); wasm 301.9 KB.
- **Honest meter (latent half, written mid-increment, superseded by the fire paragraph below):**
  phase law measured where the table says so and honestly `Unknown` where it does not.
- **Fire is a finite store now, not a boundary condition.** `Chunk.fuel` (transient, folded into
  full-state/golden hashes, HUA3-reset on load like `temp_residual`/`latent`) carries the joules a
  flame has left. `process_fire` charges a newborn flame `FIRE_FUEL_J = 6.0e5 J` (declared, sized so
  the declared idle draw reproduces the old 24-tick clock exactly: 6.0e5 / (3.0e5 W · 1/12 s)) and
  drains it every tick through Helicity's FiniteSource law (`thermo::FiniteSource::release_j`:
  `min(remaining, max_power·dt, demand·dt)`, `FIRE_MAX_POWER_W = 5.0e6 W`): own plateau hold first
  (booked `declared source` exactly as the old hold path did), then the declared idle draw
  (`FIRE_IDLE_DRAW_W = 3.0e5 W`). The store's discharge books OPEN under the new name `fire store`;
  charge appears at ignition (+6e5) and each tick's discharge cancels it
  (`- (hold_j + idle_j)`), so the books see net ~0 across a burn's life. When the store hits zero
  the flame ends under `cause::SPENT` — same ashame 25% hash rule as the old clock, now the clock
  is the chemistry. The `+250 K/tick` neighbour warm stays an OPEN declaration by name (a voxel of
  stone needs ~5.6e9 J for 250 K; no small flame pays that) — the finite store bounds the flame's
  own lifetime and hold, not yet the neighborhood's borrowed heat. A flame loaded from a save is
  charged one fresh declared store (HUA3 resets fuel), booked open by name. Native test
  `a_flame_ends_when_its_store_runs_out_never_sooner_never_immortal` pins the behavior.
- **`deposit_latent` eligibility closed:** the vaporisation fold on warm-up now excludes KIND_GAS
  rows, mirroring `phase_completed`'s boil-flip exclusion by kind — identical selection rules in
  both, recorded in D28. Golden unchanged by this slice.
- **The time-scale got honest substeps (D30):** the heat pass now runs `HEAT_SUBSTEPS = 4` times per
  tick with dt = 1/48 s instead of one pass at 1/12 s, exactly what the Helicity hand-off prescribed.
  Stiffer faces now deliver what they can per substep instead of being smeared by the six-neighbour
  stability clamp (identical results where the clamp never bound — it moved many hashes, so it bound
  a lot of the time). `HEAT_TIME_SCALE = 1e5` itself is *not* shrunk — Helicity's own text offers the
  two options ("substep and shrink the number" or "keep a named Quantity"), and Hua keeps the named,
  σ'd, explicitly calibrated time-scale rather than pretending it measured. Golden moved deliberately
  `0217afcd0a5dfeed` → `1000982b885d25e9`; ledger digest `c958de568b415eca` (948,973 faces — four
  bookings per face now, that is honest accounting of the work done — with 824 OPEN terms, still 0
  refusals, net 0 J); soak unchanged (`c5054e692d7e0f0b`); replay `5a325777d8f93a0a`;
  `tick x600` went 42.7 ms → 59.8 ms (still comfortably under the 60 fps bar); native 41/41.
- **Steam's thinning law was a silent no-op, and sealed steam was erased by disperse — found only
  by end-to-end level testing (D31).** Two bugs: (1) the thinning read the PUBLIC rounded kelvin,
  and a 1 K loss never crosses the two-kelvin commit band — steam never cooled at all; (2) the
  dispersal branch (2%/tick) could erase steam before its ~1.35 GJ/voxel vaporisation bill was paid.
  Fixes: the thinning cools the exact (residual-included) temperature; at the saturation plateau its
  `freeze` row vetoes dispersal — saturated steam exits only by condensation, via the bill the
  thinning itself pays; dispersal above the plateau remains the declared gas model and is now booked
  with everything it erases (sensible + latent). A rise hop no longer resets newborn steam to spawn
  warmth — it carries the folded exact value. End-to-end native proof:
  `a_sealed_steam_cell_condenses_and_lands_at_the_threshold` (steam descends, pins at 368 K, pays,
  becomes WATER at the threshold). Golden moved deliberately `1000982b885d25e9` → `97b163fd1468c2e6`;
  ledger digest `b8d13f111a91f4a6` (949,003 faces, 823 OPEN); soak `83ba397a0957858f` (259 witnessed
  transformations); replay unchanged; native **42/42**; wasm 302.2 KB. The D28 "do not claim steam
  condensing end-to-end until shown" caveat is discharged.
- **Honest meter, closing the increment:** latent heat (D28), finite fire (D29), honest substeps
  (D30) and the steam end-to-end fix (D31) are all on mainline, all gate-green, all provenance-
  declared. Still open (named, not hidden): combustion's chemical energy booked **closed** (D29 only
  finite-ized and named it), environment readings (humidity/dew point/boiling-vs-altitude/ice-under-
  pressure — no Hua feature consumes them yet, so nothing was wired in to decoration), lava's `source_k`
  hold resting one explicit extra declaration short of a closed chemical story, and measured (not
  `Assumed`) material data. Still not ~20% of the multi-year version — call it three or four honest
  rungs on top of the earlier increments, with four deliberate re-baselines recorded against them and
  zero silent hash changes.

### 2027-01-01 (Phase 2 increment 4 — combustion chemical energy booked closed)

- **The named remaining debt is paid, in the smallest honest form.** The heat-and-fire increments
  (D28–D31) left exactly one unbooked term in the conservation account: the chemical energy a burn
  spends. D32 closes it. The ledger gains a closed `CHEMICAL` book (`Books::CHEMICAL`, `chemical_j:
  Sum`, folded into `Ledger::digest`); every joule a flame's store releases into heat crosses as a
  closed CHEMICAL→ENERGY transfer — the `kindle` first heat and each tick's own plateau top-up —
  booked `ENERGY +q` / `CHEMICAL -q`, the same two-call shape as `book_face`. A mixed closed/open
  mask is refused and counted, and refusals still block nothing. The store's *charge* is not a
  booking (unspent fuel potential has not moved); the store-side OPEN lens is gone; a flame reloaded
  from a HUA3 save charges a fresh store with no booking — a reload is not a flow. What leaves as
  light and flicker is a declared OPEN loss, one name, one sign, `radiated light`. The neighbour
  `+250 K/tick` warm stays OPEN (`flame`) — a store that paid a whole neighbourhood would empty in a
  few ticks and falsify fire; it is also exactly why per-voxel chemical rows must come first, and
  that rung stays open by declaration. Lava's `source_k` hold is not combustion and stays OPEN
  (`declared source`).
- **The ledger-smoke contract is redefined deliberately, not relaxed.** `hua_ledger_stride` 8→9 (a
  new `chemical` reading); the closure assertion is now `net + chemical == 0` (the old `net == 0` was
  only ever true while combustion was unbooked — conduction alone zeroes it, the burn is what breaks
  it, and now the matching debit is on the books). The old absorbed==released assertion is gone:
  combustion legitimately injects ENERGY without a matching ENERGY release, and the account now says
  where those joules came from. The native receipt prints net/chemical bits and both targets must
  agree bitwise. Golden scenario: digest `aef8f7a454ea648f`, 949,003 faces (unchanged count, as it
  must be), **819 OPEN** (`kindle` and `fire store` gone, `radiated light` appeared), 0 refusals,
  net **+897.6 MJ**, chemical **−897.6 MJ**, `net + chemical` exactly 0 in both targets.
- **Nothing the state depends on moved.** Golden unchanged at `97b163fd1468c2e6`; soak unchanged at
  `83ba397a0957858f` (259 witnessed); replay unchanged; closure battery 93; asks green; policy
  R1–R7 green; asks/palette/PALETTE untouched. New proofs: native suite **45/45** (new
  `combustion_books_closed_across_a_full_burn` — a lava-kindled flame inside a sealed stone room
  burns to `SPENT` with the closed books netting to 0 to 1e-6 J, chemical strictly negative, zero
  refusals; plus two ledger unit tests). wasm 301.9 KB.
- **Honest meter:** combustion→thermal is closed. Still open, by name and not by silence:
  `radiated light` and the neighbour `flame` warm (both OPEN, both fire), lava's `source_k` hold
  (declared, not combustion), rows carrying per-fuel combustion enthalpy (J/kg) blocked on a declared
  voxel mass — the heat model's capacities are per-voxel calibration bounds, not kg-scale, so no row
  invents one — and measured (not `Assumed`) material data. Still not ~20% of the multi-year
  version; this is the fifth honest rung of Phase 2 and, like the others, it is a bookkeeping
  boundary made honest rather than a new feature.

### 2027-01-01 (Phase 2 increment 5 — Information gains memory: `闩`)

- **Information's second rung is one bit on purpose.** D27's three control rows make information a
  thing in the world; they do not remember anything. The smallest honest memory composable from the
  existing pulse machinery is a flip-flop, and flip-flop latch is what shipped: `Mat::kind`
  `KIND_LATCH = 7`, row id 30 `闩`, `BLOCK_COUNT` 31. `process_information`'s latch branch reads
  adjacent pulse sources (heat sources, `脉`, open `门`, another latch — the usual definition),
  detects a **rising edge** on the combined inputs, and flips the remembered bit; with no edge the
  bit holds. `data` bit 0 is the remembered state — it feeds `row_glow` (lit when high, exactly
  like the other info rows) and `pulse_input` as a full-strength 15 source. `data` bit 1 is
  previous-input-high, edge memory, exposed nowhere. No directed faces, no second pulse phase, no
  new verb; the pulse law is level-clocked, so an edge that rises and falls between two
  processings is missed — declared, not hidden.
- **`闩` is starter matter** alongside `脉`/`门`/`灯` (asks.js STARTER_UNLOCKS + hotbar keys
  extended; slots 12–15 now answer `[` `]` `\` `;` — `Backquote` was already the debug toggle and
  stays out of the palette; the key legend follows). Glyph regenerated (`闩`, Ma Shan Zheng ships
  it); `web/src/glyphs.ts` now carries 55 glyphs. The laws panel teaches the rule in one sentence.
  Glow flows through the same emitter set as the other info rows; `data` is ordinary state —
  saved, hashed, replayed, rehashed.
- **Client fix in passing, recorded not hidden:** the fragment shader's `u_albedo[27]` was smaller
  than the material table since the information rows landed (rows 28–30 sampled out of bounds);
  the array is now `MATTER.length` by construction (`uniform vec3 u_albedo[MATTER_COUNT]`), so the
  two can never drift again.
- **Native suite grew 45 → 47** (`a_latch_toggles_on_rising_edge_and_holds_between_pulses`,
  `a_latch_drives_a_signal_chain_and_lamp_like_a_source`; the blocks.rs information-row test grew
  the latch and its bit-0/bit-1 glow assertions). Golden UNCHANGED at `97b163fd1468c2e6`; ledger
  digest unchanged `aef8f7a454ea648f` (949,003 faces, 819 OPEN, 0 refusals); closure battery grew
  93 → **94** cases (the soak's table-derived placement set grew the latch row; the soak hash
  deliberately re-baselined `83ba397a0957858f` → `4b20b194beda84b9`, 249 witnessed transformations);
  replay unchanged; asks green; policy R1–R7 green; wasm 303.8 KB. Zero dependencies; no helicity
  dependency.
- **Honest meter:** memory exists; registers, branching composition and automation are the open
  rungs. A level-clocked cell misses an edge shorter than one processing interval — that is the
  declared limit of this rung, not a bug to patch silently.

### 2027-01-01 (Phase 2 increment 6 — surface-environment readings, tool-side first)

- **HUA-INTEGRATION §4 (`helicity_astro::surface_env`) is ported as read-only readings, not wired
  into any law.** No Hua feature consumes them yet, so nothing was wired in to decoration — the
  port is the physics layer plus tool-facing ABI, exactly where D24 put the first read-only
  increment. Ported: Somigliana normal gravity on WGS 84 plus the free-air correction
  (`surface_gravity_ms2`, accuracy ≈ 5e-5 m/s²; 9.80665 is the 45° sea-level value, not a
  convention), water's boiling line from integrated Clausius–Clapeyron anchored at the exact
  373.15 K / 101 325 Pa definition (`boiling_point_k`, 10–200 kPa declared), the Magnus humidity
  ceiling over liquid water (`humidity_saturation_pressure_pa`, −20…+50 °C) with
  `relative_humidity` and `dew_point_k` (supersaturation reads > 1, never clamped), and the exact
  Clapeyron statement for ice under pressure (`ice_melting_k`; ice melts *colder*, and it refuses
  below 0.1 MPa rather than extrapolate). `saturation_vapour_pressure_pa` comes along as the
  integrated-Clapeyron room-temperature refusal (80–120 °C only) — the complement Magnus does not
  cover.
- **The “vs altitude” cluster is one tool-facing call.** `hua_surface_env(latitude_deg,
  altitude_m, relative_humidity, …)` (stride 6, `hua_surface_env_stride()`): gravity, ISA pressure,
  ISA temperature, boiling point at that pressure, Magnus saturation pressure at that temperature,
  dew point at that temperature and RH — one place, one altitude, one humidity fraction, derived
  against the same ISA the atmosphere reading already serves. Declared over 0–5 000 m: the game's
  terrain, and the ISA temperature at 5 km (255.65 K) still inside the Magnus range; above that the
  combined reading refuses rather than mixing ranges. Ice-under-pressure stays a standalone
  primitive — its declared range starts an order of magnitude above ISA pressures and it answers a
  compression question, not an atmosphere one.
- **Refusal discipline throughout:** every reading returns `None` outside its declared range
  (Somigliana |lat| ≤ 90° and 0–10 km; Clapeyron 10–200 kPa; Magnus 253.15–323.15 K; dew point
  RH ∈ (0, 1]; ice 0.1–50 MPa) and the ABI returns 0 rather than a number it cannot stand behind.
  Sun geometry, irradiance and colour deliberately stay at the D25 readings — §4's Meeus/Kasten–Young
  alternatives are not a drop-in and are not smuggled in as an "upgrade".
- **Native suite grew 47 → 52** (gravity/Somigliana vs the conventional values, boiling anchor and
  steam-table slopes, ice Clapeyron slope, Magnus vs steam tables, dew-point psychrometric points,
  and the combined altitude cluster vs the ISA profile). The physics ABI smoke (`npm run
  check:physics`) asserts sea level, 3 km and the refusals. Golden UNCHANGED at `97b163fd1468c2e6`;
  ledger digest unchanged `aef8f7a454ea648f`; soak unchanged `4b20b194beda84b9`; replay unchanged;
  closure 94; asks green; policy R1–R7 green; wasm 312,392 bytes (305.1 KiB). Zero dependencies;
  no helicity dependency — ported code with provenance, not a dependency.
- **Honest meter:** the readings exist; nothing consumes them yet. The first law that earns one
  flips it on with a declared provenance — frost/fog decisions reading a dew point, or boiling at
  elevation in a mountain scene. Until then they are tool- and Book-facing honesty, not gameplay.
  Still open by name: measured (not `Assumed`) material data, per-fuel combustion enthalpy (blocked
  on a declared voxel mass), `radiated light` and the neighbour `flame` warm (OPEN), lava's
  `source_k` hold, and the Information rungs above memory (registers, branching, automation).

### 2027-01-01 (Phase 2 increment 7 — boiling vs altitude, the first consuming law)

- **D34's named first consuming law landed, for the vaporisation line only.** Two declared
  calibrations, both extensions of the declared location/date scene calibration (27.7 N, day 80):
  **1 voxel = 1 m** (consistent with the gravity-derived 1.25 m playable jump) and **the scene's
  absolute altitude is 1 400 m** — the valley bowl the reference image has always shown (a hazy,
  low-sun river valley with a snow range; at 27.7 N that is the Kathmandu valley floor, ringed by
  higher ridges). Neither is a measurement claim about any real place on any given day.
- **The mechanism:** `world.rs` declares `METRES_PER_VOXEL = 1.0` and `SCENE_ALTITUDE_M = 1400.0`.
  `thermo.rs` gains `BOIL_WATER_K`, a committed 51-band floor-kelvin table of the integrated
  Clausius–Clapeyron boiling line against ISA pressure (0–5 000 m absolute), with
  `boil_adjust_k(y)` → how far below the sea-level row the vaporisation line sits at voxel `y`.
  The kernel cannot call `physics.rs` from STATE (R1), so the physics functions are not on the
  path; a native test re-derives every table entry from the live `standard_atmosphere` +
  `boiling_point_k` (51/51, exact floor equality) — the table cannot drift silently.
- **Scope, declared:** every vaporisation line rides the water Clapeyron slope until per-material
  measurements exist; the **fusion line is pressure-independent** (7e-3 K/MPa, and ice-under-
  pressure lives in `ice_melting_k` for the rare load case) and stays un-shifted. The steam
  condense pin stays at the row's 368 K — in the valley both branches now read the one saturation
  line exactly (368 K), which is the correct integer T_sat at 1 480 m; at sea level the 373/368
  gap remains untouched. Consequence: in this world, water boils at 368 K everywhere (the whole
  96-voxel altitude span rounds to the same 100 m band).
- **Touched laws:** the boil flip (`phase_completed` — plateau, bill and landing temperature all
  altitude-adjusted), the sensible/latent fold (`deposit_latent` — the overshoot pin), the
  warm-up worklist (`transition_near`), and nothing else. Freeze, fusion, combustion, the ledger,
  the information rows, worldgen, saves: untouched. `boil_adjust_k` is pure f64 multiply and an
  integer table read — no host transcendentals; R1 green.
- **Gate:** native **54/54** (new `a_valley_water_cell_boils_at_the_altitude_adjusted_plateau` —
  a sealed valley water cell flips to STEAM and lands at 368 K; plus
  `the_boil_table_matches_the_live_physics_every_band` — 51/51 bands; plus the D35 assertions in
  `phase_completed`'s unit test at sea level (adjust 0, 373 K) and in-band (adjust 5, 368 K)).
- **Golden `97b163fd1468c2e6` UNCHANGED** — the golden scenario never crosses the boil line;
  ledger `aef8f7a454ea648f` unchanged (949,003 faces, 819 OPEN); soak `4b20b194beda84b9` unchanged;
  replay unchanged; closure 94 cases (the boil checks now assert the altitude-adjusted plateau,
  mirrored as `BOIL_WATER_K` in the tool with an in-tool ISA/Clapeyron cross-check, within 1 K,
  on every run); asks green; policy R1–R7 green. wasm 305.5 KB. **No hashes moved.**
- Web text follows the world: the water tooltip says "boils at 368 K up here"; the laws blurb
  explains the valley's boiling point; ENGINE/GENESIS/REFERENCE record the altitude-adjusted line.
- **Honest meter:** the reading is consumed for boiling; it is not a license to pretend the valley
  is a weather model. Frost/dew remains its own open law (pressure-independent here), measured
  (not `Assumed`) material data is still open, per-fuel combustion enthalpy still waits on a
  declared voxel mass, and the Information rungs above memory (registers, branching, automation)
  are still open. This is the seventh honest rung of Phase 2.

### 2027-01-01 (Phase 2 increment 8 — the valley breathes: sun, sky and the kernel's clock)

- **Deliverable:** the world now has a thermal rhythm, and one clock owns it. The kernel
  derives the time of day from its own tick counter (`world.rs`: `START_TOD = 0.32` dawn at tick 0,
  `DAY_LENGTH_TICKS = 2880` — the client's committed 240 s day × 12 ticks/s — and `scene_tod`,
  all `rem_euclid`, no new state beyond the tick it already had). The client no longer keeps a
  second clock: it reads `hua_tod(w)` every frame, so the sun drawn and the sun the laws feel
  cannot drift apart. The title screen stays at dawn because the kernel does not tick until the
  valley is entered (the loop now gates on `entered`); a restored save opens at its own saved
  hour, which is the time it actually was.
- **The law (`sim.rs::step_sky` → `process_sky_exposure`):** every column in the gameplay
  neighbourhood (the ±2 band the player awakens) has exactly one face open to the sky — its
  topmost non-air cell — and that face is found by a bounded column scan every tick, *outside*
  the matter queue (the queue hugs terrain; the sun does not care about queue policy). The face
  absorbs clear-sky sunlight, weighted by the row's declared emissivity (Kirchhoff), and pays a
  blackbody exchange with the effective night sky — both signed through
  `thermo::surface_exchange_w`, ε from the material table, sun from a committed table, sky as
  blackbody. Rows whose row carries no emissivity (gases, air, flame — the table says Unknown,
  not zero) sit the increment out silently; that is a named gap, not a deployed zero. The new
  joules fold through `deposit_latent`, so sun that would push a face past a phase plateau pays
  the latent bill instead of inflating temperature. The exchange never blocks a transition and
  books nothing to the closed books.
- **Declared calibrations (new, this increment):**
  - `SOLAR_SURFACE_W_M2` (thermo.rs): one floor-W/m² entry per minute of the 240-minute day —
    the clear-sky horizontal flux at the declared scene calibration (27.7 N, day 80; the same
    location/date as D25/D35). The kernel cannot call `physics.rs` from STATE (R1), so the table
    is committed; a native test re-derives every entry from the live `surface_irradiance_w_m2` +
    `solar_elevation_deg` (≤1 W/m² on all 240) — the table cannot drift silently. Sum over the
    committed day: 74 947 W·min/m² (≈312 W/m² full-day average; ≈641 W/m² across the 117
    above-horizon minutes).
  - `SKY_EFFECTIVE_T_K = 245.0` (thermo.rs): clear, dry valley atmosphere. The valley haze would
    raise it; the game has no weather model yet — declared, not measured.
  - `SOLAR_RADIATIVE_GAME_FACTOR = 600.0` (thermo.rs): the visible day/night swing calibration.
    Same class of honesty as `HEAT_TIME_SCALE` (a named `Assumed`, basis
    `visible-day-night-thermal-swing`, σ large), and deliberately *not* unified with it — the
    heat time-scale is conduction's. Measured from the sealed scene (seed 12345, STONE floating
    at y = 80): dawn 293 K → 295 K (t 240) → 299 K (t 480) → ~301–305 K afternoon plateau
    (t 720–1200) → 303, 301, 299, 297 K across the following night; i.e. a ~10–12 K daytime
    swing that lags solar noon (thermal inertia), and a net +4–5 K/day drift toward the declared
    clear-sky equilibrium (≈309 K for ε = 0.9, full-day absorption ≈281 W/m²). **Recorded, not
    hidden:** the world warms toward the radiative equilibrium over several game days, exactly
    as a clear-sky-only world with no weather, ocean or albedo feedback must. This is a
    calibration for the readable swing, not a forecast.
- **Ledger (OPEN, named, one entry per side per tick):** `sun absorbed (declared clear-sky
  flux)` and `clear-sky radiation (declared exchange)` — aggregated over the ±2 columns, so the
  golden account books ~2 terms per tick, not one per column. The closed books are untouched
  (`net + chemical == 0` still holds bitwise); refusals stay 0.
- **Touched:** world clock fields + `scene_tod` (world.rs), `SOLAR_SURFACE_W_M2`,
  `SKY_EFFECTIVE_T_K`, `SOLAR_RADIATIVE_GAME_FACTOR`, `solar_surface_irradiance_w_m2`,
  `surface_exchange_w` (thermo.rs), `step_sky`/`process_sky_exposure` (sim.rs — the only callers;
  `process_cell` does *not* double-book), `hua_tod` export (lib.rs, C ABI), the web boundary
  (`wasm.ts`, `main.ts` — the client tod variable is gone; `DAY_SECONDS` is gone). Freeze, fusion,
  combustion, the information rows, worldgen, saves, the Book, asks, glyphs: untouched. No host
  transcendentals in the law path (table read + f64 arithmetic); R1 green.
- **Gate:** native **58/58** (new: `the_solar_table_matches_the_live_physics_every_minute` —
  240/240 within 1 W/m²; `the_sky_exchange_is_signed_and_balanced` — signs, monotonicity in T,
  NaN/zero emissivity refusal, minute wrap; `the_kernel_clock_starts_at_dawn_and_wraps_the_day`;
  `a_sky_exposed_face_tracks_the_sun_across_one_committed_day` — peak−trough ≥ 2 K, afternoon
  face above the 293 K reference, OPEN books written, 0 refusals).
- **GOLDEN DELIBERATELY re-bootstrapped `97b163fd1468c2e6` → `b03fbe0812306db1`** — the law is
  live on every sky-facing face the ±2 band awakens, so the sealed scenario's temperatures moved
  (native == wasm bitwise, re-recorded in `tools/golden.txt` with the reason). Ledger
  `aef8f7a454ea648f` → **`4f2ec8c33ed452a3`** (956,022 faces — +7,019 because sun-warmed faces
  joined the hot band; 2,019 named OPEN terms — 801 carried + ~2/tick × 600; 0 refusals;
  closed-book net +897.6 MJ balanced by chemical −897.6 MJ, bitwise in both targets). Soak
  `4b20b194beda84b9` **unchanged** (its seeded script witnesses the same ids; the sketch barely
  leaves camper-warmth kelvins). Closure 94 cases green (determinism kept by construction — the
  law is a pure function of tick and state). Replay green — the recorded session *ticks the
  kernel*, so its state hash moved with the law (`a1331a739316a356`); the player hash is
  untouched (`f63ccaaf8260ac6f`). Asks green; perf green (tick ×600 103.1 ms); policy R1–R7
  green. wasm 307.7 KB.
- **Honest meter:** the increment buys the rhythm, not the weather. Frost and dew — the §4
  dew-point reading finally earning a law of its own — remain the open rung this was built to
  feed: the night side now cools faces toward the dry-sky radiance, but no humidity is declared
  and no film is paid yet, so nothing glistens that shouldn't. The clear-sky-only equilibrium
  drift (~+4–5 K/day from a 293 K start) is declared and will need the weather model or a
  feedback term to bound — it is not a surprise buried in a hash. The Information rungs above
  memory, measured (not `Assumed`) material data, per-fuel combustion enthalpy (blocked on a
  declared voxel mass) and steam's altitude-shifted condense line all remain open, in that order
  of honesty.

### 2027-01-01 (Day 3, increment 9: the valley's dew)
- **Declared and baked:** `SCENE_SURFACE_ALBEDO = 0.35` (Assumed, basis `measured-march-surface`:
  dry-valley grass, sun 50°, α ≈ 0.28–0.33) and `SCENE_REL_HUMIDITY = 0.90` (Assumed, valley haze
  at dawn). `SOLAR_RADIATIVE_GAME_FACTOR` **retuned 600→1000** to carry the ±6 K visible swing
  across the dew point (measurement-pinned; supersedes D36's pinning note).
- **The law:** sky-facing KIND_SOLID faces pool atmospheric moisture once the face itself sits
  below the dew point (exact air-cell dew point from a committed decikelvin table, 254–323 K,
  built from the declared ρ_v; hysteresis 0.05 K). Film accrues in **integer atomic steps** of
  `max(1, floor(0.5·|deficit|))` g/tick, stored as whole grams in the cell's `data` byte
  (0–255; saturating cap = the declared voxel film capacity). Evaporates the same atomic way
  when the face is above Td. Every gram is booked to OPEN as **`atmospheric moisture (declared)`**
  — the atmosphere is not the world's. Latent heat rides `deposit_latent` + `store_heat`, so the
  film pays and receives in the same unit the phase laws use; the closed books stay bitwise zero.
- **Touched:** `thermo.rs` (albedo, retune, table, dew point fn, test guards), `sim.rs`
  (`process_sky_exposure` → `(sun, sky, film)` triple and `process_dew`), `mesh.rs` (variant bit 3
  = filmed cell), `web/src/shaders.ts` (cool glassy sheen on up-facing filmed cells), native tests
  (table drift guard, film deposit/evaporate + ledger trace, albedo sun term, booking no longer
  assumes a positive signed sum — the clear-sky valley can legally book a net-negative day).
- **GOLDEN DELIBERATELY re-bootstrapped `b03fbe0812306db1` → `3afa7b5da3331a7b`** (two declared
  reasons: the sun term moved by the albedo factor on every sky-facing face the ±2 band awakens,
  **and the film is real state** — the sealed scenario does film its exposed faces at pre-dawn
  (1–3 cells carry whole grams into the folded `data` byte, peak 144 g measured),
  so the state hash moved twice over; native == wasm bitwise). Ledger **moved** `4f2ec8c33ed452a3` → **`85c6e82b39067ec1`** (951,901 faces, −4,121
  — the retuned exchange no longer pushes as many faces over the booked-band threshold; named
  OPEN terms 2,019 → 2,037; 0 refusals; closed book unchanged, net +897.6 MJ balanced by
  chemical −897.6 MJ bitwise in both targets). Soak `4b20b194beda84b9` unchanged. **Replay state
  hash moved** `a1331a739316a356` → `9a85de9cf7b024c6` (the recorded session ticks the kernel, so
  the retuned sun law moved the resident state; the player hash is untouched `f63ccaaf8260ac6f`).
  Asks green; policy R1–R7 green; closure green (94); golden/ledger re-baselined in
  the same commit as the reason recorded here and in D37.
- **The byte accident the gate caught:** `data` on `KIND_SOLID` rows is not free — the plant
  rows (`SEED`, `PLANT1`, `PLANT2`, `TALLGRASS`) carry the declared growth counter there. The
  film law initially wrote every solid face and the kernel smoke caught it: a seed on soil never
  grew, because evaporation kept pushing its counter back down. The film law now **refuses rows
  whose `data` byte carries declared gameplay meaning** (the plant flag) rather than share the
  byte silently, and the glisten bit in the mesher skips the same rows. Nothing else on land
  matter overloads that byte (liquids are a different kind; information rows are not
  `KIND_SOLID`).
- **Sealed-world witness:** a one-off native diagnostic (removed after the measurement, not
  committed) ran the golden scenario to completion and counted filmed cells per tick — 600 of
  600 ticks carry a film (1–3 cells; peak 144 g) — so the film law is exercised end-to-end by
  the gate, not only by its unit test.
- **Honest meter:** the frost rung stays open by honesty, not oversight — the committed scene
  never reaches 273 K at this factor, so no frost law is shipped and the laws panel says so.
  What *does* now exist: humidity declared, dew point law-bound, latent-heat-correct film
  deposit/evaporate, glisten rendering, and a books-honest ledger for every gram. The sky
  still brings no weather system proper (no advection, no precipitation); dew is the valley's
  whisper, not its storm.


### 2027-01-01 (Day 3, increment 10 — per-fuel combustion enthalpy)
- **Declared and committed:** the voxel mass block cleared with D35 (1 voxel = 1 m — a cell is
  1 m³). `thermo` gains `FIRE_FUEL_J` (moved, unchanged, the D29 anchor — the fire D29
  calibrated against is still the fire it builds), `COMBUSTION_J_PER_KG` (committed 31-slot
  table, rows 6/7/11/21/22/23/24 filled; log & planks 1.8e7, dry foliage/grass 1.7e7, oily seed
  1.9e7 — **Assumed-class literature LHV ballpark, dated 2027-01-01, σ 20 %, not bench
  measurements**) and `combustion_store_j()`: store = anchor × (ρ_fuel·h_fuel)/(ρ_log·h_log).
  Measured-ratio differentiation over a declared master constant — the solar-table honesty class.
- **Touched:** `thermo.rs` (constants + `combustion_store_j` + drift/ordering test),
  `sim.rs` (FIRE_FUEL_J references → `crate::thermo`; `ignite` reads the fuel id before the
  transform; the reload path charges the anchor, declared), native tests (+2). Nothing else:
  idle draw, plateau hold, FiniteSource, D32 closed booking, ash-by-hash SPENT — all unchanged.
- **Reload honesty:** a flame from a HUA3 save charges the anchor (the save carries no fuel
  identity). Declared in D38; a reload is not a flow at the ledger boundary (D32).
- **Gate:** native **62/62** (new `the_fuel_store_scales_with_density_and_enthalpy` — exact
  ratio identities, declared-fallback rows, and the planks > log > seed > leaves ordering;
  `a_leaves_flame_burns_out_before_a_log_flame_in_the_same_room` — two identical sealed rooms,
  lava kindling, leaves dies strictly before log). **Golden deliberately re-bootstrapped**
  `3afa7b5da3331a7b` → `3b3afc7bc9472e6e` (per-fuel stores moved resident flame stoichiometry;
  native == wasm bitwise). Ledger `85c6e82b39067ec1` → **`592893b3fdc1a8f5`** (951,907 faces,
  +6; 2,050 named OPEN terms; 0 refusals; closed book bitwise unchanged). Replay state
  `9a85de9cf7b024c6` → `37a93cb3bc103cf3` (player untouched). Closure 94 green; asks green;
  perf green; policy R1–R7 green; soak unchanged `4b20b194beda84b9`. wasm 309.9 KB.
- **Honest meter:** the enthalpies are declared literature ratios, not measurements — the
  `Source`-cited bench data rung (real datasets with `Source` revisions) stays open, and the
  material rows remain Assumed-class throughout. The flame now knows *that* it burns pine
  better than grass; it does not yet know anything about chemistry beyond enthalpy of
  combustion. Information rungs above memory and the weather system remain open.


### 2027-01-01 (Day 3, increment 11 — the water row stops being an approximation)
- **The rung and its shape:** "measured (not `Assumed`) material data" lands first for the
  **water row** — the load-bearing row of the thermal arc (the film pays `LATENT_WATER_VAPOR`,
  the dew tables, the boil line, the face exchange). Method: CoolProp 8.2.0 (PyPI wheel,
  default `Water` EOS), read 2027-01-01 at a declared state point; values are **derived**, not
  assumed — σ declared per quantity; retained-`Assumed`: fusion (no solid EOS in the method) and
  liquid-surface emissivity (no EOS supplies it). The vaporisation enthalpy is derived at the
  valley's altitude-adjusted T_sat (368.15 K, D35), not at the sea-level reference.
- **Guards (new):** `the_water_row_carries_the_cited_eos_derivation` pins values + Derived tags +
  Assumed retention; the old `current_bulk_approximations_are_not_called_measured` became a
  **global no-`Measured`-without-a-pinned-source guard**. `physics-smoke.mjs` asserts derived
  codes 2/2/2 and the EOS values on the ABI.
- **Gate:** native **63/63**. **Golden deliberately re-bootstrapped** `3b3afc7bc9472e6e` →
  `11728459cacbe245` (row thermophysics moved; native == wasm bitwise). Ledger
  `592893b3fdc1a8f5` → **`b10216a9231a0f5a`** (faces identical 951,907; 2,050 OPEN terms; 0
  refusals; closed book bitwise unchanged). Replay `37a93cb3bc103cf3` → `6a63a154cf37a4f8`
  (player untouched). Soak **moved for the first time since D35**: `4b20b194beda84b9` →
  `2727b72af398ece7` (witnessed transformations unchanged at 249; only temperatures moved).
  Closure 94 green; asks green; perf green; R1–R7 green. wasm 310.2 KB.
- **Honest meter:** one row Derived; the rest of the table stays Assumed-class. Next candidates
  in this pattern: ice Ih density (row 917.0 vs the 916.7 convention), the steam gas cp/k pair,
  the basalt fusion class, then the plank/log rows D38 named. `Measured` stays unavailable until
  a source revision is pinned. Fusion and emissivity stay Assumed here by construction.

### 2027-01-01 (Day 3, increment 12 — steam derived at its spawn point; ice corrected)
- **The rung:** the D39 derivation pattern carries to the water-adjacent rows. Steam's
  density/cp/k are derived from the cited EOS at the row's declared 400 K / 1 atm spawn point
  (0.5549 kg/m³, 2009.3 J/kg/K, 0.02683 W/m/K — was 0.60 / 2080 / 0.025 assumed); emissivity
  stays `Unknown` by construction. Ice Ih density corrected 917.0 → 916.7 kg/m³ to the quoted
  convention band already committed in `physics.rs::RHO_ICE_KG_M3` (quoted, not re-derived).
- **Gate:** native **64/64**. **Golden deliberately re-bootstrapped** `11728459cacbe245` →
  `5c2f3b7dfaad16b5`; ledger `b10216a9231a0f5a` → **`e54a8d894ee92d78`** (faces 951,907 →
  951,917 (+10); 2,050 OPEN terms; 0 refusals; closed book bitwise unchanged). Replay UNCHANGED
  `6a63a154cf37a4f8`; soak UNCHANGED `2727b72af398ece7`; closure 94 green; asks/perf green.
- **Honest meter:** the rest of the table is still Assumed-class (the basalt fusion class,
  the fuel-row densities, the plant canopy approximation) — each now gate-verified for the
  same treatment whenever a cited method is committed for it. No row anywhere claims
  measurement.

### 2027-01-01 (Day 3, increment 13 — the Book asks for a seventh transformation)
- **The rung:** D31/D35/D39/D40 made steam fully honest matter; the world already performs
  condensation — so the Book now asks for it. `It condenses` (`it-condenses`): witness
  `STEAM → WATER` by cause `COLD` (deterministic — the freeze-side path), unlocking `汽`
  steam in the hand. The capstone stays `Quenched`; palette grows to 17 ids.
- **Touched:** `web/src/asks.js` (one data row), `web/src/matter.ts` (PALETTE append),
  `tools/asks-smoke.mjs` (PALETTE mirror + header note), ENGINE/GAME-DESIGN asks rows,
  DECISIONS D41. **Kernel untouched** — the ask witnesses an existing law; no golden/ledger/
  replay/soak hash moves; asks-smoke now reports the seventh triple (completion, unlock,
  once-only) green. Asks remain the world's own verbs — no scripted completions.
- **Honest meter:** two further deterministic asks are now *possible* and remain unclaimed
  (snow crust by COLD on cold matter; ash by SPENT). The asks stay small on purpose —
  they are the world's verbs, not a quest track.

### 2027-01-01 (Day 3, increment 14 — the Information rung grows a second bit: `计`)
- **The rung:** D33 shipped one-bit memory; the declared open frontier is registers and
  automation. The honest next primitive is a two-bit counter — the same rising-edge clock,
  the same `data` byte, no directed faces. `KIND_COUNTER = 8`; bits 0-1 count rising edges
  (wrapping 3 → 0); the high bit is the output — a half-period level held at counts 2 and 3,
  dividing a full input cycle by four and chaining (two counters = ÷16). Bit 3 is
  previous-input-high (edge memory, not exposed). `计` is starter matter; palette grows to
  18 ids; hotbar keys extended (`'` steam, `,` counter); glyph regenerated (56 glyphs).
- **Gate:** native **66/66** (two new end-to-end tests + the information-row provenance/glow
  test grew the counter). Golden **UNCHANGED** `5c2f3b7dfaad16b5`; ledger **UNCHANGED**
  `e54a8d894ee92d78` (951,917 faces; 2,050 OPEN; 0 refusals); replay **UNCHANGED**
  `6a63a154cf37a4f8`; soak **deliberately re-baselined** `2727b72af398ece7` →
  **`287ea1e8ce3afd6c`** (witnessed 249 → **261** — the counter joined the soak's
  table-derived placement set); closure grew 94 → **95** cases; asks green; policy R1–R7
  green; wasm 312.2 KB.
- **Honest meter:** no automation, no registers beyond two bits, no branching composition,
  and no persistence of a partial count through a save migration (it is ordinary `data` and
  rides the save like the latch's bit). A pulse faster than two processings between edges is
  still missed — level-clocked, declared.

### 2027-01-01 (Day 3, bug hunt — no increment number, no law moved)
- **The hunt:** static warnings (all 16 `cargo check` warnings are never-used
  public API/const lints — no dead logic in law paths, and no `unwrap`/`expect`
  on any runtime law path; every one sits in tests or on static finite
  constants), FFI boundary review (`unsafe` confined to `lib.rs`, alloc/dealloc
  pairs symmetric), palette/key wiring re-verified end-to-end (PALETTE 18,
  ui key-label string length 18 — `1…0 - = [ ] \ ; ' ,`), asks invariants
  re-pinned by the shared smoke, and a stale-constant sweep across
  tools/kernel/closure (31→32 carried everywhere; `physics.rs` Clapeyron
  constants are the committed 373.15 K/0 °C anchors by construction and now
  say so in comments — the D39/D40 row derivations are different, declared
  state points, not drift).
- **What it found and fixed:** (1) the 법 (laws) panel never taught the new
  `计` law — the D42 row reaches the Book/asks but the panel is the teaching
  surface; it now does. (2) the help overlay still listed only `1–9 0 - =` —
  now lists all slot keys through `'` and `,`. (3) `tools/physics-smoke.mjs`
  pinned the water row (D39) but not the steam row (D40) — the steam slice is
  now asserted end to end (values, `Derived` codes 2/2/2, emissivity
  `Unknown`/NaN). (4) Five BUILD-PLAN increment headers were dated
  2026-01-01 (increments 9, 10, 11, 13, 14) — all are 2027 work; corrected.
- **Hashes:** none move — every change is documentation, an assertion-only
  smoke addition, or comments. Gate re-run green after the fixes (native
  66/66, golden `5c2f3b7dfaad16b5`, ledger `e54a8d894ee92d78`, soak
  `287ea1e8ce3afd6c`, closure 95, asks, perf, replay unchanged).

### 2027-01-01 (Phase 3 rung P3.1 — the inverter `非`, increment 15)
- **The plan:** [`PLAN-PHASE-3.md`](PLAN-PHASE-3.md) sets the rung ladder and the gate for each
  rung. The vision defines no percentage, so progress is counted in rungs that pass a gate, not
  in a guessed fraction of the vision.
- **The rung:** a complement. `KIND_NOT = 9`, block id 32 (`非`), starter matter. Lit while no
  pulse reaches it. Decision row D43.
- **What it taught, measured:** the grid is undirected, so an inverter reads its own output
  through any wire it drives. A lone inverter beside a wire oscillates. A loop of one inverter
  and three wires settles into a period of 8 ticks. An even loop of two inverters also
  oscillates, which refutes the parity theory this increment started from. The test that
  expected it to hold was replaced by the measured behaviour, not weakened. Directed faces (P3.2)
  are the fix.
- **Gate:** native 69/69 (`an_inverter_is_lit_until_a_pulse_reaches_it`,
  `an_inverter_loop_with_three_wires_is_a_clock`,
  `an_inverter_that_drives_a_wire_it_reads_oscillates`); golden UNCHANGED `5c2f3b7dfaad16b5`;
  ledger UNCHANGED `e54a8d894ee92d78`; soak UNCHANGED `287ea1e8ce3afd6c`; closure 95; asks
  green; perf green; replay unchanged; policy R1–R7 green; wasm 321,666 bytes.
- **Pins moved, deliberately:** `kernel-smoke` block count 32 → 33; the combustion table in
  `thermo.rs` gained one row (compiler-enforced); the asks-smoke palette mirror gained id 32;
  glyphs 56 → 57 (regenerated; the diff adds one glyph and changes only the count comment).
- **Honest meter:** the inverter works only when it drives non-emitting matter. No directed
  faces, no read-out, no register wider than two bits, and the browser look of the new slot is
  not checked in this sandbox.

### 2027-01-01 (Phase 3 rung P3.2 — directed faces, increment 16)
- **The rung:** the fix for D43's finding. An inverter now has a facing, and a facing inverter
  drives only its front and reads only its back. Set by the hand: the inverter faces the face the
  player aimed at. Decision row D44.
- **The gate, met:** a three-inverter chain across wires computes NOT for both inputs; a lone
  directed inverter that drives a wire it cannot hear stays stable (the D43 pair oscillated
  undirected); the facing survives the data byte; a hand-placed inverter faces the aimed-at face.
- **A mistake, kept:** the first chain test used a flame as its input, which burned out by tick
  ~25. The law was right; the test held its input too briefly. It now uses standing lava.
- **Gate:** native 73/73 (4 new); golden `5c2f3b7dfaad16b5`, ledger `e54a8d894ee92d78`, soak
  `287ea1e8ce3afd6c`, closure 95, asks, perf, replay all UNCHANGED; wasm 322,323 bytes.
- **Honest meter:** wires are still undirected, and the facing is not drawn on the block.

### 2027-01-01 (Phase 3 rungs P3.3 and P3.4 — the readout and the four-bit register, increments 17-18)
- **P3.3 (D45):** `显` DISPLAY reads the counter or register beside it and shows its value as
  brightness (0 dark; 1..15 at 4..18). Gate met: the display equals the counter after every edge
  of two full cycles.
- **P3.4 (D46):** `存` REGISTER counts rising edges to fifteen, wraps, holds, and its top bit drives
  a lamp at eight. Gate met for *count and hold*. **Load is not built** and is recorded as deferred:
  nothing can yet carry a value into a register from outside.
- **Gate:** native 75/75; golden `5c2f3b7dfaad16b5`, ledger `e54a8d894ee92d78`, soak
  `287ea1e8ce3afd6c`, closure 95, asks, perf, replay all UNCHANGED; glyphs 58; palette 21.
- **Honest meter:** no load, no device check of the 21-slot palette, readout is brightness not a
  digit.

### 2027-01-01 (Phase 3 composition — increment 19: information evaluates synchronously, D47)
- **The machine:** an inverter ring (clock) → two directed inverters (a buffer that carries a
  one-tick pulse as a wide one) → a four-bit register → a display. No script counts.
- **The finding:** the machine stalled at one. The cause was the information timing law: cells
  were processed in place, so a one-tick pulse was missed by the next cell. That was the declared
  D33 limit, and it was binding for composition.
- **The fix:** synchronous evaluation. Information writes commit together at the end of each
  tick's cell pass (`World::pending_info`). Non-information physics is unchanged.
- **Consequences, pinned:** ring period 16 ticks (was 8); display lags its register by one tick;
  the clock counts once per period in order. Gate: native 76/76.
- **Gate:** golden `5c2f3b7dfaad16b5`, ledger `e54a8d894ee92d78`, soak `287ea1e8ce3afd6c`,
  closure 95, replay `6a63a154cf37a4f8` all UNCHANGED; wasm 326,673 bytes.
- Increment 19 (P3.4 load, D51): serial-bus load of a nibble through the bottom (clock) and top
  (data) faces. Gate: `a_register_loads_a_nibble_serially_then_counts_and_holds` passes; full
  `npm run gate` EXIT 0; native 78/78; golden `5c2f3b7dfaad16b5` unchanged. Debug: the lava
  that appeared to vanish was a liquid falling into air, fixed by a stone clock floor in the test.
- Increment 20 (P3.7 v0, D52): `declare.rs` parses and validates data-only row declarations; refuses
  unknown kinds, keys and out-of-range values. Gate: native 87/87 (9 new); `npm run gate` EXIT 0;
  golden `5c2f3b7dfaad16b5` and ledger `e54a8d894ee92d78` unchanged. Not done: declared rows in the
  world table; P3.6 sourcing (31 Assumed rows remain); P3.5 device frame rate.
- Increment 21 (P3.6 sourcing attempt, D53): granite relabel to Measured tried and refused by the
  no-measurement guard (a source revision must be pinned). Reverted. No values or hashes changed.
  Gate after revert: `npm run gate` EXIT 0; native 87/87; golden `5c2f3b7dfaad16b5` unchanged.
- Increment 22 (P3.6 batch 1, D54): granite bulk density, specific heat and conductivity relabelled
  `Measured` from a pinned secondary source (matmake, citing Cardarelli 2018 and CRC 97th), values
  unchanged. Guard narrowed to STONE with a pinned source; R1 exemption widened to `Source`. Gate:
  `npm run gate` EXIT 0; golden `5c2f3b7dfaad16b5`, ledger `e54a8d894ee92d78` unchanged.
- Increment 23 (V1–V4, D55–D58): world-owned material rows, atomic declaration registration, HUA4
  persistence and declaration-aware hashes, plus the Book Forge with live declared palette/glyph/
  matter entries and HUS2 declaration scroll replay. Built-in-only HUS1 remains byte-compatible.
  Gate: `npm run typecheck`, Vite `npm run build`, and full `npm run gate` EXIT 0 (native 97/97,
  R1–R7, closure 95, Forge/replay/asks/perf/golden); built-in golden, ledger, soak and replay
  baselines unchanged. Verification here is headless smoke plus production build; a visual/device
  browser check remains for the later browser close-out.
- Increment 24 (V5, D59 — soil, moisture & competition): separate per-cell fertility/moisture arrays,
  deterministic soil defaults, water uptake, mature-plant light competition, temperature bounds and
  bare-stone refusal. HUA5 stores only non-default soil sparsely; HUA3/HUA4 and HUS1 remain compatible.
  Gate: `npm run gate` EXIT 0 (native **101/101**, R1–R7, closure **95**, kernel, replay/HUS1+HUS2,
  Forge, asks, ledger, perf and golden); `npm run build` EXIT 0. Golden `5c2f3b7dfaad16b5` →
  **`1c28803133668883`**; ledger UNCHANGED `e54a8d894ee92d78`; soak `287ea1e8ce3afd6c` →
  **`ba11afcd3bdd1f57`**; replay `6a63a154cf37a4f8` → **`23abcdf0f1117a93`**, player unchanged
  `f63ccaaf8260ac6f`. Real browser/WebGL visual and device verification remains open.

### 2027-01-02 (V10 — data-only PROGRAM truth tables, increment 25)
- **The increment:** add `KIND_PROGRAM = 13` and a validated eight-entry declaration table. The
  syntax is `name = and_process`, `kind = program`, and
  `table = 0,0,0,0,0,0,0,1`; entries are indexed by control/A/B bits `000` through `111`, with
  opcodes `0` low, `1` high and `2` hold. Unknown opcodes and malformed tables are refused, never
  evaluated as code. The processor uses ordinary directed control/A/B input faces and one output
  face, with a distinct `0xb000` auxiliary tag and strict PROGRAM four-face ABI.
- **Persistence and compatibility:** canonical declaration source (including the table) is saved and
  hashed; per-cell wiring/output use HUA6 auxiliary state. HUS2 replay validates the same source.
  Existing built-in ids, HUS1 encoding, legacy declaration layout refusal and established hashes are
  unchanged. Declared PROGRAM rows use the generated `序` glyph and the Forge hint documents the
  table syntax.
- **Gate:** `npm run gate` and `npm run build` both EXIT 0. Native **137/137**, real-WASM PROGRAM
  smoke **51 checks**, policy R1–R7, closure **99**, SELECT, replay including PROGRAM HUS2
  carriage/tamper/refusal, Forge, asks, ledger, performance and native==WASM golden all pass. Golden **`b7d24f8315b18f3b`**, ledger
  **`df893d89527a6fb8`**, then-current soak **`ac87e8c1e5a8689a`**, and established replay state/player
  **`10f8592a7d856875`/`f63ccaaf8260ac6f`** are unchanged. Final-gate tick ×600 measured **117.0 ms**.
  Rebuilt ignored WASM artifact: **426,792 bytes**, SHA-256
  **`cdd789eb88bc50b15f6cda1dd834843e71b3708de152613051d548878e144f52`**; glyph set **60**.
- **Honest meter:** the table is deliberately bounded data, not a general programming language.
  No real-browser visual or device audit is claimed; the new ABI and persistence paths are covered
  by native and real-WASM smoke tests.

### 2027-01-02 (V11 — evaporation and coarse vapour, increment 26)
- **The increment:** warm, sky-facing liquid water with a declared vapour transition and finite SI
  properties transfers one whole voxel into a sparse 8 m field. The field stores exact `u64` grams,
  advects from a snapshot with declared +x wind and upward rise, and is bounded by cell and total-mass
  caps. Cold/covered water and invalid writes do nothing. Water's density and latent heat retain their
  D39 Derived provenance; the wind, rise, periods, warm threshold and humidity index are Assumed game
  calibrations. The humidity number is not an EOS relative humidity. Latent heat is booked OPEN as
  `evaporation`; no closed-atmosphere claim is made.
- **Persistence and client:** HUA7 adds validated sparse `VAPR` records and preserves HUA3–HUA6 and
  empty-field behavior. New WASM read/total/config exports and TypeScript wrappers expose exact mass
  and the declared configuration. The Book's `EVAPORATE=12`/`气` cause describes the coarse atmospheric
  destination, and the laws panel discloses the approximation. At that increment, clouds, rain and
  a rendered weather layer were left for V12; the bounded cloud/rain cycle is recorded below.
- **Gate:** `npm run gate` and `npm run build` both EXIT 0. Native **141/141**, policy R1–R7, closure
  **99**, real-WASM V11 smoke **26 checks**, SELECT/PROGRAM, replay including legacy seals, Forge,
  asks, ledger, performance and native==WASM golden all pass. The committed-day pool loses mass with
  exact field accounting; cold/covered refusal, bounds, malformed HUA7 atomicity and deterministic
  post-load transport are covered.
- **Intentional hashes:** seeded soak **`ac87e8c1e5a8689a` → `b94d93fa31713c14`** because the new law
  is live in that fixture; isolated vapour fixture state **`da4277ccc2440025` → `c10c41f9dcc590fc`**
  when its packet is added. Established golden **`b7d24f8315b18f3b`**, ledger
  **`df893d89527a6fb8`**, and replay state/player **`10f8592a7d856875`/`f63ccaaf8260ac6f`** are
  unchanged. Final tick ×600 measured **106.9 ms**. Rebuilt ignored WASM artifact: **456,335 bytes**,
  SHA-256 **`d09eef1520f89d12ee975e90d00af290d9cea3e5ee237013aaaeff133c12e548`**.
- **Honest meter:** this is a deterministic coarse gas model, not a weather forecast or a closed
  thermodynamic cycle. No real-browser visual or device audit is claimed; native and real-WASM smoke
  tests cover the law, ABI and persistence paths.

### 2027-01-02 (V12 — bounded clouds and rain, increment 27)
- **The increment:** saturated coarse vapour condenses into at most one whole water-voxel cloud packet
  per key per 240-tick pass. Only whole packets are removed; any remainder stays in the field. `STEAM` cells carry
  `CLOUD_AUX`/`RAIN_AUX` markers rather than new material ids; clouds hold for 24 ticks, rain falls
  one resident empty cell per tick, and impact makes liquid water, wets the separate soil index by
  32, or quenches fire. Falling/impact thermal state is preserved instead of resetting to the steam
  spawn temperature; condensation books OPEN `condensation` latent heat.
- **Persistence, ABI and client:** HUA6/HUA7 retain the existing auxiliary representation, with
  final-record validation and atomic refusal of malformed or legacy-layout weather. Read-only weather
  and combined water-account exports are wrapped in TypeScript. The existing puff card now distinguishes
  cloud, rain and ordinary steam and draws a moving rain streak; transformation/cause disclosures include
  `CONDENSE=13` and `RAIN=14` alongside V11's `EVAPORATE=12`.
- **Gate:** `npm run gate` and `npm run build` both EXIT 0. Native **146/146**, policy R1–R7, closure
  **99**, real-WASM vapour/weather smoke **46 checks**, SELECT/PROGRAM, replay including legacy seals,
  Forge, asks, ledger, performance and native==WASM golden all pass. The tests cover whole-packet
  conservation, cloud hold/fall, fire quenching, soil wetting, save/load, malformed-record atomicity,
  remainder preservation and ABI strides/configuration.
- **Hashes and measurements:** golden **`b7d24f8315b18f3b`**, ledger **`df893d89527a6fb8`**, and
  replay state/player **`10f8592a7d856875`/`f63ccaaf8260ac6f`** are unchanged. Seeded soak
  **`b94d93fa31713c14` → `b73fd23354932397`** with **716** witnessed transformations; the isolated
  vapour fixture remains **`da4277ccc2440025` → `c10c41f9dcc590fc`**. Final tick ×600 measured
  **111.8 ms**. Rebuilt ignored WASM artifact: **483,679 bytes**, SHA-256
  **`60662ea44e544b7d56100817cd90306f27d2f5526da16a3f09d57a68a2af1e02`**.
- **Honest meter:** this is a deterministic coarse water cycle, not a weather forecast or a closed
  thermodynamic cycle. The weather representation was not separately user-approved. No real-browser,
  device, or real legacy-file audit is claimed; native and real-WASM smoke tests cover the law, ABI
  and persistence paths.

### 2027-01-02 (V13 — erosion and deposition, increment 28)
- **The increment:** strong flowing water entrains one whole sand, gravel or ash cell into a resident
  downstream air cell. The law uses the existing solid/gravity/non-plant row properties, excludes
  bedrock and unbreakable rows, and applies an Assumed shear threshold of 3. Destination-first writes
  and rollback prevent duplicate ownership; data, auxiliary state and exact temperature travel with
  the cell. Weak flow or no downstream air stops transport, with ordinary gravity providing settling.
- **Persistence, ABI and client:** no new sediment field or save header is needed; transported cells
  use ordinary persistent block records. ERODE=15 and DEPOSIT=16 are disclosed in the Book, asks
  cause documentation and laws panel. The transport is a declared whole-cell approximation, not a
  continuum sediment solver.
- **Gate:** `npm run gate`, `npm run typecheck` and `npm run build` all EXIT 0. Native **149/149**,
  policy R1–R7, closure **99**, real-WASM vapour smoke **46 checks**, SELECT/PROGRAM, replay including
  legacy seals, Forge, asks, ledger, performance and native==WASM golden all pass. Tests cover
  conservation, shear cutoff, bedrock exclusion, repeated bounded transport, gravity settling/deposition,
  state preservation and save/load.
- **Hashes and measurements:** golden **`b7d24f8315b18f3b`**, ledger **`df893d89527a6fb8`**, and
  replay state/player **`10f8592a7d856875`/`f63ccaaf8260ac6f`** are unchanged. Seeded soak
  **`b73fd23354932397` → `4657b4983eeb7a97`** with **762** witnessed transformations because V13 is
  live in that fixture. Final tick ×600 measured **110.8 ms**. Rebuilt ignored WASM artifact:
  **486,324 bytes**, SHA-256 **`224f1903bf48692de2aa711f1ddf974d86b6d9373f6a1ae2ba77021b071729fb`**;
  `dist/hua_core.wasm` matches.
- **Honest meter:** no real-browser visual, device, or real-legacy-file audit is claimed. The law is
  deterministic and tested in native and real WASM, but remains a coarse whole-cell approximation.

### 2027-01-02 (V14 — sourced rocks & earth audit, increment 29)
- **The increment:** the provenance audit finished with quantity-level decisions rather than a blanket
  relabelling. STONE keeps its pinned granite readings; DIRT conductivity is measured from the CGJ
  dry-soil range in section 2.3.1. SAND's three values are derived across-type summaries of the 43
  dry samples in Campanale et al. Table 1: density 1468 ± 175 kg m^-3, cp 796 ± 65 J kg^-1 K^-1,
  and conductivity 0.245 ± 0.043 W m^-1 K^-1. The source rows are archived in `tools/sand-source.csv`
  and recomputed by `node tools/sand-summary.mjs`; cp is `(rho*c)/rho` per sample before the summary.
- **Demotions and compatibility:** DIRT density/cp and all GRAVEL bulk values return to their original
  `Assumed` calibrations. The Procedia crushed-aggregate tables are not loose gravel, the E3S candidate
  is consolidated rock, and the Sensors table's rendered columns are incomplete. COBBLE and GLASS stay
  `Assumed`; obsidian remains absent. The read-only source ABI adds 384-byte slots with 192-byte
  dataset/revision fields, while the numeric 12-f64 material ABI, block ids, saves, HUS and gameplay
  transitions remain unchanged.
- **Gate:** `npm run gate`, `npm run typecheck` and `npm run build` all EXIT 0. Native **150/150**,
  policy R1–R7, closure **99**, real-WASM physics/source ABI, kernel/tree/SELECT/PROGRAM/vapour,
  replay including legacy seals, Forge, asks, ledger, performance and native==WASM golden all pass.
- **Hashes and measurements:** golden moves intentionally from the V13 committed **`b7d24f8315b18f3b`**
  to **`f510bc3406deb5b4`** because the material heat capacities/conductivity changed; native and WASM
  agree. Ledger digest **`ab7ffa9fda6065b6`** covers **1,013,584** faces, **2,050** OPEN terms and **0**
  refusals. Seeded soak remains **`4657b4983eeb7a97`** with **762** witnessed transformations; replay
  state/player remain **`10f8592a7d856875`/`f63ccaaf8260ac6f`**. Final tick ×600 measured **144.0 ms**.
  Rebuilt ignored WASM artifact: **488,325 bytes**, SHA-256
  **`793da2b214f22f9e79a555bf0108faf90dd906fb8dd86c6da61c625dbd7df52a`**; `dist/hua_core.wasm` matches.
- **Honest meter:** the sand SDs are across-type variability, not instrument uncertainty; all rows are
  dry material-class approximations. No real-browser, device or real-legacy-file audit is claimed. The
  V13 slope-carving/delta-deposition scenario remains unproven, and obsidian still needs a separate
  block-id/save/UI/gameplay decision.

### 2027-01-02 (V15 — sourced ice & atmosphere audit, increment 30)
- **The increment:** AIR keeps the ISA-1976 density convention and its declared cp/conductivity
  assumptions; CoolProp dry-Air readings are recorded as candidates, not mixed into the ISA ABI.
  ICE-Ih density and cp are derived from IAPWS R10-06(2009) at 273.15 K / 0.101325 MPa, with
  explicit conservative model-uncertainty bands. ICE conductivity is the NIST/Harvey 2.16 ± 0.108
  W m^-1 K^-1 reading, using Wood 2016's cited 5% accuracy estimate. The native and real-WASM ABI
  checks assert those values, provenance codes and pinned source fields.
- **Deliberate non-promotions:** LOG, PLANKS, LEAVES and SNOW retain their numeric Assumed
  calibrations because the candidate sources do not pin a unique species, moisture, fibre direction,
  generic leaf state, or snow density/texture. The combustion table remains Assumed-class with its
  declared σ20% convention. ICE/SNOW emissivity and the shared water/ice fusion value remain
  Assumed; vaporisation remains Unknown. The phase thresholds and shared fusion value are unchanged.
- **Gate:** `npm run gate`, `npm run typecheck` and `npm run build` all EXIT 0. Native **158/158**,
  policy R1–R7, closure **99**, real-WASM physics/source ABI, kernel/tree/SELECT/PROGRAM/vapour,
  replay including legacy seals, Forge, asks, ledger, performance and native==WASM golden all pass.
- **Hashes and measurements:** golden moves intentionally from **`f510bc3406deb5b4`** to
  **`9ca985d7d7b1b840`** because the sourced ICE density/cp/conductivity change the heat scenario;
  native and WASM agree. Ledger digest moves from **`ab7ffa9fda6065b6`** to
  **`ae120dc275d205d6`**, covering **1,013,584** faces, **2,050** OPEN terms and **0** refusals.
  Seeded soak remains **`4657b4983eeb7a97`** with **762** witnessed transformations; replay state/player
  remain **`10f8592a7d856875`/`f63ccaaf8260ac6f`**. Final tick ×600 measured **132.7 ms**. Rebuilt
  ignored WASM artifact: **502,642 bytes**, SHA-256
  **`2cf08c84478a925f33fb45ca70a485a4385b805d211414a0eb89dc3cd2a2bdca`**; `dist/hua_core.wasm` matches.
- **Honest meter:** ICE is a scalar near-freezing Ih reference, not a temperature-dependent voxel
  model; its density/cp sigmas are declared model bands, not instrument measurements. No real-browser,
  device or real-legacy-file audit is claimed. The V13 slope-carving/delta-deposition scenario remains
  unproven, and obsidian still needs a separate block-id/save/UI/gameplay decision.
