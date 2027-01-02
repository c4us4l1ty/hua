# Hua — engine

Status: **plan.** The technical layer under [`GENESIS.md`](GENESIS.md) and
[`GAME-DESIGN.md`](GAME-DESIGN.md). Concrete modules, data layouts and the boundary. No code.

## 1. Constraints inherited, not chosen

| Constraint | Consequence |
| --- | --- |
| Zero external crates (crates.io unreachable) | All math, noise, RNG, serialisation are hand-written and small. |
| `wasm32-unknown-unknown`, `std` | `Vec`/`String`/`Box` available; no threads, no fs, no net. |
| No `wasm-bindgen` | The JS boundary is hand-written `extern "C"` functions over wasm linear memory. |
| Determinism (Law 8) | Seeded RNG; integer tick; no `HashMap` iteration in the kernel; no wall clock. |
| Potato-first (Law 6) | Only the active bubble simulates; mesh only dirty chunks. |
| Zero binary assets (R1) | Textures are generated at boot; none are shipped. |

## 2. The dependency graph

```
L0 math · rng · noise · blocks · material table
 └─ L1 world · chunk store · clock · save/load
     └─ L2 worldgen · mesher · far field · paintings · sounds
         └─ L3 simulation (heat · fire · flow · gravity · growth · vapour)
             └─ L4 play: player · view (streaming, culling, sky) · particles
                 └─ L5 ABI (C-ABI exports)
web/ (TS) is a separate tree; it imports only the ABI.
```

A layer may only import from below. The kernel never draws; the renderer never simulates.
`physics.rs` contains provenance types and arithmetic thermal helpers used by STATE, plus
solar/atmosphere/display reference models used by the ABI. STATE may reference the provenance
types and `thermal_diffusivity`/`sim_exchange_fraction`, but not the solar, atmosphere or display
models (the additional R1 guard in `ci/kernel-policy.sh`).

## 3. Data layout

### 3.1 World and chunks

- **256 × 256** blocks, **96** tall: 16 × 16 columns of 6 chunks of 16³ (`world.rs`).
- A chunk is flat arrays (no per-block objects): block id, light, integer temperature, a fractional
  heat residual, a per-id byte, a `u16` auxiliary word (organic ages, directed faces,
  SELECT/PROGRAM layouts and V12 cloud/rain markers), and one bit per cell for matter the player shaped by hand.
- A column is generated and lit the first time it is needed, and stays resident.
- Block ids are `u16`; air is 0. Each world owns a `Vec<Mat>` material table, seeded from the immutable built-in rows; declared rows append to that world's copy, capped at 256 rows. Declaration names may not collide with other declarations or the reserved built-in names/palette aliases.

### 3.2 Material table

One `Mat` per block id (see [`GENESIS.md`](GENESIS.md) §2 for the fields as built).
`blocks.rs` owns the immutable built-in rows; `World::mats` is the table the world actually reads.
A new block is a new row — never a new code path: the sim dispatches on the row's `kind`, and phase
change, heat sources, spawn temperatures and liquid pacing/spread are all read from the row
([`DECISIONS.md`](DECISIONS.md) D19). Each row also has `physical`: SI `Quantity` values with units,
uncertainty and provenance. `hua_material_physics_rows` is a separate read-only export for the
built-in table; `hua_world_material_rows`, `hua_world_material_physics_rows` and
`hua_world_block_flags` expose a world's complete table, including declarations. The legacy 24-i32
gameplay row is unchanged. The heat solver uses the SI density, specific heat and conductivity for
nonzero legacy-conductivity rows; zero-conductivity gas rows use the explicitly declared game-scale
gas multiplier described in §7. Policy R7 fails the build if any field stops being read, so the table
cannot silently rot back into decoration.

## 4. Determinism

| Rule | Enforcement |
| --- | --- |
| Seeded RNG only | One counter-based RNG (e.g. Philox4x32 or a splitmix64 stream), seed in the world state. |
| No hash-order dependence | No `HashMap` in the kernel; indexed structures only. |
| Time is an argument | `tick: u64`; no `Instant::now`. |
| Fixed tick | Simulation advances in whole ticks; rendering presents the last state. |
| Same seed + same inputs ⇒ same world | Gate: generate a world twice from one seed and compare a hash (`tools/kernel-smoke.mjs`). |
| Native and wasm agree bit-for-bit on the state path | Golden gate: `tools/golden.mjs` runs `golden::scenario_hash` natively (`crates/hua-core/examples/golden.rs`) and in wasm (`hua_golden_hash`, same Rust code), and compares both with the committed `tools/golden.txt`. Bootstrapped 2026-12-24 at `67a5db64c87343ac`; re-bootstrapped for S1
(table-driven laws, [`DECISIONS.md`](DECISIONS.md) D19) at `d7181c2d705d9161`, and for the
SI heat/gravity/solar integration (D25) at `480997ddec6f82d4`; latent heat (D28), the first
Information primitives (D27), the finite fire store (D29), substepped heat with the declared
time-scale unchanged (D30), the steam thinning law fix (D31) and the golden-scenario conservation
account (D26) at `97b163fd1468c2e6`; re-bootstrapped for the valley's day/night breath (D36) at
`b03fbe0812306db1` — the first law that moves the golden world by design rather than by accident:
sun-warmed sky-facing faces changed their temperatures. |
| Table and behaviour agree, and the sim is closed under its laws | Closure battery: `tools/closure-smoke.mjs` (`npm run check:closure`) generates spawn/phase/inert/source expectations from `hua_material_rows` and drives the real world; a seeded soak must reproduce its hash with ids, temperatures and events in bounds and no created bedrock ([`DECISIONS.md`](DECISIONS.md) D20). |
| A played session replays to the same world | Proof-of-Transformation: `tools/replay-smoke.mjs` (`npm run check:replay`) records a scripted session through the real step/hand/stream/tick path, seals it as a HUS1 scroll (quantized steps with per-frame tick counts, tick+frame-stamped edits, per-frame stream calls+reach, fly/respawn ops) under `hua_state_hash` + `hua_player_state_hash`, and replays it headlessly in a fresh world demanding both hashes; a tampered step and a mutated kernel law must both diverge. The Book of Transformations exports the same scroll from live play. Built-in-only exports remain byte-compatible HUS1; declaration-bearing exports use HUS2 with canonical sources and ordered declaration/edit/op records, covered by a separate replay fixture ([`DECISIONS.md`](DECISIONS.md) D21, D58). |
| Knowledge becomes new matter | The Book's asks: `tools/asks-smoke.mjs` (`npm run check:asks`) pins the progression rules in `web/src/asks.js` — the starter set, seven ask triples (from→to by cause) with their unlocks, once-only order-free completion, legacy-save migration by entry-proven completion, and starter ∪ unlockable = the hotbar palette exactly. The client dims locked slots; the kernel is untouched except the sand row's declared `melt 1100 → GLASS` ([`DECISIONS.md`](DECISIONS.md) D22) and the seventh ask (`it-condenses`, steam → water by cold, unlocks 汽 steam — D41). |
| The rules above are grep-enforced | `ci/kernel-policy.sh`, rules R1–R7 (R7: no dead `Mat` field), run locally (`npm run check:policy`) and in CI ([`DECISIONS.md`](DECISIONS.md) D18, D19). |

**Floats, classified (2026-12-24, D18).** Only code that can change stored state must agree
bit-for-bit across targets; everything else may differ in the last ulp harmlessly.

- **STATE** — worldgen, sim, light, save (`blocks.rs`, `noise.rs`, `save.rs`, `sim.rs`,
  `world.rs`): no host transcendentals and no `mul_add` (policy R1/R5), seeded integer
  hashing, `BTreeSet`-ordered worklists (R3). One grandfathered exception: the arrival
  track's `(dz * 0.45).sin()` in `world.rs`. Replacing it changes generated land, which
  breaks HUA3 saves ([`DECISIONS.md`](DECISIONS.md) D12); it must go away at the next
  worldgen/save-format change. Policy R1 exempts exactly that line and nothing else.
- **PRESENTATION / READ-ONLY PHYSICS** — `paint.rs`, `mesh.rs`, `view.rs`, `sky.rs`,
  `particles.rs`, and the solar/atmosphere/display functions in `physics.rs`: libm freely;
  deliberately not golden-covered. A differing last ulp changes pixels or a reference reading,
  not stored state. The provenance data and arithmetic thermal helpers are the only physics
  helpers allowed to be referenced from STATE.
- **BORDERLINE** — `player.rs` (f64 `sin`/`cos` over yaw/pitch): not exercised by the
  golden scenario. The transformation scroll (D21) logs quantized inputs (look to µrad,
  dt to µs) plus the tick count each frame ran, so a same-kernel replay reproduces the
  player bit-for-bit; cross-target agreement *through the player* is still not gated —
  golden covers the pure sim, replay covers the session, on one target at a time.

An intentional worldgen/sim/light change — or a change to the scenario in
`crates/hua-core/src/golden.rs` — changes the golden hash. Update `tools/golden.txt`
(`node tools/golden.mjs --update`) and say why in the same commit. An unintentional
change is a bug with a number attached.

## 5. Worldgen

As built (`world.rs`, `noise.rs`). Deterministic from the seed:

1. **Relief:** a river valley winding west to east, a long ridge to the south and a range to the
   north whose faces step into cliff bands, with spurs and a headland.
2. **The arrival:** a spot on the southern ridge, shaped into a meadow, with the composed first
   view ([`DECISIONS.md`](DECISIONS.md) D15).
3. **Columns:** bedrock, stone, dirt; turf, sand or gravel on top; bare rock where a drop
   exposes a face; caves kept underground; ore by depth; water to sea level 34.
4. **Composed arrival trees:** the seven spruces of D15 are the only adult trees stamped by
   worldgen. Other adult wood is not generated; it must grow from a `SEED` through the simulation.
   The far backdrop keeps its separate presentation-only forest (D14).

A column is generated purely from `(seed, column)`.

## 6. Mesher and far field

As built; the layouts are documented at the top of `mesh.rs` (vertex 20 B, grass tuft 12 B) and
`far.rs`.

- Per chunk, from a 20³ neighbour cache: exposed faces, with baked skylight, ambient occlusion,
  fire and lava glow, and the sun's horizons (`shade.rs`) per vertex.
- Light is two values a cell. Daylight is full above each column's highest opaque block and
  spreads two cells into covered space; fire and lava light loses a level with each block. Both
  cross chunk borders, and are worked out when a mesh first needs them.
- Natural matter is rounded (surface nets); collision and picking keep the plain grid. Crafted
  matter, matter set down by hand and holes dug by hand keep their edges.
- Foliage, plants and vapour are cards that face the camera; a flame is those plus two fixed
  crossed planes nested inside the billboard, so it has extent from the side; turf grows tufts.
- Solid indices list whole surfaces first, then cut-outs, so only the cut-out shader discards.
  Water, glass and vapour go in a second, blended buffer.
- **The far field** is a build-time snapshot: a coarse heightfield with a flat tree standing for
  each composed/worldgen tree. Inside the walkable square it mirrors those composed voxels, column
  by column; beyond it is the independent procedural backdrop (D14). It does not synthesize new
  far-tree instances for later growth. Grown trees are ordinary voxel state and appear in the
  voxel mesh when their chunks stream; the distant procedural forest remains presentation-only.

**Reserve lever:** greedy meshing (merge coplanar same-material faces) if per-face misses budget.

## 7. Simulation systems

All systems are transitions over the active bubble, evaluated on the fixed tick. Each is a function
of a cell and its neighbours; none is scripted and none knows about a player.

| System | State | Transition |
| --- | --- | --- |
| **Gravity** | granular solids (sand, gravel) | If the cell below is air or liquid, move down. |
| **Flow** | water, lava | Move down; else spread sideways up to N cells. Lava is slower and hotter. |
| **Heat** | `temp[]` + `temp_residual[]` | SI finite-volume face exchange using `rho*cp` heat capacity and harmonic face conductance, with a six-neighbour stability limit. Equal and opposite energy is exchanged; a fractional residual accumulates small exchanges while the public temperature remains integer kelvin. Fire and lava hold their declared source temperature. |
| **Phase** | block id + temp | Water's vaporisation line is altitude-adjusted (DECISIONS D35): at the declared 1 400 m valley floor it is 368 K, exactly the steam condense pin — one saturation line; at sea level it remains 373 K. Ice and snow melt at 274; stone melts at 1500 and lava sets at 1150 (fusion line, pressure-independent). |
| **Vapour (V11)** | sparse aligned 8 m cells → exact `u64` water grams | A due, warm liquid row with a declared vapour transition and an `AIR` cell above may transfer one whole voxel into the field. Snapshot advection moves packets +x every 64 ticks and +y every 32 ticks; invalid or unresident destinations leave the packet in place. |
| **Clouds & rain (V12)** | marked `STEAM` cells + `aux[]` packet phase; cloud countdown in `data[]` | At the steam saturation line, one whole packet condenses into a cloud. After a declared hold it falls one resident air cell per tick; impact leaves one liquid `WATER` voxel, wets soil's separate growth index, or quenches fire. |
| **Erosion & deposition (V13)** | existing granular block ids; no new sediment field | Strong flowing water entrains one whole sand/gravel/ash cell into a resident downstream air cell, preserving its data, auxiliary state and exact temperature. Weaker flow leaves it in place; ordinary gravity settles it. Bedrock is excluded. |
| **Fire** | FIRE id + `data[]` age | Ignite flammable neighbours; consume fuel; emit heat + light; die without fuel or in water. |
| **Growth** | seed/plant id + `data[]` stage; DIRT/GRASS `soil_fertility[]` + `soil_moisture[]` | Given effective light + water + fertile soil + viable temperature, advance `SEED → PLANT1 → PLANT2 → TALLGRASS`; the final gated stage grows `LOG`/`LEAVES`. Mature neighbours shade the light check; growth absorbs adjacent water or spends stored moisture; spread passes the same gate on grass. |
| **Information** | information rows + `data[]` pulse/result state; `aux[]` directed faces and SELECT/PROGRAM layouts | A live source (fire, lava) feeds the pulse with level 15; a line thins by one cell; a gate opens where two pulses meet it; a lamp lights on one. V9 SELECT chooses A or B by its control face and drives only its output face. V10 PROGRAM evaluates its declaration's eight-entry data table over control/A/B and drives only its output face. State is saved and deterministic. |

**V11 atmospheric scope and provenance.** Evaporation is a declared whole-voxel approximation, not a
continuum weather solver. It runs every 240 ticks for a liquid row whose `boil_to` is `STEAM`, whose
SI density and vaporisation enthalpy are finite and positive, and whose temperature is at least
`AMBIENT_K + 20 K` but below the row's altitude-adjusted boiling line. The cell above must be `AIR`.
The row supplies density and latent heat (water's values remain **Derived** under D39); the 8 m cell
size, +x wind, rise, periods, 20 K warm threshold and humidity full-scale are **Assumed game
calibrations**. The humidity readout is `min(1000, grams * 1000 / 100000)` permille, a bounded game
index, **not** relative humidity from an equation of state. The latent bill is booked OPEN under
`evaporation`; the atmosphere is not pretended to be a closed thermal system. The field is capped at
1,024 cells and 10^12 g, uses checked additions, and never uses wall time or ambient randomness.
Dry/covered water does not evaporate. **V12 clouds and precipitation** reuse the steam card and its
auxiliary word rather than adding material ids: `CLOUD_AUX`/`RAIN_AUX` mark exactly one whole
water-voxel packet, and cloud `data[]` holds the declared 24-tick countdown. Condensation runs every
240 ticks before advection/evaporation, requires both the declared humidity full-scale and a resident
air cell at or below the steam row's saturation temperature, and creates at most one cloud packet per
coarse key per pass. Only whole packets are removed; any remainder stays in the field rather than
being split into invented water. Rain moves only
into empty resident air; on impact it becomes one ordinary water voxel. Soil moisture is a separate
0..255 gameplay index, not another copy of physical mass. The declared water account is resident
liquid `WATER` + coarse vapour grams + cloud/rain packets; ordinary steam and soil moisture are outside
that account. HUA6/HUA7 persist the existing auxiliary records, with malformed or legacy-layout weather
markers refused atomically. The older dew-film law remains separate.

**V13 sediment scope and provenance.** Erosion is a deterministic whole-cell game law, not a
continuum shear or sediment-transport solver. `SEDIMENT_SHEAR_THRESHOLD = 3` is an **Assumed**
calibration: water with a lower flow-pressure index and remaining spread can move one granular row
into the air immediately beyond it. The row test is `KIND_SOLID && gravity && !plant && hardness <
255`, covering sand, gravel and ash without giving declared rows hidden behavior; bedrock and other
unbreakable rows cannot be entrained. Destination and source writes are whole existing block records,
so HUA saves need no new format and transported cells are conserved. Data, auxiliary state and exact
thermal state travel with the cell. When flow is too weak or no downstream air remains, no further
transport occurs and ordinary gravity provides the deposit/settling path. ERODE=15 and DEPOSIT=16
are disclosed in the Book and laws panel. This is a coarse approximation, not a claim of measured
erosion physics; no real-browser/device audit is claimed.

V5 soil values are declared game indices, not measurements: fertility is 0..255 (zero is sterile),
and moisture is 0..255 growth-water units. DIRT and GRASS receive deterministic nonzero defaults;
other rows have zero soil state. A growth stage needs light after a two-level shade penalty per
adjacent mature plant (minimum effective light 8), fertility above zero, moisture or adjacent WATER,
and a plant-cell temperature of 273..323 K. An actual stage advance removes one adjacent WATER and
adds 16 moisture units before spending one, or spends one stored unit when no liquid neighbour exists.
The plant's `data` byte remains only its growth counter.

**V6 tree law.** Species and height are deterministic functions of the world seed and root
coordinate; the spruce and broadleaf shape callbacks are shared with composed worldgen. After the
same growth interval as the earlier stages, `TALLGRASS` commits a complete trunk-and-canopy plan.
The plan is preflighted before the final water uptake: every cell must be resident, leaves fill air,
and existing wood may be reused, but unrelated matter or another living plant is never overwritten.
An unloaded or obstructed crown waits without spending that uptake; final-stage water removal and
stored-moisture spend are explicitly tested. Thus a seed takes four gated
growth intervals to become a tree, and a sterile or invalid plot never reaches the tree stage.
Worldgen retains only D15's seven composed roots; the procedural forest beyond the walkable square
is a drawing backdrop, not adult voxel generation. No new block id or growth-state field is needed:
plant stage/counter and soil remain ordinary saved state, so HUA3/HUA4/HUA5 and HUS1/HUS2 decoding
remain compatible (with the worldgen-baseline caveat recorded in D60).

**Realism status — SI heat and standard-gravity movement are integrated; the first conservation
account and the first Information primitives are wired; solar presentation remains explicitly
approximate.** `physics.rs` provides provenance types, exact SI definitions, sourced measured
constants, ISA-1976 atmosphere readings, solar geometry, a declared clear-sky approximation,
radiation and thermal-diffusivity helpers. `ledger.rs` is the STATE-path conservation account
(not a reference model): it is read by `sim.rs` and `World`. `Mat::physical` carries four
SI quantities per material, and native plus WASM tests cover their contracts. As of D39 the
water row is no longer an approximation: its density, specific heat, conductivity and
vaporisation enthalpy are **derived** from a cited equation of state (CoolProp 8.2.0, default
`Water`, values read 2027-01-01; the vaporisation enthalpy evaluated at the valley's
altitude-adjusted T_sat), pinned on the physics ABI smoke and guarded by a native test. Fusion
and liquid-surface emissivity remain declared Assumed-class by construction. D53/D54 established
the source-revision rule and approved pinned secondary sources; D54 promoted granite only. V14
promotes additional quantities only from a published range, a reported uncertainty, or a computed
computed means and sample SDs from published replicate or across-type readings; all other quantities stay Assumed or
Unknown rather than receiving an invented sigma. The final V14 audit keeps granite and dirt
conductivity `Measured`, marks the three sand across-type summaries `Derived`, and restores dirt
density/cp and all gravel bulk values to their original `Assumed` calibrations. Cobble and glass
remain explicitly `Assumed` because their candidate sources do not match the rows closely enough.
Sand uses the 43-row Table 1 dataset in [`PHYSICS-SOURCES.md`](PHYSICS-SOURCES.md): cp is derived
per sample as volumetric heat capacity divided by density, and the reported sample SDs describe
between-sample variability, not instrument uncertainty. Range-only claims retain D54's half-range
convention. V15 retains the ISA-derived AIR density and its declared cp/conductivity assumptions,
promotes only the state-matched ICE-Ih density/cp EOS readings and NIST conductivity reading, and
leaves generic wood, leaf, snow and fuel values explicitly `Assumed` or `Unknown` where no unique
state match exists. The shared water/ice fusion value and phase thresholds are not retuned by V15.
`hua_material_physics_sources` exposes zero-padded dataset/revision fields alongside
the unchanged 12-f64 numeric ABI. Obsidian has no block row in this checkout and remains an explicit
open item, not a relabelling of stone or glass.

The heat solver uses SI `rho*cp` capacity and conductivity in an energy-conserving face law. Its
`HEAT_TIME_SCALE` and voxel size are declared game calibrations, not a claim that one tick is a real
second or one voxel is a calibrated physical sample. The public state still rounds to integer kelvin;
the fractional residual is retained for accumulation and included in full-state/golden hashes, but
HUA3 deliberately resets temperature and residual on load. Rows whose legacy conductivity is zero
(air and steam) use a declared `GAS_HEAT_CONDUCTIVITY_SCALE` of `0.0004`; their SI conductivity
readings remain unchanged and the multiplier is a game approximation, not a measurement. The scene uses latitude/day solar geometry and packed cardinal horizons with clear-sky/display approximations,
not local weather. The player uses standard gravity and a gravity-derived jump. The heat pass is substepped
four times per tick (`HEAT_SUBSTEPS`, D30) with dt/4 — the declared 1/12 s tick becomes narrower per step,
and stiff faces behave honestly instead of being smeared by the six-neighbour clamp. The declared time-scale
(`HEAT_TIME_SCALE = 1e5`, an `Assumed` with σ 5e4) is *not* shrunk: it is a named visible-heat calibration,
not a measurement, and the conservation account does not pretend otherwise.

**Steam's thinning law, exact (D31).** Steam's 1 K/tick thinning reads the exact temperature (residual
included), not the rounded public kelvin — a one-kelvin loss never crossed the two-kelvin commit band, so
the law was a silent no-op (steam never actually cooled). Saturated steam, at its 368 K `freeze` row, may not
disperse into invisibility: its only exit is condensation once the bill is paid. Dispersal above the plateau
remains the declared gas model and is booked with all the enthalpy it erases.

The conservation account moves exactly what the heat solver moves: every face exchange books `+q` and
`-q` on closed ENERGY books, with entropy production `q·(1/T_to − 1/T_from) ≥ 0`; combustion is a closed CHEMICAL→ENERGY transfer (D32 — the same joule booked on both books with opposite signs, so a burn leaves `net_j + chemical_j == 0`). Lava while it holds `source_k`, the gas model's 1 K drop and the final numerical clamps are booked as OPEN with their cause names, as is the flame's warm-up of a neighbour and the flame's light and flicker (`radiated light`). The day's exchange is booked too (D36): `sun absorbed (declared clear-sky flux)` and `clear-sky radiation (declared exchange)`, one named aggregate per side per tick — the sun's supply and the sky's heat capacity are not the world's, so both terms ride OPEN. The day's dew is booked the same way (D37): `atmospheric moisture (declared)` — every gram condensed onto an open face, signed both ways, one named aggregate per tick; the golden world measurably films 1–3 pre-dawn cells (peak 144 g), so the term is live in the gate's sealed scenario. This is an account, not a referee: refusals are counted, never silently swallowed, and
it never blocks a transition. `tools/ledger-smoke.mjs` (in `npm run gate` and CI) runs the golden
scenario on native and wasm: digest `df893d89527a6fb8`, 1,013,379 faces (four substeps of heat per tick, all booked),
2,050 named OPEN terms, 0 refusals, closed-book net +897.6 MJ balanced by chemical -897.6 MJ (`net + chemical` exactly 0 in both targets). The V11/V12 atmospheric laws leave this golden receipt unchanged because its scenario has no eligible vapour transfer or condensation.

**Fire owes a finite debt, and the books now see where it is paid from (D29 + D32, per-fuel since D38).** A flame is a
store of joules (`Chunk.fuel`): its ignition charges `combustion_store_j(kindled_id)` — the D29
anchor (6.0e5 J, log reference) scaled by density × declared enthalpy of combustion
(`COMBUSTION_J_PER_KG`, Assumed-class literature LHV ballpark; planks > log > seed > leaves) —
 drained every tick by
Helicity's FiniteSource law (`min(remaining, max_power·dt, demand·dt)`) through its own plateau hold
and a declared idle burn (`3.0e5 W`, chosen so the declared store reproduces the old 24-tick flame
exactly: 6e5/(3e5·1/12)). Empty store ⇒ the flame ends as `SPENT` (same 25%-ash hash rule as the
historic age ceiling), never a zombie. The chemical energy the burn spends is booked closed: the
`kindle` first heat and each tick's own plateau top-up are CHEMICAL→ENERGY transfers on both books
with opposite signs; what leaves as light and flicker is a declared OPEN loss, `radiated light`;
the unspent fuel potential is not booked (no flow has occurred until it does), and a flame reloaded
from a HUA3 save charges a fresh store with no booking — a reload is not a flow. What the finite
store does **not** yet bound is the neighbourhood: the `+250 K/tick` warm-up of adjacent cells stays
an OPEN declaration (a m³ of stone owes ~5.6e9 J for 250 K; no honest small store pays that, and
silently shrinking it is fake physics — row capacities are measured in SI). Lava keeps its declared
`source_k` hold, and it shares the plateau law's freeze bookkeeping when it leaves source
temperature. Neither the gas model's `1 K` step nor the steam path is affected.

**Phase change owes a debt (D28).** The material rows now carry the fusion and vaporisation
enthalpies (water fusion 3.34e5 J/kg Assumed-band; water vaporisation 2.2695248e6 J/kg **derived** at the valley's T_sat, D39; rock class 4.2e5 J/kg; silica 1.5e5 J/kg — declared
`Assumed` with σ, never claimed as measurements we took). A cell that stands at or past its
transition threshold is pinned there and every joule past the plateau is folded into its latent
bill — an ice laid in warm air absorbs the overshoot into the bill until it is paid, and a face
flux does the same continuously. The transition fires exactly at the threshold when the bill is
payed, never before; the cell lands at the threshold, not at the row's spawn temperature, so no
joule crosses the plateau for free (rows' spawn temperatures no longer inject phantom energy at
phase flips). Steam's thinning law routes through the same plateau, so it pays its vaporisation
bill from the cooling law itself rather than draining around it. A row held at `source_k` (lava,
fire) never reaches its freeze line while the source lives — the hold outranks the phase law,
declared, the same way the smoke pin does. Consequence accepted with eyes open: transitions that
cost gigjoules per cubic metre of voxel now take game-sensible time to come in rather than
flipping on first contact. Combustion's chemical energy is booked closed since D32: the kindle
heat and the flame's own plateau hold are CHEMICAL→ENERGY transfers, and the books net to zero
across a full burn. The named leftovers are `radiated light` (the flame's light and flicker, which
genuinely leaves the thermal system), the neighbour `flame` warm (no store pays a whole
neighbourhood), and lava's `declared source` hold, which is not combustion.

The Information primitives are materially stored state, not scripts. `SIGNAL` keeps a level 0..15 in
its `data[]` row; sources feed it 15; each cell thins it by one; `GATE` counts adjacent pulses and
opens at two; `LAMP` answers one. The rows are dispatched by `Mat::kind`; the remembered byte is
part of full-state and saves, so a stop/reload cannot invent or lose a pulse. Memory, read-out
screens and players' constructions remain separate rungs; none is faked as already built.

**V9 SELECT/MUX (`择`, built-in id 35, `KIND_SELECT`) is the first conditional composition primitive.**
Its auxiliary `u16` names four distinct axis faces in **control, input A, input B, output** order.
The zero word is the useful default: control below, A east, B west, output up. A non-zero word uses
tag `0xa000` plus four three-bit face codes. `data` bit 0 is the result. Control low chooses A and
control high chooses B; the selected binary pulse leaves at full strength only through the output
face. Role-specific reads and the shared directed-face router prevent the output from feeding back
into the cell. Information writes still commit through `pending_info`, as for the other primitives.
A malformed or incomplete layout closes every face and clears a stale output; it never falls back
to an undirected all-face connection. The generic two-mask setter deliberately refuses SELECT because
two masks cannot preserve the control/A/B roles.

**V10 PROGRAM (`序` on declared rows, `KIND_PROGRAM = 13`) is a bounded truth table, not a scripting
language.** A declaration uses the same `key = value` matter language as other rows and adds exactly
one required field:

```
name = and_process
kind = program
table = 0,0,0,0,0,0,0,1
```

`table` contains eight decimal opcodes in `(control << 2) | (input_a << 1) | input_b` order, from
`000` through `111`. Opcode `0` drives low, `1` drives high, and `2` holds the previous output bit.
Any other opcode, a wrong entry count, a non-decimal entry, a missing table, or `table` on another
kind is refused atomically. There are no expressions, callbacks, engine calls, `unsafe` blocks, or
code-evaluation path in the declaration or its evaluator; the processor only reads the validated
bytes and the ordinary directed neighbour pulses.

PROGRAM uses the same four distinct axis faces as SELECT in control/A/B/output order, but packs them
with the distinct `0xb000` auxiliary tag. Its zero word has the same useful default (control below,
A east, B west, output up). `data` bit 0 is the result, and the directed router prevents output
feedback. The generic two-mask setter refuses PROGRAM as it does SELECT; the explicit four-face ABI
is `hua_get_program_faces`/`hua_set_program_faces`. Malformed wiring closes all faces and clears a
stale output rather than becoming an undirected process.

The canonical declaration source, including `table`, is persisted in HUA4/HUA5/HUA6/HUA7 declaration
sections and folded into `hua_state_hash`; the per-cell wiring and output use HUA6 auxiliary state.
An unmarked legacy declaration layout cannot acquire PROGRAM retroactively. The table therefore
changes both the sealed state and the computed function without changing the wiring. HUS2 carries the
same canonical declaration source, so declaration-bearing replay remains data-only and validates the
table through the real parser.

Plant growth is a rules model, not a biological simulator. The remaining integration work is:

1. replace bulk `Assumed` material values with sourced measurements where available, retaining
   `Unknown` where no defensible value exists;
2. shrink the named OPEN declarations further: the flame's `+250 K/tick` neighbour warm and the
   flame's `radiated light` are the remaining fire terms; the lava `source_k` hold rests one explicit
   declaration away from a closed chemical story for lava (lava is not combustion, so it is out of
   D32's scope by construction). Rows carrying per-fuel combustion enthalpy (J/kg) wait on a declared
   voxel mass — the heat model's capacities are per-voxel calibration bounds, not kg-scale, so no row
   invents one;
3. replace the declared gas multiplier and integer-kelvin presentation with a finer, sourced model
   if the game budget and measurements justify it.

A tick works through a list, not the world: cells that changed and their neighbours, warm cells,
and the few blocks round the player. Whatever runs on a clock (lava, fire, steam, young plants)
puts itself back on the list, so it carries on wherever the player goes. The rest is at rest.
This is the hierarchical-simulation principle: *compute the right things at the right resolution.*

## 8. The JS↔WASM boundary

**Rust computes; TypeScript drives the browser.** The kernel holds the world and its laws, meshes,
light and saves, the player (`player.rs`), what the camera sees (`view.rs`: streaming, culling,
draw order and the light of the hour), particles, textures and sound samples. `web/` issues the
WebGL2 calls and owns the page, input, WebAudio playback and storage.

The boundary is a flat C ABI (`lib.rs`) with no callbacks. TypeScript calls Rust; Rust answers with
a scalar, writes into a caller's buffer, or returns a pointer into its own memory that is valid
until the next call.

```rust
hua_player_step(p, w, keys, look_dx, look_dy, dt) -> *const i32  // landed, stepped or splashed
hua_view_stream(v, w, x, z, reach) -> *const u32                 // next mesh to upload, or null
hua_view_frame(v, p, width, height, tod, reach, grass, forest_permille) -> *const u32  // what to draw
hua_tod(w) -> f64                                                  // the world's time of day — one clock
hua_declare_matter(w, source_ptr, source_len) -> i32               // new id, or negative refusal
hua_world_new_legacy(seed) -> *mut World                           // replay-only unmarked HUS2 table
hua_declare_matter_legacy_names(w, source_ptr, source_len) -> i32 // marked legacy-name replay import
hua_world_block_count(w) -> i32                                    // built-ins + this world's declarations
hua_world_declaration_count(w) -> i32                              // declared rows only
hua_world_declaration_source(w, index, out, cap) -> i32            // canonical UTF-8 byte length
hua_get_soil(w, x, y, z, out) -> i32                               // fertility + moisture bytes
hua_set_soil(w, x, y, z, fertility, moisture) -> i32               // resident DIRT/GRASS only
hua_vapour_read(w, x, y, z, out, cap) -> i32                       // [mass_g, humidity_permille] u64
hua_vapour_total(w) -> u64                                        // exact sparse-field grams
hua_vapour_config(out, cap) -> i32                                // declared wind/rise/period vector
hua_get_info_faces(w, x, y, z, out) -> i32                         // input/output masks (2 bytes)
hua_set_info_faces(w, x, y, z, input, output) -> i32               // ordinary information rows only
hua_get_select_faces(w, x, y, z, out) -> i32                       // SELECT: 12 i32 control/A/B/output
hua_set_select_faces(w, x, y, z, faces) -> i32                     // atomic SELECT four-face write
hua_get_program_faces(w, x, y, z, out) -> i32                      // PROGRAM: same four roles
hua_set_program_faces(w, x, y, z, faces) -> i32                    // atomic PROGRAM four-face write
```

A frame is one block of words: matrices, camera and light, then the chunks to draw, nearest first,
and the far land's runs (layout at the top of `view.rs`). Meshes and textures go to the GPU straight
from wasm memory:

```
gl.bufferData(gl.ARRAY_BUFFER, heap.u8, gl.STATIC_DRAW, offset, length)
```

`hua_declare_matter` returns the new id on success; `-1` is a null world/pointer, `-2` invalid UTF-8,
`-3` an invalid declaration, `-4` a duplicate or built-in-reserved name, and `-5` a full 256-row byte-id table. Errors are
atomic. The two `*_legacy*` entry points are replay compatibility boundaries only: normal Forge
authoring uses `hua_declare_matter` and still refuses reserved `select`/`mux` names. The legacy
`hua_material_rows`/`hua_material_physics_rows` exports remain built-in-only for
the closure and provenance tools; their `hua_world_*` counterparts include declared rows. V3 persists
those declarations in HUA4 and includes their canonical table in `hua_state_hash` when declarations
exist. V5 adds explicit soil arrays to the resident/golden hashes and uses HUA5 only for non-default
soil; old HUA3/HUA4 saves remain loadable with deterministic default soil. Replay refuses an edit id
outside the replay world's table. HUS1 retains the legacy 35-row boundary and refuses id 35+.
V4 adds the Book's Forge and HUS2 declaration carriage. HUS2 byte 5 bit 0 marks the current
36-row layout; an unmarked header is the pre-V9 35-row layout, and bit 1 permits only the narrow
legacy `select`/`mux` declaration-name import. Replay selects the matching table and still checks
the real validator, expected ids, canonical source and sealed hashes. V9 uses HUS2 for declarations,
explicit HUS2 requests, and SELECT/later-id sessions (including zero-declaration SELECT-only scrolls).
V9 adds the SELECT data/face API: `hua_get_data`/`hua_set_data`
read and write the row's output byte, `hua_get_info_faces` exposes SELECT's derived input-union and
output masks, and `hua_get_select_faces`/`hua_set_select_faces` transfer the four named vectors as
twelve i32 values. Invalid, duplicate, non-axis or non-SELECT layouts return 0 without changing the
old layout. PROGRAM has separate, strict `*_program_faces` functions: non-PROGRAM cells are refused,
and TypeScript exposes `getProgramFaces`/`setProgramFaces` returning ordinary nested arrays rather
than views into wasm memory. `tools/program-smoke.mjs` runs those functions against the real WASM
ABI for all eight rows of two different tables on identical wiring, an asymmetric control/A/B table,
custom faces, HOLD, malformed writes, unknown opcodes and HUA6/state-hash restoration. V11 adds
`hua_vapour_stride`/`hua_vapour_config_stride` and the read/config/total calls above; TypeScript
wraps them as `vapour`, `vapourTotal` and `vapourConfig`, with exact `bigint` masses and no wasm-memory
views escaping a call. `tools/vapour-smoke.mjs` drives the real ABI through evaporation, transport,
HUA7 reload and malformed-record refusal. V12 adds read-only `hua_weather_stride`/`hua_weather_read`
(`[phase, packets, cloud_ticks_left, raw_aux]`), `hua_weather_total`, `hua_weather_config`, and the
combined `hua_water_account`; TypeScript wraps these as `weather`, `weatherTotal`, `weatherConfig`
and `waterAccount`. `tools/vapour-smoke.mjs` covers their real-WASM behavior through cloud formation,
rain, persistence and fire quenching. `tools/forge-smoke.mjs` runs the actual client
`HuaKernel`/`MatterTable` modules against the real WASM validator and checks authoring, palette,
refusal, canonical reads, placement, and HUA4/HUA5 restoration.

A call that allocates may grow wasm memory and detach the old views, so a view is taken after the
call that returns its pointer (`HuaKernel.heap` renews them).

## 9. Renderer (web/)

As built; all GLSL is in `web/src/shaders.ts`.

- One light and one air: sun, shadow and haze are settled per vertex.
- **Order:** voxel surfaces nearest first, cut-outs (alpha-to-coverage), grass (thinned with
  distance), the far field wherever no voxel column is drawn, the sky where nothing covered it,
  water/glass/vapour far to near, then particles. No screen pass.
- **Textures:** painted at boot by `paint.rs` (ground grain, sprite sheet, cloud), mipmapped,
  nearest-filtered up close. Matter albedo is a separate 256×1 RGBA texture refreshed after a
  declaration or restore, so declared material ids do not require a compile-time uniform array.
- **Camera:** perspective; chunks and far tiles outside the frustum are skipped (`view.rs`).
- Multisampled default framebuffer.

## 10. Player and input

- AABB (0.6 × 1.8 × 0.6) with swept collision against the voxel grid, axis by axis (`player.rs`).
- Walk, jump, swim, gravity, a one-block step up; creative fly on F or its button.
- Voxel raycast (Amanatides–Woo DDA) up to 6 m for break/place.
- Pointer Lock on desktop; touch joystick + look-drag + buttons on mobile.

## 11. Persistence

- Save = `seed` + `tick` + player state + the deltas of every modified chunk (not the whole world).
- Format `HUA3` for ordinary built-in-only worlds, `HUA4` when declarations are present, `HUA5`
  when explicit soil state differs from deterministic generation, and `HUA6` when nonzero V7–V10
  auxiliary state must be persisted, and HUA7 when the sparse V11 vapour field is nonempty; saves are
  stored in IndexedDB (localStorage if that fails). HUA4/HUA5/HUA6/HUA7
  retain the HUA3 fields and chunk-count offset, then store a declaration count, a u64 canonical
  declaration-section length, a u64 integrity digest, and length-delimited canonical declaration
  source before the chunk records. HUA5 adds `SOIL_SPARSE` records containing
  `(index, fertility, moisture)`; HUA6 adds `AUXP` records containing `(index, auxiliary u16)` for
  organic ages, directed face masks, dispersed-seed marks, and SELECT/PROGRAM four-face layouts.
  HUA7 additionally writes `VAPR` records `(aligned x, aligned y, aligned z, u64 grams)`; loading
  rejects zero mass, unaligned/out-of-world keys, duplicates, excess cells or excess total mass before
  committing anything. Empty vapour state keeps the preceding format, so old HUA3–HUA6 bytes and
  hashes remain compatible. Soil- or aux-only deltas need no cell record. Old HUA3 saves still load
  with the built-in table; old HUA4/HUA5/HUA6 saves load their
  validated declaration table. Loading regenerates default soil before applying any explicit
  HUA5/HUA6 soil records. The world is reconstructed by regenerating from the seed and applying deltas, which keeps
  saves small and exact. Declaration records, soil records and every cell id are validated before
  the destination world is changed. V6 deliberately changes the pristine tree baseline: old
  HUA3/HUA4/HUA5 readers still accept saves, but an old sparse delta is applied to the V6 baseline
  and does not recreate procedural adults that V6 removed; dense records restore their stored cells.
  HUA6 is selected only when auxiliary state is nonzero; HUS1 encoding is unchanged, while HUS2
  carries the byte-5 layout and legacy-name flags described in §8.
  New declaration sections set `DECLARATION_LAYOUT_V2` (`0x8000_0000`), selecting the current
  36-row built-in id space. An unmarked section is the legacy 35-row layout; only a present
  declaration table triggers the one-slot shift of declared cell ids. `DECLARATION_LEGACY_NAMES`
  (`0x4000_0000`) preserves the narrow legacy `select`/`mux` name exception on re-save. `select`
  is canonical and `mux` is accepted as an authoring alias, canonicalized on storage; the legacy
  loader normalizes that alias only for the reserved names. An undeclared legacy id 35 is refused, never silently treated as
  built-in SELECT. SELECT's and PROGRAM's nonzero auxiliary layouts and outputs are included in HUA6
  and the full state hash; PROGRAM's canonical table is also included in the declaration hash.
- A modified chunk is diffed against the chunk the seed grows. A quarter or less changed (the old
  documentation's threshold is now the implemented 1024-cell cutoff): a sparse record — a tag word
  where the coordinates would sit, the count, then `(index, cell)` pairs at 4 bytes each. More than
  that: the dense record, unchanged since HUA3, so saves written before
  sparse deltas load exactly as written. A chunk changed and changed back writes nothing.
- The pristine chunk is regenerated once per modified chunk and then kept in memory (`pristine`):
  generation is seed-true, so it cannot go stale until a load reseeds the world, which clears it.
  The first save of a heavily built world pays the regeneration (190 ms at 810 chunks in a kernel
  probe); every save after diffs against memory (8 ms).
- A cell is 16 bits: its id, its age or pressure, whether the laws were still at work on it (so
  falling and burning resume), and whether hands shaped it. V5 soil is **not** packed into this
  cell: fertility and moisture have separate chunk arrays and HUA5 records, so plant growth, dew,
  liquid pressure and information state never share a byte silently.
- The conservation ledger is transient history, not a HUA save field. A successful load starts a
  fresh account; a rejected load leaves the destination account untouched.
- A save that does not read whole is refused and the world left as it was: cut short, of unknown
  matter, with a bad declaration section/digest, or with its player or spawn outside the world.
  Setting matter of an unknown kind is refused the same way. Declaration source is validated canonically,
  apart from the explicitly marked narrow legacy alias normalization, so formatting-only or semantic edits
  cannot silently change the persisted row. The page sets such
  a save aside before writing a new one, and says so at boot when storage will not answer at all.
  Malformed face-mask, SELECT-layout or PROGRAM-layout encodings fail closed rather than opening feedback routes. Loading rebuilds the
  final awake worklist after all
  cell records, so duplicate records cannot resurrect stale work. Data-only writes mark their chunk
  modified, ensuring pulse and growth state reaches the next save.
  Saves happen on demand (`E`), when the tab hides or unloads, and automatically every 120 s if the
  world changed since the last one.
- A save is a reading of the state, not a dump of it — the same principle as odderon's kilobyte saves.

## 12. Tests (what proves the engine)

| Test | Instrument |
| --- | --- |
| Same seed ⇒ identical world | `hua_world_hash` equality. |
| Mesher emits only exposed faces | quad count vs a brute-force reference. |
| AO is symmetric | swap two chunks; AO unchanged. |
| Fire spreads and dies | a controlled box of wood; assert burnout. |
| Water finds its level | a controlled basin; assert equal level. |
| Phase change | heat water to steam; cool lava to stone. |
| Save/load round-trip | `hua_world_hash` before == after; HUA6 also checks SELECT/PROGRAM layout/output equality and PROGRAM table/hash equality; HUA7 checks exact vapour packets, post-load transport and malformed-record atomicity; V12 also checks cloud/rain phase, packet count and final-record weather validation. |
| SELECT/MUX conditional composition | `tools/select-smoke.mjs` drives the real WASM ABI through all eight control/A/B rows, custom faces, malformed/data-write atomicity and HUA6 reload; native tests also cover declared custom-face routing, dense legacy migration, malformed-layout reload, legacy id refusal and refused ABI data writes. |
| PROGRAM data-table execution | `tools/program-smoke.mjs` (`npm run check:program`, in gate and CI) drives all eight rows of AND and OR on identical wiring, an asymmetric control/A/B table, custom faces, HOLD, strict ABI refusal and HUA6/state-hash round trips; native tests cover parsing, fail-closed execution and persistence. |
| Evaporation and coarse vapour | `tools/vapour-smoke.mjs` (`npm run check:vapour`, in gate and CI) drives the real WASM ABI through a committed-day pool, exact mass transfer, downwind rise, OPEN booking, HUA7 round trip and malformed-record refusal; native tests pin cold/covered refusal, bounded writes and deterministic post-load transport. |
| Legacy scroll compatibility | `tools/replay-smoke.mjs` pins HUS1 bytes and id-35 refusal, reproduces the pre-V9 HUS2 zero/frame seals, and checks marked current-layout and legacy-name imports. |
