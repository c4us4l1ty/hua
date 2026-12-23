// Small flying matter: debris, puffs, embers, splashes and landing dust. A fixed
// pool with swap-remove compaction; the client draws the arrays as points.

use crate::blocks::{FIRE, LAVA};
use crate::noise::Rng;
use crate::world::World;

pub const MAX: usize = 2048;

/// The kinds of burst the client asks for, in its own colours.
pub const BREAK: u32 = 0;
pub const PLACE: u32 = 1;
pub const SPLASH: u32 = 2;
pub const DUST: u32 = 3;

struct Burst {
    count: usize,
    speed: f32,
    life: f32,
    size: f32,
    gravity: f32,
    up: f32,
}

const fn burst(count: usize, speed: f32, life: f32, size: f32, gravity: f32, up: f32) -> Burst {
    Burst { count, speed, life, size, gravity, up }
}

const EMBER: Burst = burst(1, 0.25, 0.8, 0.045, 1.6, 0.9);

pub struct Particles {
    pub count: usize,
    /// xyz, rgba and point size per particle.
    pub pos: Vec<f32>,
    pub color: Vec<f32>,
    pub size: Vec<f32>,
    vel: Vec<f32>,
    life: Vec<f32>,
    max_life: Vec<f32>,
    gravity: Vec<f32>,
    rng: Rng,
}

impl Particles {
    pub fn new(seed: u64) -> Self {
        Particles {
            count: 0,
            pos: vec![0.0; MAX * 3],
            color: vec![0.0; MAX * 4],
            size: vec![0.0; MAX],
            vel: vec![0.0; MAX * 3],
            life: vec![0.0; MAX],
            max_life: vec![0.0; MAX],
            gravity: vec![0.0; MAX],
            rng: Rng::new(seed ^ 0x9a27),
        }
    }

    pub fn burst(&mut self, kind: u32, at: [f32; 3], rgb: [f32; 3]) {
        let shape = match kind {
            BREAK => burst(20, 2.4, 0.55, 0.075, -9.0, 1.2),
            PLACE => burst(7, 1.1, 0.32, 0.055, -3.0, 0.6),
            SPLASH => burst(14, 1.8, 0.45, 0.06, -8.0, 2.0),
            DUST => burst(10, 1.4, 0.4, 0.07, -1.5, 0.25),
            _ => return,
        };
        self.spawn(at, rgb, &shape);
    }

    /// Fire and molten stone throw the odd ember while looked at.
    pub fn smoulder(&mut self, w: &World, c: [i32; 3]) {
        let chance = match w.get_block(c[0], c[1], c[2]) {
            FIRE => 0.55,
            LAVA => 0.07,
            _ => return,
        };
        if self.rng.next_f32() < chance {
            let at = [c[0] as f32 + 0.5, c[1] as f32 + 0.9, c[2] as f32 + 0.5];
            self.spawn(at, [1.0, 0.55, 0.16], &EMBER);
        }
    }

    fn spawn(&mut self, at: [f32; 3], rgb: [f32; 3], b: &Burst) {
        for _ in 0..b.count {
            if self.count >= MAX {
                return;
            }
            let i = self.count;
            self.count += 1;
            let r = &mut self.rng;
            // A random direction on the sphere, biased upward.
            let (turn, rise) = (r.next_f32() * std::f32::consts::TAU, 2.0 * r.next_f32() - 1.0);
            let flat = (1.0 - rise * rise).max(0.0).sqrt();
            let speed = b.speed * (0.35 + r.next_f32() * 0.85);
            let vel = [flat * turn.cos() * speed, rise * speed + b.up, flat * turn.sin() * speed];
            let shade = 0.75 + r.next_f32() * 0.45;
            let size = b.size * (0.6 + r.next_f32() * 0.9);
            let life = b.life * (0.6 + r.next_f32() * 0.8);
            self.pos[i * 3..i * 3 + 3].copy_from_slice(&at);
            self.vel[i * 3..i * 3 + 3].copy_from_slice(&vel);
            let [cr, cg, cb] = rgb.map(|v| (v * shade).clamp(0.0, 1.0));
            self.color[i * 4..i * 4 + 4].copy_from_slice(&[cr, cg, cb, 1.0]);
            self.size[i] = size;
            self.life[i] = life;
            self.max_life[i] = life;
            self.gravity[i] = b.gravity;
        }
    }

    pub fn update(&mut self, dt: f32) {
        let drag = (1.0 - 1.6 * dt).max(0.0);
        let mut i = 0;
        while i < self.count {
            self.life[i] -= dt;
            if self.life[i] <= 0.0 {
                self.kill(i);
                continue;
            }
            self.vel[i * 3 + 1] += self.gravity[i] * dt;
            for a in i * 3..i * 3 + 3 {
                self.vel[a] *= drag;
                self.pos[a] += self.vel[a] * dt;
            }
            self.color[i * 4 + 3] = (self.life[i] / self.max_life[i] / 0.45).min(1.0);
            i += 1;
        }
    }

    fn kill(&mut self, i: usize) {
        self.count -= 1;
        let last = self.count;
        if i == last {
            return;
        }
        self.pos.copy_within(last * 3..last * 3 + 3, i * 3);
        self.vel.copy_within(last * 3..last * 3 + 3, i * 3);
        self.color.copy_within(last * 4..last * 4 + 4, i * 4);
        for v in [&mut self.size, &mut self.life, &mut self.max_life, &mut self.gravity] {
            v[i] = v[last];
        }
    }
}
