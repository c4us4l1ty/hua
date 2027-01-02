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
//! Vaporisation lines are pressure-dependent vs altitude through the
//! committed per-100 m band table (`BOIL_WATER_K`); the fusion line is not
//! (see above).

use crate::physics::STEFAN_BOLTZMANN;

// ---------------------------------------------------------------------------
// Vaporisation line vs altitude (the scene sits ~1.4 km up).
//
// The kernel cannot call physics.rs from STATE (kernel policy R1: no host
// transcendentals, no read-only model imports), so the integrated
// Clausius–Clapeyron reading of water's boiling line — the same law as
// `physics::boiling_point_k` fed `physics::standard_atmosphere` — is
// committed here as a per-100 m band of floor-kelvin values, 0–5 000 m
// absolute altitude. A native test re-derives every entry from the live
// physics functions, so the table cannot drift silently. The declared
// assumption: every vaporisation line in this world rides the water
// Clausius–Clapeyron slope until per-material measurements exist. The fusion
// line (ice↔water, lava→stone) is pressure-independent to ~7e-3 K/MPa and
// stays un-shifted.
// ---------------------------------------------------------------------------

/// Daylight curve: clear-sky horizontal irradiance at the declared scene
/// calibration (27.7 N latitude, day 80 — the constants `sky.rs` and the
/// `physics.rs` readings already use), floor W/m^2, one entry per minute of
/// the 240-second day, open at both dawn and dusk. The kernel cannot call
/// libm (R1), so the committed table is the law; the native suite
/// re-derives every entry from `physics::surface_irradiance_w_m2` and
/// `physics::solar_elevation_deg` (within 1 W/m² — the truncation slack).
pub const SOLAR_SURFACE_W_M2: [i16; 240] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 3, 14, 31, 52, 75, 100, 126, 153, 180, 208,
    235, 263, 291, 319, 346, 374, 401, 428, 455, 481, 507, 532,
    557, 582, 606, 630, 653, 676, 698, 720, 741, 762, 782, 801,
    819, 837, 855, 871, 887, 903, 917, 931, 944, 956, 968, 979,
    989, 998, 1006, 1014, 1021, 1027, 1032, 1037, 1041, 1043, 1046, 1047,
    1047, 1047, 1046, 1043, 1041, 1037, 1032, 1027, 1021, 1014, 1006, 998,
    989, 979, 968, 956, 944, 931, 917, 903, 887, 871, 855, 837,
    819, 801, 782, 762, 741, 720, 698, 676, 653, 630, 606, 582,
    557, 532, 507, 481, 455, 428, 401, 374, 346, 319, 291, 263,
    235, 208, 180, 153, 126, 100, 75, 52, 31, 14, 3, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// Effective sky temperature for the radiative loss, K. Declared: a clear,
/// dry valley atmosphere — the haze is present and noted (valley haze *raises*
/// this); a cloudy-sky model is the weather model this game does not have.
pub const SKY_EFFECTIVE_T_K: f64 = 245.0;

/// Declared surface albedo of the committed scene: the thin, bright, dry
/// grass and sun-baked turf of a high valley in March — not asphalt, which
/// would run at 314 K. Declared (not measured); σ large; basis
/// "dry-valley-grass-march-surface". It lands the clear-sky equilibrium just
/// above the world's 293 K reference (≈295 K, computed from the same
/// committed table) instead of letting it run away to 314 K — that balance is
/// WHY this value is declared, and it is disclosed here. Per-row albedos are
/// future work.
pub const SCENE_SURFACE_ALBEDO: f64 = 0.35;

/// Game calibration for the visible day/night thermal swing. Declared, not
/// measured — the same class of honesty as HEAT_TIME_SCALE, and deliberately
/// NOT unified with it (that factor is conduction's; a sky-exposed face under
/// it would flash to equilibrium within a tick and the day/night distinction
/// would be dead state in the other direction). Magnitude chosen so the
/// sealed-scene swing across one committed day is measurable in single-digit
/// kelvin per game-day; uncertainty bands are absorbed by the basis statement.
/// One factor multiplies both terms (sun in, sky out).
/// Assumed{ basis: "visible-day-night-thermal-swing", sigma: large }.
pub const SOLAR_RADIATIVE_GAME_FACTOR: f64 = 1000.0;

/// Declared relative humidity of the committed scene's air: the valley's
/// pre-dawn haze on day 80 — not a measurement, a calibration chosen so the
/// valley's humid mornings are real (dew forms) while its days burn dry.
/// Basis "valley-haze-march-day-80", σ large. When the weather model lands,
/// this becomes per-cell state; until then one constant serves every cell.
pub const SCENE_REL_HUMIDITY: f64 = 0.90;

/// Dew point at the declared scene humidity, decikelvin, for air temperature
/// 254..=323 K in 1 K steps (the declared Magnus band). The kernel cannot call the Magnus model from
/// STATE (R1), so the curve is committed; a native test re-derives every entry
/// from `physics::dew_point_k` (within 0.05 K). The Magnus input range clamps
/// outside this band; the scene never sees it.
pub const DEW_POINT_DHK: [i16; 70] = [
    2528, 2538, 2548, 2557, 2567, 2577, 2587, 2597, 2607, 2617, 2627, 2637,
    2646, 2656, 2666, 2676, 2686, 2696, 2706, 2716, 2725, 2735, 2745, 2755,
    2765, 2775, 2785, 2795, 2804, 2814, 2824, 2834, 2844, 2854, 2864, 2874,
    2883, 2893, 2903, 2913, 2923, 2933, 2943, 2953, 2962, 2972, 2982, 2992,
    3002, 3012, 3022, 3032, 3041, 3051, 3061, 3071, 3081, 3091, 3101, 3110,
    3120, 3130, 3140, 3150, 3160, 3170, 3179, 3189, 3199, 3209,
];

/// Dew point, kelvin, of air at `t_k` (clamped to the declared Magnus band) at
/// the declared scene humidity. Quantised to 0.1 K; no host transcendentals.
pub fn dew_point_at_scene_humidity_k(t_k: f64) -> f64 {
    if !t_k.is_finite() {
        return 0.0;
    }
    let clamped = t_k.clamp(254.0, 323.0);
    let idx = (clamped - 254.0).floor() as usize;
    DEW_POINT_DHK[idx.min(69)] as f64 / 10.0
}

/// Film law: condensation and evaporation move in **integer atomic steps** of
/// `max(1, floor(0.5·|deficit|))` g/tick — the same atomicity discipline as the
/// heat substep — bounded below by 0 and above by the `data` byte's capacity.
/// No per-tick float rates are declared; the film is counted, not estimated.
/// Film cap, grams per cell (255 g; the `data` byte holds it whole). The cap is
/// a law of the cell format, not an accident of storage.
pub const FILM_CAP_G: f64 = 255.0;

/// The D29 anchor store: the declared joules a freshly kindled flame of the
/// log reference carries. A game calibration, not a measurement — chosen so
/// the declared idle draw reproduces the old 24-tick burn clock exactly
/// (6.0e5 J / (3.0e5 W · 1/12 s) = 24 ticks). Assumed-class, σ ±30 %.
pub const FIRE_FUEL_J: f64 = 6.0e5;

/// Declared enthalpy of combustion, dry matter, lower-heating class, J/kg
/// (DECISIONS D38). **Assumed-class literature ballpark, dated 2027-01-01,
/// σ 20 % — not bench measurements.** The bands, from common engineering
/// references for dry solid fuels: pine firewood and sawn boards 17–19 MJ/kg
/// (taken as 18.0); dry foliage and grass 16–19 MJ/kg (taken as 17.0); dry
/// seed 17–21 MJ/kg (oily grains, taken as 19.0). Rows with no declared
/// enthalpy carry 0.0 and kindle at the anchor store — never a silent zero.
pub const COMBUSTION_J_PER_KG: [f64; crate::blocks::BLOCK_COUNT] = [
    0.0,      //  0 air
    0.0,      //  1 stone
    0.0,      //  2 dirt
    0.0,      //  3 grass
    0.0,      //  4 sand
    0.0,      //  5 water
    1.8e7,    //  6 LOG — pine reference row (D29 anchor scales from this)
    1.7e7,    //  7 LEAVES — dry foliage
    0.0,      //  8 coal ore (not a fuel row)
    0.0,      //  9 iron ore
    0.0,      // 10 gold ore
    1.8e7,    // 11 PLANKS — sawn pine, same stock as the log row
    0.0,      // 12 cobble
    0.0,      // 13 brick
    0.0,      // 14 glass
    0.0,      // 15 ice
    0.0,      // 16 lava
    0.0,      // 17 fire
    0.0,      // 18 steam
    0.0,      // 19 gravel
    0.0,      // 20 bedrock
    1.7e7,    // 21 TALLGRASS — dry grass
    1.9e7,    // 22 SEED — oily grain
    1.7e7,    // 23 PLANT1 — young growth
    1.7e7,    // 24 PLANT2 — dry growth
    0.0,      // 25 ash
    0.0,      // 26 snow
    0.0,      // 27 signal
    0.0,      // 28 lamp
    0.0,      // 29 gate
    0.0,      // 30 latch
    0.0,      // 31 counter
    0.0,      // 32 inverter
    0.0,      // 33 display
    0.0,      // 34 register
    0.0,      // 35 select — a control primitive, not a fuel
];

/// Joules a freshly kindled flame of `fuel_id` carries (DECISIONS D38).
///
/// The store scales the D29 anchor (the log reference) by the ratio of mass
/// per cell (the declared voxel is 1 m — D35 — so a cell carries its row's
/// declared density in kilograms) times the declared enthalpy of combustion
/// — measured-ratio differentiation over a declared master constant, the
/// same honesty class as the solar table. Non-fuel rows and rows without a
/// declared enthalpy (or with an absurd density) fall back to the anchor:
/// a declared fallback, never a silent zero and never a fake measurement.
pub fn combustion_store_j(mats: &[crate::blocks::Mat], fuel_id: u16) -> f64 {
    let m = crate::blocks::mat(mats, fuel_id);
    let h = COMBUSTION_J_PER_KG
        .get(fuel_id as usize)
        .copied()
        .unwrap_or(0.0);
    if m.flammable == 0 || h <= 0.0 {
        return FIRE_FUEL_J;
    }
    let rho = m.physical.density_kg_m3.value();
    if !rho.is_finite() || rho <= 0.0 {
        return FIRE_FUEL_J;
    }
    let log_row = crate::blocks::mat(mats, crate::blocks::LOG);
    let ref_rho = log_row.physical.density_kg_m3.value();
    let ref_h = COMBUSTION_J_PER_KG[crate::blocks::LOG as usize];
    FIRE_FUEL_J * (rho * h) / (ref_rho * ref_h)
}

/// Floor of the Clapeyron boiling line, K, for absolute altitude in 100 m
/// bands from 0 to 5 000 m. Entry 0 is the exact 373 K sea-level convention;
/// entry 14 (the scene's valley floor band) is 368 K.
pub const BOIL_WATER_K: [i16; 51] = [
    373, 372, 372, 372, 371, 371, 371, 370, 370, 370, 369, 369, 369, 368, 368, 368, 367, 367,
    367, 366, 366, 366, 365, 365, 365, 364, 364, 363, 363, 363, 362, 362, 362, 361, 361, 361,
    360, 360, 360, 359, 359, 359, 358, 358, 358, 357, 357, 357, 356, 356, 356,
];


/// Sunlight on one metre of horizontal face at `tod` (0..1), W/m^2.
/// Quantised to one minute; reads the committed table, no libm.
pub fn solar_surface_irradiance_w_m2(tod: f64) -> f64 {
    if !tod.is_finite() {
        return 0.0;
    }
    let minute = (tod.rem_euclid(1.0) * 240.0) as usize;
    SOLAR_SURFACE_W_M2[minute.min(239)] as f64
}

/// Watts crossing the top face of one sky-exposed voxel: sunlight in
/// (weighted by the row's declared emissivity under Kirchhoff), blackbody
/// exchange with the effective sky out. Returns `(in, out)`; negative `out`
/// (ground below the sky's radiance) is a gain and is booked as such.
/// The game factor scales both terms — the same calibration for the same
/// physics.
pub fn surface_exchange_w(emissivity: f64, t_k: f64, tod: f64) -> (f64, f64) {
    if !emissivity.is_finite() || emissivity <= 0.0 || !t_k.is_finite() || t_k <= 0.0 {
        return (0.0, 0.0);
    }
    // Sunlight is absorbed as (1 − albedo); the night sky exchange stays
    // εσT⁴ (Kirchhoff is emission, not albedo — the two are not the same
    // property and the table keeps them separate).
    let sun_in = solar_surface_irradiance_w_m2(tod) * (1.0 - SCENE_SURFACE_ALBEDO) * emissivity * SOLAR_RADIATIVE_GAME_FACTOR;
    let t2 = t_k * t_k;
    let s2 = SKY_EFFECTIVE_T_K * SKY_EFFECTIVE_T_K;
    let sky_out =
        emissivity * STEFAN_BOLTZMANN * (t2 * t2 - s2 * s2) * SOLAR_RADIATIVE_GAME_FACTOR;
    (sun_in, sky_out)
}

const SEA_LEVEL_BOIL_K: i16 = 373;

/// How far below sea level the vaporisation line sits at voxel `y` in this
/// world, in whole kelvin. Non-negative; zero at sea level; committed-table
/// read, no float math beyond one multiply and a truncation (both exact).
pub fn boil_adjust_k(y: i32) -> i16 {
    let alt = crate::world::SCENE_ALTITUDE_M + (y as f64) * crate::world::METRES_PER_VOXEL;
    let band = (alt.clamp(0.0, 5000.0) * 0.01) as usize;
    SEA_LEVEL_BOIL_K - BOIL_WATER_K[band.min(50)]
}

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
        // The laboratory values the Hua rows carry with provenance: the water
        // row now derives from the cited EOS (D39 — density 998.2 kg/m3, cp
        // 4184.1 J/kg/K, k 0.598 W/m/K at 293.15 K/1 atm; fusion 3.34e5 J/kg
        // σ 1e3 Assumed-band; vaporisation 2.2695248e6 J/kg at the valley
        // T_sat, derived via CoolProp 8.2.0).
        MaterialProps {
            density_kg_m3: 998.2071504679437,
            conductivity_w_m_k: 0.598,
            emissivity: 0.96,
            cp_solid_j_kg_k: 2100.0,
            cp_liquid_j_kg_k: 4184.1,
            cp_gas_j_kg_k: 2080.0,
            melt_k: Some(273.15),
            latent_fusion_j_kg: 3.34e5,
            boil_k: Some(373.15),
            latent_vaporisation_j_kg: 2.2695248e6,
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
        cell.add_heat_j(4184.1);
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

    #[test]
    fn the_boil_table_matches_the_live_physics_every_band() {
        // The kernel cannot call physics.rs from STATE (R1), so the
        // Clapeyron/ISA reading is committed as BOIL_WATER_K. This test is
        // the drift guard: every entry re-derives from the live functions.
        for (band, &entry) in BOIL_WATER_K.iter().enumerate() {
            let alt = band as f64 * 100.0;
            let air = crate::physics::standard_atmosphere(alt)
                .unwrap_or_else(|| panic!("ISA refused {alt} m"));
            let kelvin = crate::physics::boiling_point_k(air.pressure.value())
                .expect("boiling reading must be declared at this pressure")
                .floor();
            assert_eq!(
                entry as f64,
                kelvin,
                "band {alt} m: table {entry}, Clapeyron {kelvin}"
            );
        }
        // Sea level is the anchor (the convention this table extends).
        assert_eq!(BOIL_WATER_K[0], 373);
        // The scene's valley bands and everything else above 5 km refuse
        // (the caller clamps).
        assert_eq!(boil_adjust_k(80), 5, "the playable band is 1 400-1 495 m");
        assert_eq!(boil_adjust_k(0), 5, "the valley floor sits at band 14");
        assert_eq!(boil_adjust_k(10_000), 17, "alt clamped to the declared 5 km table top");
    }

    #[test]
    fn the_solar_table_matches_the_live_physics_every_minute() {
        // R1: the kernel cannot call physics.rs at tick time, so the clear-sky
        // surface flux is committed as SOLAR_SURFACE_W_M2. This test is the
        // drift guard: every entry re-derives from the live readings.
        let declination = crate::physics::solar_declination_deg(crate::sky::SCENE_DAY_OF_YEAR);
        for minute in 0..240usize {
            let tod = minute as f64 / 240.0;
            let hour_angle = ((tod - 0.5) * 360.0 + 180.0).rem_euclid(360.0) - 180.0;
            let elevation = crate::physics::solar_elevation_deg(
                crate::sky::SCENE_LATITUDE_DEG,
                declination,
                hour_angle,
            );
            let live = crate::physics::surface_irradiance_w_m2(elevation);
            let tabled = SOLAR_SURFACE_W_M2[minute] as f64;
            assert!(
                (tabled - live).abs() <= 1.0,
                "minute {minute}: table {tabled}, live {live}"
            );
        }
        // Dawn and dusk are dark; noon is the peak of the table.
        assert_eq!(SOLAR_SURFACE_W_M2[0], 0);
        assert_eq!(SOLAR_SURFACE_W_M2[239], 0);
        let noon = (0.5f64 * 240.0) as usize;
        assert!(SOLAR_SURFACE_W_M2[noon] >= 1000);
    }

    #[test]
    fn v15_fuel_enthalpies_remain_declared_assumptions() {
        // These are the existing σ20% game calibrations, not a silent
        // relabelling of the species-specific leaf or wood literature values.
        assert_eq!(FIRE_FUEL_J, 6.0e5);
        assert_eq!(COMBUSTION_J_PER_KG[crate::blocks::LOG as usize], 1.8e7);
        assert_eq!(COMBUSTION_J_PER_KG[crate::blocks::PLANKS as usize], 1.8e7);
        for id in [
            crate::blocks::LEAVES,
            crate::blocks::TALLGRASS,
            crate::blocks::PLANT1,
            crate::blocks::PLANT2,
        ] {
            assert_eq!(COMBUSTION_J_PER_KG[id as usize], 1.7e7, "fuel row {id}");
        }
        assert_eq!(COMBUSTION_J_PER_KG[crate::blocks::SEED as usize], 1.9e7);
    }

    #[test]
    fn the_fuel_store_scales_with_density_and_enthalpy() {
        use crate::blocks::{LEAVES, LOG, PLANT1, PLANT2, PLANKS, SEED, STONE, TALLGRASS};
        let anchor = FIRE_FUEL_J;
        assert_eq!(combustion_store_j(&crate::blocks::BUILTIN_MATS, LOG), anchor);
        assert_eq!(combustion_store_j(&crate::blocks::BUILTIN_MATS, PLANKS), anchor * 550.0 / 500.0);
        assert_eq!(combustion_store_j(&crate::blocks::BUILTIN_MATS, LEAVES), anchor * (400.0 * 17.0) / (500.0 * 18.0));
        assert_eq!(combustion_store_j(&crate::blocks::BUILTIN_MATS, TALLGRASS), anchor * (400.0 * 17.0) / (500.0 * 18.0));
        assert_eq!(combustion_store_j(&crate::blocks::BUILTIN_MATS, SEED), anchor * (400.0 * 19.0) / (500.0 * 18.0));
        assert_eq!(combustion_store_j(&crate::blocks::BUILTIN_MATS, PLANT1), combustion_store_j(&crate::blocks::BUILTIN_MATS, PLANT2));
        // Non-fuel matter: the declared fallback to the anchor, never zero.
        assert_eq!(combustion_store_j(&crate::blocks::BUILTIN_MATS, STONE), anchor);
        // The ordering the game reads: planks > log > seed > leaves.
        assert!(combustion_store_j(&crate::blocks::BUILTIN_MATS, PLANKS) > combustion_store_j(&crate::blocks::BUILTIN_MATS, LOG));
        assert!(combustion_store_j(&crate::blocks::BUILTIN_MATS, LOG) > combustion_store_j(&crate::blocks::BUILTIN_MATS, SEED));
        assert!(combustion_store_j(&crate::blocks::BUILTIN_MATS, SEED) > combustion_store_j(&crate::blocks::BUILTIN_MATS, LEAVES));
    }

    #[test]
    fn the_dew_point_table_matches_magnus_every_kelvin() {
        // R1: the law path cannot call the Magnus model, so the curve is
        // committed as DEW_POINT_DHK at the declared scene humidity. This test
        // is the drift guard: every entry re-derives from the live reading.
        for (i, &entry) in DEW_POINT_DHK.iter().enumerate() {
            let t = 254.0 + i as f64;
            let live = crate::physics::dew_point_k(t, SCENE_REL_HUMIDITY)
                .expect("the committed RH inside the Magnus range must evaluate");
            let tabled = entry as f64 / 10.0;
            assert!(
                (tabled - live).abs() <= 0.05,
                "t {t} K: table {tabled}, live {live}"
            );
        }
        // The declared scene's pre-dawn: 293 K air at 90 % RH — the film forms
        // around 291 K, exactly where the sealed-scene trace lands at dawn.
        assert!((dew_point_at_scene_humidity_k(293.0) - 291.3).abs() < 0.1);
        assert_eq!(dew_point_at_scene_humidity_k(f64::NAN), 0.0);
        assert_eq!(dew_point_at_scene_humidity_k(200.0), DEW_POINT_DHK[0] as f64 / 10.0);
        assert_eq!(dew_point_at_scene_humidity_k(400.0), DEW_POINT_DHK[69] as f64 / 10.0);
    }

    #[test]
    fn the_sky_exchange_is_signed_and_balanced() {
        // Noon sun deposits; night deposits nothing; a warm face always loses
        // more to the sky than a cold one (monotonic in T).
        let noon = 0.5;
        let midnight = 0.0;
        let (sun_n, sky_n) = surface_exchange_w(0.9, 293.0, noon);
        let (sun_m, sky_m) = surface_exchange_w(0.9, 293.0, midnight);
        assert!(sun_n > 0.0 && sky_n > 0.0);
        assert_eq!(sun_m, 0.0);
        assert!(sky_m > 0.0);
        // The declared albedo absorbs (1−A) of the sun — noon gain is below
        // the raw flux, and ABOVE the unrelated εσ loss at the reference.
        let raw = solar_surface_irradiance_w_m2(noon) * 0.9 * SOLAR_RADIATIVE_GAME_FACTOR;
        assert!((sun_n - raw * (1.0 - SCENE_SURFACE_ALBEDO)).abs() < 1.0e-9);
        // Sub-zero sky cannot be outshone below freezing: a very cold face
        // gains from the sky rather than losing to it.
        let (_, sky_cold) = surface_exchange_w(0.9, 200.0, midnight);
        assert!(sky_cold < 0.0, "a 200 K face radiates less than the 245 K sky absorbs");
        // Monotonicity: hotter face always radiates more outward.
        let (_, sky_a) = surface_exchange_w(0.9, 293.0, noon);
        let (_, sky_b) = surface_exchange_w(0.9, 313.0, noon);
        assert!(sky_b > sky_a);
        // Unknown or zero emissivity refuses (the sim skips it; here the
        // function must not invent a number).
        assert_eq!(surface_exchange_w(f64::NAN, 293.0, noon), (0.0, 0.0));
        assert_eq!(surface_exchange_w(0.0, 293.0, noon), (0.0, 0.0));
        // The clock is quantised to the minute and wraps cleanly.
        assert_eq!(solar_surface_irradiance_w_m2(1.0), solar_surface_irradiance_w_m2(0.0));
        assert_eq!(solar_surface_irradiance_w_m2(f64::NAN), 0.0);
    }
}
