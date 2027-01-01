//! Phase change with latent heat, and heat sources that can run out.
//!
//! Ported from `helicity-laws::thermo` (repository `c4us4l1ty/odderon`, same
//! author; hand-off contract in `docs/HUA-INTEGRATION.md` §1–3 of that repo).
//! The reason it exists, unchanged: a cell whose temperature is the state, with
//! phase change as an instantaneous threshold crossing, conserves nothing.
//! Heat a kilogram of ice at 0 °C and it must absorb its fusion enthalpy before
//! any of it is liquid; a model that flips the block id at the threshold and
//! moves on has created or destroyed that energy, and no book can tell you
//! which.
//!
//! The fix is the enthalpy method, and Hua's grid implements the same law in
//! `sim.rs` (`store_heat`'s plateau deposit and `process_phase`): the temperature
//! is pinned at the transition while the invested energy pays the fusion or
//! vaporisation bill, and no transition lands until the bill is paid.
//!
//! This module is the reusable, self-contained reference and the library form
//! of the law (tests in this file pin it against hand arithmetic; `sim.rs`
//! cross-checks its grid against it). It is STATE-path code: no host
//! transcendentals, no fused multiply-add, no clock — only finite arithmetic,
//! and it refuses rather than guesses.
//!
//! Scope, stated plainly: constant per-phase heat capacities, pure-substance
//! transition temperatures, no pressure dependence of the melting point, and
//! no new material modelling in Hua's rows until the measurements exist.

use crate::physics::STEFAN_BOLTZMANN;

/// Why a material description or a source was refused. A refusal with a name,
/// like everywhere in the kernel: the caller decides what it means; the module
/// does not guess.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThermoError {
    /// A density, heat capacity or mass was not positive and finite.
    NonPositive,
    /// A latent heat was given without its transition temperature (or the reverse).
    LatentWithoutThreshold,
    /// Boiling at or below the melting point: the liquid range does not exist.
    EmptyLiquidRange,
    /// Emissivity outside [0, 1].
    EmissivityOutOfRange,
    /// A non-finite input where a finite one is required.
    NonFinite,
}

/// A pure substance's thermal properties, in SI. Heat capacities are per phase
/// because ice and water differ by a factor of about two and that is not a
/// detail; a caller with one number sets all three equal and says so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialProps {
    /// Density, kg/m³.
    pub density_kg_m3: f64,
    /// Thermal conductivity, W m⁻¹ K⁻¹ (carried for the caller's exchange law).
    pub conductivity_w_m_k: f64,
    /// Hemispherical emissivity, dimensionless in [0, 1]. 0 is a perfect
    /// mirror, 1 a blackbody.
    pub emissivity: f64,
    /// Specific heat of the solid, J kg⁻¹ K⁻¹.
    pub cp_solid_j_kg_k: f64,
    /// Specific heat of the liquid, J kg⁻¹ K⁻¹.
    pub cp_liquid_j_kg_k: f64,
    /// Specific heat of the gas, J kg⁻¹ K⁻¹.
    pub cp_gas_j_kg_k: f64,
    /// Melting temperature, K. `None` for a material that never melts in range.
    pub melt_k: Option<f64>,
    /// Latent heat of fusion, J/kg. Positive exactly when `melt_k` is.
    pub latent_fusion_j_kg: f64,
    /// Boiling (or sublimation, if `melt_k` is absent) temperature, K.
    pub boil_k: Option<f64>,
    /// Latent heat of vaporisation, J/kg. Positive exactly when `boil_k` is.
    pub latent_vaporisation_j_kg: f64,
}

impl MaterialProps {
    /// Validate a description; the first refusal found is returned.
    pub fn validate(&self) -> Result<(), ThermoError> {
        for v in [
            self.density_kg_m3,
            self.cp_solid_j_kg_k,
            self.cp_liquid_j_kg_k,
            self.cp_gas_j_kg_k,
            self.conductivity_w_m_k,
        ] {
            if !v.is_finite() {
                return Err(ThermoError::NonFinite);
            }
            if v <= 0.0 {
                return Err(ThermoError::NonPositive);
            }
        }
        if !self.emissivity.is_finite() {
            return Err(ThermoError::NonFinite);
        }
        if !(0.0..=1.0).contains(&self.emissivity) {
            return Err(ThermoError::EmissivityOutOfRange);
        }
        match (self.melt_k, self.latent_fusion_j_kg) {
            (Some(t), l) if t.is_finite() && l.is_finite() && l > 0.0 => {}
            (None, 0.0) => {}
            _ => return Err(ThermoError::LatentWithoutThreshold),
        }
        match (self.boil_k, self.latent_vaporisation_j_kg) {
            (Some(t), l) if t.is_finite() && l.is_finite() && l > 0.0 => {}
            (None, 0.0) => {}
            _ => return Err(ThermoError::LatentWithoutThreshold),
        }
        if let (Some(m), Some(b)) = (self.melt_k, self.boil_k) {
            if b <= m {
                return Err(ThermoError::EmptyLiquidRange);
            }
        }
        Ok(())
    }

    /// Enthalpy breakpoints, J/kg, relative to the solid at 273.15 K (an
    /// arbitrary internal zero; only differences are ever read).
    fn enthalpy_breaks(&self) -> (f64, f64, f64, f64) {
        const T_REF: f64 = 273.15;
        let t_top = self.melt_k.or(self.boil_k).unwrap_or(T_REF);
        let h_solid_top = self.cp_solid_j_kg_k * (t_top - T_REF);
        let h_liquid_bottom = h_solid_top + self.latent_fusion_j_kg;
        let h_liquid_top = match (self.melt_k, self.boil_k) {
            (Some(m), Some(b)) => h_liquid_bottom + self.cp_liquid_j_kg_k * (b - m),
            _ => h_liquid_bottom,
        };
        let h_gas_bottom = h_liquid_top + self.latent_vaporisation_j_kg;
        (h_solid_top, h_liquid_bottom, h_liquid_top, h_gas_bottom)
    }
}

/// One lump of material: a mass, its properties, and its specific enthalpy.
/// Everything else — temperature, melt fraction, vapour fraction — is a
/// *reading* of the enthalpy, so readings can never disagree with each other
/// or with the energy that was added.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseCell {
    props: MaterialProps,
    mass_kg: f64,
    specific_enthalpy_j_kg: f64,
}

/// The temperature and phase fractions read off an enthalpy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseReading {
    /// Sensible temperature, K. Pinned exactly at a transition temperature
    /// while that transition is in progress.
    pub temperature_k: f64,
    /// Liquid fraction of the condensed mass in [0, 1].
    pub melt_fraction: f64,
    /// Gas fraction in [0, 1].
    pub vapour_fraction: f64,
}

impl PhaseCell {
    /// A cell of `mass_kg` at sensible temperature `temperature_k` (no latent
    /// heat invested at construction).
    pub fn new(props: MaterialProps, mass_kg: f64, temperature_k: f64) -> Result<Self, ThermoError> {
        props.validate()?;
        if !mass_kg.is_finite() || !temperature_k.is_finite() {
            return Err(ThermoError::NonFinite);
        }
        if mass_kg <= 0.0 {
            return Err(ThermoError::NonPositive);
        }
        let mut cell = Self {
            props,
            mass_kg,
            specific_enthalpy_j_kg: 0.0,
        };
        cell.specific_enthalpy_j_kg = cell.enthalpy_at_temperature(temperature_k);
        Ok(cell)
    }

    /// A cell from a specific enthalpy directly (deserialisation, a saved game).
    pub fn from_specific_enthalpy(
        props: MaterialProps,
        mass_kg: f64,
        specific_enthalpy_j_kg: f64,
    ) -> Result<Self, ThermoError> {
        props.validate()?;
        if !mass_kg.is_finite() || !specific_enthalpy_j_kg.is_finite() {
            return Err(ThermoError::NonFinite);
        }
        if mass_kg <= 0.0 {
            return Err(ThermoError::NonPositive);
        }
        Ok(Self {
            props,
            mass_kg,
            specific_enthalpy_j_kg,
        })
    }

    /// The material this cell is made of.
    pub fn props(&self) -> MaterialProps {
        self.props
    }

    /// Mass, kg.
    pub fn mass_kg(&self) -> f64 {
        self.mass_kg
    }

    /// Specific enthalpy, J/kg (internal zero: solid at 273.15 K). Only
    /// differences are physical.
    pub fn specific_enthalpy_j_kg(&self) -> f64 {
        self.specific_enthalpy_j_kg
    }

    /// Total enthalpy relative to the same zero, J — the number a
    /// whole-grid audit sums.
    pub fn enthalpy_j(&self) -> f64 {
        self.mass_kg * self.specific_enthalpy_j_kg
    }

    /// Temperature and phase fractions read now.
    pub fn reading(&self) -> PhaseReading {
        let p = &self.props;
        let h = self.specific_enthalpy_j_kg;
        let (h_solid_top, h_liquid_bottom, h_liquid_top, h_gas_bottom) = p.enthalpy_breaks();
        const T_REF: f64 = 273.15;
        match (p.melt_k, p.boil_k) {
            (Some(tm), Some(tb)) => {
                if h < h_solid_top {
                    PhaseReading { temperature_k: T_REF + h / p.cp_solid_j_kg_k, melt_fraction: 0.0, vapour_fraction: 0.0 }
                } else if h < h_liquid_bottom {
                    PhaseReading { temperature_k: tm, melt_fraction: (h - h_solid_top) / p.latent_fusion_j_kg, vapour_fraction: 0.0 }
                } else if h < h_liquid_top {
                    PhaseReading { temperature_k: tm + (h - h_liquid_bottom) / p.cp_liquid_j_kg_k, melt_fraction: 1.0, vapour_fraction: 0.0 }
                } else if h < h_gas_bottom {
                    PhaseReading { temperature_k: tb, melt_fraction: 1.0, vapour_fraction: (h - h_liquid_top) / p.latent_vaporisation_j_kg }
                } else {
                    PhaseReading { temperature_k: tb + (h - h_gas_bottom) / p.cp_gas_j_kg_k, melt_fraction: 1.0, vapour_fraction: 1.0 }
                }
            }
            (Some(tm), None) => {
                if h < h_solid_top {
                    PhaseReading { temperature_k: T_REF + h / p.cp_solid_j_kg_k, melt_fraction: 0.0, vapour_fraction: 0.0 }
                } else if h < h_liquid_bottom {
                    PhaseReading { temperature_k: tm, melt_fraction: (h - h_solid_top) / p.latent_fusion_j_kg, vapour_fraction: 0.0 }
                } else {
                    PhaseReading { temperature_k: tm + (h - h_liquid_bottom) / p.cp_liquid_j_kg_k, melt_fraction: 1.0, vapour_fraction: 0.0 }
                }
            }
            (None, Some(tb)) => {
                if h < h_solid_top {
                    PhaseReading { temperature_k: T_REF + h / p.cp_solid_j_kg_k, melt_fraction: 1.0, vapour_fraction: 0.0 }
                } else if h < h_gas_bottom {
                    PhaseReading { temperature_k: tb, melt_fraction: 1.0, vapour_fraction: (h - h_solid_top) / p.latent_vaporisation_j_kg }
                } else {
                    PhaseReading { temperature_k: tb + (h - h_gas_bottom) / p.cp_gas_j_kg_k, melt_fraction: 1.0, vapour_fraction: 1.0 }
                }
            }
            (None, None) => PhaseReading { temperature_k: T_REF + h / p.cp_solid_j_kg_k, melt_fraction: 0.0, vapour_fraction: 0.0 },
        }
    }

    /// Sensible temperature now, K.
    pub fn temperature_k(&self) -> f64 {
        self.reading().temperature_k
    }

    /// Melt fraction now in [0, 1].
    pub fn melt_fraction(&self) -> f64 {
        self.reading().melt_fraction
    }

    /// Vapour fraction now in [0, 1] (1.0 for a gas with no melt transition).
    pub fn vapour_fraction(&self) -> f64 {
        self.reading().vapour_fraction
    }

    /// Add `joules` of heat (negative removes). This is the only way energy
    /// enters or leaves a cell's thermal state; conduction in a caller ends
    /// here, which is what makes the sum auditable.
    pub fn add_heat_j(&mut self, joules: f64) {
        if joules.is_finite() {
            self.specific_enthalpy_j_kg += joules / self.mass_kg;
        }
    }

    /// Sensible heat capacity of the current phase, J/K: `m·c_p` of the phase
    /// the temperature is actually moving in. On a plateau the *apparent*
    /// capacity is unbounded — heat goes to latent storage at fixed temperature
    /// — so an exchange step should use this sensible value for its stability
    /// limit and let [`Self::add_heat_j`] absorb the rest.
    pub fn sensible_heat_capacity_j_k(&self) -> f64 {
        let r = self.reading();
        let cp = if r.vapour_fraction >= 1.0 {
            self.props.cp_gas_j_kg_k
        } else if r.melt_fraction >= 1.0 {
            self.props.cp_liquid_j_kg_k
        } else {
            self.props.cp_solid_j_kg_k
        };
        self.mass_kg * cp
    }

    /// Net radiative loss to surroundings at `environment_k`, watts, over
    /// `area_m2`: `εσA(T⁴ − T_env⁴)`. Negative when the environment is hotter.
    pub fn net_radiative_loss_w(&self, area_m2: f64, environment_k: f64) -> f64 {
        let t = self.temperature_k();
        self.props.emissivity
            * STEFAN_BOLTZMANN
            * area_m2
            * (t * t * t * t - environment_k * environment_k * environment_k * environment_k)
    }

    /// Thermal diffusivity of the current phase, m²/s: `k/(ρc_p)`.
    pub fn diffusivity_m2_s(&self) -> f64 {
        let r = self.reading();
        let cp = if r.vapour_fraction >= 1.0 {
            self.props.cp_gas_j_kg_k
        } else if r.melt_fraction >= 1.0 {
            self.props.cp_liquid_j_kg_k
        } else {
            self.props.cp_solid_j_kg_k
        };
        self.props.conductivity_w_m_k / (self.props.density_kg_m3 * cp)
    }

    fn enthalpy_at_temperature(&self, temperature_k: f64) -> f64 {
        let p = &self.props;
        let (_h_solid_top, h_liquid_bottom, _h_liquid_top, h_gas_bottom) = p.enthalpy_breaks();
        const T_REF: f64 = 273.15;
        match (p.melt_k, p.boil_k) {
            (Some(tm), Some(tb)) => {
                if temperature_k <= tm {
                    p.cp_solid_j_kg_k * (temperature_k - T_REF)
                } else if temperature_k <= tb {
                    h_liquid_bottom + p.cp_liquid_j_kg_k * (temperature_k - tm)
                } else {
                    h_gas_bottom + p.cp_gas_j_kg_k * (temperature_k - tb)
                }
            }
            (Some(tm), None) => {
                if temperature_k <= tm {
                    p.cp_solid_j_kg_k * (temperature_k - T_REF)
                } else {
                    h_liquid_bottom + p.cp_liquid_j_kg_k * (temperature_k - tm)
                }
            }
            (None, Some(tb)) => {
                if temperature_k <= tb {
                    p.cp_solid_j_kg_k * (temperature_k - T_REF)
                } else {
                    h_gas_bottom + p.cp_gas_j_kg_k * (temperature_k - tb)
                }
            }
            (None, None) => p.cp_solid_j_kg_k * (temperature_k - T_REF),
        }
    }
}

/// Heat exchanged between two cells through a face of conductance
/// `conductance_w_per_k` (W/K) over `dt_s` seconds. Returns the signed joules
/// moved from `a` to `b`.
///
/// The transfer is the explicit step `G·(T_a − T_b)·dt`, limited to the energy
/// that would equalise the two *sensible* temperatures. The limit keeps a
/// stiff face from overshooting and manufactures no energy.
pub fn exchange_between(a: &mut PhaseCell, b: &mut PhaseCell, conductance_w_per_k: f64, dt_s: f64) -> f64 {
    if !conductance_w_per_k.is_finite() || !dt_s.is_finite() {
        return 0.0;
    }
    if conductance_w_per_k <= 0.0 || dt_s <= 0.0 {
        return 0.0;
    }
    let ta = a.temperature_k();
    let tb = b.temperature_k();
    let delta = ta - tb;
    if delta == 0.0 {
        return 0.0;
    }
    let ca = a.sensible_heat_capacity_j_k();
    let cb = b.sensible_heat_capacity_j_k();
    let raw = conductance_w_per_k * delta * dt_s;
    let equalising = delta.abs() / (1.0 / ca + 1.0 / cb);
    let magnitude = raw.abs().min(equalising);
    let dq = if delta > 0.0 { magnitude } else { -magnitude };
    a.add_heat_j(-dq);
    b.add_heat_j(dq);
    dq
}

/// Radiate from a cell to an environment at `environment_k` for `dt_s` seconds;
/// returns the joules lost by the cell.
pub fn apply_radiation(cell: &mut PhaseCell, area_m2: f64, environment_k: f64, dt_s: f64) -> f64 {
    if !area_m2.is_finite() || !environment_k.is_finite() || !dt_s.is_finite() {
        return 0.0;
    }
    let lost = cell.net_radiative_loss_w(area_m2, environment_k) * dt_s;
    cell.add_heat_j(-lost);
    lost
}

/// A finite store of releasable energy with a maximum release rate: fuel. A
/// flame, a heating element, a lump of burning coal is a *store* of joules, not
/// a boundary condition that holds a temperature forever.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FiniteSource {
    remaining_j: f64,
    max_power_w: f64,
}

impl FiniteSource {
    /// A store of `total_energy_j` joules releasable at up to `max_power_w` watts.
    pub fn new(total_energy_j: f64, max_power_w: f64) -> Result<Self, ThermoError> {
        if !total_energy_j.is_finite() || !max_power_w.is_finite() {
            return Err(ThermoError::NonFinite);
        }
        if total_energy_j < 0.0 || max_power_w <= 0.0 {
            return Err(ThermoError::NonPositive);
        }
        Ok(Self {
            remaining_j: total_energy_j,
            max_power_w,
        })
    }

    /// Energy still stored, J.
    pub fn remaining_j(&self) -> f64 {
        self.remaining_j
    }

    /// Maximum release rate, W.
    pub fn max_power_w(&self) -> f64 {
        self.max_power_w
    }

    /// True once the store is empty. An empty source releases exactly nothing.
    pub fn exhausted(&self) -> bool {
        self.remaining_j <= 0.0
    }

    /// Release energy for `dt_s` seconds against a demand of `demand_w` watts.
    /// Returns `min(remaining, max_power·dt, demand·dt)`, floored at zero.
    pub fn release_j(&mut self, dt_s: f64, demand_w: f64) -> f64 {
        if !dt_s.is_finite() || !demand_w.is_finite() {
            return 0.0;
        }
        let want = demand_w.max(0.0) * dt_s.max(0.0);
        let cap = self.max_power_w * dt_s.max(0.0);
        let released = want.min(cap).min(self.remaining_j).max(0.0);
        self.remaining_j -= released;
        released
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn water_props() -> MaterialProps {
        // The laboratory values the Hua rows carry with provenance: ice and
        // water fusion 3.34e5 J/kg (σ 1e3), vaporisation 2.257e6 J/kg at 373 K.
        MaterialProps {
            density_kg_m3: 1000.0,
            conductivity_w_m_k: 0.60,
            emissivity: 0.96,
            cp_solid_j_kg_k: 2100.0,
            cp_liquid_j_kg_k: 4186.0,
            cp_gas_j_kg_k: 2080.0,
            melt_k: Some(273.15),
            latent_fusion_j_kg: 3.34e5,
            boil_k: Some(373.15),
            latent_vaporisation_j_kg: 2.257e6,
        }
    }

    #[test]
    fn water_validates_and_a_steam_only_props_reads_without_a_melt_plateau() {
        assert!(water_props().validate().is_ok());
        let mut p = water_props();
        p.melt_k = None;
        p.latent_fusion_j_kg = 0.0;
        assert!(p.validate().is_ok());
    }

    #[test]
    fn invalid_descriptions_are_refused() {
        let mut p = water_props();
        p.latent_fusion_j_kg = 0.0;
        assert_eq!(p.validate(), Err(ThermoError::LatentWithoutThreshold));
        let mut p = water_props();
        p.boil_k = Some(270.0);
        assert_eq!(p.validate(), Err(ThermoError::EmptyLiquidRange));
        let mut p = water_props();
        p.emissivity = 1.5;
        assert_eq!(p.validate(), Err(ThermoError::EmissivityOutOfRange));
        let mut p = water_props();
        p.density_kg_m3 = f64::NAN;
        assert_eq!(p.validate(), Err(ThermoError::NonFinite));
    }

    #[test]
    fn melting_an_ice_kilogram_absorbs_exactly_the_fusion_enthalpy() {
        let mut cell = PhaseCell::new(water_props(), 1.0, 273.15).unwrap();
        let before = cell.enthalpy_j();
        cell.add_heat_j(3.34e5);
        assert_eq!(cell.temperature_k(), 273.15);
        assert!((cell.melt_fraction() - 1.0).abs() < 1e-12);
        assert!((cell.enthalpy_j() - before - 3.34e5).abs() < 1e-6);
        // One more joule starts the liquid on its way up.
        cell.add_heat_j(4186.0);
        assert!((cell.temperature_k() - 274.15).abs() < 1e-9);
    }

    #[test]
    fn exchange_between_moves_exactly_what_it_books() {
        let props = water_props();
        let mut hot = PhaseCell::new(props, 1.0, 373.15).unwrap();
        let mut cold = PhaseCell::new(props, 1.0, 273.15).unwrap();
        let before = hot.enthalpy_j() + cold.enthalpy_j();
        let dq = exchange_between(&mut hot, &mut cold, 0.5, 1.0);
        assert!(dq > 0.0);
        assert!((hot.enthalpy_j() + cold.enthalpy_j() - before).abs() < 1e-9);
        // The exchange never overshoots past equalisation, however stiff the face.
        let mut a = PhaseCell::new(props, 1.0, 373.15).unwrap();
        let mut b = PhaseCell::new(props, 1.0, 273.15).unwrap();
        let ca = a.sensible_heat_capacity_j_k();
        let cb = b.sensible_heat_capacity_j_k();
        let limit = 100.0 / (1.0 / ca + 1.0 / cb);
        assert!(exchange_between(&mut a, &mut b, 1e30, 100.0) <= limit + 1e-9);
    }

    #[test]
    fn a_finite_source_releases_only_what_it_holds() {
        let mut s = FiniteSource::new(1e6, 100.0).unwrap();
        assert_eq!(s.release_j(10.0, 1e12), 1000.0); // capped by power, not demand
        let mut s = FiniteSource::new(500.0, 1e12).unwrap();
        assert_eq!(s.release_j(1.0, 1e12), 500.0);
        assert!(s.exhausted());
        assert_eq!(s.release_j(1.0, 1e12), 0.0);
        assert!(FiniteSource::new(-1.0, 1.0).is_err());
    }
}
