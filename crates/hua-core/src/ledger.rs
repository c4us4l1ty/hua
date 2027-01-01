//! Conservation books: what the laws moved, and what they declared.
//!
//! The ledger is an *account*, not a referee. It records the energy each
//! transition moved and refuses only a term that cannot be recorded honestly
//! (non-finite, or an open term with no named cause). It never blocks a
//! transition, so it cannot change the world; `tools/ledger-smoke.mjs` proves
//! the books balance over a live scenario instead.
//!
//! Scope, stated rather than implied: the account covers *thermal* energy and
//! the entropy conduction produces. Latent heat is carried by the material
//! rows since the D28 increment — a transition is only made after the cell's
//! enthalpy has paid the declared fusion or vaporisation bill, and the energy
//! that pays it crosses on booked faces — so a phase change now moves exactly
//! what its sensible term moves plus its accounted latent storage. Chemical
//! energy of combustion is booked since the D32 increment: every joule a
//! flame's store releases into heat crosses as a closed CHEMICAL→ENERGY
//! transfer (the `kindle` first heat, and each tick's own plateau top-up), so
//! the closure invariant `net_j + chemical_j == 0` holds across a burn. What
//! leaves as light and flicker is a declared OPEN loss (`radiated light`),
//! and the flame's warm-up of neighbouring cells remains a declared OPEN loss
//! (`flame`) — an entire neighbourhood of voxels cannot be paid from this
//! store. Lava's `source_k` hold is not combustion and stays declared OPEN
//! (`declared source`). `ENGINE.md` §7 records the remaining shape of the account.
//!
//! This module is on the STATE path (it is read by `sim.rs`): no host
//! transcendentals, no fused multiply-add, no clock. `ci/kernel-policy.sh` lists it.

use crate::noise::mix64;

/// Neumaier compensated running sum. Plain `+=` would let a long run of small
/// fluxes vanish under a large total; the correction term keeps them, which is
/// the whole point of an energy account.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    total: f64,
    correction: f64,
}

impl Sum {
    pub const ZERO: Sum = Sum {
        total: 0.0,
        correction: 0.0,
    };

    pub fn add(&mut self, x: f64) {
        let t = self.total + x;
        if self.total.abs() >= x.abs() {
            self.correction += (self.total - t) + x;
        } else {
            self.correction += (x - t) + self.total;
        }
        self.total = t;
    }

    pub fn value(self) -> f64 {
        self.total + self.correction
    }

    pub fn correction(self) -> f64 {
        self.correction
    }

    /// The exact bits of the reading, for a cross-target digest.
    pub fn bits(self) -> u64 {
        self.value().to_bits()
    }
}

/// Books a law is allowed to move. OPEN is a declared non-conservation term;
/// using it requires a cause at the booking site. CHEMICAL is the closed book
/// for chemical potential: a transfer into heat books the same joule on
/// ENERGY and on CHEMICAL with opposite signs, so a burn leaves
/// `net_j + chemical_j == 0`. CHEMICAL may not be combined with ENERGY or
/// OPEN in one booking — the pair is two explicit calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Books(u8);

impl Books {
    pub const NONE: Books = Books(0);
    pub const ENERGY: Books = Books(1 << 0);
    pub const MASS: Books = Books(1 << 1);
    pub const ENTROPY: Books = Books(1 << 2);
    pub const OPEN: Books = Books(1 << 3);
    pub const CHEMICAL: Books = Books(1 << 4);

    pub const fn contains(self, asked: Books) -> bool {
        self.0 & asked.0 == asked.0
    }

    pub const fn missing(self, asked: Books) -> Books {
        Books(asked.0 & !self.0)
    }

    pub const fn union(self, other: Books) -> Books {
        Books(self.0 | other.0)
    }

    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }
}

impl core::ops::BitOr for Books {
    type Output = Books;

    fn bitor(self, other: Books) -> Books {
        self.union(other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotInMask(Books),
    UnnamedCause,
    EntropyFell,
    NonFinite,
}

/// The thermal account of one world.
///
/// `net_j` is the sum over closed (ENERGY) books: a face exchange books `+q`
/// and `-q`, so conduction must leave it at zero; combustion (D32) adds closed
/// CHEMICAL→ENERGY transfers, so across a burn `net_j + chemical_j == 0`.
/// `chemical_j` is the net joules moved out of chemical potential into
/// thermal form — always non-positive while the world only burns its fuel.
/// `open_j` is everything the game declares as not conserved — a source holding its temperature, a flame's light and flicker, a flame warming a neighbour — and each of those terms carries a cause string at
/// the call site. `entropy_j_k` is what the irreversible flow produced.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ledger {
    pub net_j: Sum,
    pub absorbed_j: Sum,
    pub released_j: Sum,
    pub open_j: Sum,
    pub entropy_j_k: Sum,
    /// Joules moved out of chemical potential into thermal form (closed
    /// CHEMICAL book). Non-positive while the world only burns fuel.
    pub chemical_j: Sum,
    /// Face exchanges booked.
    pub faces: u64,
    /// Named open terms booked.
    pub open_terms: u64,
    /// Terms refused: non-finite, or open without a cause.
    pub refusals: u64,
}

impl Ledger {
    pub const ZERO: Ledger = Ledger {
        net_j: Sum::ZERO,
        absorbed_j: Sum::ZERO,
        released_j: Sum::ZERO,
        open_j: Sum::ZERO,
        entropy_j_k: Sum::ZERO,
        chemical_j: Sum::ZERO,
        faces: 0,
        open_terms: 0,
        refusals: 0,
    };

    /// Book one face exchange: `q_j` leaves `t_from_k` and reaches `t_to_k`.
    /// Both halves go on closed ENERGY books, so the pair nets to zero by
    /// construction; the entropy of heat crossing a gradient is booked against
    /// the Second Law. A non-finite flow is refused rather than swallowed.
    pub fn book_face(&mut self, q_j: f64, t_from_k: f64, t_to_k: f64) {
        if !q_j.is_finite() {
            self.refusals += 1;
            return;
        }
        if self.book_energy(Books::ENERGY, -q_j, None).is_err() {
            return;
        }
        if self.book_energy(Books::ENERGY, q_j, None).is_err() {
            return;
        }
        self.faces += 1;
        if t_from_k > 0.0 && t_to_k > 0.0 {
            let produced = q_j * (1.0 / t_to_k - 1.0 / t_from_k);
            // A negative reading would be a Second-Law violation, not a
            // rounding artefact; it is refused and left out of the account.
            if produced.is_finite() && produced > 0.0 {
                let _ = self.book_entropy(produced);
            }
        }
    }

    /// Book one energy term. `allowed` must contain exactly one of ENERGY,
    /// CHEMICAL (closed books) or OPEN with a `cause` (declared
    /// non-conservation). ENERGY and CHEMICAL are never mixed in one call — a
    /// transfer is two explicit calls, the same shape as `book_face`. Anything
    /// else, and any non-finite term, is refused and counted.
    pub fn book_energy(
        &mut self,
        allowed: Books,
        delta_j: f64,
        cause: Option<&'static str>,
    ) -> Result<(), Refusal> {
        if !delta_j.is_finite() {
            self.refusals += 1;
            return Err(Refusal::NonFinite);
        }
        let closed = allowed.contains(Books::ENERGY) || allowed.contains(Books::CHEMICAL);
        let open = allowed.contains(Books::OPEN);
        if closed && open {
            self.refusals += 1;
            return Err(Refusal::NotInMask(Books::ENERGY));
        }
        if allowed.contains(Books::CHEMICAL) {
            self.chemical_j.add(delta_j);
            return Ok(());
        }
        if !allowed.contains(Books::ENERGY) {
            if allowed.contains(Books::OPEN) {
                if cause.is_none() {
                    self.refusals += 1;
                    return Err(Refusal::UnnamedCause);
                }
                self.open_j.add(delta_j);
                self.open_terms += 1;
                return Ok(());
            }
            self.refusals += 1;
            return Err(Refusal::NotInMask(Books::ENERGY));
        }
        self.net_j.add(delta_j);
        if delta_j >= 0.0 {
            self.absorbed_j.add(delta_j);
        } else {
            self.released_j.add(-delta_j);
        }
        Ok(())
    }

    pub fn book_entropy(&mut self, produced: f64) -> Result<(), Refusal> {
        if !produced.is_finite() {
            self.refusals += 1;
            return Err(Refusal::NonFinite);
        }
        if produced < 0.0 {
            return Err(Refusal::EntropyFell);
        }
        self.entropy_j_k.add(produced);
        Ok(())
    }

    pub fn net_j(&self) -> f64 {
        self.net_j.value()
    }

    pub fn absorbed_j(&self) -> f64 {
        self.absorbed_j.value()
    }

    pub fn released_j(&self) -> f64 {
        self.released_j.value()
    }

    pub fn open_j(&self) -> f64 {
        self.open_j.value()
    }

    /// Net joules moved out of chemical potential into thermal form. Zero when
    /// nothing has burned; non-positive otherwise.
    pub fn chemical_j(&self) -> f64 {
        self.chemical_j.value()
    }

    pub fn entropy_j_k(&self) -> f64 {
        self.entropy_j_k.value()
    }

    /// A deterministic digest of the whole account, for cross-target gating.
    pub fn digest(&self) -> u64 {
        let mut h = 0x6a09_e667_f3bc_c09c;
        h = mix64(h ^ self.net_j.bits());
        h = mix64(h ^ self.absorbed_j.bits());
        h = mix64(h ^ self.released_j.bits());
        h = mix64(h ^ self.open_j.bits());
        h = mix64(h ^ self.entropy_j_k.bits());
        h = mix64(h ^ self.chemical_j.bits());
        h = mix64(h ^ self.faces.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        h = mix64(h ^ self.open_terms.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        h = mix64(h ^ self.refusals.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "actual={actual}, expected={expected}, tolerance={tolerance}"
        );
    }

    #[test]
    fn ledger_refuses_undeclared_unnamed_and_nonfinite_changes() {
        let mut ledger = Ledger::ZERO;
        assert!(ledger.book_energy(Books::NONE, 1.0, None).is_err());
        assert!(ledger.book_energy(Books::OPEN, 1.0, None).is_err());
        assert!(ledger.book_energy(Books::ENERGY, 1.0, None).is_ok());
        assert!(ledger.book_energy(Books::ENERGY, f64::NAN, None).is_err());
        assert!(ledger.book_entropy(-1.0).is_err());
        assert!(ledger.book_entropy(f64::NAN).is_err());
        assert!(ledger.book_entropy(1.0).is_ok());
        near(ledger.net_j(), 1.0, 1.0e-12);
        assert_eq!(ledger.refusals, 4, "every refused term is counted");
    }

    #[test]
    fn a_combustion_transfer_closes_net_plus_chemical() {
        // A burn books the same joule twice with opposite signs: ENERGY up,
        // CHEMICAL down. The closure invariant holds exactly.
        let mut ledger = Ledger::ZERO;
        for _ in 0..24 {
            let q = 2.5e4;
            ledger.book_energy(Books::ENERGY, q, None).unwrap();
            ledger.book_energy(Books::CHEMICAL, -q, None).unwrap();
        }
        near(ledger.net_j(), 6.0e5, 1.0e-6);
        near(ledger.chemical_j(), -6.0e5, 1.0e-6);
        near(ledger.net_j() + ledger.chemical_j(), 0.0, 1.0e-6);
        assert_eq!(ledger.refusals, 0);
    }

    #[test]
    fn chemical_is_closed_alone_and_never_mixed_with_open() {
        let mut ledger = Ledger::ZERO;
        // A mixed closed/open mask is a refusal, counted — never silently coerced.
        assert!(
            ledger
                .book_energy(Books::ENERGY.union(Books::OPEN), 1.0, Some("mixed"))
                .is_err()
        );
        assert!(
            ledger
                .book_energy(Books::CHEMICAL.union(Books::OPEN), 1.0, Some("mixed"))
                .is_err()
        );
        // Chemical on its own is a closed booking and needs no cause.
        assert!(ledger.book_energy(Books::CHEMICAL, -1.0e3, None).is_ok());
        assert!(ledger.book_energy(Books::CHEMICAL, f64::INFINITY, None).is_err());
        assert_eq!(ledger.refusals, 3);
        near(ledger.chemical_j(), -1.0e3, 1.0e-9);
    }

    #[test]
    fn compensated_sum_retains_small_terms() {
        let mut sum = Sum::ZERO;
        for _ in 0..1000 {
            sum.add(1.0e-10);
        }
        near(sum.value(), 1.0e-7, 1.0e-12);
    }

    #[test]
    fn a_face_exchange_nets_to_zero_and_produces_entropy() {
        let mut ledger = Ledger::ZERO;
        // 5 kJ leaves a 1300 K cell and reaches a 293 K cell.
        ledger.book_face(5.0e3, 1300.0, 293.0);
        near(ledger.net_j(), 0.0, 1.0e-9);
        near(ledger.absorbed_j(), 5.0e3, 1.0e-9);
        near(ledger.released_j(), 5.0e3, 1.0e-9);
        assert_eq!(ledger.faces, 1);
        let expected = 5.0e3 * (1.0 / 293.0 - 1.0 / 1300.0);
        near(ledger.entropy_j_k(), expected, 1.0e-9);
        assert!(ledger.entropy_j_k() > 0.0);
        // The reverse flow produces the same positive entropy.
        let mut back = Ledger::ZERO;
        back.book_face(-5.0e3, 293.0, 1300.0);
        near(back.entropy_j_k(), expected, 1.0e-9);
    }

    #[test]
    fn a_named_open_term_is_booked_and_counted() {
        let mut ledger = Ledger::ZERO;
        ledger
            .book_energy(Books::OPEN, 2.0e3, Some("declared source"))
            .expect("a named open term");
        near(ledger.open_j(), 2.0e3, 1.0e-12);
        assert_eq!(ledger.open_terms, 1);
        near(ledger.net_j(), 0.0, 1.0e-12);
        assert_eq!(ledger.refusals, 0);
    }

    #[test]
    fn digest_is_deterministic_and_sensitive() {
        let mut a = Ledger::ZERO;
        let mut b = Ledger::ZERO;
        assert_eq!(a.digest(), b.digest());
        a.book_face(1.0e3, 900.0, 300.0);
        assert_ne!(a.digest(), b.digest());
        b.book_face(1.0e3, 900.0, 300.0);
        assert_eq!(a.digest(), b.digest());
        a.book_energy(Books::OPEN, 7.0, Some("declared source")).unwrap();
        assert_ne!(a.digest(), b.digest());
    }

    #[test]
    fn nonfinite_flow_is_refused_not_swallowed() {
        let mut ledger = Ledger::ZERO;
        ledger.book_face(f64::NAN, 300.0, 300.0);
        ledger.book_face(f64::INFINITY, 300.0, 300.0);
        assert_eq!(ledger.faces, 0);
        assert_eq!(ledger.refusals, 2);
        assert!(ledger.net_j().is_finite());
    }
}
