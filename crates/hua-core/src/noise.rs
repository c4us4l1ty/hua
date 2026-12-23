// Deterministic noise and hashing. No host libm dependency, no wall clock, no randomness
// beyond the seed. The same (seed, x, y, z) always gives the same bits.

#[inline]
pub fn mix64(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51afd7ed558ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ceb9fe1a85ec53);
    h ^= h >> 33;
    h
}

/// A counter-based hash of a seed and three integers, in `u64`.
#[inline]
pub fn hash3(seed: u64, x: i32, y: i32, z: i32) -> u64 {
    let mut h = seed;
    h = h.wrapping_add((x as u64).wrapping_mul(0x9E3779B97F4A7C15));
    h = mix64(h);
    h = h.wrapping_add((y as u64).wrapping_mul(0xBF58476D1CE4E5B9));
    h = mix64(h);
    h = h.wrapping_add((z as u64).wrapping_mul(0x94D049BB133111EB));
    mix64(h)
}

/// `hash3` mapped to `[0, 1)`.
#[inline]
pub fn hash01(seed: u64, x: i32, y: i32, z: i32) -> f32 {
    (hash3(seed, x, y, z) >> 40) as f32 / 16_777_216.0
}

/// A splitmix64 stream — a small, fast, deterministic RNG.
pub struct Rng {
    state: u64,
}

impl Rng {
    #[inline]
    pub fn new(seed: u64) -> Self {
        Rng { state: seed }
    }
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        mix64(self.state)
    }
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
    /// Uniform in `[0, 1)`.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / 16_777_216.0
    }
    /// Uniform int in `[0, n)`.
    #[inline]
    pub fn below(&mut self, n: u32) -> u32 {
        (self.next_u64() % (n as u64)) as u32
    }
}

#[inline]
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// 2-D value noise in `[0, 1]`.
pub fn vnoise2(seed: u64, x: f32, z: f32) -> f32 {
    let x0 = x.floor();
    let z0 = z.floor();
    let fx = smooth(x - x0);
    let fz = smooth(z - z0);
    let x0 = x0 as i32;
    let z0 = z0 as i32;
    let a = hash01(seed, x0, 0, z0);
    let b = hash01(seed, x0 + 1, 0, z0);
    let c = hash01(seed, x0, 0, z0 + 1);
    let d = hash01(seed, x0 + 1, 0, z0 + 1);
    lerp(lerp(a, b, fx), lerp(c, d, fx), fz)
}

/// 3-D value noise in `[0, 1]`.
pub fn vnoise3(seed: u64, x: f32, y: f32, z: f32) -> f32 {
    let x0 = x.floor();
    let y0 = y.floor();
    let z0 = z.floor();
    let fx = smooth(x - x0);
    let fy = smooth(y - y0);
    let fz = smooth(z - z0);
    let x0 = x0 as i32;
    let y0 = y0 as i32;
    let z0 = z0 as i32;
    let c000 = hash01(seed, x0, y0, z0);
    let c100 = hash01(seed, x0 + 1, y0, z0);
    let c010 = hash01(seed, x0, y0 + 1, z0);
    let c110 = hash01(seed, x0 + 1, y0 + 1, z0);
    let c001 = hash01(seed, x0, y0, z0 + 1);
    let c101 = hash01(seed, x0 + 1, y0, z0 + 1);
    let c011 = hash01(seed, x0, y0 + 1, z0 + 1);
    let c111 = hash01(seed, x0 + 1, y0 + 1, z0 + 1);
    let x00 = lerp(c000, c100, fx);
    let x10 = lerp(c010, c110, fx);
    let x01 = lerp(c001, c101, fx);
    let x11 = lerp(c011, c111, fx);
    let y0v = lerp(x00, x10, fy);
    let y1v = lerp(x01, x11, fy);
    lerp(y0v, y1v, fz)
}

/// Fractal Brownian motion over 2-D value noise, roughly `[0, 1]`.
pub fn fbm2(seed: u64, x: f32, z: f32, octaves: u32, lacunarity: f32, gain: f32) -> f32 {
    let mut amp = 1.0;
    let mut freq = 1.0;
    let mut sum = 0.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp * vnoise2(seed.wrapping_add(i as u64 * 0x100000001b3), x * freq, z * freq);
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    sum / norm
}

/// Fractal Brownian motion over 3-D value noise, roughly `[0, 1]`.
pub fn fbm3(seed: u64, x: f32, y: f32, z: f32, octaves: u32, lacunarity: f32, gain: f32) -> f32 {
    let mut amp = 1.0;
    let mut freq = 1.0;
    let mut sum = 0.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp * vnoise3(seed.wrapping_add(i as u64 * 0x100000001b3), x * freq, y * freq, z * freq);
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    sum / norm
}

/// Ridged noise in roughly `[0, 1]`: the folds of each octave make sharp crests.
pub fn ridged(seed: u64, x: f32, z: f32, octaves: u32) -> f32 {
    let (mut amp, mut freq, mut sum, mut norm, mut carry) = (1.0f32, 1.0f32, 0.0f32, 0.0f32, 1.0f32);
    for i in 0..octaves {
        let v = 1.0 - (vnoise2(seed.wrapping_add(i as u64 * 0x100000001b3), x * freq, z * freq) * 2.0 - 1.0).abs();
        let v = v * v * carry;
        sum += amp * v;
        norm += amp;
        carry = (v * 1.6).min(1.0);
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / norm
}
