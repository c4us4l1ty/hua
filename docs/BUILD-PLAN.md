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
