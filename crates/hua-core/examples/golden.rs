// Native side of the golden gate (ENGINE §4): prints the golden-scenario
// hash for a seed (default `hua_core::golden::GOLDEN_SEED`), computed by the
// kernel's own code on this target. `tools/golden.mjs` runs this and compares
// against the wasm export and the committed `tools/golden.txt`.

fn main() {
    let seed: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(hua_core::golden::GOLDEN_SEED);
    println!("GOLDEN {:016x}", hua_core::golden::scenario_hash(seed));
}
