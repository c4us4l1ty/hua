// The golden scenario (ENGINE §4, DECISIONS D18): one fixed seed, one fixed
// script of edits, a fixed number of ticks, then a hash over everything the
// *state* path produced — every resident chunk's blocks, skylight, glow,
// temperature, per-id data and V5 soil fertility/moisture, plus the tick count.
//
// Both gate sides run this exact code: natively via `examples/golden.rs`,
// in wasm via `hua_golden_hash`. The only difference between them is the
// target — codegen, float behaviour, libm where the code calls it — which
// is precisely what the gate exists to catch. `tools/golden.mjs` compares
// the two against the committed `tools/golden.txt`.
//
// What must stay bit-identical is classified in ENGINE §4: this scenario
// exercises only STATE code (worldgen, sim, light, temperatures). Presentation
// code (paint, mesh normals, view, sky, particles) may differ in the last ulp
// and is deliberately not covered. The player is borderline and excluded:
// its inputs are not logged (yet), so its f64 trig is not exercised here.
//
// An intentional change to worldgen/sim/light — or to this script — changes
// the hash. That is the gate working, not failing: update `tools/golden.txt`
// (`node tools/golden.mjs --update`) and say so in the same commit's docs.

use crate::blocks::*;
use crate::noise::mix64;
use crate::world::World;

/// The gate's seed. Changing it changes the hash: treat as a new golden.
pub const GOLDEN_SEED: u64 = 12345;
/// Ticks run after the scripted edits. 600 turns every fixture below through
/// several of its own periods (lava flow, fire spread, growth stages).
pub const GOLDEN_TICKS: u64 = 600;

/// The world the gate runs, before the final tick loop. Separated so the tool-
/// facing ledger receipt runs the identical scenario code — not a copy of it.
pub fn scenario_world(seed: u64) -> World {
    let mut w = World::new(seed);
    // The origin columns, made resident (whole columns, as in the fixtures).
    for cz in -1..=1 {
        for cx in -1..=1 {
            w.ensure_chunk(cx, 0, cz);
        }
    }
    w.set_player(0, 0);

    // A built platform stands at SKY, above any hill or tree at the origin.
    const SKY: i32 = 80;
    for dx in -3..=3 {
        for dz in -3..=3 {
            w.set_block(dx, SKY, dz, STONE);
        }
    }
    // Gravity: a sand column that must fall to the platform.
    w.set_block(-3, SKY + 4, -3, SAND);
    w.set_block(-3, SKY + 3, -3, SAND);
    // Flow: water dropped at the platform's centre.
    w.set_block(0, SKY + 1, 0, WATER);
    // Fire: lava under planks (the kernel-smoke fixture, on the platform).
    w.set_block(2, SKY + 1, -2, LAVA);
    w.set_block(2, SKY + 2, -2, PLANKS);
    w.set_block(2, SKY + 3, -2, PLANKS);
    // Heat + phase: lava on a stone pedestal, ice beside the lava, stone above.
    w.set_block(-2, SKY + 1, 2, STONE);
    w.set_block(-2, SKY + 2, 2, LAVA);
    w.set_block(-2, SKY + 3, 2, STONE);
    w.set_block(-1, SKY + 2, 2, ICE);
    // Meet: water against lava (steam + stone, by the MEET law).
    w.set_block(1, SKY + 1, 2, WATER);
    w.set_block(1, SKY + 1, 3, LAVA);
    // Growth: a seed on soil.
    w.set_block(3, SKY + 1, 1, DIRT);
    w.set_block(3, SKY + 2, 1, SEED);

    w
}

/// The golden scenario's conservation account after the same 600 ticks. Tool-
/// facing (`examples/ledger.rs`, `tools/ledger-smoke.mjs`); it runs the same
/// `scenario_world` the hash uses, so the account is booked against the world
/// the gate hashes — not a lookalike scenario.
pub fn ledger_receipt(seed: u64) -> crate::ledger::Ledger {
    let mut w = scenario_world(seed);
    for _ in 0..GOLDEN_TICKS {
        w.step();
    }
    w.ledger
}

pub fn scenario_hash(seed: u64) -> u64 {
    let mut w = scenario_world(seed);
    for _ in 0..GOLDEN_TICKS {
        w.step();
    }

    // Fold the whole resident state, in storage order (a Vec — deterministic).
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let fold = |h: &mut u64, v: u64| {
        *h = mix64(*h ^ v.wrapping_add(0x9e37_79b9_7f4a_7c15));
    };
    fold(&mut h, w.tick ^ (seed.wrapping_mul(0x51_7c_c1_b7_27_22_0a_95)));
    for c in w.chunks.iter().flatten() {
        for i in 0..c.blocks.len() {
            fold(&mut h, c.blocks[i] as u64);
            fold(&mut h, c.light[i] as u64);
            fold(&mut h, c.glow[i] as u64);
            fold(&mut h, (c.temp[i] as u16) as u64);
            fold(&mut h, c.temp_residual[i].to_bits());
            fold(&mut h, c.latent[i].to_bits());
            fold(&mut h, c.fuel[i].to_bits());
            fold(&mut h, c.data[i] as u64);
            fold(&mut h, c.soil_fertility[i] as u64);
            fold(&mut h, c.soil_moisture[i] as u64);
        }
        if c.aux.iter().any(|&v| v != 0) {
            fold(&mut h, 0x4155_5578); // "AUXx"
            for (i, &value) in c.aux.iter().enumerate() {
                if value != 0 {
                    fold(&mut h, i as u64);
                    fold(&mut h, u64::from(value));
                }
            }
        }
    }
    w.fold_vapour(&mut h);
    h
}
