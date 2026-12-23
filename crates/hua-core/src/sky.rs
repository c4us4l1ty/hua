// The light of the hour: where the sun (or by night the moon) stands, and the
// colours of sunlight, sky, ground bounce and air.
//
// A sun that never climbs far: long shadows all day, gold when low, and air that
// turns the distance blue. It rises in the west and sets in the east, swinging
// south between, which is what the baked shadows assume (shade.rs).

use crate::shade::SUN_LEAN;
use std::f64::consts::PI;

const SUN_TOP: f64 = 36.0 * PI / 180.0;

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
    /// Towards the light.
    pub sun_dir: [f64; 3],
    pub sky: Sky,
}

/// `tod` 0 is midnight, 0.25 sunrise, 0.5 noon.
pub fn hour(tod: f64) -> Hour {
    let mut a = (tod - 0.25) * PI * 2.0;
    let height = a.sin(); // above the horizon while positive
    if height < 0.0 {
        a -= PI; // the moon takes the same road
    }
    let up = height.abs();
    let elevation = SUN_TOP * up;
    let lean = SUN_LEAN as f64;
    let (hx, hz) = (-a.cos(), lean + (1.0 - lean) * up);
    let flat = elevation.cos() / hx.hypot(hz);
    let sun_dir = [hx * flat, elevation.sin(), hz * flat];

    let day = (height * 2.6 + 0.2).clamp(0.0, 1.0);
    let dusk = (1.0 - height.abs() / 0.34).clamp(0.0, 1.0);
    // The light fades out at the horizon, where sun hands over to moon.
    let t = (up / 0.14).clamp(0.0, 1.0);
    let fade = t * t * (3.0 - 2.0 * t);

    let mix = |a: Rgb, b: Rgb, t: f64| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    let blend = |f: fn(&Sky) -> Rgb| mix(mix(f(&NIGHT), f(&DAY), day), f(&DUSK), dusk * 0.85);
    let sky = Sky {
        sun_color: blend(|s| s.sun_color).map(|v| v * fade),
        amb_sky: blend(|s| s.amb_sky),
        amb_ground: blend(|s| s.amb_ground),
        zenith: blend(|s| s.zenith),
        middle: blend(|s| s.middle),
        horizon: blend(|s| s.horizon),
        air: blend(|s| s.air),
        mist: blend(|s| s.mist),
    };
    Hour { night: 1.0 - day, sun_dir, sky }
}
