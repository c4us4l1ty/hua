//! Physically grounded readings and small, testable models for Hua.
//!
//! This module is deliberately separate from the stored world state. The current
//! cellular simulation keeps its integer-kelvin heat path; these functions are the
//! first provenance-aware physics layer, not a claim that that path is continuous
//! or exact. A caller must not silently promote an `Assumed` or `Unknown` quantity
//! into a measured reading.
//!
//! The conservation account that used to live here moved to `ledger.rs`: it is
//! bookkeeping the STATE path writes, not a reference model the STATE path must
//! not reach. See `ci/kernel-policy.sh` (STATE now lists `ledger.rs`).
//!
//! The distinction is the important part: an exact SI definition, a published
//! measurement, a derivation, a declared game calibration, and an unknown value
//! are different kinds of claim. Source metadata travels with measured values.

/// A dataset and its revision. A bare number is not a sufficient citation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub dataset: &'static str,
    pub revision: &'static str,
}

impl Source {
    fn valid(self) -> bool {
        !self.dataset.is_empty() && !self.revision.is_empty()
    }
}

/// Where a physical quantity came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prov {
    /// An exact SI definition or an explicitly declared convention.
    Defined,
    /// A published measurement with a declared uncertainty. D54 uses half a
    /// published range when no replicate SD is available; a reported or
    /// computed sample SD is used for replicate or across-type summaries. The
    /// register distinguishes that variability from instrument uncertainty.
    Measured { sigma: f64 },
    /// A value computed by a named law or model.
    Derived { method: &'static str },
    /// A declared calibration or approximation, not a measurement.
    Assumed { basis: &'static str },
    /// No known value; arithmetic on it produces NaN rather than a fake zero.
    Unknown,
}

impl Prov {
    pub fn measured(sigma: f64) -> Option<Prov> {
        if sigma.is_finite() && sigma > 0.0 {
            Some(Prov::Measured { sigma })
        } else {
            None
        }
    }

    /// Whether this is a claim about reality rather than a choice or a gap.
    /// A derivation still needs its input provenance to be meaningful.
    pub fn is_knowledge(self) -> bool {
        matches!(self, Prov::Measured { .. } | Prov::Defined | Prov::Derived { .. })
    }

    pub fn tag(self) -> &'static str {
        match self {
            Prov::Measured { .. } => "measured",
            Prov::Defined => "defined",
            Prov::Derived { .. } => "derived",
            Prov::Assumed { .. } => "assumed",
            Prov::Unknown => "unknown",
        }
    }
}

/// A value, its unit, its provenance, and its uncertainty.
///
/// `sigma` is in the same unit as `value`. Defined and exactly derived model
/// values use zero; measured and assumed values must have a positive sigma;
/// unknown values use NaN and infinite sigma. For D54 range-based claims the
/// declared sigma is half the published range, not a fitted one-sigma estimate;
/// replicate or across-type summaries instead use a reported or computed sample
/// SD, explicitly labelled as variability rather than instrument uncertainty.
/// Fields are private so constructors enforce those rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantity {
    value: f64,
    unit: &'static str,
    prov: Prov,
    sigma: f64,
    source: Option<Source>,
}

impl Quantity {
    pub fn measured(
        value: f64,
        unit: &'static str,
        sigma: f64,
        source: Source,
    ) -> Option<Quantity> {
        if !value.is_finite() || unit.is_empty() || !source.valid() {
            return None;
        }
        Some(Quantity {
            value,
            unit,
            prov: Prov::measured(sigma)?,
            sigma,
            source: Some(source),
        })
    }

    pub fn defined(value: f64, unit: &'static str) -> Option<Quantity> {
        Self::defined_with_source(value, unit, None)
    }

    pub fn defined_with_source(
        value: f64,
        unit: &'static str,
        source: Option<Source>,
    ) -> Option<Quantity> {
        if !value.is_finite() || unit.is_empty() || source.is_some_and(|s| !s.valid()) {
            return None;
        }
        Some(Quantity {
            value,
            unit,
            prov: Prov::Defined,
            sigma: 0.0,
            source,
        })
    }

    pub fn derived(
        value: f64,
        unit: &'static str,
        sigma: f64,
        method: &'static str,
    ) -> Option<Quantity> {
        if !value.is_finite()
            || unit.is_empty()
            || method.is_empty()
            || !sigma.is_finite()
            || sigma < 0.0
        {
            return None;
        }
        Some(Quantity {
            value,
            unit,
            prov: Prov::Derived { method },
            sigma,
            source: None,
        })
    }

    pub fn assumed(
        value: f64,
        unit: &'static str,
        sigma: f64,
        basis: &'static str,
    ) -> Option<Quantity> {
        if !value.is_finite()
            || unit.is_empty()
            || basis.is_empty()
            || !sigma.is_finite()
            || sigma <= 0.0
        {
            return None;
        }
        Some(Quantity {
            value,
            unit,
            prov: Prov::Assumed { basis },
            sigma,
            source: None,
        })
    }

    pub const fn unknown(unit: &'static str) -> Quantity {
        assert!(unit.len() > 0);
        Quantity {
            value: f64::NAN,
            unit,
            prov: Prov::Unknown,
            sigma: f64::INFINITY,
            source: None,
        }
    }

    /// Const constructor for a static material table. It enforces the same
    /// measurement contract as `measured`; runtime code should normally use
    /// the `Option`-returning constructor above.
    pub const fn measured_static(
        value: f64,
        unit: &'static str,
        sigma: f64,
        source: Source,
    ) -> Quantity {
        assert!(value > f64::NEG_INFINITY && value < f64::INFINITY);
        assert!(unit.len() > 0 && source.dataset.len() > 0 && source.revision.len() > 0);
        assert!(sigma > 0.0 && sigma < f64::INFINITY);
        Quantity {
            value,
            unit,
            prov: Prov::Measured { sigma },
            sigma,
            source: Some(source),
        }
    }

    /// Const constructor for a declared static assumption.
    pub const fn assumed_static(
        value: f64,
        unit: &'static str,
        sigma: f64,
        basis: &'static str,
    ) -> Quantity {
        assert!(value > f64::NEG_INFINITY && value < f64::INFINITY);
        assert!(unit.len() > 0 && basis.len() > 0);
        assert!(sigma > 0.0 && sigma < f64::INFINITY);
        Quantity {
            value,
            unit,
            prov: Prov::Assumed { basis },
            sigma,
            source: None,
        }
    }

    /// Const constructor for an exactly derived static model value.
    pub const fn derived_static(
        value: f64,
        unit: &'static str,
        sigma: f64,
        method: &'static str,
    ) -> Quantity {
        assert!(value > f64::NEG_INFINITY && value < f64::INFINITY);
        assert!(unit.len() > 0 && method.len() > 0);
        assert!(sigma >= 0.0 && sigma < f64::INFINITY);
        Quantity {
            value,
            unit,
            prov: Prov::Derived { method },
            sigma,
            source: None,
        }
    }

    /// Const constructor for a derived static value with an explicit pinned
    /// input dataset and revision. The method remains available for the exact
    /// computation and state point; the source makes the input auditable.
    pub const fn derived_sourced_static(
        value: f64,
        unit: &'static str,
        sigma: f64,
        method: &'static str,
        source: Source,
    ) -> Quantity {
        assert!(value > f64::NEG_INFINITY && value < f64::INFINITY);
        assert!(unit.len() > 0 && method.len() > 0);
        assert!(source.dataset.len() > 0 && source.revision.len() > 0);
        assert!(sigma >= 0.0 && sigma < f64::INFINITY);
        Quantity {
            value,
            unit,
            prov: Prov::Derived { method },
            sigma,
            source: Some(source),
        }
    }

    pub const fn value(self) -> f64 {
        self.value
    }

    pub const fn unit(self) -> &'static str {
        self.unit
    }

    pub const fn prov(self) -> Prov {
        self.prov
    }

    pub const fn sigma(self) -> f64 {
        self.sigma
    }

    pub const fn source(self) -> Option<Source> {
        self.source
    }

    pub fn is_knowledge(self) -> bool {
        self.prov.is_knowledge()
    }
}

/// A measured constant with dataset and revision metadata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    value: f64,
    sigma: f64,
    dataset: &'static str,
    revision: &'static str,
}

impl Measured {
    pub const fn new(
        value: f64,
        sigma: f64,
        dataset: &'static str,
        revision: &'static str,
    ) -> Measured {
        // NaN fails both comparisons; infinities fail the upper comparison.
        assert!(value > f64::NEG_INFINITY && value < f64::INFINITY);
        assert!(sigma > 0.0 && sigma < f64::INFINITY);
        assert!(!dataset.is_empty() && !revision.is_empty());
        Measured {
            value,
            sigma,
            dataset,
            revision,
        }
    }

    pub const fn value(self) -> f64 {
        self.value
    }

    pub const fn sigma(self) -> f64 {
        self.sigma
    }

    pub const fn source(self) -> Source {
        Source {
            dataset: self.dataset,
            revision: self.revision,
        }
    }

    pub fn relative_sigma(self) -> f64 {
        self.sigma / self.value
    }

    pub fn quantity(self, unit: &'static str) -> Option<Quantity> {
        Quantity::measured(self.value, unit, self.sigma, self.source())
    }
}

// ---------------------------------------------------------------------------
// Exact SI definitions and declared conventional constants.
// ---------------------------------------------------------------------------

/// Caesium-133 hyperfine transition frequency; defines the second. Exact.
pub const DELTA_NU_CS: f64 = 9_192_631_770.0;
/// Speed of light in vacuum, m/s; defines the metre. Exact.
pub const C_LIGHT: f64 = 299_792_458.0;
/// Planck constant, J s. Exact.
pub const H_PLANCK: f64 = 6.626_070_15e-34;
/// Elementary charge, C. Exact.
pub const ELEMENTARY_CHARGE: f64 = 1.602_176_634e-19;
/// Boltzmann constant, J/K. Exact.
pub const K_B: f64 = 1.380_649e-23;
/// Avogadro constant, mol^-1. Exact.
pub const N_A: f64 = 6.022_140_76e23;
/// Luminous efficacy, lm/W. Exact assigned value.
pub const K_CD: f64 = 683.0;
/// h/(2 pi), rounded to f64 precision.
pub const H_BAR: f64 = 1.054_571_817_646_156_5e-34;
/// Celsius-to-kelvin offset. Exact.
pub const ZERO_CELSIUS_K: f64 = 273.15;
/// Standard gravity, m/s^2. A declared conventional value, not a measurement
/// of local gravity at a particular place.
pub const STANDARD_GRAVITY: f64 = 9.806_65;
/// Astronomical unit, m. Exact by the IAU 2012 definition.
pub const AU_M: f64 = 149_597_870_700.0;
/// Stefan-Boltzmann constant, W m^-2 K^-4, rounded from the exact SI
/// constants. It is derived, not one of the seven defining constants.
pub const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;

/// Newtonian constant of gravitation, m^3 kg^-1 s^-2, CODATA 2022.
pub const G: Measured =
    Measured::new(6.674_30e-11, 0.000_15e-11, "codata-2022", "2022");
/// Inverse fine-structure constant, CODATA 2022.
pub const ALPHA_INV: Measured =
    Measured::new(137.035_999_177, 0.000_000_021, "codata-2022", "2022");

/// Total solar irradiance during the 2008 solar minimum at one astronomical
/// unit, W/m^2. Kopp and Lean 2011, SORCE/TIM; the uncertainty is retained
/// rather than rounded away. This is a solar-minimum reference, not a current
/// or annual-mean measurement.
pub const SOLAR_CONSTANT: Measured =
    Measured::new(1360.8, 0.5, "SORCE-TIM", "Kopp-Lean-2011");
pub const S0_W_M2: f64 = SOLAR_CONSTANT.value();
pub const S0_SIGMA: f64 = SOLAR_CONSTANT.sigma();

/// IAU 2015 nominal solar luminosity, W. This is a nominal convention, not a
/// new SI defining constant; use `iau_nominal_luminosity()` for its provenance.
pub const L_SUN_W: f64 = 3.828e26;
/// IAU 2015 nominal solar effective temperature, K.
pub const T_EFF_SUN_K: f64 = 5772.0;
/// IAU 2015 nominal solar radius, m.
pub const R_SUN_M: f64 = 6.957e8;

pub fn iau_nominal_luminosity() -> Quantity {
    Quantity::defined_with_source(
        L_SUN_W,
        "W",
        Some(Source {
            dataset: "IAU-2015-Resolution-B3",
            revision: "Prsa-2016",
        }),
    )
    .expect("nominal solar luminosity is finite")
}

pub fn iau_nominal_temperature() -> Quantity {
    Quantity::defined_with_source(
        T_EFF_SUN_K,
        "K",
        Some(Source {
            dataset: "IAU-2015-nominal-solar-values",
            revision: "Prsa-2016",
        }),
    )
    .expect("nominal solar temperature is finite")
}

pub fn iau_nominal_radius() -> Quantity {
    Quantity::defined_with_source(
        R_SUN_M,
        "m",
        Some(Source {
            dataset: "IAU-2015-nominal-solar-values",
            revision: "Prsa-2016",
        }),
    )
    .expect("nominal solar radius is finite")
}

// ---------------------------------------------------------------------------
// Solar geometry and a declared clear-sky approximation.
// -------------------------------------------------------------------------

/// Solar declination in degrees using Cooper's 1969 day-of-year approximation.
/// This is an empirical approximation, not an ephemeris; it is labelled as such.
pub fn solar_declination_deg(day_of_year: f64) -> f64 {
    if !day_of_year.is_finite() {
        return f64::NAN;
    }
    let angle = 2.0 * std::f64::consts::PI * (284.0 + day_of_year) / 365.0;
    23.45 * angle.sin()
}

/// Solar elevation in degrees from latitude, declination and hour angle.
/// Hour angle is zero at solar noon and negative in the morning.
pub fn solar_elevation_deg(latitude_deg: f64, declination_deg: f64, hour_angle_deg: f64) -> f64 {
    if !latitude_deg.is_finite()
        || !declination_deg.is_finite()
        || !hour_angle_deg.is_finite()
        || !(-90.0..=90.0).contains(&latitude_deg)
        || !(-90.0..=90.0).contains(&declination_deg)
    {
        return f64::NAN;
    }
    let lat = latitude_deg.to_radians();
    let dec = declination_deg.to_radians();
    let hour = hour_angle_deg.to_radians();
    let sin_elevation = lat.sin() * dec.sin() + lat.cos() * dec.cos() * hour.cos();
    sin_elevation.clamp(-1.0, 1.0).asin().to_degrees()
}

/// Solar azimuth in degrees clockwise from north. The local east/north vector
/// avoids the quadrant ambiguity of the inverse-cosine-only formula.
pub fn solar_azimuth_deg(latitude_deg: f64, declination_deg: f64, hour_angle_deg: f64) -> f64 {
    if !latitude_deg.is_finite()
        || !declination_deg.is_finite()
        || !hour_angle_deg.is_finite()
        || !(-90.0..=90.0).contains(&latitude_deg)
        || !(-90.0..=90.0).contains(&declination_deg)
    {
        return f64::NAN;
    }
    let lat = latitude_deg.to_radians();
    let dec = declination_deg.to_radians();
    let hour = hour_angle_deg.to_radians();
    let east = -dec.cos() * hour.sin();
    let north = lat.cos() * dec.sin() - lat.sin() * dec.cos() * hour.cos();
    if east.abs() + north.abs() < 1.0e-12 {
        return f64::NAN; // azimuth is undefined at the zenith/nadir
    }
    let mut azimuth = east.atan2(north).to_degrees();
    if azimuth < 0.0 {
        azimuth += 360.0;
    }
    if azimuth >= 360.0 {
        azimuth -= 360.0;
    }
    azimuth
}

/// Extraterrestrial irradiance on a horizontal surface using the declared
/// SORCE/TIM solar-minimum reference at one astronomical unit, W/m^2. This is
/// not a current irradiance measurement, an annual mean, or a weather forecast.
pub fn extraterrestrial_irradiance_w_m2(elevation_deg: f64) -> f64 {
    if !elevation_deg.is_finite() || !(-90.0..=90.0).contains(&elevation_deg) {
        return f64::NAN;
    }
    S0_W_M2 * elevation_deg.to_radians().sin().max(0.0)
}

/// Clear-sky direct transmittance, dimensionless. The optical depth is an
/// explicit game approximation (0.12, with a 0.03 uncertainty), not a measured
/// atmospheric state. The simple air-mass cap is part of that approximation.
const CLEAR_SKY_TAU: f64 = 0.12;

pub fn atmospheric_transmission(elevation_deg: f64) -> f64 {
    if !elevation_deg.is_finite() || !(-90.0..=90.0).contains(&elevation_deg) {
        return f64::NAN;
    }
    if elevation_deg <= 0.0 {
        return 0.0;
    }
    let air_mass = (1.0 / elevation_deg.to_radians().sin()).min(38.0);
    (-CLEAR_SKY_TAU * air_mass).exp()
}

/// Direct clear-sky irradiance on a surface normal to the sun, W/m^2. Unlike
/// the horizontal reading, this does not multiply by sin(elevation); it is the
/// quantity appropriate to a directional-light display calibration.
pub fn direct_normal_irradiance_w_m2(elevation_deg: f64) -> f64 {
    if !elevation_deg.is_finite() || !(-90.0..=90.0).contains(&elevation_deg) || elevation_deg <= 0.0 {
        return 0.0;
    }
    S0_W_M2 * atmospheric_transmission(elevation_deg)
}

/// Direct clear-sky irradiance on a horizontal surface, W/m^2.
pub fn surface_irradiance_w_m2(elevation_deg: f64) -> f64 {
    extraterrestrial_irradiance_w_m2(elevation_deg) * atmospheric_transmission(elevation_deg)
}

/// A renderer exposure scale, dimensionless. Dividing by 1000 W/m^2 is an
/// explicit display calibration, not a physical conversion.
pub fn sun_intensity_scale(elevation_deg: f64) -> f64 {
    surface_irradiance_w_m2(elevation_deg) / 1000.0
}

pub fn clear_sky_optical_depth() -> Quantity {
    Quantity::assumed(CLEAR_SKY_TAU, "dimensionless", 0.03, "clear-midlatitude-sea-level-game-approximation")
        .expect("optical depth assumption is valid")
}

pub fn heat_time_scale() -> Quantity {
    Quantity::assumed(HEAT_TIME_SCALE, "dimensionless", 5.0e4, "visible-heat-calibration-not-a-measurement")
        .expect("heat time-scale assumption is valid")
}

/// Mean solar angular diameter in degrees, derived from the IAU nominal radius
/// and the exact astronomical unit. This is a geometric reading, not a penumbra
/// model for the current binary shadow map.
pub fn solar_angular_diameter_deg() -> f64 {
    2.0 * (R_SUN_M / AU_M).atan().to_degrees()
}

/// Display-only blackbody colour approximation. The input is clamped to the
/// range supported by the Tanner Helland approximation and the output is
/// sRGB-encoded, not linear RGB and not a measured spectrum. Do not use this as
/// a physical radiance value.
pub fn blackbody_rgb_srgb(temp_k: f64) -> [f64; 3] {
    if !temp_k.is_finite() || temp_k <= 0.0 {
        return [f64::NAN; 3];
    }
    let t = (temp_k / 100.0).clamp(10.0, 400.0);
    let r = if t <= 66.0 {
        255.0
    } else {
        329.698_727_446 * (t - 60.0).powf(-0.133_204_759_2)
    };
    let g = if t <= 66.0 {
        99.470_802_586_1 * t.ln() - 161.119_568_166_1
    } else {
        288.122_169_528_3 * (t - 60.0).powf(-0.075_514_849_2)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7
    };
    [r, g, b].map(|v| (v / 255.0).clamp(0.0, 1.0))
}

/// A display-only sunset colour approximation. The effective-temperature curve
/// is an assumption; only the broad reddening trend is physically motivated.
pub fn sun_colour_at_elevation_srgb(elevation_deg: f64) -> [f64; 3] {
    if !elevation_deg.is_finite() {
        return [f64::NAN; 3];
    }
    let s = elevation_deg.to_radians().sin().clamp(0.0, 1.0);
    let effective_k = T_EFF_SUN_K * (0.35 + 0.65 * s.powf(0.7));
    blackbody_rgb_srgb(effective_k)
}

// ---------------------------------------------------------------------------
// 1976 U.S. Standard Atmosphere, dry air, geopotential layers.
// -------------------------------------------------------------------------

pub const DRY_AIR_GAS_CONSTANT: f64 = 287.052_87;
pub const DRY_AIR_GAMMA: f64 = 1.4;
pub const GEOPOTENTIAL_EARTH_RADIUS_M: f64 = 6_356_766.0;
pub const MAX_GEOPOTENTIAL_ALTITUDE_M: f64 = 84_852.0;

const SEA_LEVEL_TEMPERATURE_K: f64 = 288.15;
const SEA_LEVEL_PRESSURE_PA: f64 = 101_325.0;
const LAYER_BASES_M: [f64; 7] = [0.0, 11_000.0, 20_000.0, 32_000.0, 47_000.0, 51_000.0, 71_000.0];
const LAPSE_RATES_K_M: [f64; 7] = [-0.0065, 0.0, 0.001, 0.0028, 0.0, -0.0028, -0.002];
const ISA_METHOD: &str = "isa-1976-hydrostatic-ideal-gas";

/// Thermodynamic readings at a geometric altitude. The four thermodynamic
/// fields carry derived provenance; the coordinates are the model input and
/// its geopotential conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtmosphericState {
    pub geometric_altitude_m: f64,
    pub geopotential_altitude_m: f64,
    pub temperature: Quantity,
    pub pressure: Quantity,
    pub density: Quantity,
    pub speed_of_sound: Quantity,
}

/// Convert geometric altitude to geopotential altitude. None is returned for
/// negative, non-finite, or out-of-model altitudes.
pub fn geopotential_altitude_m(geometric_altitude_m: f64) -> Option<f64> {
    if !geometric_altitude_m.is_finite() || geometric_altitude_m < 0.0 {
        return None;
    }
    let h = GEOPOTENTIAL_EARTH_RADIUS_M * geometric_altitude_m
        / (GEOPOTENTIAL_EARTH_RADIUS_M + geometric_altitude_m);
    if !h.is_finite() || h > MAX_GEOPOTENTIAL_ALTITUDE_M + 1.0e-9 {
        return None;
    }
    Some(if h > MAX_GEOPOTENTIAL_ALTITUDE_M {
        MAX_GEOPOTENTIAL_ALTITUDE_M
    } else {
        h
    })
}

fn pressure_at_layer_height(
    base_pressure_pa: f64,
    base_temperature_k: f64,
    temperature_k: f64,
    delta_geopotential_m: f64,
    lapse_rate_k_m: f64,
) -> f64 {
    if lapse_rate_k_m == 0.0 {
        base_pressure_pa
            * (-STANDARD_GRAVITY * delta_geopotential_m
                / (DRY_AIR_GAS_CONSTANT * base_temperature_k))
                .exp()
    } else {
        base_pressure_pa
            * (temperature_k / base_temperature_k)
                .powf(-STANDARD_GRAVITY / (DRY_AIR_GAS_CONSTANT * lapse_rate_k_m))
    }
}

/// Sample the standard atmosphere. The model ends at 84.852 km geopotential;
/// it does not extrapolate into the thermosphere or pretend to be weather.
pub fn standard_atmosphere(geometric_altitude_m: f64) -> Option<AtmosphericState> {
    let h = geopotential_altitude_m(geometric_altitude_m)?;
    let mut layer = 0usize;
    while layer + 1 < LAYER_BASES_M.len() && h > LAYER_BASES_M[layer + 1] {
        layer += 1;
    }

    let mut base_temperature = SEA_LEVEL_TEMPERATURE_K;
    let mut base_pressure = SEA_LEVEL_PRESSURE_PA;
    for i in 0..layer {
        let layer_height = LAYER_BASES_M[i + 1] - LAYER_BASES_M[i];
        let lapse = LAPSE_RATES_K_M[i];
        let top_temperature = base_temperature + lapse * layer_height;
        base_pressure = pressure_at_layer_height(
            base_pressure,
            base_temperature,
            top_temperature,
            layer_height,
            lapse,
        );
        base_temperature = top_temperature;
    }

    let delta_h = h - LAYER_BASES_M[layer];
    let lapse = LAPSE_RATES_K_M[layer];
    let temperature = base_temperature + lapse * delta_h;
    let pressure = pressure_at_layer_height(
        base_pressure,
        base_temperature,
        temperature,
        delta_h,
        lapse,
    );
    let density = pressure / (DRY_AIR_GAS_CONSTANT * temperature);
    let sound_speed = (DRY_AIR_GAMMA * DRY_AIR_GAS_CONSTANT * temperature).sqrt();
    if !temperature.is_finite()
        || !pressure.is_finite()
        || !density.is_finite()
        || !sound_speed.is_finite()
        || temperature <= 0.0
        || pressure <= 0.0
        || density <= 0.0
        || sound_speed <= 0.0
    {
        return None;
    }
    Some(AtmosphericState {
        geometric_altitude_m,
        geopotential_altitude_m: h,
        temperature: Quantity::derived(temperature, "K", 0.0, ISA_METHOD)?,
        pressure: Quantity::derived(pressure, "Pa", 0.0, ISA_METHOD)?,
        density: Quantity::derived(density, "kg m^-3", 0.0, ISA_METHOD)?,
        speed_of_sound: Quantity::derived(sound_speed, "m s^-1", 0.0, ISA_METHOD)?,
    })
}

// ---------------------------------------------------------------------------
// Earth's surface environment (HUA-INTEGRATION §4 / helicity surface_env).
//
// Readings, not behaviour: no Hua law consumes these yet — nothing is wired in
// for decoration. The closed forms match the odderon kernel's declared ranges
// and refusal discipline. Latents are the IAPWS reference values at the normal
// transition points; the declared ranges keep the constant-latent integration
// error small, and outside them the readings refuse rather than extrapolate.
// ---------------------------------------------------------------------------

/// Somigliana formula constants (WGS 84), m/s^2 and dimensionless.
const GRAVITY_GAMMA_E_MS2: f64 = 9.780_325_335_9;
const GRAVITY_K: f64 = 0.001_931_852_652_41;
const GRAVITY_E2: f64 = 0.006_694_379_990_14;
/// Free-air gravity gradient, m/s^2 per metre (3.086 mGal/m).
const FREE_AIR_GRADIENT_MS2_PER_M: f64 = 3.086e-6;
/// Altitude above which the free-air gradient itself changes character; the
/// reading refuses rather than extrapolating (the game world is ~2 km).
pub const SURFACE_ALTITUDE_MAX_M: f64 = 10_000.0;

/// Somigliana (1982) normal gravity on the WGS 84 ellipsoid at geodetic
/// `latitude_deg`, plus the free-air correction for `height_m`. Accuracy
/// ≈ 5e-5 m/s^2 against closed-form geodesy; this is the *normal* gravity of
/// the ellipsoid plus height, not a local anomaly measurement. 9.80665 — the
/// conventional [`STANDARD_GRAVITY`] — is this at 45° latitude, sea level.
/// Refuses outside |lat| ≤ 90° and 0..=10 000 m, and on non-finite input.
pub fn surface_gravity_ms2(latitude_deg: f64, height_m: f64) -> Option<f64> {
    if !latitude_deg.is_finite()
        || !height_m.is_finite()
        || latitude_deg.abs() > 90.0
        || !(0.0..=SURFACE_ALTITUDE_MAX_M).contains(&height_m)
    {
        return None;
    }
    let sin_lat = latitude_deg.to_radians().sin();
    let sin2 = sin_lat * sin_lat;
    let g = GRAVITY_GAMMA_E_MS2 * (1.0 + GRAVITY_K * sin2) / (1.0 - GRAVITY_E2 * sin2).sqrt();
    Some(g - FREE_AIR_GRADIENT_MS2_PER_M * height_m)
}

const T_BOIL_REF_K: f64 = 373.15;
const P_REF_PA: f64 = 101_325.0;
/// Specific latent heat of vaporisation at 100 °C, J/kg (IAPWS reference).
/// Deliberately the 100 °C anchor: `boiling_point_k` / `saturation_vapour_pressure_pa`
/// are anchored at the definition of the normal boiling point (373.15 K at
/// 101 325 Pa). The matter table's LATENT_WATER_VAPOR is the D39-derived
/// value at 368.15 K (the valley's altitude-adjusted T_sat, 2.2695248e6 J/kg);
/// the two are one principle evaluated at two declared state points — the
/// Clapeyron integration stays consistent with its own 373.15 K anchor.
const L_VAP_J_KG: f64 = 2_257_000.0;
/// Specific gas constant of water vapour, J/(kg·K): R / M(H₂O).
const R_VAPOUR_J_KG_K: f64 = 461.5;
/// Latent heat of fusion of ice at 0 °C, J/kg (IAPWS reference).
const L_FUSION_J_KG: f64 = 333_500.0;
// The Clapeyron Δv anchor must sit at the fusion point: water at 0 °C and
// ice at 0 °C, one standard atmosphere — NOT the 293.15 K row the D39-derived
// matter table carries (998.207 kg/m³). The matter table and these reference
// anchors are different state points by construction, not drift; both are
// cited and neither is a measurement claim.
const RHO_WATER_KG_M3: f64 = 999.84;
const RHO_ICE_KG_M3: f64 = 916.7;

/// Boiling temperature of water at `pressure_pa`, kelvin, from the integrated
/// Clausius–Clapeyron relation with constant latent heat, anchored at the
/// definition of the normal boiling point (373.15 K at 101 325 Pa — exact).
/// Declared range 10–200 kPa (≈ 45–120 °C), where it tracks the steam tables
/// to ≲ 0.5 K; outside it the latent heat's own temperature dependence is no
/// longer a detail, so the reading refuses.
pub fn boiling_point_k(pressure_pa: f64) -> Option<f64> {
    if !pressure_pa.is_finite() || !(10_000.0..=200_000.0).contains(&pressure_pa) {
        return None;
    }
    let ln_p = (pressure_pa / P_REF_PA).ln();
    let inv_t = 1.0 / T_BOIL_REF_K - (R_VAPOUR_J_KG_K / L_VAP_J_KG) * ln_p;
    if inv_t <= 0.0 {
        return None;
    }
    Some(1.0 / inv_t)
}

/// Saturated vapour pressure at `temperature_k`, kelvin, inverting
/// [`boiling_point_k`]. Declared range 353.15–393.15 K (80–120 °C); outside
/// that the constant-L integration is not a humidity ceiling (use
/// [`humidity_saturation_pressure_pa`] for room temperature).
pub fn saturation_vapour_pressure_pa(temperature_k: f64) -> Option<f64> {
    if !temperature_k.is_finite() || !(353.15..=393.15).contains(&temperature_k) {
        return None;
    }
    let ln_p = -(L_VAP_J_KG / R_VAPOUR_J_KG_K) * (1.0 / temperature_k - 1.0 / T_BOIL_REF_K);
    Some(P_REF_PA * ln_p.exp())
}

/// Melting temperature of pure ice under pressure, kelvin, from the exact
/// Clapeyron slope dT/dp = T·Δv/L (Δv = 1/ρ_water − 1/ρ_ice < 0): ice melts
/// *colder* under pressure. Anchored at 273.15 K at one standard atmosphere.
/// Declared range 0.1–50 MPa, accurate to ~0.01 K there.
pub fn ice_melting_k(pressure_pa: f64) -> Option<f64> {
    if !pressure_pa.is_finite() || !(100_000.0..=50_000_000.0).contains(&pressure_pa) {
        return None;
    }
    let dv = 1.0 / RHO_WATER_KG_M3 - 1.0 / RHO_ICE_KG_M3;
    let slope = ZERO_CELSIUS_K * dv / L_FUSION_J_KG;
    Some(ZERO_CELSIUS_K + slope * (pressure_pa - P_REF_PA))
}

/// Saturated vapour pressure of water at `temperature_k`, kelvin, from the
/// Magnus formula over liquid water (Alduchov & Eskridge 1996):
/// `610.94 · exp(17.625·t / (243.04 + t))` Pa, `t` in °C. The room-temperature
/// humidity ceiling, complementary to [`saturation_vapour_pressure_pa`]:
/// Magnus −20…+50 °C, Clapeyron 80–120 °C, neither claims the other's range.
pub fn humidity_saturation_pressure_pa(temperature_k: f64) -> Option<f64> {
    if !temperature_k.is_finite() || !(253.15..=323.15).contains(&temperature_k) {
        return None;
    }
    let t_c = temperature_k - ZERO_CELSIUS_K;
    Some(610.94 * (17.625 * t_c / (243.04 + t_c)).exp())
}

/// Relative humidity at `temperature_k` for `vapour_pressure_pa` of water
/// vapour, as a fraction. Above 1 is returned as-is: supersaturation is a
/// physical reading, not an error to clamp.
pub fn relative_humidity(vapour_pressure_pa: f64, temperature_k: f64) -> Option<f64> {
    if !vapour_pressure_pa.is_finite() || vapour_pressure_pa < 0.0 {
        return None;
    }
    Some(vapour_pressure_pa / humidity_saturation_pressure_pa(temperature_k)?)
}

/// Dew point, kelvin, for air at `temperature_k` and `relative_humidity` in
/// (0, 1], by inverting the Magnus formula (`α = ln RH + a·t/(b+t)`,
/// `T_d = b·α/(a−α)`). Declared for the Magnus range; at very dry air the
/// formula extrapolates below −20 °C and says so here rather than silently.
pub fn dew_point_k(temperature_k: f64, relative_humidity: f64) -> Option<f64> {
    if !temperature_k.is_finite()
        || !(253.15..=323.15).contains(&temperature_k)
        || !relative_humidity.is_finite()
        || relative_humidity <= 0.0
        || relative_humidity > 1.0
    {
        return None;
    }
    let t_c = temperature_k - ZERO_CELSIUS_K;
    let alpha = relative_humidity.ln() + 17.625 * t_c / (243.04 + t_c);
    Some(243.04 * alpha / (17.625 - alpha) + ZERO_CELSIUS_K)
}

/// The tool-facing combined reading at a place and altitude. This is the
/// "gravity/boiling/dew-point vs altitude" cluster: one call, six readings,
/// all derived from one place, one geometric altitude and one humidity fraction. Declared over 0..=5 000 m — the game's terrain and the Magnus
/// input range (ISA temperature at 5 km is 255.65 K, inside 253.15..=323.15 K);
/// above that the combined reading refuses rather than mixing ranges. Sun
/// geometry, irradiance and colour deliberately stay where D25 put them.
/// Ice-under-pressure ([`ice_melting_k`]) is a standalone primitive: its
/// declared range starts at 0.1 MPa, an order of magnitude above the ISA
/// pressures this cluster reads with altitude, and it answers a compression
/// question, not an atmosphere one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceEnvironment {
    pub gravity_ms2: f64,
    pub pressure_pa: f64,
    pub temperature_k: f64,
    pub boiling_point_k: f64,
    pub humidity_saturation_pressure_pa: f64,
    pub dew_point_k: f64,
}

pub const SURFACE_ENV_ALTITUDE_MAX_M: f64 = 5_000.0;

/// Read [`SurfaceEnvironment`]. Inputs: geodetic `latitude_deg`, geometric
/// `altitude_m` above the ellipsoid, and `relative_humidity` for the dew-point
/// reading. Six values, field for field as the struct lists them. Refuses
/// (None) outside the declared ranges or on non-finite input.
pub fn surface_environment(
    latitude_deg: f64,
    altitude_m: f64,
    relative_humidity: f64,
) -> Option<SurfaceEnvironment> {
    if !altitude_m.is_finite() || !(0.0..=SURFACE_ENV_ALTITUDE_MAX_M).contains(&altitude_m) {
        return None;
    }
    let air = standard_atmosphere(altitude_m)?;
    let gravity = surface_gravity_ms2(latitude_deg, altitude_m)?;
    let pressure = air.pressure.value();
    let temperature = air.temperature.value();
    Some(SurfaceEnvironment {
        gravity_ms2: gravity,
        pressure_pa: pressure,
        temperature_k: temperature,
        boiling_point_k: boiling_point_k(pressure)?,
        humidity_saturation_pressure_pa: humidity_saturation_pressure_pa(temperature)?,
        dew_point_k: dew_point_k(temperature, relative_humidity)?,
    })
}

// ---------------------------------------------------------------------------
// Radiation and conduction.
// -------------------------------------------------------------------------

/// Net radiative flux from a surface to its surroundings, W/m^2:
/// epsilon * sigma * (T^4 - T_surroundings^4). Invalid inputs return NaN.
pub fn radiative_flux_w_m2(t_k: f64, t_surr_k: f64, emissivity: f64) -> f64 {
    if !t_k.is_finite()
        || !t_surr_k.is_finite()
        || !emissivity.is_finite()
        || t_k <= 0.0
        || t_surr_k < 0.0
        || !(0.0..=1.0).contains(&emissivity)
    {
        return f64::NAN;
    }
    let flux = emissivity * STEFAN_BOLTZMANN * (t_k.powi(4) - t_surr_k.powi(4));
    if flux.is_finite() {
        flux
    } else {
        f64::NAN
    }
}

/// Radiative rejection in watts for a finite, non-negative area.
pub fn radiative_rejection_w(
    t_k: f64,
    t_surr_k: f64,
    emissivity: f64,
    area_m2: f64,
) -> f64 {
    if !area_m2.is_finite() || area_m2 < 0.0 {
        return f64::NAN;
    }
    radiative_flux_w_m2(t_k, t_surr_k, emissivity) * area_m2
}

/// Thermal diffusivity alpha = k/(rho*cp), m^2/s. Invalid or non-positive
/// material inputs return NaN rather than a convenient zero.
pub fn thermal_diffusivity(k_w_m_k: f64, density_kg_m3: f64, cp_j_kg_k: f64) -> f64 {
    if !k_w_m_k.is_finite()
        || !density_kg_m3.is_finite()
        || !cp_j_kg_k.is_finite()
        || k_w_m_k < 0.0
        || density_kg_m3 <= 0.0
        || cp_j_kg_k <= 0.0
    {
        return f64::NAN;
    }
    let alpha = k_w_m_k / (density_kg_m3 * cp_j_kg_k);
    if alpha.is_finite() {
        alpha
    } else {
        f64::NAN
    }
}

/// Declared visible-heat calibration, not a physical tick duration. The caller
/// must apply its own stability limit; this function does not hide one.
pub const HEAT_TIME_SCALE: f64 = 1.0e5;

pub fn sim_exchange_fraction(
    k_w_m_k: f64,
    density_kg_m3: f64,
    cp_j_kg_k: f64,
    dt_s: f64,
    dx_m: f64,
) -> f64 {
    if !dt_s.is_finite() || !dx_m.is_finite() || dt_s < 0.0 || dx_m <= 0.0 {
        return f64::NAN;
    }
    let fraction = thermal_diffusivity(k_w_m_k, density_kg_m3, cp_j_kg_k)
        * HEAT_TIME_SCALE
        * dt_s
        / (dx_m * dx_m);
    if fraction.is_finite() {
        fraction
    } else {
        f64::NAN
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

    fn geometric_from_geopotential(h: f64) -> f64 {
        GEOPOTENTIAL_EARTH_RADIUS_M * h / (GEOPOTENTIAL_EARTH_RADIUS_M - h)
    }

    #[test]
    fn si_definitions_are_exact_and_sigma_is_derived() {
        assert_eq!(C_LIGHT.to_bits(), 299_792_458.0f64.to_bits());
        assert_eq!(H_PLANCK.to_bits(), 6.626_070_15e-34f64.to_bits());
        assert_eq!(K_B.to_bits(), 1.380_649e-23f64.to_bits());
        assert_eq!(ZERO_CELSIUS_K, 273.15);
        let sigma = 2.0 * std::f64::consts::PI.powi(5) * K_B.powi(4)
            / (15.0 * C_LIGHT.powi(2) * H_PLANCK.powi(3));
        near(STEFAN_BOLTZMANN, sigma, sigma * 1.0e-9);
        near(H_BAR, H_PLANCK / (2.0 * std::f64::consts::PI), H_BAR * 1.0e-14);
    }

    #[test]
    fn measured_values_require_source_and_nonzero_sigma() {
        assert!(Prov::measured(0.0).is_none());
        assert!(Quantity::measured(1.0, "K", 0.0, SOLAR_CONSTANT.source()).is_none());
        let q = SOLAR_CONSTANT.quantity("W m^-2").expect("solar constant");
        assert_eq!(q.unit(), "W m^-2");
        assert_eq!(q.source(), Some(SOLAR_CONSTANT.source()));
        assert!(q.is_knowledge());
        assert!(Quantity::unknown("K").value().is_nan());
        assert!(!Quantity::unknown("K").is_knowledge());
    }

    #[test]
    fn isa_sea_level_matches_published_reference() {
        let air = standard_atmosphere(0.0).expect("sea level");
        near(air.temperature.value(), 288.15, 1.0e-10);
        near(air.pressure.value(), 101_325.0, 1.0e-8);
        near(air.density.value(), 1.225_000_018, 2.0e-8);
        near(air.speed_of_sound.value(), 340.294, 0.002);
        assert_eq!(air.temperature.prov().tag(), "derived");
    }

    #[test]
    fn isa_layer_boundaries_match_published_reference() {
        let at_11_km = standard_atmosphere(geometric_from_geopotential(11_000.0))
            .expect("tropopause");
        near(at_11_km.temperature.value(), 216.65, 1.0e-9);
        near(at_11_km.pressure.value(), 22_632.06, 0.02);
        near(at_11_km.density.value(), 0.363_917_6, 2.0e-6);

        let at_20_km = standard_atmosphere(geometric_from_geopotential(20_000.0))
            .expect("stratosphere boundary");
        near(at_20_km.temperature.value(), 216.65, 1.0e-8);
        near(at_20_km.pressure.value(), 5_474.89, 0.03);
    }

    #[test]
    fn isa_top_is_included_and_outside_is_refused() {
        let geometric_top = geometric_from_geopotential(MAX_GEOPOTENTIAL_ALTITUDE_M);
        let top = standard_atmosphere(geometric_top).expect("top layer");
        near(top.geopotential_altitude_m, MAX_GEOPOTENTIAL_ALTITUDE_M, 1.0e-8);
        assert!(standard_atmosphere(geometric_top + 1.0).is_none());
        assert!(standard_atmosphere(-1.0).is_none());
        assert!(standard_atmosphere(f64::NAN).is_none());
        assert!(standard_atmosphere(200_000.0).is_none());
    }

    #[test]
    fn solar_geometry_has_the_right_noon_and_horizon_readings() {
        let elevation = solar_elevation_deg(27.7, 0.0, 0.0);
        near(elevation, 62.3, 0.5);
        near(solar_azimuth_deg(27.7, 0.0, 0.0), 180.0, 1.0e-9);
        assert!(solar_azimuth_deg(27.7, 0.0, -45.0) < 180.0);
        assert!(solar_azimuth_deg(27.7, 0.0, 45.0) > 180.0);
        assert!(surface_irradiance_w_m2(elevation) > 800.0);
        assert!(surface_irradiance_w_m2(elevation) < 1200.0);
        assert_eq!(surface_irradiance_w_m2(-5.0), 0.0);
        assert!(solar_angular_diameter_deg() > 0.53);
        assert!(solar_angular_diameter_deg() < 0.54);
    }

    #[test]
    fn low_sun_is_dim_and_display_colour_is_explicitly_srgb() {
        let noon = sun_colour_at_elevation_srgb(62.0);
        let low = sun_colour_at_elevation_srgb(3.0);
        assert!(low[0] > low[2] + 0.2);
        assert!(surface_irradiance_w_m2(3.0) < surface_irradiance_w_m2(62.0) * 0.3);
        assert!(noon[0] > 0.9);
        assert!(blackbody_rgb_srgb(f64::NAN)[0].is_nan());
    }

    #[test]
    fn radiation_obeys_stefan_boltzmann_and_rejects_bad_inputs() {
        let q1 = radiative_flux_w_m2(300.0, 0.0, 1.0);
        let q2 = radiative_flux_w_m2(600.0, 0.0, 1.0);
        near(q2 / q1, 16.0, 1.0e-12);
        near(radiative_rejection_w(300.0, 0.0, 1.0, 2.0), q1 * 2.0, 1.0e-12);
        assert!(radiative_flux_w_m2(-1.0, 0.0, 1.0).is_nan());
        assert!(radiative_flux_w_m2(300.0, 0.0, 1.1).is_nan());
        assert!(radiative_rejection_w(300.0, 0.0, 1.0, -1.0).is_nan());
    }

    #[test]
    fn surface_gravity_matches_somigliana_and_the_convention() {
        let g45 = surface_gravity_ms2(45.0, 0.0).expect("45 deg sea level");
        near(g45, 9.806_65, 1.0e-3);
        near(surface_gravity_ms2(0.0, 0.0).expect("equator"), 9.780_325_335_9, 1.0e-9);
        near(surface_gravity_ms2(90.0, 0.0).expect("pole"), 9.832_184_937_8, 1.0e-9);
        // Free-air gradient: 3.086e-6 m/s^2 per metre.
        let at_1km = surface_gravity_ms2(45.0, 1_000.0).expect("45 deg 1 km");
        near(g45 - at_1km, 3.086e-3, 1.0e-9);
        assert!(surface_gravity_ms2(91.0, 0.0).is_none());
        assert!(surface_gravity_ms2(0.0, -1.0).is_none());
        assert!(surface_gravity_ms2(0.0, 10_001.0).is_none());
        assert!(surface_gravity_ms2(f64::NAN, 0.0).is_none());
    }

    #[test]
    fn boiling_and_saturation_anchor_at_the_definition() {
        let at_std = boiling_point_k(P_REF_PA).expect("1 atm");
        near(at_std, T_BOIL_REF_K, 1.0e-9);
        let at_70 = boiling_point_k(70_100.0).expect("70.1 kPa");
        near(at_70, 363.15, 0.6); // steam table 89.95 C; Clapeyron lands ~89.8
        let at_50 = boiling_point_k(50_000.0).expect("50 kPa");
        near(at_50, 354.48, 0.6); // steam table 81.33 C
        assert!(boiling_point_k(5_000.0).is_none());
        assert!(boiling_point_k(250_000.0).is_none());
        // Inversion: saturation pressure at 373.15 K is the reference atmosphere.
        near(
            saturation_vapour_pressure_pa(T_BOIL_REF_K).expect("100 C"),
            P_REF_PA,
            1.0e-6,
        );
        near(saturation_vapour_pressure_pa(353.15).expect("80 C"), 47_390.0, 1_200.0);
        assert!(saturation_vapour_pressure_pa(298.15).is_none());
    }

    #[test]
    fn ice_melts_colder_under_pressure() {
        near(ice_melting_k(P_REF_PA).expect("1 atm"), 273.15, 1.0e-9);
        // Clapeyron slope ≈ −7.43e-8 K/Pa, about −0.74 K at 10 MPa.
        near(ice_melting_k(10_000_000.0).expect("10 MPa"), 273.15 - 0.735, 0.05);
        assert!(ice_melting_k(50_000.0).is_none());
        assert!(ice_melting_k(60_000_000.0).is_none());
    }

    #[test]
    fn magnus_saturation_and_dew_point_match_the_tables() {
        near(humidity_saturation_pressure_pa(273.15).expect("0 C"), 611.2, 3.0);
        near(humidity_saturation_pressure_pa(298.15).expect("25 C"), 3_169.9, 16.0);
        near(humidity_saturation_pressure_pa(303.15).expect("30 C"), 4_246.5, 21.0);
        assert!(humidity_saturation_pressure_pa(350.0).is_none());
        assert!(humidity_saturation_pressure_pa(240.0).is_none());
        // Saturated air reads RH 1; supersaturation reads > 1 rather than clamped.
        let p25 = humidity_saturation_pressure_pa(298.15).expect("p_sat 25 C");
        near(relative_humidity(p25, 298.15).expect("rh"), 1.0, 1.0e-12);
        assert!(relative_humidity(p25 * 1.2, 298.15).expect("rh") > 1.0);
        assert!(relative_humidity(-1.0, 298.15).is_none());
        // Standard psychrometric points.
        near(dew_point_k(298.15, 0.5).expect("25 C 50 %"), 287.0, 0.4);
        near(dew_point_k(293.15, 0.65).expect("20 C 65 %"), 286.4, 0.4);
        near(dew_point_k(298.15, 1.0).expect("saturated"), 298.15, 1.0e-9);
        assert!(dew_point_k(298.15, 0.0).is_none());
        assert!(dew_point_k(298.15, 1.5).is_none());
    }

    #[test]
    fn surface_environment_reads_gravity_boiling_and_dew_point_against_altitude() {
        let sea_level = surface_environment(45.0, 0.0, 1.0).expect("sea level");
        near(sea_level.gravity_ms2, 9.806_65, 1.0e-3);
        near(sea_level.pressure_pa, 101_325.0, 1.0e-6);
        near(sea_level.temperature_k, 288.15, 1.0e-9);
        near(sea_level.boiling_point_k, 373.15, 1.0e-9);
        // Saturated air: the dew point is the air temperature.
        near(sea_level.dew_point_k, sea_level.temperature_k, 1.0e-9);
        // Altitude lowers pressure, hence the boiling point; lowers gravity;
        // and, at fixed humidity, the dew point.
        let aloft = surface_environment(45.0, 3_000.0, 0.5).expect("3 km");
        assert!(aloft.pressure_pa < sea_level.pressure_pa);
        assert!(aloft.boiling_point_k < sea_level.boiling_point_k);
        assert!(aloft.gravity_ms2 < sea_level.gravity_ms2);
        assert!(aloft.dew_point_k < sea_level.dew_point_k);
        near(aloft.gravity_ms2, sea_level.gravity_ms2 - FREE_AIR_GRADIENT_MS2_PER_M * 3_000.0, 1.0e-9);
        // Boiling at 3 km against the Clapeyron reading of the ISA pressure there.
        near(
            aloft.boiling_point_k,
            boiling_point_k(aloft.pressure_pa).expect("boiling at 3 km"),
            1.0e-12,
        );
        assert!(surface_environment(45.0, -1.0, 1.0).is_none());
        assert!(surface_environment(45.0, 5_001.0, 1.0).is_none());
        assert!(surface_environment(45.0, 1_000.0, 0.0).is_none());
        assert!(surface_environment(f64::NAN, 1_000.0, 0.5).is_none());
    }

    #[test]
    fn diffusivity_has_physical_ordering_and_validates_inputs() {
        let copper = thermal_diffusivity(401.0, 8960.0, 385.0);
        let stone = thermal_diffusivity(2.5, 2700.0, 790.0);
        let wood = thermal_diffusivity(0.15, 500.0, 1700.0);
        assert!(copper > stone * 10.0);
        assert!(stone > wood);
        assert!(thermal_diffusivity(1.0, 0.0, 1.0).is_nan());
        assert!(sim_exchange_fraction(1.0, 1.0, 1.0, 1.0, 0.0).is_nan());
        assert_eq!(sim_exchange_fraction(1.0, 1.0, 1.0, 0.0, 1.0), 0.0);
    }
}
