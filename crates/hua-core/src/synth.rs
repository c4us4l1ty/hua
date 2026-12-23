// The sounds made as samples: white noise that the matter sounds are filtered
// from, and a plucked string.

use crate::noise::Rng;

pub fn noise(seed: u64, out: &mut [f32]) {
    let mut rng = Rng::new(seed);
    out.iter_mut().for_each(|v| *v = rng.next_f32() * 2.0 - 1.0);
}

/// A guqin-like pluck (Karplus–Strong): a soft burst of noise one period long,
/// fed back through a two-sample average.
pub fn pluck(seed: u64, rate: f32, freq: f32, out: &mut [f32]) {
    let mut rng = Rng::new(seed);
    let n = ((rate / freq).round() as usize).clamp(1, out.len().max(1));
    let mut soft = 0.0;
    for v in out.iter_mut().take(n) {
        soft += (rng.next_f32() * 2.0 - 1.0 - soft) * 0.55; // a finger, not a plectrum
        *v = soft;
    }
    for i in n..out.len() {
        out[i] = 0.4985 * (out[i - n] + out[i - n + 1]);
    }
}
