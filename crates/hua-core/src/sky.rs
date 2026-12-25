// The light of the hour: real scene solar geometry by day, with an explicitly
// artistic moon and atmospheric palette by night.
//
// The scene is a declared location/date calibration (27.7 N, day 80), not a
// claim about the player's actual location or an ephemeris. `tod` 0 is midnight,
// 0.25 sunrise, 0.5 noon and 0.75 sunset. The solar direction, irradiance and
// effective-temperature colour come from `physics.rs`; exposure and the night
// palette remain display choices.

use crate::physics;

pub const SCENE_LATITUDE_DEG: f64 = 27.7;
pub const SCENE_DAY_OF_YEAR: f64 = 80.0;

type Rgb = [f64; 3];

/// Sunlight, sky and ground ambient, the three bands of the sky, air and mist.
pub struct Sky {
    pub sun_color: Rgb,
    pub amb_sky: Rgb,
    pub amb_ground: Rgb,
    pub zenith: Rgb,
    pub middle: Rgb,
    pub horizon: Rgb,
    pub air: Rgb,
    pub mist: Rgb,
}

const DAY: Sky = Sky {
    sun_color: [1.5, 1.2, 0.88],
    amb_sky: [0.43, 0.50, 0.65],
    amb_ground: [0.21, 0.19, 0.15],
    zenith: [0.47, 0.59, 0.72],
    middle: [0.61, 0.70, 0.79],
    horizon: [0.75, 0.79, 0.83],
    air: [0.25, 0.39, 0.64],
    mist: [0.38, 0.46, 0.63],
};
const DUSK: Sky = Sky {
    sun_color: [1.55, 0.78, 0.40],
    amb_sky: [0.34, 0.36, 0.60],
    amb_ground: [0.16, 0.12, 0.11],
    zenith: [0.30, 0.37, 0.58],
    middle: [0.58, 0.56, 0.70],
    horizon: [0.93, 0.68, 0.53],
    air: [0.27, 0.28, 0.47],
    mist: [0.47, 0.38, 0.50],
};
const NIGHT: Sky = Sky {
    sun_color: [0.26, 0.34, 0.52],
    amb_sky: [0.13, 0.19, 0.34],
    amb_ground: [0.05, 0.06, 0.10],
    zenith: [0.018, 0.032, 0.085],
    middle: [0.045, 0.075, 0.165],
    horizon: [0.10, 0.15, 0.27],
    air: [0.045, 0.078, 0.165],
    mist: [0.075, 0.105, 0.20],
};

pub struct Hour {
    /// 0 by day, 1 by night.
    pub night: f64,
    /// Actual direction towards the sun, including below the horizon.
    pub sun_dir: [f64; 3],
    /// Direction used for direct lighting: sun by day, opposite-sun moon by night.
    pub light_dir: [f64; 3],
    pub sun_elevation_deg: f64,
    pub sun_azimuth_deg: f64,
    pub sky: Sky,
}

fn direction(azimuth_deg: f64, elevation_deg: f64) -> [f64; 3] {
    // World x is east, world z is south (north is -z), and y is up.
    let az = azimuth_deg.to_radians();
    let el = elevation_deg.to_radians();
    [az.sin() * el.cos(), el.sin(), -az.cos() * el.cos()]
}

/// `tod` 0 is midnight, 0.25 sunrise, 0.5 noon.
pub fn hour(tod: f64) -> Hour {
    let hour_angle = ((tod - 0.5) * 360.0 + 180.0).rem_euclid(360.0) - 180.0;
    let declination = physics::solar_declination_deg(SCENE_DAY_OF_YEAR);
    let elevation = physics::solar_elevation_deg(SCENE_LATITUDE_DEG, declination, hour_angle);
    let azimuth = physics::solar_azimuth_deg(SCENE_LATITUDE_DEG, declination, hour_angle);
    let sun_dir = direction(azimuth, elevation);
    let light_dir = if elevation >= 0.0 {
        sun_dir
    } else {
        [-sun_dir[0], -sun_dir[1], -sun_dir[2]]
    };

    let day = (elevation / 10.0 + 0.18).clamp(0.0, 1.0);
    let dusk = (1.0 - elevation.abs() / 12.0).clamp(0.0, 1.0);
    let t = (elevation.abs() / 8.0).clamp(0.0, 1.0);
    let fade = t * t * (3.0 - 2.0 * t);

    // SORCE/TIM is a solar-minimum reference at 1 AU. The clear-sky optical
    // depth and the division by 1000 W/m^2 are declared display approximations,
    // not a weather forecast or a radiometric camera model.
    let direct_normal = physics::direct_normal_irradiance_w_m2(elevation);
    let exposure = (0.10 + 1.10 * direct_normal / 1000.0) * fade;
    let physical = physics::sun_colour_at_elevation_srgb(elevation).map(|v| v * exposure);

    let mix = |a: Rgb, b: Rgb, t: f64| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    let blend = |f: fn(&Sky) -> Rgb| mix(mix(f(&NIGHT), f(&DAY), day), f(&DUSK), dusk * 0.85);
    let sky = Sky {
        // The moon retains the authored night colour; daytime direct light is
        // derived from the solar effective-temperature approximation.
        sun_color: mix(NIGHT.sun_color, physical, day),
        amb_sky: blend(|s| s.amb_sky),
        amb_ground: blend(|s| s.amb_ground),
        zenith: blend(|s| s.zenith),
        middle: blend(|s| s.middle),
        horizon: blend(|s| s.horizon),
        air: blend(|s| s.air),
        mist: blend(|s| s.mist),
    };
    Hour {
        night: 1.0 - day,
        sun_dir,
        light_dir,
        sun_elevation_deg: elevation,
        sun_azimuth_deg: azimuth,
        sky,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_noon_is_south_and_above_the_horizon() {
        let noon = hour(0.5);
        assert!(noon.sun_elevation_deg > 60.0);
        assert!((noon.sun_azimuth_deg - 180.0).abs() < 1.0e-9);
        assert!(noon.sun_dir[1] > 0.8);
        assert!(noon.sun_dir[2] > 0.4);
        assert!(noon.sun_dir[0].abs() < 1.0e-9);
        assert_eq!(noon.light_dir, noon.sun_dir);
    }

    #[test]
    fn morning_and_evening_use_opposite_east_west_directions() {
        let morning = hour(0.25);
        let evening = hour(0.75);
        assert!(morning.sun_dir[0] > 0.99);
        assert!(evening.sun_dir[0] < -0.99);
        assert!(morning.sun_dir[1].abs() < 0.01);
        assert!(evening.sun_dir[1].abs() < 0.01);
    }
}
