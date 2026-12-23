// The boot-time textures, painted here so there are no image files to download:
// a tileable grain for the ground (16 texels to a block, sharp up close), a
// sheet of needle boughs, leaves, plants and flame, and a soft cloud field.
//
// Output (little-endian): u32 size, u32 levels, then RGBA mips from `size` down.

use std::f64::consts::PI;

pub const GRAIN: u32 = 0;
pub const SPRITES: u32 = 1;
pub const CLOUD: u32 = 2;

/// mulberry32, the generator these paintings were composed with.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4_294_967_296.0
    }

    /// Uniform in ±r/2.
    fn jit(&mut self, r: f64) -> f64 {
        (self.next() - 0.5) * r
    }
}

pub fn paint(seed: u32, which: u32) -> Vec<u8> {
    let (size, levels) = match which {
        GRAIN => (256, vec![grain(seed)]),
        SPRITES => (SHEET, coverage_mips(sprites(seed), SHEET)),
        CLOUD => (256, vec![cloud(seed)]),
        _ => return Vec::new(),
    };
    let mut out = Vec::with_capacity(8 + levels.iter().map(Vec::len).sum::<usize>());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&(levels.len() as u32).to_le_bytes());
    levels.iter().for_each(|l| out.extend_from_slice(l));
    out
}

// ------------------------------------------------------------ noise fields

/// Tileable value noise on a `pu` × `pv` lattice, sampled at u, v in [0, 1).
struct Lattice {
    pu: i64,
    pv: i64,
    g: Vec<f32>,
}

impl Lattice {
    fn new(rng: &mut Rng, pu: usize, pv: usize) -> Self {
        Lattice { pu: pu as i64, pv: pv as i64, g: (0..pu * pv).map(|_| rng.next() as f32).collect() }
    }

    fn at(&self, u: f64, v: f64) -> f64 {
        let (x, y) = (u * self.pu as f64, v * self.pv as f64);
        let (i, j) = (x.floor() as i64, y.floor() as i64);
        let s = |t: f64| t * t * (3.0 - 2.0 * t);
        let (fx, fy) = (s(x - i as f64), s(y - j as f64));
        let g = |i: i64, j: i64| self.g[(j.rem_euclid(self.pv) * self.pu + i.rem_euclid(self.pu)) as usize] as f64;
        let a = g(i, j) + (g(i + 1, j) - g(i, j)) * fx;
        let b = g(i, j + 1) + (g(i + 1, j + 1) - g(i, j + 1)) * fx;
        a + (b - a) * fy
    }
}

fn byte(v: f64) -> u8 {
    (v * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8
}

/// R soil and turf grain · G rock strata · B bark and boards · A rounded pebbles.
fn grain(seed: u32) -> Vec<u8> {
    const S: usize = 256;
    const N: i64 = 40;
    let rng = &mut Rng(seed);
    let clump = Lattice::new(rng, 64, 64);
    let blot = Lattice::new(rng, 17, 17);
    let band = Lattice::new(rng, 9, 44);
    let crack = Lattice::new(rng, 40, 24);
    let lump = Lattice::new(rng, 21, 21);
    let streak = Lattice::new(rng, 88, 11);
    let knot = Lattice::new(rng, 30, 20);
    // Pebbles: each texel belongs to the nearest of one jittered point per cell.
    let pebbles: Vec<[f64; 3]> = (0..N * N).map(|_| [rng.next(), rng.next(), rng.next()]).collect();
    let stone = |u: f64, v: f64| {
        let (x, y) = (u * N as f64, v * N as f64);
        let (ci, cj) = (x.floor() as i64, y.floor() as i64);
        let (mut first, mut second, mut shade) = (9.0f64, 9.0f64, 0.0);
        for dj in -1..=1 {
            for di in -1..=1 {
                let [px, py, t] = pebbles[((cj + dj).rem_euclid(N) * N + (ci + di).rem_euclid(N)) as usize];
                let (ex, ey) = ((ci + di) as f64 + px - x, (cj + dj) as f64 + py - y);
                let d = (ex * ex + ey * ey).sqrt();
                if d < first {
                    (second, first, shade) = (first, d, t);
                } else if d < second {
                    second = d;
                }
            }
        }
        let gap = ((second - first) * 3.0).min(1.0);
        0.12 + gap * (0.3 + shade * 0.5)
    };
    let mut data = vec![0u8; S * S * 4];
    for (k, px) in data.chunks_exact_mut(4).enumerate() {
        let (u, v) = (((k % S) as f64 + 0.5) / S as f64, ((k / S) as f64 + 0.5) / S as f64);
        let n = rng.next();
        px[0] = byte(0.5 + (n - 0.5) * 0.5 + (clump.at(u, v) - 0.5) * 0.55 + (blot.at(u, v) - 0.5) * 0.4);
        let seam = (1.0 - (crack.at(u, v) - 0.5).abs() * 14.0).max(0.0);
        px[1] = byte(0.5 + (band.at(u, v) - 0.5) * 0.8 + (lump.at(u, v) - 0.5) * 0.45 + (n - 0.5) * 0.16 - seam * 0.3);
        px[2] = byte(0.5 + (streak.at(u, v) - 0.5) * 0.95 + (knot.at(u, v) - 0.5) * 0.4 + (n - 0.5) * 0.12);
        px[3] = byte(stone(u, v) + (n - 0.5) * 0.1);
    }
    data
}

/// Soft, horizontally drawn-out noise for the high cloud.
fn cloud(seed: u32) -> Vec<u8> {
    const S: usize = 256;
    let rng = &mut Rng(seed ^ 0x2c10);
    let a = Lattice::new(rng, 5, 9);
    let b = Lattice::new(rng, 12, 24);
    let c = Lattice::new(rng, 30, 60);
    let mut data = vec![255u8; S * S * 4];
    for (k, px) in data.chunks_exact_mut(4).enumerate() {
        let (u, v) = ((k % S) as f64 / S as f64, (k / S) as f64 / S as f64);
        px[..3].fill(byte(0.55 * a.at(u, v) + 0.3 * b.at(u, v) + 0.15 * c.at(u, v)));
    }
    data
}

// ------------------------------------------------------------ sprites
//
// A 4 × 4 sheet of cells. Red = tone (shade to lit), alpha = shape. mesh.rs
// names cells by number: 0 bough, 1 leaves, 2 seed, 3 sprout, 4 seedling,
// 5 flame, 6 vapour, 7 dead limb.

const CELL: usize = 128;
const SHEET: usize = CELL * 4;
/// Samples per pixel side.
const SUB: usize = 4;

/// A small grey canvas with coverage anti-aliasing: each shape is sampled
/// `SUB`×`SUB` per pixel and laid over what is already there. Coordinates are
/// local to the current cell, and drawing is clipped two pixels inside it.
struct Sheet {
    /// Premultiplied tone (0..255) and opacity (0..1).
    tone: Vec<f32>,
    alpha: Vec<f32>,
    origin: (usize, usize),
}

impl Sheet {
    fn cell(&mut self, id: usize) {
        self.origin = ((id % 4) * CELL, (id / 4) * CELL);
    }

    fn over(&mut self, x: usize, y: usize, tone: f64, a: f64) {
        let i = (self.origin.1 + y) * SHEET + self.origin.0 + x;
        self.tone[i] = (tone * a + self.tone[i] as f64 * (1.0 - a)) as f32;
        self.alpha[i] = (a + self.alpha[i] as f64 * (1.0 - a)) as f32;
    }

    /// The pixels of a box that fall within the cell's clip.
    fn span(lo: f64, hi: f64) -> std::ops::Range<usize> {
        let clip = |v: f64| v.clamp(2.0, (CELL - 2) as f64) as usize;
        clip(lo.floor())..clip(hi.ceil())
    }

    fn fill(&mut self, bbox: [f64; 4], tone: f64, inside: impl Fn(f64, f64) -> bool) {
        let tone = tone.trunc().clamp(0.0, 255.0);
        for y in Self::span(bbox[1], bbox[3]) {
            for x in Self::span(bbox[0], bbox[2]) {
                let mut n = 0;
                for sy in 0..SUB {
                    for sx in 0..SUB {
                        let at = |p: usize, s: usize| p as f64 + (s as f64 + 0.5) / SUB as f64;
                        n += inside(at(x, sx), at(y, sy)) as usize;
                    }
                }
                if n > 0 {
                    self.over(x, y, tone, n as f64 / (SUB * SUB) as f64);
                }
            }
        }
    }

    fn ellipse(&mut self, x: f64, y: f64, rx: f64, ry: f64, angle: f64, tone: f64) {
        let (s, c) = angle.sin_cos();
        let r = rx.max(ry);
        self.fill([x - r, y - r, x + r, y + r], tone, |px, py| {
            let (dx, dy) = (px - x, py - y);
            let (u, v) = (dx * c + dy * s, dy * c - dx * s);
            (u / rx).powi(2) + (v / ry).powi(2) <= 1.0
        });
    }

    /// A straight stroke with round ends.
    fn line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, width: f64, tone: f64) {
        let h = width / 2.0;
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = (dx * dx + dy * dy).max(1e-12);
        let bbox = [x0.min(x1) - h, y0.min(y1) - h, x0.max(x1) + h, y0.max(y1) + h];
        self.fill(bbox, tone, |px, py| {
            let t = (((px - x0) * dx + (py - y0) * dy) / len2).clamp(0.0, 1.0);
            let (ex, ey) = (px - x0 - dx * t, py - y0 - dy * t);
            ex * ex + ey * ey <= h * h
        });
    }

    /// A closed outline, filled by the non-zero winding rule, one sample row at
    /// a time.
    fn polygon(&mut self, points: &[(f64, f64)], tone: f64, opacity: f64) {
        let tone = tone.trunc().clamp(0.0, 255.0);
        let (lo, hi) = points.iter().fold(((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)), |(lo, hi), &(x, y)| {
            ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y)))
        });
        let span = Self::span(lo.0, hi.0);
        let mut count = vec![0u32; span.len()];
        let mut crossings: Vec<(f64, i32)> = Vec::new();
        for y in Self::span(lo.1, hi.1) {
            count.fill(0);
            for sy in 0..SUB {
                let py = y as f64 + (sy as f64 + 0.5) / SUB as f64;
                crossings.clear();
                for (i, &(ax, ay)) in points.iter().enumerate() {
                    let (bx, by) = points[(i + 1) % points.len()];
                    if (ay <= py) != (by <= py) {
                        let at = ax + (py - ay) / (by - ay) * (bx - ax);
                        crossings.push((at, if by > ay { 1 } else { -1 }));
                    }
                }
                crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let (mut winding, mut next) = (0, 0);
                for (x, n) in span.clone().zip(count.iter_mut()) {
                    for sx in 0..SUB {
                        let px = x as f64 + (sx as f64 + 0.5) / SUB as f64;
                        while next < crossings.len() && crossings[next].0 < px {
                            winding += crossings[next].1;
                            next += 1;
                        }
                        *n += (winding != 0) as u32;
                    }
                }
            }
            for (x, &n) in span.clone().zip(&count) {
                if n > 0 {
                    self.over(x, y, tone, opacity * n as f64 / (SUB * SUB) as f64);
                }
            }
        }
    }

    /// A white radial fade, `peak` opaque at the centre and clear at `r`.
    fn puff(&mut self, x: f64, y: f64, r: f64, peak: f64) {
        for py in Self::span(y - r, y + r) {
            for px in Self::span(x - r, x + r) {
                let d = ((px as f64 + 0.5 - x).powi(2) + (py as f64 + 0.5 - y).powi(2)).sqrt();
                if d < r {
                    self.over(px, py, 255.0, peak * (1.0 - d / r));
                }
            }
        }
    }

    fn rgba(&self) -> Vec<u8> {
        let mut out = vec![0u8; SHEET * SHEET * 4];
        for (px, (&t, &a)) in out.chunks_exact_mut(4).zip(self.tone.iter().zip(&self.alpha)) {
            if a > 0.0 {
                px[..3].fill(byte((t / a) as f64 / 255.0));
                px[3] = byte(a as f64);
            }
        }
        out
    }
}

/// A young leaf from (x, y), pointing along `a`.
fn leaf(sheet: &mut Sheet, rng: &mut Rng, x: f64, y: f64, a: f64, l: f64) {
    let tone = 130.0 + rng.next() * 110.0;
    sheet.ellipse(x + a.cos() * l * 0.5, y + a.sin() * l * 0.5, l * 0.5, l * 0.2, a, tone);
}

/// A crooked dead spar with bare twigs, thinning to the tip.
#[allow(clippy::too_many_arguments)]
fn spar(sheet: &mut Sheet, rng: &mut Rng, x: f64, y: f64, angle: f64, length: f64, width: f64, depth: u32) {
    let steps = if depth == 0 { 5 } else { 3 };
    let (mut px, mut py, mut a) = (x, y, angle);
    for k in 0..steps {
        a += rng.jit(0.5) - if depth == 0 && k > 2 { 0.22 } else { 0.0 };
        let qx = px + a.cos() * (length / steps as f64);
        let qy = py + a.sin() * (length / steps as f64);
        let w = width * (1.0 - (k as f64 / steps as f64) * 0.7);
        let tone = 150.0 + rng.jit(50.0);
        sheet.line(px, py, qx, qy, w, tone);
        let tone = 225.0 + rng.jit(40.0);
        sheet.line(px, py - w * 0.25, qx, qy - w * 0.25, w * 0.4, tone);
        if depth < 2 {
            let side = if k % 2 == 0 { 1.0 } else { -1.0 };
            let turn = a + side * (0.8 + rng.jit(0.6));
            let reach = length * (0.3 + rng.next() * 0.16);
            spar(sheet, rng, qx, qy, turn, reach, w * 0.55, depth + 1);
        }
        (px, py) = (qx, qy);
    }
}

fn sprites(seed: u32) -> Vec<u8> {
    let n = SHEET * SHEET;
    let mut s = Sheet { tone: vec![0.0; n], alpha: vec![0.0; n], origin: (0, 0) };
    let rng = &mut Rng(seed ^ 0x5f37_59df);

    // A spruce bough seen from the side: drooping twigs thick with needles,
    // ragged at the tips, darker beneath.
    s.cell(0);
    for _ in 0..22 {
        let (x, y) = (64.0 + rng.jit(46.0), 60.0 + rng.jit(34.0));
        let (rx, ry) = (8.0 + rng.next() * 9.0, 6.0 + rng.next() * 7.0);
        s.ellipse(x, y, rx, ry, 0.0, 70.0);
    }
    const TWIGS: u32 = 17;
    for k in 0..TWIGS {
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let rank = k as f64 / TWIGS as f64;
        let x0 = 64.0 + rng.jit(26.0);
        let y0 = 18.0 + rank * 72.0 + rng.jit(14.0);
        let len = 20.0 + rank * 26.0 + rng.next() * 16.0;
        let droop = 0.18 + rng.next() * 0.5;
        let (x1, y1) = (x0 + side * droop.cos() * len, y0 + droop.sin() * len);
        let shade = 160.0 - rank * 70.0 + rng.jit(50.0);
        s.line(x0, y0, x1, y1, 2.6, shade * 0.55);
        for i in 0..=9 {
            let t = i as f64 / 9.0;
            let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
            let l = (1.0 - t * 0.55) * (8.0 + rng.next() * 6.0);
            for lean in [-1.0, 1.0] {
                let a = droop + lean * (0.75 + rng.jit(0.3));
                let tone = shade + if lean < 0.0 { 48.0 } else { -26.0 } + rng.jit(36.0);
                s.line(x, y, x + side * a.cos() * l, y + a.sin() * l, 2.1, tone);
            }
        }
    }
    // the leader
    for i in 0..16 {
        let tone = 150.0 + rng.jit(90.0);
        let y = 8.0 + i as f64 * 2.6;
        let reach = if i % 2 == 1 { 1.0 } else { -1.0 } * (3.0 + i as f64 * 0.7);
        s.line(64.0, y, 64.0 + reach, y + 7.0, 2.2, tone);
    }

    // Broadleaf: a mass of small leaves.
    s.cell(1);
    for _ in 0..18 {
        let (x, y) = (64.0 + rng.jit(52.0), 64.0 + rng.jit(48.0));
        s.ellipse(x, y, 13.0, 11.0, 0.0, 110.0);
    }
    for _ in 0..210 {
        let a = rng.next() * PI * 2.0;
        let r = rng.next().sqrt() * 56.0;
        let y = 64.0 + a.sin() * r * 0.9;
        let tone = 200.0 - (y - 20.0) * 1.1 + rng.jit(90.0);
        let turn = 0.6 + rng.jit(1.2);
        s.ellipse(64.0 + a.cos() * r, y, 5.6, 3.2, turn, tone);
    }

    // Young plants, rooted at the bottom edge of the cell.
    s.cell(2);
    for k in 0..7 {
        let tone = 90.0 + rng.next() * 140.0;
        let x = 64.0 + rng.jit(20.0);
        let y = 120.0 - if k > 4 { 9.0 } else { 0.0 } + rng.jit(5.0);
        let turn = rng.jit(1.0);
        s.ellipse(x, y, 6.0, 4.5, turn, tone);
    }
    s.cell(3);
    s.line(64.0, 127.0, 66.0, 82.0, 5.0, 110.0);
    leaf(&mut s, rng, 66.0, 86.0, -2.6, 32.0);
    leaf(&mut s, rng, 66.0, 86.0, -0.55, 34.0);
    s.cell(4);
    s.line(64.0, 127.0, 61.0, 36.0, 5.5, 90.0);
    for (y, a) in [(104.0, -0.4), (92.0, -2.7), (76.0, -0.6), (62.0, -2.5), (46.0, -1.0), (46.0, -2.3)] {
        leaf(&mut s, rng, 62.0, y, a, 36.0);
    }

    // A dead limb: a spar from the left.
    s.cell(7);
    spar(&mut s, rng, 2.0, 64.0, 0.1, 118.0, 8.0, 0);

    // Flame: tongues, hotter (lighter) at the heart.
    s.cell(5);
    for (x, top, w, tone) in [
        (40.0, 52.0, 22.0, 90.0),
        (88.0, 44.0, 20.0, 90.0),
        (52.0, 22.0, 24.0, 130.0),
        (76.0, 30.0, 22.0, 130.0),
        (64.0, 8.0, 34.0, 170.0),
        (58.0, 56.0, 26.0, 210.0),
        (68.0, 70.0, 20.0, 255.0),
    ] {
        let left = (x - w / 2.0 + rng.jit(16.0), 80.0);
        let tip = (x + rng.jit(20.0), top);
        let right = (x + w / 2.0 + rng.jit(16.0), 80.0);
        let mut outline = vec![(x - w / 2.0, 122.0)];
        quad(&mut outline, left, tip);
        quad(&mut outline, right, (x + w / 2.0, 122.0));
        s.polygon(&outline, tone, if tone > 200.0 { 1.0 } else { 0.85 });
    }

    // Vapour: a soft bank, wider than tall.
    s.cell(6);
    for _ in 0..18 {
        let a = rng.next() * PI * 2.0;
        let d = rng.next().sqrt();
        let x = 64.0 + a.cos() * d * 34.0;
        let y = 66.0 + a.sin() * d * 14.0;
        let r = 13.0 + rng.next() * 15.0;
        s.puff(x, y, r, 0.42);
    }

    s.rgba()
}

/// Flatten a quadratic curve from the outline's last point through `c` to `end`.
fn quad(outline: &mut Vec<(f64, f64)>, c: (f64, f64), end: (f64, f64)) {
    const STEPS: u32 = 24;
    let from = outline[outline.len() - 1];
    for i in 1..=STEPS {
        let t = i as f64 / STEPS as f64;
        let (u, v, w) = ((1.0 - t) * (1.0 - t), 2.0 * (1.0 - t) * t, t * t);
        outline.push((u * from.0 + v * c.0 + w * end.0, u * from.1 + v * c.1 + w * end.1));
    }
}

/// Mip levels of a sheet of cut-out sprites. A plain box filter thins needles
/// until a distant crown vanishes, so each cell's alpha is rescaled to keep the
/// share of it that passes the alpha test.
fn coverage_mips(base: Vec<u8>, size: usize) -> Vec<Vec<u8>> {
    let coverage = |data: &[u8], s: usize, k: usize, scale: f64| {
        let c = s / 4;
        let (cx, cy) = (k % 4, k / 4);
        let mut n = 0;
        for y in cy * c..(cy + 1) * c {
            for x in cx * c..(cx + 1) * c {
                n += (data[(y * s + x) * 4 + 3] as f64 * scale > 127.0) as usize;
            }
        }
        n as f64 / (c * c) as f64
    };
    let want: Vec<f64> = (0..16).map(|k| coverage(&base, size, k, 1.0)).collect();
    let mut levels = Vec::new();
    let mut prev = base.clone();
    levels.push(base);
    let mut s = size / 2;
    while s >= 16 {
        let mut next = vec![0u8; s * s * 4];
        for y in 0..s {
            for x in 0..s {
                let from = [0, 1, s * 2, s * 2 + 1].map(|d| (y * s * 4 + x * 2 + d) * 4);
                let alpha: u32 = from.iter().map(|&i| prev[i + 3] as u32).sum();
                // tone is weighted by coverage, or clear texels darken the edges
                let tone: u32 = from.iter().map(|&i| prev[i] as u32 * prev[i + 3] as u32).sum();
                let o = (y * s + x) * 4;
                next[o..o + 3].fill((tone / alpha.max(1)) as u8);
                next[o + 3] = (alpha / 4) as u8;
            }
        }
        let mut kept = next.clone();
        let c = s / 4;
        for (k, &target) in want.iter().enumerate() {
            if target == 0.0 {
                continue;
            }
            let (mut lo, mut hi) = (0.5, 4.0);
            for _ in 0..8 {
                let mid = (lo + hi) / 2.0;
                if coverage(&next, s, k, mid) < target {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            for y in (k / 4) * c..(k / 4 + 1) * c {
                for x in (k % 4) * c..(k % 4 + 1) * c {
                    let i = (y * s + x) * 4 + 3;
                    kept[i] = (next[i] as f64 * hi).min(255.0) as u8;
                }
            }
        }
        levels.push(kept);
        prev = next;
        s /= 2;
    }
    levels
}
