// The Proof-of-Transformation verifier (ENGINE §4, DECISIONS D21) — rung S4.
//
// Odderon's Proof-of-Flight replays a recorded input stream (<100 KB) to the
// same hash. Hua's scroll does the same for a whole session: seed, per-frame
// steps (keys, quantized look, dt, ticks run), tick-stamped digs/places,
// stream activity (calls + reach — residency is hashed state), and fly /
// respawn ops. This tool:
//
//   1. plays a scripted session through the real kernel (player step, hand,
//      view streaming, fixed-step ticks) exactly as web/src/main.ts drives it,
//      recording everything the game's ScrollRecorder would;
//   2. seals it with hua_state_hash / hua_player_state_hash, encodes HUS1
//      (the shared web/src/scroll-codec.js — the very bytes a Book export
//      produces), decodes it back;
//   3. replays the decoded scroll headlessly in a fresh world and demands
//      both hashes match — including applying trailing edits/ops recorded
//      after the last frame, as a live Book export can contain;
//   4. mutates one step's keys and demands the replay now mismatches (the
//      teeth check: a verifier that always says yes proves nothing).
//
// Usage: node tools/replay-smoke.mjs [scroll.hus]
// With a file argument, verifies that exported scroll instead of generating one.
import { readFileSync, writeFileSync } from 'node:fs';
import { encodeScroll, decodeScroll, hashHex, OP_TOGGLE_FLY, OP_RESPAWN } from '../web/src/scroll-codec.js';

const wasm = readFileSync(new URL('../web/public/hua_core.wasm', import.meta.url));
const { instance } = await WebAssembly.instantiate(wasm, {});
const ex = instance.exports;
const u64 = (v) => BigInt.asUintN(64, v);

let fail = 0;
const check = (cond, msg) => {
  console.log(`${cond ? 'PASS' : 'FAIL'}  ${msg}`);
  if (!cond) fail++;
};

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const evBuf = ex.hua_alloc(6 * 4096 * 4);
const drainEvents = (w) => ex.hua_take_events(w, evBuf, 4096);

function playerPos(p) {
  const f = new Float64Array(ex.memory.buffer, ex.hua_player_state(p), 10);
  return [f[0], f[1], f[2]];
}

// One stream() as the renderer runs it, capped at an explicit call count
// (the live cap is a wall-clock budget; the scroll records the outcome).
function streamN(view, w, x, z, reach, cap) {
  let calls = 0;
  do {
    calls++;
    if (!ex.hua_view_stream(view, w, x, z, reach)) break;
  } while (calls < cap);
  ex.hua_view_evict(view, x, z, reach);
  return calls;
}

// The boot sequence both the game (main.ts) and replay perform before
// frame 0: unstick (spawn inside a tree lifts before anything streams),
// set_player, then stream reach 1 until nothing is left to mesh.
function boot(w, p, view) {
  ex.hua_player_unstick(p, w);
  const [x, , z] = playerPos(p);
  ex.hua_world_set_player(w, x | 0, z | 0);
  streamN(view, w, x, z, 1, 100000); // cap is runaway protection; null ends it
}

// ------------------------------------------------------------ session A: record
function recordSession() {
  const SEED = 777001;
  const FRAMES = 600;
  const SIM_DT = 1 / 12;
  const rng = mulberry32(SEED ^ 0x5eed);
  const w = ex.hua_world_new(SEED);
  const p = ex.hua_player_new(w);
  const view = ex.hua_view_new();
  boot(w, p, view);

  const steps = [], edits = [], streams = [], ops = [];
  let simTicks = 0, simAcc = 0;
  let keys = 1; // walking forward
  const placeIds = [1, 11, 1, 11];
  let placeNext = 0, digs = 0, places = 0, lavaPlaced = 0;

  for (let f = 0; f < FRAMES; f++) {
    // Control ops land between frames, like the real key handlers.
    if (f === 200 || f === 380) { ex.hua_player_toggle_fly(p); ops.push({ frame: f, op: OP_TOGGLE_FLY }); }
    if (f === 500) { ex.hua_player_respawn(p, w); ops.push({ frame: f, op: OP_RESPAWN }); }

    // The hand, between frames: aim comes from the accumulated gaze.
    if (f % 17 === 8) {
      const at = ex.hua_player_dig(p, w);
      if (at) {
        const i = new Int32Array(ex.memory.buffer, at, 4);
        edits.push({ tick: simTicks, frame: f, x: i[0], y: i[1], z: i[2], id: 0 });
        digs++;
      }
    }
    if (f % 23 === 11) {
      const at = ex.hua_player_place(p, w, placeIds[placeNext++ % placeIds.length]);
      if (at) {
        const i = new Int32Array(ex.memory.buffer, at, 4);
        edits.push({ tick: simTicks, frame: f, x: i[0], y: i[1], z: i[2], id: i[3] });
        places++;
      }
    }
    // While flying and pitched down (below), pour lava on the ground: the
    // session must put a live source into the world through the hand, so the
    // sim laws (source pin, flow, heat) are genuinely exercised and sealed.
    if (f >= 210 && f < 260 && f % 5 === 0 && lavaPlaced < 2) {
      const at = ex.hua_player_place(p, w, 16);
      if (at) {
        const i = new Int32Array(ex.memory.buffer, at, 4);
        edits.push({ tick: simTicks, frame: f, x: i[0], y: i[1], z: i[2], id: i[3] });
        places++;
        lavaPlaced++;
      }
    }

    // This frame's step input, in the units the kernel receives (integer
    // mouse pixels for look — quantization is exact; the game records
    // Player.lastStep after the fact and lands on the same values).
    if (rng() < 0.08) {
      keys = 0;
      if (rng() < 0.8) keys |= 1;
      if (rng() < 0.3) keys |= 16;
      if (rng() < 0.2) keys |= 64;
      if (rng() < 0.25) keys |= 4;
      else if (rng() < 0.25) keys |= 8;
      if (rng() < 0.15) keys |= 32;
    }
    if (f >= 200 && f < 260) keys = 1 | 32; // flying forward and down: lava-pouring runs
    else if (f >= 300 && f < 360) keys = 1; // on foot, gazing down at the ground
    let lookDX = Math.round(rng() * 80 - 40);
    if (rng() < 0.05) lookDX *= 3;
    let lookDY;
    if (f >= 200 && f < 260) lookDY = 12; // pitched down (~0.03 rad/frame): places land below
    else if (f >= 300 && f < 360) lookDY = 9;
    else lookDY = Math.round(rng() * 16 - 8);
    const dt = Math.round([1 / 60, 1 / 60, 1 / 30, 1 / 45, 0, 1 / 20, 0.1][Math.floor(rng() * 7)] * 1e6) / 1e6;

    ex.hua_player_step(p, w, keys, lookDX, lookDY, dt);
    const [px, , pz] = playerPos(p);
    ex.hua_world_set_player(w, px | 0, pz | 0);
    simAcc += dt;
    let ticks = 0;
    while (simAcc >= SIM_DT) {
      ex.hua_tick(w, 1);
      simTicks++;
      simAcc -= SIM_DT;
      ticks++;
    }
    drainEvents(w);
    steps.push({ keys, lookDX, lookDY, dt, ticks });

    const reach = f < 200 ? 2 : f < 400 ? 3 : 2;
    const calls = streamN(view, w, px, pz, reach, 1 + Math.floor(rng() * 5));
    streams.push({ frame: f, calls, reach });
  }

  const scroll = {
    seed: SEED, ticks: simTicks, frames: FRAMES, steps, edits, streams, ops,
    stateHash: u64(ex.hua_state_hash(w)), playerHash: u64(ex.hua_player_state_hash(p)),
  };
  console.log(
    `recorded: ${FRAMES} frames, ${simTicks} ticks, ${edits.length} edits ` +
    `(${digs} digs, ${places} places incl. ${lavaPlaced} lava), ${ops.length} ops, ` +
    `state ${hashHex(scroll.stateHash)}, player ${hashHex(scroll.playerHash)}`,
  );
  check(digs > 0 && places > 0, `session exercised the hand (${digs} digs, ${places} places)`);
  check(lavaPlaced > 0, 'session put lava in the world through the hand (source pin + flow sealed)');
  check(ops.length === 3, 'session exercised fly toggle and respawn');
  return scroll;
}

// ------------------------------------------------------------ replay
function replay(scroll) {
  const w = ex.hua_world_new(scroll.seed);
  const p = ex.hua_player_new(w);
  const view = ex.hua_view_new();
  boot(w, p, view);

  const byFrame = (list) => {
    const m = new Map();
    for (const r of list) {
      if (!m.has(r.frame)) m.set(r.frame, []);
      m.get(r.frame).push(r);
    }
    return m;
  };
  const opsAt = byFrame(scroll.ops);
  const editsAt = byFrame(scroll.edits);
  const streamsAt = byFrame(scroll.streams);

  let tickCount = 0;
  const applyEdit = (e) => {
    if (e.tick !== tickCount) {
      throw new Error(`edit tick stamp ${e.tick} but replay is at tick ${tickCount} (frame ${e.frame})`);
    }
    ex.hua_place_block(w, e.x, e.y, e.z, e.id);
    ex.hua_relight(w, Math.floor(e.x / 16), Math.floor(e.y / 16), Math.floor(e.z / 16));
  };
  const applyOps = (f) => {
    for (const o of opsAt.get(f) ?? []) {
      if (o.op === OP_TOGGLE_FLY) ex.hua_player_toggle_fly(p);
      else if (o.op === OP_RESPAWN) ex.hua_player_respawn(p, w);
      else throw new Error(`unknown op ${o.op} at frame ${f}`);
    }
  };

  for (let f = 0; f < scroll.frames; f++) {
    applyOps(f);
    for (const e of editsAt.get(f) ?? []) applyEdit(e);
    const st = scroll.steps[f];
    if (!st) throw new Error(`scroll has no step for frame ${f} (frames=${scroll.frames}, steps=${scroll.steps.length})`);
    ex.hua_player_step(p, w, st.keys, st.lookDX, st.lookDY, st.dt);
    const [px, , pz] = playerPos(p);
    ex.hua_world_set_player(w, px | 0, pz | 0);
    for (let t = 0; t < st.ticks; t++) {
      ex.hua_tick(w, 1);
      tickCount++;
    }
    drainEvents(w);
    for (const s of streamsAt.get(f) ?? []) streamN(view, w, px, pz, s.reach, s.calls);
  }
  // Edits/ops recorded after the last frame (a Book export between frames
  // seals exactly these): they are in the live hash, so they apply here.
  for (const [f, list] of opsAt) if (f >= scroll.frames) for (const e of list) {
    if (e.op === OP_TOGGLE_FLY) ex.hua_player_toggle_fly(p);
    else if (e.op === OP_RESPAWN) ex.hua_player_respawn(p, w);
  }
  for (const [f, list] of editsAt) if (f >= scroll.frames) for (const e of list) applyEdit(e);

  if (tickCount !== scroll.ticks) {
    throw new Error(`tick count ${tickCount} does not match scroll header (${scroll.ticks})`);
  }
  return { stateHash: u64(ex.hua_state_hash(w)), playerHash: u64(ex.hua_player_state_hash(p)) };
}

function verify(scroll, label, report = true) {
  const t0 = Date.now();
  const got = replay(scroll);
  const okState = got.stateHash === scroll.stateHash;
  const okPlayer = got.playerHash === scroll.playerHash;
  if (report) {
    check(okState, `${label}: state hash ${hashHex(got.stateHash)}${okState ? '' : ` != sealed ${hashHex(scroll.stateHash)}`}`);
    check(okPlayer, `${label}: player hash ${hashHex(got.playerHash)}${okPlayer ? '' : ` != sealed ${hashHex(scroll.playerHash)}`}`);
  } else if (!okState || !okPlayer) {
    console.log(`  (${label} diverged as expected: state ${hashHex(got.stateHash)}, player ${hashHex(got.playerHash)})`);
  }
  console.log(`  (${label} replayed in ${((Date.now() - t0) / 1000).toFixed(1)}s)`);
  return okState && okPlayer;
}

// ------------------------------------------------------------ main
const fileArg = process.argv[2];
if (fileArg) {
  const bytes = new Uint8Array(readFileSync(fileArg));
  let scroll;
  try {
    scroll = decodeScroll(bytes);
  } catch (err) {
    console.log(`FAIL  ${fileArg}: ${err.message}`);
    process.exit(1);
  }
  console.log(`${fileArg}: seed ${scroll.seed}, ${scroll.frames} frames, ${scroll.ticks} ticks, ${bytes.length} bytes`);
  verify(scroll, 'exported scroll');
} else {
  const recorded = recordSession();
  const bytes = encodeScroll(recorded);
  if (process.env.HUA_SCROLL_OUT) {
    writeFileSync(process.env.HUA_SCROLL_OUT, bytes);
    console.log(`wrote ${process.env.HUA_SCROLL_OUT} (${bytes.length} bytes)`);
  }
  const decoded = decodeScroll(bytes);
  check(decoded.stateHash === recorded.stateHash && decoded.playerHash === recorded.playerHash
    && decoded.steps.length === recorded.steps.length && decoded.edits.length === recorded.edits.length,
    `HUS1 round-trip (${bytes.length} bytes for ${recorded.frames} frames)`);
  // The zero-frame export (Book opened before the first tick): seal right
  // after boot and demand the replay's boot lands on the same hashes.
  {
    const w = ex.hua_world_new(777001);
    const p = ex.hua_player_new(w);
    const view = ex.hua_view_new();
    boot(w, p, view);
    const empty = {
      seed: 777001, ticks: 0, frames: 0, steps: [], edits: [], streams: [], ops: [],
      stateHash: u64(ex.hua_state_hash(w)), playerHash: u64(ex.hua_player_state_hash(p)),
    };
    verify(decodeScroll(encodeScroll(empty)), 'empty scroll');
  }
  if (verify(decoded, 'replay')) {
    // Teeth: swing the gaze half a radian on the final frame. Mid-session
    // mutations can be absorbed (a respawn resyncs position and velocity);
    // a last-frame look cannot — yaw is folded into the player hash and
    // nothing runs after it to heal the difference.
    const tampered = structuredClone(decoded);
    tampered.steps[tampered.steps.length - 1].lookDX += 0.5;
    let caught = false;
    try {
      caught = !verify(tampered, 'tampered replay', false);
    } catch {
      caught = true; // a throw is also a refusal, just less precise
    }
    check(caught, 'tampered step is caught (hash mismatch)');
  }
}

console.log(fail === 0 ? 'REPLAY OK' : `REPLAY FAIL (${fail})`);
process.exit(fail === 0 ? 0 : 1);
