// The player's body and hand: first-person movement with axis-separated voxel
// collision (substeps, one-block step-up, gravity, jumping, swimming, flight,
// unstick), a voxel raycast (Amanatides–Woo), digging and placing.

use crate::blocks::*;
use crate::physics::STANDARD_GRAVITY;
use crate::world::{World, CHUNK};

const HALF: f64 = 0.3;
const HEIGHT: f64 = 1.8;
pub const EYE: f64 = 1.62;
/// One block is one metre and the player step's `dt` is seconds. Gravity is
/// the SI conventional value, not the old 26 m/s² game calibration.
const GRAVITY: f64 = STANDARD_GRAVITY;
/// Declared playable jump height; the launch speed is derived from g below.
const JUMP_HEIGHT_M: f64 = 1.25;
/// Horizontal and flight speeds remain explicitly game calibrations.
const WALK: f64 = 5.2;
const SPRINT: f64 = 8.0;
const FLY_SPEED: f64 = 11.0;
/// The world is 256 blocks across; nobody walks off the scroll.
const EDGE: f64 = 128.0 - HALF - 0.01;
const EPS: f64 = 0.0001;
const SUBSTEP: f64 = 0.05;
const REACH: f64 = 6.0;

/// Keys held, as bits (the client packs them; see `wasm.ts`).
pub const FORWARD: u32 = 1;
pub const BACK: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const JUMPING: u32 = 16;
pub const DOWN: u32 = 32;
pub const SPRINTING: u32 = 64;

/// What a step did, for the client to make heard and seen.
pub const LANDED: i32 = 1;
pub const FOOTSTEP: i32 = 2;
pub const SPLASH: i32 = 4;

pub struct Player {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub on_ground: bool,
    pub fly: bool,
    spawn: [f64; 3],
    was_on_ground: bool,
    feet_were: u16,
    step_timer: f64,
    /// Scratch for answering the client.
    pub out_state: [f64; 10],
    pub out: [i32; 6],
}

fn solid(w: &World, x: i32, y: i32, z: i32) -> bool {
    w.mat(w.get_block(x, y, z)).solid
}

fn cell(p: [f64; 3], dy: f64) -> [i32; 3] {
    [p[0].floor() as i32, (p[1] + dy).floor() as i32, p[2].floor() as i32]
}

fn block_at(w: &World, c: [i32; 3]) -> u16 {
    w.get_block(c[0], c[1], c[2])
}

fn collides(w: &World, p: [f64; 3]) -> bool {
    let lo = |v: f64| v.floor() as i32;
    let hi = |v: f64| v.ceil() as i32 - 1;
    let (x0, x1) = (lo(p[0] - HALF + EPS), hi(p[0] + HALF - EPS));
    let (y0, y1) = (lo(p[1] + EPS), hi(p[1] + HEIGHT - EPS));
    let (z0, z1) = (lo(p[2] - HALF + EPS), hi(p[2] + HALF - EPS));
    (y0..=y1).any(|y| (z0..=z1).any(|z| (x0..=x1).any(|x| solid(w, x, y, z))))
}

impl Player {
    pub fn new(w: &World) -> Self {
        let spawn = [w.spawn.0 as f64 + 0.5, w.spawn.1 as f64, w.spawn.2 as f64 + 0.5];
        Player {
            pos: spawn,
            vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
            fly: false,
            spawn,
            was_on_ground: false,
            feet_were: AIR,
            step_timer: 0.0,
            out_state: [0.0; 10],
            out: [0; 6],
        }
    }

    pub fn eye(&self) -> [f64; 3] {
        [self.pos[0], self.pos[1] + EYE, self.pos[2]]
    }

    /// Tool-facing fold of the whole body (DECISIONS D21): position, velocity,
    /// gaze, the flags and timers that decide what the next step does. Two
    /// sessions that end here stepped alike.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut fold = |v: u64| {
            h = crate::noise::mix64(h ^ v.wrapping_add(0x9e37_79b9_7f4a_7c15));
        };
        for v in self.pos.iter().chain(self.vel.iter()) {
            fold(v.to_bits());
        }
        fold(self.yaw.to_bits());
        fold(self.pitch.to_bits());
        fold(self.step_timer.to_bits());
        for v in self.spawn {
            fold(v.to_bits());
        }
        fold((self.on_ground as u64) | ((self.fly as u64) << 1) | ((self.was_on_ground as u64) << 2));
        fold(self.feet_were as u64);
        h
    }

    fn look_dir(&self) -> [f64; 3] {
        let cp = self.pitch.cos();
        [self.yaw.sin() * cp, self.pitch.sin(), -self.yaw.cos() * cp]
    }

    pub fn respawn(&mut self, w: &World) {
        self.pos = self.spawn;
        self.vel = [0.0; 3];
        self.on_ground = false;
        self.unstick(w);
    }

    /// One frame: move, then report what happened (`out`: events, the block
    /// landed on, the block stepped on).
    pub fn step(&mut self, w: &World, keys: u32, look_dx: f64, look_dy: f64, dt: f64) {
        let fell = self.vel[1];
        self.update(w, keys, look_dx, look_dy, dt);
        let feet = block_at(w, cell(self.pos, 0.3));
        let mut events = 0;
        let (mut landed_on, mut stepped_on) = (AIR, AIR);
        if !self.was_on_ground && self.on_ground && fell < -7.0 {
            events |= LANDED;
            landed_on = block_at(w, cell(self.pos, -0.6));
        }
        if self.on_ground && self.vel[0].hypot(self.vel[2]) > 1.2 {
            self.step_timer -= dt;
            if self.step_timer <= 0.0 {
                self.step_timer = 0.38;
                events |= FOOTSTEP;
                stepped_on = block_at(w, cell(self.pos, -0.4));
            }
        } else {
            self.step_timer = 0.0;
        }
        if feet == WATER && self.feet_were != WATER {
            events |= SPLASH;
        }
        self.was_on_ground = self.on_ground;
        self.feet_were = feet;
        self.out[..3].copy_from_slice(&[events, landed_on as i32, stepped_on as i32]);
    }

    fn update(&mut self, w: &World, keys: u32, look_dx: f64, look_dy: f64, dt: f64) {
        let dt = dt.clamp(0.0, 1.0 / 30.0);
        if dt == 0.0 {
            return;
        }
        // Never stay trapped inside a block (spawn in a tree, a block growing
        // into the player, a restored save): lift to the nearest free space.
        if collides(w, self.pos) {
            self.unstick(w);
        }

        self.yaw += look_dx * 0.0025;
        let lim = std::f64::consts::FRAC_PI_2 - 0.01;
        self.pitch = (self.pitch - look_dy * 0.0025).clamp(-lim, lim);

        let held = |k: u32| keys & k != 0;
        let axis = |plus: u32, minus: u32| (held(plus) as i32 - held(minus) as i32) as f64;
        let (mut fx, mut fz) = (axis(RIGHT, LEFT), axis(FORWARD, BACK));
        let len = fx.hypot(fz);
        if len > 0.0 {
            (fx, fz) = (fx / len, fz / len);
        }
        // Forward is -Z rotated by yaw.
        let (sy, cy) = (self.yaw.sin(), self.yaw.cos());
        let wx = sy * fz + cy * fx;
        let wz = -cy * fz + sy * fx;

        self.on_ground = self.probe_ground(w);

        // Swimming: liquid at feet or waist slows gravity, caps the sink rate,
        // and holding jump strokes upward anywhere in the water.
        let wet = |dy: f64| w.mat(block_at(w, cell(self.pos, dy))).liquid;
        let in_water = wet(0.25) || wet(0.9);

        let jumping = held(JUMPING);
        if self.fly {
            let sp = if held(SPRINTING) { FLY_SPEED * 1.8 } else { FLY_SPEED };
            let up = if jumping { sp } else { 0.0 } + if held(DOWN) { -sp } else { 0.0 };
            self.vel = [wx * sp, up, wz * sp];
        } else {
            let sp = if held(SPRINTING) { SPRINT } else { WALK } * if in_water { 0.55 } else { 1.0 };
            self.vel[0] = wx * sp;
            self.vel[2] = wz * sp;
            if in_water {
                self.vel[1] = (self.vel[1] - GRAVITY * 0.16 * dt).max(-2.4);
                if jumping {
                    self.vel[1] = 3.4;
                }
            } else {
                self.vel[1] = (self.vel[1] - GRAVITY * dt).max(-42.0);
                if jumping && self.on_ground {
                    // v = sqrt(2 g h): the jump is a consequence of standard
                    // gravity and the declared height, not a second arbitrary
                    // acceleration constant.
                    self.vel[1] = (2.0 * GRAVITY * JUMP_HEIGHT_M).sqrt();
                }
            }
        }

        self.move_across(w, 0, self.vel[0] * dt);
        self.move_across(w, 2, self.vel[2] * dt);

        let dy = self.vel[1] * dt;
        if !self.move_axis(w, 1, dy) && dy != 0.0 {
            if dy < 0.0 {
                self.on_ground = true;
            }
            self.vel[1] = 0.0;
        } else {
            self.on_ground = if dy < 0.0 { self.probe_ground(w) } else { self.on_ground && dy == 0.0 };
        }

        self.pos[0] = self.pos[0].clamp(-EDGE, EDGE);
        self.pos[2] = self.pos[2].clamp(-EDGE, EDGE);

        if self.pos[1] < -10.0 || self.pos[1] > 200.0 {
            self.respawn(w);
        }
    }

    fn probe_ground(&self, w: &World) -> bool {
        collides(w, [self.pos[0], self.pos[1] - 0.02, self.pos[2]])
    }

    /// Lift out of solid geometry: straight up, then a small spiral.
    pub fn unstick(&mut self, w: &World) {
        if !collides(w, self.pos) {
            return;
        }
        let base = self.pos;
        let mut lift = 0.1;
        while lift <= 4.0 {
            let at = [base[0], base[1] + lift, base[2]];
            if !collides(w, at) {
                self.pos = at;
                self.vel[1] = self.vel[1].min(0.0);
                return;
            }
            lift += 0.1;
        }
        for r in [0.5, 1.0, 1.5, 2.0] {
            for (dx, dz) in [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r), (r, r), (-r, r), (r, -r), (-r, -r)] {
                let at = [base[0] + dx, base[1] + 0.5, base[2] + dz];
                if !collides(w, at) {
                    self.pos = at;
                    self.vel = [0.0; 3];
                    return;
                }
            }
        }
        // Last resort: back to spawn, lifted until free.
        self.pos = self.spawn;
        self.vel = [0.0; 3];
        for i in 0..=40 {
            let at = [self.pos[0], self.spawn[1] + i as f64 * 0.5, self.pos[2]];
            if !collides(w, at) {
                self.pos = at;
                return;
            }
        }
    }

    /// Move along one axis in small steps; true if it moved at all.
    fn move_axis(&mut self, w: &World, axis: usize, amount: f64) -> bool {
        if amount == 0.0 {
            return false;
        }
        let steps = (amount.abs() / SUBSTEP).ceil().max(1.0);
        let step = amount / steps;
        let mut moved = false;
        for _ in 0..steps as u32 {
            let old = self.pos[axis];
            self.pos[axis] = old + step;
            if collides(w, self.pos) {
                self.pos[axis] = old;
                break;
            }
            moved = true;
        }
        moved
    }

    /// Horizontal movement, with a one-block step up while grounded.
    fn move_across(&mut self, w: &World, axis: usize, amount: f64) {
        if amount == 0.0 || self.move_axis(w, axis, amount) || !self.on_ground {
            return;
        }
        let from = self.pos;
        self.pos[1] += 1.0;
        if collides(w, self.pos) || !self.move_axis(w, axis, amount) {
            self.pos = from;
            return;
        }
        // Settle back down onto the step when there is support beneath.
        let landed = [self.pos[0], self.pos[1] - 1.0, self.pos[2]];
        if !collides(w, landed) {
            self.pos = landed;
        }
    }

    // ------------------------------------------------------------ the hand

    /// The first matter within reach along the gaze, and the face entered by.
    /// Steam is not a surface, and from under water the ray passes through water.
    pub fn aim(&self, w: &World) -> Option<([i32; 3], [i32; 3])> {
        let eye = self.eye();
        let wet = block_at(w, cell(eye, 0.0)) == WATER;
        raycast(w, |id| id != AIR && id != STEAM && !(wet && id == WATER), eye, self.look_dir(), REACH)
    }

    fn edit(w: &mut World, c: [i32; 3], id: u16) {
        w.place_block(c[0], c[1], c[2], id);
        w.relight(c[0].div_euclid(CHUNK), c[1].div_euclid(CHUNK), c[2].div_euclid(CHUNK));
    }

    /// Break the matter aimed at; returns the cell and what was there.
    pub fn dig(&mut self, w: &mut World) -> Option<([i32; 3], u16)> {
        let (at, _) = self.aim(w)?;
        let was = block_at(w, at);
        if w.mat(was).hardness == u8::MAX {
            return None; // bedrock
        }
        Self::edit(w, at, AIR);
        Some((at, was))
    }

    /// Set `id` against the face aimed at, unless the player stands there.
    pub fn place(&mut self, w: &mut World, id: u16) -> Option<([i32; 3], u16)> {
        let (hit, n) = self.aim(w)?;
        let at = [hit[0] + n[0], hit[1] + n[1], hit[2] + n[2]];
        let (p, c) = (self.pos, at.map(|v| v as f64));
        let overlaps = c[0] + 1.0 > p[0] - HALF
            && c[0] < p[0] + HALF
            && c[1] + 1.0 > p[1]
            && c[1] < p[1] + HEIGHT
            && c[2] + 1.0 > p[2] - HALF
            && c[2] < p[2] + HALF;
        if overlaps || id as usize >= w.mats.len() || id as usize >= MAX_MATERIALS {
            return None;
        }
        Self::edit(w, at, id);
        // Nothing takes beyond the edge of the world.
        if block_at(w, at) != id {
            return None;
        }
        // Every information primitive set against a face uses the same hand
        // convention: its back input reads the aimed-at side and its output
        // drives away from it. NOT also keeps its legacy data-facing bits in
        // sync; other rows use the explicit auxiliary masks.
        if is_information_kind(w.mat(id).kind) && n != [0, 0, 0] {
            w.set_facing(at[0], at[1], at[2], n);
            w.enqueue(at[0], at[1], at[2]);
        }
        Some((at, id))
    }
}

/// The first cell along `dir` whose id `pick` accepts, and the normal of the
/// face the ray entered through.
fn raycast(
    w: &World, pick: impl Fn(u16) -> bool, origin: [f64; 3], dir: [f64; 3], max: f64,
) -> Option<([i32; 3], [i32; 3])> {
    let mut at = origin.map(|v| v.floor() as i32);
    let step = dir.map(|d| if d > 0.0 { 1 } else { -1 });
    let delta = dir.map(|d| if d != 0.0 { (1.0 / d).abs() } else { f64::INFINITY });
    let mut next = [0.0; 3];
    for a in 0..3 {
        let f = origin[a] - at[a] as f64;
        let ahead = if step[a] > 0 { 1.0 - f } else { f };
        next[a] = if dir[a] != 0.0 { ahead * delta[a] } else { f64::INFINITY };
    }
    let mut normal = [0; 3];
    for _ in 0..256 {
        if pick(block_at(w, at)) {
            return Some((at, normal));
        }
        let a = if next[0] < next[1] && next[0] < next[2] {
            0
        } else if next[1] < next[2] {
            1
        } else {
            2
        };
        let t = next[a];
        at[a] += step[a];
        next[a] += delta[a];
        normal = [0; 3];
        normal[a] = -step[a];
        if t > max {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_placed_inverter_faces_away_from_the_block_it_is_set_against() {
        // Whichever way the camera's pitch sign runs, the hand aims at the
        // floor; the inverter it places must face the face it aimed at.
        const SKY: i32 = 80;
        let mut w = World::new(9981);
        for cz in -1..=1 {
            for cx in -1..=1 {
                w.ensure_chunk(cx, 0, cz);
            }
        }
        w.set_player(0, 0);
        for dx in -2..=2 {
            for dz in -2..=2 {
                w.set_block(dx, SKY - 1, dz, STONE);
            }
        }
        let mut p = Player::new(&w);
        p.pos = [0.5, SKY as f64 + 1.0, 0.5];
        let mut aimed = None;
        for pitch in [-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2] {
            p.pitch = pitch;
            if let Some(a) = p.aim(&w) {
                aimed = Some(a);
                break;
            }
        }
        let (hit, n) = aimed.expect("looking straight up or down must hit the floor");
        let (at, id) = p.place(&mut w, NOT).expect("the inverter is placed");
        assert_eq!(id, NOT);
        assert_eq!(at, [hit[0] + n[0], hit[1] + n[1], hit[2] + n[2]], "placed in the aimed-at cell");
        assert_eq!(
            crate::blocks::not_facing(w.get_data(at[0], at[1], at[2])),
            Some(n),
            "it faces away from the block the hand aimed at"
        );
    }
}
