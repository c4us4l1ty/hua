# Hua — Phase 3 plan (the climb toward the vision)

Status: **plan, in progress.** Written 2027-01-01 at the start of the push past the Phase 2
increments in [`GAME-DESIGN.md`](GAME-DESIGN.md) §8. It is the plan of record for what comes
next. Where it disagrees with [`DECISIONS.md`](DECISIONS.md), the decision log wins.

## 0. What "progress toward the vision" means here

[`VISION.md`](VISION.md) is a multi-year target, and it does not define a percentage of
completion. Inventing one would break the project's own rule that a number without a unit and a
test is decoration. So progress is measured against three things that can be checked:

1. **Rungs.** Each rung below has a falsifiable gate (a test, a measurement, or a playable
   check). A rung is done when its gate passes on the branch, not when the code is written.
2. **The five pillars** from [`GAME-DESIGN.md`](GAME-DESIGN.md) §1: compositionality, emergence,
   causality, extensibility, persistence. Each rung names the pillar it moves.
3. **The non-negotiables** in [`VISION.md`](VISION.md) §7, especially *generative power with
   realism* and *60 fps on the baseline hardware*. No rung may break the golden hash, the ledger
   or the replay without a recorded re-baseline.

## 1. Where we start (verified on the branch, 2027-01-01)

- Gate green before any Phase 3 work: native 66/66, golden `5c2f3b7dfaad16b5`, ledger
  `e54a8d894ee92d78`, soak `287ea1e8ce3afd6c`, closure 95, asks, perf, replay.
- Information primitives so far: `脉` pulse, `灯` lamp, `门` gate (AND-like), `闩` one-bit latch,
  `计` two-bit counter. All are undirected: a cell reads every neighbour and is read by every
  neighbour.
- Not yet built: inverters, directed faces, registers wider than two bits, any read-out of a
  register in the world, any player-visible clock, and any definition language.
- Not verified here: frame rate on the baseline hardware, and the look of new matter in a
  real browser session. Both are recorded as open, not assumed.

## 2. The rungs

| Rung | What it adds | Pillar | Gate (falsifiable) | Status |
| --- | --- | --- | --- | --- |
| **P3.1 Inverter** | `非` NOT: lit while no pulse reaches it. Completes NOT + GATE as a logic pair. Starter matter. | Compositionality, emergence | Native: truth table on a safe load (a lamp on the far side); a loop of one inverter and three wires settles into a steady period; a lone inverter that drives a wire it reads oscillates. Golden, ledger and soak unchanged. | **Done (increment 15, D43)** |
| **P3.2 Directed faces** | A facing for inverters, so a driver does not read its own output. Set by the hand. Wires stay undirected. | Causality, compositionality | A three-inverter chain computes NOT³ across a wire with no self-oscillation, over the full truth table. Existing latch/counter/gate tests unchanged. | **Done (increment 16, D44)** |
| **P3.3 Read-out** | A world cell that shows a register's value so a player can read a circuit without the panel. | Extensibility (players make instruments) | A player-built counter's value is readable from a display cell; the readout matches the register at every state of a full cycle. | **Done (increment 17, D45)** |
| **P3.4 Four-bit register** | Wider memory: four bits in `data`, counting, holding, and reading out. Load is a later rung. | Compositionality | Sixteen edges step 1..15 and wrap; the value holds through 100 quiet ticks; the top bit drives a lamp. **Load** (a value supplied from outside) is deferred until a rung supplies a value source. | **Done for count and hold (increment 18, D46); load done as a serial bus (D51, four clock pulses load a nibble, gate in sim.rs).|
| **P3.5 Mesh cost (re-scoped, D48)** | Measured first: 91.8% of the spawn scene's triangles are natural surface, 8.1% foliage, 0% crafted. Greedy merging of crafted faces is refuted as the lever. Next: measure frame time on the baseline device, then choose between a coarser near-LOD and fewer surface quads. | Potato-first (law 6) | A device frame-time measurement on the baseline, recorded in `PERFORMANCE.md`; the chosen lever is then gated by `perf-smoke` triangle counts. | **Re-scoped: needs a device** |
| **P3.6 Plant integration** | The four open items in [`ENGINE.md`](ENGINE.md) §7 (sourced values where they exist, `Unknown` where they do not). | Realism with provenance | Each row's provenance code is checked by `physics-smoke`; no new `Assumed` value without a basis string. | Planned |
| **P3.7 Definition language (v0, D52)** | A constrained, data-only way to declare a new row (name, kind from the existing list, constants). Not code; no engine access. | Extensibility (the vision's law 4) | A row declared in a data file loads, passes the material-table tests, and behaves like a built-in row of the same kind. Refuses unknown kinds. | **Done through V4: registered (D56), persistent/hashed (D57), Forge + HUS2 client (D58).** |

## 3. Order and why

P3.2 comes before P3.3 and P3.4 because every wider memory or readout needs faces that do not
feed back. P3.5 runs in parallel as a separate track because it touches the renderer, not the
law; it needs a browser check that this sandbox cannot do. P3.7 waits until the information
primitives are stable, so a declared row is not a moving target.

## 4. Honest limits we accept for this phase

- The information layer is synchronous (D47): every cell reads the start-of-tick state, so a
  pulse of at least one tick reaches whatever it touches. The earlier in-place limit is gone.
  Timing is a tick, and a readout lags its register by one tick.
- Undirected feedback is a property of the grid, not a bug in one row. P3.2 is the fix; until it
  lands, an inverter must drive only non-emitting matter such as a lamp.
- No claim of fun, immersion or any other adjective without an instrument (GAME-DESIGN §7).

## 5. Per-increment routine (unchanged from BUILD-PLAN §3)

1. Write the gate first, as a native test or a smoke check.
2. Build the smallest change that passes it.
3. Run `npm run gate`. Any moved hash is re-baselined only with a row in `DECISIONS.md` that says
   why, and with the old and new values.
4. Record the increment in `BUILD-PLAN.md` §7 and a decision row in `DECISIONS.md`.

## 6. Progress log (this phase)

- P3.1 inverter (D43) — done.
- P3.2 directed faces (D44) — done.
- P3.3 readout (D45) — done.
- P3.4 four-bit register (D46) — done for count and hold; load deferred.
- Composition (D47) — a clock built from inverters counts into a register a display reads; this
  exposed the in-place timing limit, which is fixed by synchronous evaluation.
- P3.4 load done as a serial bus (D51); reversible if the owner prefers a larger cell.
- P3.7 definition language v0 (D52/D56/D57/D58): a refusing parser, atomic world registration, HUA4 declaration persistence, declaration-aware state hashes, and the V4 Book Forge with live palette entries and HUS2 declaration carriage. Declared solid, fuel and signal rows pass the behavior gate; old HUA3 saves and built-in-only HUS1 bytes still load/replay unchanged.
- P3.6 started: first relabel (D53, then D54 owner decision: a pinned secondary source counts). Granite bulk values are `Measured` from a pinned source; values unchanged; 30 rows still `Assumed`.
- Next: pin a source for the next batch of `Assumed` rows (primary where reachable), then P3.5 device frame rate when a device is available.
- Persistence of a running machine (D49): a mid-count machine resumes in a reloaded world and
  agrees with the original tick for tick. Gate met.
- P3.5 refuted as planned (D48): crafted matter is 0% of the spawn scene's triangles. Re-scoped to
  a device measurement.
- P3.4 load blocked by the six-face cell budget (D50); the choice is a design decision, not a hack.

