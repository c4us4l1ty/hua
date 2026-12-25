# Genesis — the minimum kit

Status: **plan.** The answer to *"what is the smallest set of primitives from which this universe
emerges?"* This document says **what is allowed to be authored at all**. No code.

## 0. The claim, in one line

> **The world is about a table of material properties, one rule set, one initial condition (a
> seed), and everything else is emergence.**

Every number in the game that is not in that kit must be either **measured** (from the real world,
with a source) or **computed** (from the rules). Otherwise it is a lie we wrote ourselves.

## 1. The ontology (six primitives, as computational systems)

From the brief, made concrete:

| Primitive | Implemented as | Example consequence |
| --- | --- | --- |
| **Matter** | Blocks with composition, phase, structure, properties. | Stone, water, wood, ore, sand. |
| **Energy** | Heat + light stored per block, transferred by conduction and radiation. | Lava heats stone; fire heats air. |
| **Interactions** | Adjacency rules: reactions, forces, dependencies, constraints. | Fire + wood → burn; water + lava → steam + stone. |
| **Life** | Growth and replication under conditions (light, water, soil). | Seeds become plants; plants spread. |
| **Information** | *Deferred.* Memory/computation/control are post-slice. | — |
| **Time** | A fixed integer tick; causality is the tick order. | Deterministic replay. |

## 2. The material table (the authored budget)

A block type is **one row**, never a module. The slice's table (initial values are placeholders to
be tuned, each with a unit):

Fields as built in `crates/hua-core/src/blocks.rs` (reconciled 2026-12-24, D19 — the
earlier sketch promised `density`/`specific_heat` fields that never existed; what
exists is below, and policy R7 keeps every field read):

| Field | Meaning | Example (water) |
| --- | --- | --- |
| `id` | u16 index | 5 |
| `kind` | SOLID / LIQUID / GAS / FIRE — which sim processor runs | LIQUID |
| `solid` / `opaque` / `blend` / `liquid` | blocks movement / culls faces + blocks light / transparent pass / mesh + swimming | false / false / true / true |
| `flammable` | 0..255 fuel value | 0 |
| `hardness` | 0 instant … 255 unbreakable | 0 |
| `conductivity` / `heat_capacity` | 0..255 heat spread / thermal mass (128 = the reference exchange) | 80 / 255 |
| `melt`→`melt_to`, `boil`→`boil_to` | K threshold + target id at/above it; 0 = never | — / 373→steam |
| `freeze`→`freeze_to` | K threshold + target id at/below it (freeze/condense/set); hysteresis lives in these rows | 270→ice |
| `emissive` | 0..15 light level | 0 |
| `source_k` / `spawn_k` | temperature held while existing / temperature at creation; 0 = none / ambient | 0 / 0 |
| `flow_period` / `spread` | liquids: ticks between flow steps / sideways range in cells | 1 / 6 |
| `gravity` / `plant` | falls / grows | false / false |
| `colour` | pigment, owned by the client (`web/src/matter.ts`) | #1f3c50 |

The **authored budget** is roughly 20–40 block rows and a rule set of similar size. Everything the
player can see, mine, burn, flood or grow is a *consequence* of that table.

## 3. The rule set (the mechanisms)

All rules are cellular-automaton-style transitions over the block grid, evaluated on a fixed tick.
Each rule is a function of a block and its 6 (or 26) neighbours.

| Rule | Trigger | Transition |
| --- | --- | --- |
| **Gravity** | Solid granular block with air/liquid below | Falls one cell per tick. |
| **Liquid flow** | Liquid with space below, then beside | Flows down, then spreads (limited cells/tick). |
| **Heat diffusion** | Temperature difference between neighbours | Heat flows proportional to conductivity. |
| **Phase change** | Block temperature crosses melt/boil point | Water↔ice↔steam; stone↔lava. |
| **Combustion** | Flammable block at temperature ≥ ignition, adjacent to fire | Ignites; burns to air/ash; emits heat + light. |
| **Fire spread** | Fire adjacent to flammable | Propagates with probability ∝ fuel. |
| **Fire death** | Fire with no fuel, or adjacent to water | Extinguishes; may leave smoke/ember. |
| **Cooling** | Hot block adjacent to cold/space | Loses heat; lava → stone/obsidian. |
| **Growth** | Seed on soil, with water and light, after N ticks | Grows a plant; may spread a seed. |

**The design principle:** you do not create a forest. You create a condition under which forests
grow. An outcome that fails to emerge is a bug in the kit, not a missing asset.

## 4. What is refused (named, not faked)

- **Per-recipe crafting trees.** No `if (wood && stone) → sword`. Consequences come from physics.
- **Scripted events.** No "a tree grows here because we placed it". The composed first view
  ([`DECISIONS.md`](DECISIONS.md) D15) is terrain laid down by worldgen, not an event.
- **Decorative blocks.** Every block has properties and participates (Law 9).
- **Full scientific realism.** Chemistry is an abstraction that preserves the *relationships* that
  matter to gameplay, not the Schrödinger equation.
- **Simulating everything.** Distant/inactive chunks are not simulated; only the active bubble is
  (see [`PERFORMANCE.md`](PERFORMANCE.md)).

## 5. The mechanism ladder (how complexity develops)

```
seed → terrain → resources exposed
     → fire/heat → cooking, smelting, light
     → water flow → irrigation, erosion, transport
     → phase change → steam, ice, lava, stone
     → growth → food, wood, ecosystem
     → the player's constructions
     → (later) information, automation, civilization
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
