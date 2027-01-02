# Genesis — the minimum kit

Status: **plan.** The answer to *"what is the smallest set of primitives from which this universe
emerges?"* This document says **what is allowed to be authored at all**. No code.

## 0. The claim, in one line

> **The world is about a table of material properties, one rule set, one initial condition (a
> seed), and everything else is emergence.**

Every number in the game that is not in that kit must be **measured** (with a source and
uncertainty), **computed** by a named rule, or explicitly labelled **Assumed** or **Unknown**.
A declared assumption is not a measurement; hiding one behind a physical unit is a lie we wrote
ourselves.

## 1. The ontology (six primitives, as computational systems)

From the brief, made concrete:

| Primitive | Implemented as | Example consequence |
| --- | --- | --- |
| **Matter** | Blocks with composition, phase, structure, properties. | Stone, water, wood, ore, sand. |
| **Energy** | Heat + light stored per block, transferred by conduction and radiation. | Lava heats stone; fire heats air. |
| **Interactions** | Adjacency rules: reactions, forces, dependencies, constraints, and pulse transduction. | Fire + wood → burn; water + lava → steam + stone; fire + signal → a level that thins as it travels. |
| **Life** | Growth and replication under conditions (light, water, fertile soil, viable temperature), with explicit per-cell moisture and mature-plant competition. | Seeds become plants; growth absorbs neighbouring water or spends soil moisture; plants spread only through the same gate. |
| **Information** | *Third pass built.* `SIGNAL` carries a level 0..15 in `data[]`, `GATE` counts two pulses, `LAMP` answers one; fire and lava are the sources (15); `闩` LATCH is a rising-edge one-bit memory (D33); `计` COUNTER is a two-bit rising-edge counter whose high bit divides a full input cycle by four and holds between edges (D42). The level and the count are state, saved and hashed. Registers beyond two bits, branching composition and automation are not built yet. | A latch holds its bit between pulses and drives a lamp chain; a counter divides the pulse rate by four. |
| **Time** | A fixed integer tick; causality is the tick order. | Deterministic replay. |

## 2. The material table (the authored budget)

A block type is **one row**, never a module. Physical properties are not free-for-tuning artwork:
each must be measured, derived by a named model, or explicitly labelled `Assumed` with its basis and
uncertainty; an unknown value stays `Unknown`. The current table's 0..255 heat fields are game-scale
calibrations, **not measurements**. The SI fields in `Mat::physical` now drive the heat solver's
energy-conserving face exchange through `α = k / (ρ·cp)` and `rho*cp` capacity. As of
DECISIONS D39 the water row is derived from a cited equation of state at a declared state
point (density/cp/k via CoolProp 8.2.0, default `Water` EOS; the vaporisation enthalpy at the
valley's altitude-adjusted T_sat), with fusion and liquid-surface emissivity honestly retained
as `Assumed`; every measurement or derivation claim carries a pinned source revision. D54/V14
promotes selected dry material-class readings and derives dataset summaries under that rule;
ambiguous rows remain `Assumed`. V15 keeps AIR on the ISA convention and promotes only the
state-matched ICE-Ih bulk readings; generic wood, leaf, snow and fuel values remain explicitly
`Assumed` or `Unknown` rather than receiving a species- or state-specific claim.
A zero legacy conductivity on a gas row selects the explicitly declared game-scale gas multiplier;
it does not erase the physical SI reading.

Gameplay and physical fields as built in `crates/hua-core/src/blocks.rs` (policy R7 keeps every
`Mat` field read):

| Field | Meaning | Example (water) |
| --- | --- | --- |
| `kind` | SOLID / LIQUID / GAS / FIRE — which sim processor runs | LIQUID |
| `solid` / `opaque` / `blend` / `liquid` | blocks movement / culls faces + blocks light / transparent pass / mesh + swimming | false / false / true / true |
| `flammable` | 0..255 fuel value; the kindled flame's chemical store is its row's mass (ρ × declared 1 m³ voxel) × declared enthalpy of combustion, scaled to the log anchor (D38, Assumed-class literature ballpark — not a bench measurement) | 0 |
| `hardness` | 0 instant … 255 unbreakable | 0 |
| `conductivity` / `heat_capacity` | legacy 0..255 gameplay calibrations; zero conductivity selects the declared gas approximation | 80 / 255 |
| `melt`→`melt_to`, `boil`→`boil_to` | K threshold + target id at/above it; 0 = never | — / 373→steam (sea-level row; the valley rides the altitude-adjusted line, 368 K — see DECISIONS D35) |
| `freeze`→`freeze_to` | K threshold + target id at/below it (freeze/condense/set); hysteresis lives in these rows | 270→ice |
| `emissive` | 0..15 light level | 0 |
| `source_k` / `spawn_k` | temperature held while existing / temperature at creation; 0 = none / ambient | 0 / 0 |
| `flow_period` / `spread` | liquids: ticks between flow steps / sideways range in cells | 1 / 6 |
| `gravity` / `plant` | falls / grows | false / false |
| `physical` | four SI `Quantity` fields: density, specific heat, conductivity and emissivity | see below |

Pigment and display names are owned by the client (`web/src/matter.ts`), not by the kernel's `Mat`.

The physical fields are one row per material, not a second hidden table:

| SI field under `physical` | Unit | Current provenance |
| --- | --- | --- |
| `density_kg_m3` | kg m⁻³ | selected bulk readings are `Measured`, sand's dataset summary is `Derived`; other bulk values are `Assumed`; air density is `Derived` from ISA |
| `specific_heat_j_kg_k` | J kg⁻¹ K⁻¹ | selected dry bulk readings are `Measured`, sand's dataset summary is `Derived`; other bulk values are `Assumed` with a declared basis |
| `thermal_conductivity_w_m_k` | W m⁻¹ K⁻¹ | selected dry bulk readings are `Measured`, sand's dataset summary is `Derived`; other bulk values are `Assumed` with a declared basis |
| `emissivity` | dimensionless 0..1 | `Assumed` for surfaces; `Unknown` for air, fire and steam |

Unpromoted bulk uncertainties are declared calibration bounds (10% for density/cp/conductivity and
0.05 for emissivity), not fitted measurement errors. D54 range-based measurements declare sigma as
half the published range; replicate or across-type summaries use reported or computed means and sample SDs,
explicitly labelled as variability rather than instrument uncertainty. `Measured` under D54 is a
published reading with pinned metadata, not necessarily a project-performed measurement.
`hua_material_physics_rows` exposes value, sigma and provenance code; `hua_material_physics_sources`
separately exposes pinned dataset/revision fields for knowledge claims. The original 24-i32 gameplay
row and 12-f64 numeric physics row are unchanged. See `PHYSICS-SOURCES.md` for the V14/V15 register,
including the retained `Assumed` bulk rows, the sourced ICE-Ih readings, and the open obsidian-row gap.

Rows 27–29 (`SIGNAL`, `LAMP`, `GATE`) are the first declared control primitives, not minerals or
living matter; their bulk fields are explicitly labelled `game-control-primitive-*-approximation`.

The **authored budget** is roughly 20–40 block rows and a rule set of similar size. Everything the
player can see, mine, burn, flood or grow is a *consequence* of that table; game-only fields such as
hardness and fuel remain explicitly `Assumed`, not measurements.

## 3. The rule set (the mechanisms)

All rules are cellular-automaton-style transitions over the block grid, evaluated on a fixed tick.
Each rule is a function of a block and its 6 (or 26) neighbours.

| Rule | Trigger | Transition |
| --- | --- | --- |
| **Gravity** | Solid granular block with air/liquid below | Falls one cell per tick. |
| **Liquid flow** | Liquid with space below, then beside | Flows down, then spreads (limited cells/tick). |
| **Heat diffusion** | Temperature difference between neighbours | SI energy-conserving face exchange with `rho*cp` capacity, harmonic conductance and a stability limit; fractional residuals accumulate small exchanges. |
| **Phase change** | Block temperature crosses melt/boil point | Water↔ice↔steam; stone↔lava. |
| **Combustion** | Flammable block at temperature ≥ ignition, adjacent to fire | Ignites; burns to air/ash; emits heat + light. |
| **Fire spread** | Fire adjacent to flammable | Propagates with probability ∝ fuel. |
| **Fire death** | Fire with no fuel, or adjacent to water | Extinguishes; may leave smoke/ember. |
| **Information** | Adjacent pulse source, line, gate or lamp | A pulse feeds 15 at a source, thins one cell; a gate opens at two; a lamp lights on one. |
| **Cooling** | Hot block adjacent to cold/space | Loses heat; lava → stone. Obsidian remains an unimplemented separate decision. |
| **Growth** | Seed on fertile DIRT/GRASS, with water or stored moisture, effective light and 273–323 K, after N ticks | Grows a plant; absorbs adjacent WATER or spends soil moisture; may spread a seed through the same gate. Bare stone is sterile. |

**The design principle:** you do not create a forest. You create a condition under which forests
grow. An outcome that fails to emerge is a bug in the kit, not a missing asset.

## 4. What is refused (named, not faked)

- **Per-recipe crafting trees.** No `if (wood && stone) → sword`. Consequences come from physics.
- **Scripted events.** No "a tree grows here because we placed it". The composed first view
  ([`DECISIONS.md`](DECISIONS.md) D15) is terrain laid down by worldgen, not an event.
- **Decorative blocks.** Every block has properties and participates (Law 9).
- **Unlabelled realism.** A number is not real merely because it is called a physical constant.
  The current cellular-automaton heat, phase and growth rules are discretised game models; their
  approximations and omitted processes must be named in [`ENGINE.md`](ENGINE.md), not disguised as
  exact chemistry or biology.
- **Simulating everything.** Distant/inactive chunks are not simulated; only the active bubble is
  (see [`PERFORMANCE.md`](PERFORMANCE.md)). Realism does not waive the performance constraint.

## 5. The mechanism ladder (how complexity develops)

```
seed → terrain → resources exposed
     → fire/heat → cooking, smelting, light
     → water flow → irrigation, erosion, transport
     → phase change → steam, ice, lava, stone
     → growth → food, wood, ecosystem
     → the player's constructions
     → information (first pass: pulse/gate/lamp) → automation, civilization
```

Each arrow is a **test site**: the rung's output must be observable in play, or the rung above it is
built on nothing.

## 6. The twenty questions, answered as commitments (condensed)

| Question | Commitment |
| --- | --- |
| Smallest ingredient set? | Matter + energy + interactions + time, as one table and one rule set. |
| What is a thing? | A block is a state, not an object; a material is a row, not a class. |
| What are space and time? | A discrete 3-D grid and a fixed integer tick. Continuous physics is the *reading*, not the substrate. |
| Why these laws? | **Refused.** Never explained in-world. |
| Simple rules → complex structures? | Yes, and the ladder in §5 is the test order. |
| Non-living → living? | **Conditions only.** Growth/replication is modelled; abiogenesis is not claimed. |
| Consciousness? | **Refused.** The player is the intelligence. |
| Can the universe understand itself? | The premise; the player is that event. |
