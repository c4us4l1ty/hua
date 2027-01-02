#!/usr/bin/env bash
# Kernel policy: the laws that can be enforced by grep.
#
# Each rule corresponds to a line in docs/ENGINE.md §4 (determinism) or §8
# (the boundary). These are not style preferences — violating one makes a
# replay unverifiable or an architecture promise false. Modelled on
# odderon's ci/kernel-policy.sh, adapted to Hua's float classification:
# only the STATE path (worldgen/sim/light/save) must be bit-identical
# across targets; presentation code may call libm freely.
#
# Run locally any time:  bash ci/kernel-policy.sh   (or: npm run check:policy)
# CI runs the same script; violations are annotated as ::error::.

set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

fail=0
report() { # report <rule> <hits>
  echo "::error::$1"
  echo "$2"
  fail=1
}

SRC=crates/hua-core/src
STATE="$SRC/blocks.rs $SRC/ledger.rs $SRC/noise.rs $SRC/save.rs $SRC/sim.rs $SRC/world.rs"

# R1 — No host transcendentals on the STATE path. WASM does not fix libm
# semantics (sin/cos/exp/ln/powf/hypot may differ in the last ulp between
# engines), so a state-affecting call makes worlds differ by target.
# sqrt and powi are exempt: IEEE sqrt is correctly rounded everywhere, and
# powi lowers to plain multiplies.
# Grandfathered, narrowly: world.rs's arrival-track curve uses one (dz*0.45).sin().
# Replacing it changes generated land, which breaks HUA3 saves (DECISIONS D12);
# it must go away at the next worldgen/save-format change. This is the ONLY
# exemption — anything else that matches is a violation.
hits=$(grep -nE '\.(sin|cos|tan|asin|acos|atan2|sinh|cosh|tanh|exp|exp2|ln|log2|log10|powf|cbrt|hypot)\(' $STATE 2>/dev/null \
  | grep -vE 'world\.rs:.*\(dz \* 0\.45\)\.sin\(\)' || true)
[ -n "$hits" ] && report "R1: host transcendental on the STATE path (ENGINE §4)" "$hits"

# The physics module also contains read-only solar/atmosphere/display models
# with libm calls. STATE may use its provenance types and the two arithmetic
# thermal helpers, but must not import any other physics model indirectly.
# The conservation account is not a model: it lives in ledger.rs (STATE) and
# only physics.rs's provenance types sit on the other side of this line.
hits=$(grep -nE 'crate::physics|physics::' $STATE 2>/dev/null \
  | grep -vE '.*blocks\.rs:[0-9]+:[[:space:]]*use crate::physics::Quantity;' \
  | grep -vE '.*blocks\.rs:[0-9]+:[[:space:]]*use crate::physics::\{Quantity, Source\};' \
  | grep -vE '.*blocks\.rs:[0-9]+:[[:space:]]*use crate::physics::\{thermal_diffusivity, Prov\};' \
  | grep -vE '^[^:]+:[0-9]+:.*physics::(thermal_diffusivity|sim_exchange_fraction)\(' || true)
[ -n "$hits" ] && report "R1: read-only physics model referenced from STATE (ENGINE §4)" "$hits"

# R2 — Time and chance are arguments, never queries: no wall clock, no
# ambient RNG anywhere in the kernel. (Seeded streams live in noise.rs.)
hits=$(grep -rnE 'Instant|SystemTime|std::time|thread_rng|rand::' $SRC 2>/dev/null || true)
[ -n "$hits" ] && report "R2: wall clock or ambient RNG in the kernel (ENGINE §4)" "$hits"

# R3 — No hash-order dependence: no HashMap/HashSet iteration in the kernel.
# BTreeSet/BTreeMap and indexed vectors are the deterministic structures.
hits=$(grep -rnE 'HashMap|HashSet' $SRC 2>/dev/null || true)
[ -n "$hits" ] && report "R3: hash-order dependence in the kernel (ENGINE §4)" "$hits"

# R4 — The kernel never touches the browser: no JS bindings crates. The
# boundary is the hand-written C ABI in lib.rs and nothing else.
hits=$(grep -rnE 'web_sys|js_sys|wasm_bindgen' crates/ 2>/dev/null || true)
[ -n "$hits" ] && report "R4: browser bindings referenced from the kernel (ENGINE §8)" "$hits"

# R5 — No FMA contraction: mul_add() fuses a*b+c only where the target has
# an FMA unit, so the same source would produce different STATE bits on
# native and wasm. (Rust does not contract plain a*b+c on its own.)
hits=$(grep -rn 'mul_add' $SRC 2>/dev/null || true)
[ -n "$hits" ] && report "R5: mul_add in the kernel — FMA availability is target-dependent (ENGINE §4)" "$hits"

# R6 — The ABI surface lives in exactly one file: #[no_mangle] exports and
# unsafe code only in lib.rs. Every other kernel module stays safe Rust
# over owned data, which is what makes the native example/golden gate and
# plain cargo tests possible at all.
hits=$(grep -rn '#\[no_mangle\]' $SRC 2>/dev/null | grep -v '/lib.rs:' || true)
[ -n "$hits" ] && report "R6: #[no_mangle] outside lib.rs (ENGINE §8)" "$hits"
hits=$(grep -rln 'unsafe' $SRC 2>/dev/null | grep -v '/lib.rs$' || true)
[ -n "$hits" ] && report "R6: unsafe outside lib.rs (ENGINE §8)" "$hits"

# R7 — No dead table data: every Mat field the laws claim to obey must be
# read outside blocks.rs. A field nobody reads is a law nobody enforces —
# melt/boil were exactly that until S1 (DECISIONS D19). The compiler's
# "fields never read" warning is the same fact from the other side; this
# rule keeps it true even for pub fields, which the compiler cannot flag.
# The field list is derived from the struct, so a future dead field fails
# here automatically.
FIELDS=$(sed -n '/pub struct Mat/,/^}/p' $SRC/blocks.rs | grep -oE 'pub [a-z_]+:' | sed 's/pub //; s/://')
for f in $FIELDS; do
  hits=$(grep -rn "\.$f\b" $SRC 2>/dev/null | grep -v '/blocks.rs:' || true)
  [ -z "$hits" ] && report "R7: Mat field .$f is never read outside blocks.rs (D19)" "field .$f"
done

if [ "$fail" -eq 0 ]; then
  echo "KERNEL POLICY OK (R1-R7)"
fi
exit $fail
