// Native side of the ledger gate (ENGINE §7): prints the golden scenario's
// conservation account. `tools/ledger-smoke.mjs` compares this against the
// `hua_golden_ledger_*` exports and checks the account balances.

fn main() {
    let seed: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(hua_core::golden::GOLDEN_SEED);
    let ledger = hua_core::golden::ledger_receipt(seed);
    println!(
        "LEDGER {:016x} faces {} open {} refusals {}",
        ledger.digest(),
        ledger.faces,
        ledger.open_terms,
        ledger.refusals
    );
}
