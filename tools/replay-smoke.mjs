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

/** Call the real validator, including the empty-input non-null-pointer rule. */
function declareInWorld(w, source, legacyNames = false) {
  const bytes = new TextEncoder().encode(source);
  const cap = Math.max(1, bytes.length);
  const ptr = ex.hua_alloc(cap);
  new Uint8Array(ex.memory.buffer, ptr, cap).set(bytes);
  const declare = legacyNames ? ex.hua_declare_matter_legacy_names : ex.hua_declare_matter;
  if (typeof declare !== 'function') throw new Error('kernel declaration compatibility export is missing');
  const id = declare(w, ptr, bytes.length);
  ex.hua_free(ptr, cap);
  return id;
}

function declarationSource(w, index) {
  const needed = ex.hua_world_declaration_source(w, index, 0, 0);
  if (needed < 0) return null;
  if (needed === 0) return '';
  const ptr = ex.hua_alloc(needed);
  const written = ex.hua_world_declaration_source(w, index, ptr, needed);
  const source = written === needed
    ? new TextDecoder().decode(new Uint8Array(ex.memory.buffer, ptr, needed))
    : null;
  ex.hua_free(ptr, needed);
  return source;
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

// ------------------------------------------------------------ session B: declarations
/**
 * A separate, deliberately small HUS2 fixture. The established HUS1 session
 * above remains byte-for-byte and hash-for-hash unchanged. The default case has
 * a declaration and declared edit as trailing records at frame zero; the framed
 * case adds a real step/tick/stream and a second declaration/edit after it.
 * Sequence numbers make each declaration precede the edit that uses its id.
 */
function recordDeclarationSession(
  withFrame = false,
  legacy = false,
  name = 'forge-replay-solid',
  legacyNames = false,
) {
  const SEED = 777002;
  const w = legacy ? ex.hua_world_new_legacy(SEED) : ex.hua_world_new(SEED);
  if (!w) throw new Error('declaration fixture world allocation failed');
  const p = ex.hua_player_new(w);
  const view = ex.hua_view_new();
  boot(w, p, view);

  const source = `name = ${name}\n`
    + 'kind = solid\n'
    + 'solid = true\n'
    + 'opaque = true\n'
    + 'hardness = 90\n'
    + 'conductivity = 0\n'
    + 'heat_capacity = 128\n'
    + 'emissive = 0\n'
    + 'flammable = 0\n';
  const id = declareInWorld(w, source, legacyNames);
  if (id < 0 || declarationSource(w, 0) !== source) {
    throw new Error(`declaration fixture was refused or not canonical (id ${id})`);
  }

  // Use the player's resident spawn column. No unrecorded ensure_chunk call is
  // needed, and replay performs the same place + relight operations.
  const [px, py, pz] = playerPos(p);
  const x = Math.floor(px), y = Math.floor(py), z = Math.floor(pz);
  ex.hua_place_block(w, x, y, z, id);
  ex.hua_relight(w, Math.floor(x / 16), Math.floor(y / 16), Math.floor(z / 16));
  const placed = ex.hua_get_block(w, x, y, z);
  if (placed !== id) throw new Error(`declaration fixture could not place id ${id} (got ${placed})`);

  const declarations = [{ tick: 0, frame: 0, seq: 0, id, source }];
  const edits = [{ tick: 0, frame: 0, x, y, z, id: placed, seq: 1 }];
  const steps = [], streams = [];
  let ticks = 0, frames = 0;
  if (withFrame) {
    // The first declaration and edit precede a real recorded frame. Replay must
    // apply them before the step and its tick, not merely at seal time.
    const step = { keys: 0, lookDX: 0, lookDY: 0, dt: 0, ticks: 1 };
    ex.hua_player_step(p, w, step.keys, step.lookDX, step.lookDY, step.dt);
    const [sx, , sz] = playerPos(p);
    ex.hua_world_set_player(w, sx | 0, sz | 0);
    ex.hua_tick(w, 1);
    drainEvents(w);
    steps.push(step);
    ticks = 1;
    frames = 1;
    const [vx, , vz] = playerPos(p);
    const calls = streamN(view, w, vx, vz, 1, 1);
    streams.push({ frame: 0, calls, reach: 1 });

    // A second declaration and edit are trailing records at frame one. Their
    // sequence numbers put them after the first frame's stream and tick.
    const source2 = `name = ${name}-two\n`
      + 'kind = solid\n'
      + 'solid = true\n'
      + 'opaque = true\n'
      + 'hardness = 91\n'
      + 'conductivity = 0\n'
      + 'heat_capacity = 128\n'
      + 'emissive = 0\n'
      + 'flammable = 0\n';
    const id2 = declareInWorld(w, source2);
    if (id2 !== id + 1 || declarationSource(w, 1) !== source2) {
      throw new Error(`second declaration fixture was refused or not canonical (id ${id2})`);
    }
    declarations.push({ tick: 1, frame: 1, seq: 2, id: id2, source: source2 });
    const [tx, ty, tz] = playerPos(p);
    const x2 = Math.floor(tx), y2 = Math.floor(ty) + 1, z2 = Math.floor(tz);
    ex.hua_place_block(w, x2, y2, z2, id2);
    ex.hua_relight(w, Math.floor(x2 / 16), Math.floor(y2 / 16), Math.floor(z2 / 16));
    const placed2 = ex.hua_get_block(w, x2, y2, z2);
    if (placed2 !== id2) throw new Error(`second declaration fixture could not place id ${id2}`);
    edits.push({ tick: 1, frame: 1, x: x2, y: y2, z: z2, id: placed2, seq: 3 });
  }

  return {
    seed: SEED,
    ticks,
    frames,
    steps,
    edits,
    streams,
    ops: [],
    declarations,
    stateHash: u64(ex.hua_state_hash(w)),
    playerHash: u64(ex.hua_player_state_hash(p)),
  };
}

// V10's declaration-aware fixture is deliberately separate from the established
// solid-row seals above. It carries a canonical truth table through the same
// HUS2 encoder and real replay validator used by the Book.
function recordProgramSession() {
  const SEED = 777006;
  const w = ex.hua_world_new(SEED);
  const p = ex.hua_player_new(w);
  const view = ex.hua_view_new();
  boot(w, p, view);
  const source = 'name = replay-process\n'
    + 'kind = program\n'
    + 'solid = false\n'
    + 'opaque = false\n'
    + 'hardness = 0\n'
    + 'conductivity = 0\n'
    + 'heat_capacity = 128\n'
    + 'emissive = 0\n'
    + 'flammable = 0\n'
    + 'table = 0,0,0,0,0,0,0,1\n';
  const id = declareInWorld(w, source);
  if (id < 0 || declarationSource(w, 0) !== source) {
    throw new Error(`PROGRAM replay fixture was refused or not canonical (id ${id})`);
  }
  const [px, py, pz] = playerPos(p);
  const x = Math.floor(px), y = Math.floor(py), z = Math.floor(pz);
  ex.hua_place_block(w, x, y, z, id);
  ex.hua_relight(w, Math.floor(x / 16), Math.floor(y / 16), Math.floor(z / 16));
  if (ex.hua_get_block(w, x, y, z) !== id) throw new Error('PROGRAM replay fixture could not be placed');
  return {
    seed: SEED, ticks: 0, frames: 0, steps: [], streams: [], ops: [],
    declarations: [{ tick: 0, frame: 0, seq: 0, id, source }],
    edits: [{ tick: 0, frame: 0, x, y, z, id, seq: 1 }],
    stateHash: u64(ex.hua_state_hash(w)),
    playerHash: u64(ex.hua_player_state_hash(p)),
  };
}

// Test-only conversion of a record made on the old table to the original
// unmarked HUS2 container. The record layout is identical; only the new layout
// flag is cleared, so this fixture exercises the bytes an old exporter wrote.
function legacyHus2Bytes(scroll) {
  const bytes = encodeScroll(scroll);
  if (String.fromCharCode(...bytes.slice(0, 4)) !== 'HUS2') {
    throw new Error('legacy fixture did not encode as HUS2');
  }
  bytes[5] = 0;
  bytes[6] = 0;
  bytes[7] = 0;
  return bytes;
}

// ------------------------------------------------------------ replay
function replay(scroll) {
  const declarations = scroll.declarations ?? [];
  const hus2 = scroll.format === 2 || declarations.length > 0;
  // Unmarked HUS2 predates SELECT and used a 35-row table. New encoders mark
  // the current layout; the id-based fallback also supports raw legacy fixtures.
  const legacyHus2 = hus2 && (scroll.declarationLayout === 1
    || (scroll.declarationLayout === undefined && declarations.length > 0 && declarations[0].id === 35));
  const w = legacyHus2 ? ex.hua_world_new_legacy(scroll.seed) : ex.hua_world_new(scroll.seed);
  if (!w) throw new Error('replay world allocation failed');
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
  const declarationsAt = byFrame(declarations);
  const opsAt = byFrame(scroll.ops);
  const editsAt = byFrame(scroll.edits);
  const streamsAt = byFrame(scroll.streams);
  // HUS1 was sealed against the original 35 built-in rows. In particular, id
  // 35 was an invalid undeclared id then and must not become SELECT now. HUS2
  // carries its layout marker and declaration sequence.

  let tickCount = 0;
  const applyEdit = (e) => {
    // Declarations can grow the HUS2 table between events, so read the limit
    // at each edit rather than capturing the boot-time row count.
    const idLimit = hus2 ? ex.hua_world_block_count(w) : 35;
    if (!Number.isInteger(e.id) || e.id < 0 || e.id >= idLimit) {
      throw new Error(`replay refused unknown material id ${e.id}`);
    }
    if (e.tick !== tickCount) {
      throw new Error(`edit tick stamp ${e.tick} but replay is at tick ${tickCount} (frame ${e.frame})`);
    }
    ex.hua_place_block(w, e.x, e.y, e.z, e.id);
    ex.hua_relight(w, Math.floor(e.x / 16), Math.floor(e.y / 16), Math.floor(e.z / 16));
  };
  const applyOp = (o, f) => {
    if (o.op === OP_TOGGLE_FLY) ex.hua_player_toggle_fly(p);
    else if (o.op === OP_RESPAWN) ex.hua_player_respawn(p, w);
    else throw new Error(`unknown op ${o.op} at frame ${f}`);
  };
  const applyOps = (f) => {
    for (const o of opsAt.get(f) ?? []) applyOp(o, f);
  };
  const applyDeclaration = (d) => {
    if (d.tick !== tickCount) {
      throw new Error(`declaration tick stamp ${d.tick} but replay is at tick ${tickCount} (frame ${d.frame})`);
    }
    if (!Number.isInteger(d.id) || d.id < 0) throw new Error(`invalid declaration id ${d.id}`);
    const id = declareInWorld(w, d.source, !legacyHus2 && scroll.legacyNames === true);
    if (id !== d.id) {
      throw new Error(`declaration returned id ${id}, expected ${d.id}`);
    }
    const index = ex.hua_world_declaration_count(w) - 1;
    if (declarationSource(w, index) !== d.source) {
      throw new Error(`declaration at frame ${d.frame} is not the kernel's canonical source`);
    }
  };
  const applyHus2Events = (f) => {
    const events = [
      ...(declarationsAt.get(f) ?? []).map((record) => ({ kind: 'declaration', record })),
      ...(opsAt.get(f) ?? []).map((record) => ({ kind: 'op', record })),
      ...(editsAt.get(f) ?? []).map((record) => ({ kind: 'edit', record })),
    ];
    for (const event of events) {
      if (!Number.isInteger(event.record.seq) || event.record.seq < 0) {
        throw new Error(`HUS2 ${event.kind} at frame ${f} has no valid sequence`);
      }
    }
    events.sort((a, b) => a.record.seq - b.record.seq);
    for (const event of events) {
      if (event.kind === 'declaration') applyDeclaration(event.record);
      else if (event.kind === 'op') applyOp(event.record, f);
      else applyEdit(event.record);
    }
  };
  const applyEvents = (f) => {
    if (hus2) applyHus2Events(f);
    else {
      // HUS1 has no declaration or sequence section; retain its original order.
      applyOps(f);
      for (const e of editsAt.get(f) ?? []) applyEdit(e);
    }
  };

  for (let f = 0; f < scroll.frames; f++) {
    applyEvents(f);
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
  if (hus2) {
    // Declarations, edits and ops recorded after the last frame share one
    // sequence space, so apply them in their actual live order.
    const trailingFrames = [...new Set([...declarationsAt.keys(), ...opsAt.keys(), ...editsAt.keys()])]
      .sort((a, b) => a - b);
    for (const f of trailingFrames) if (f >= scroll.frames) applyHus2Events(f);
  } else {
    // Edits/ops recorded after the last frame (a Book export between frames
    // seals exactly these): they are in the live hash, so they apply here.
    for (const [f, list] of opsAt) if (f >= scroll.frames) for (const e of list) applyOp(e, f);
    for (const [f, list] of editsAt) if (f >= scroll.frames) for (const e of list) applyEdit(e);
  }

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
  // Pin the original HUS1 byte layout independently of the current encoder's
  // own round-trip. This fixture covers every HUS1 record type.
  {
    const legacy = {
      seed: 1, ticks: 1, frames: 1,
      steps: [{ keys: 5, lookDX: -2, lookDY: 3, dt: 1 / 12, ticks: 1 }],
      edits: [{ tick: 0, frame: 0, x: -1, y: 80, z: 2, id: 1 }],
      streams: [{ frame: 0, calls: 1, reach: 2 }],
      ops: [{ frame: 0, op: OP_TOGGLE_FLY }],
      stateHash: 0x0123456789abcdefn, playerHash: 0xfedcba9876543210n,
    };
    const expected = '485553310100000001000000010000000100000001000000010000000100000001000000'
      + 'efcdab89674523011032547698badcfe05000000807be1ffc0c62d0085450100010000000000000000'
      + '000000ffffffff5000000002000000010000000000000001000000020000000000000001000000';
    check(Buffer.from(encodeScroll(legacy)).toString('hex') === expected,
      'built-in-only HUS1 bytes remain byte-for-byte compatible');
  }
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
  // SELECT is a new built-in id, so a declaration-free SELECT edit cannot use
  // the old HUS1 id space. Keep it in ordered HUS2 instead of silently writing
  // an ambiguous legacy container.
  {
    const seed = 777003;
    const w = ex.hua_world_new(seed);
    const p = ex.hua_player_new(w);
    const view = ex.hua_view_new();
    boot(w, p, view);
    const [px, py, pz] = playerPos(p);
    const x = Math.floor(px), y = Math.floor(py), z = Math.floor(pz);
    ex.hua_place_block(w, x, y, z, 35);
    ex.hua_relight(w, Math.floor(x / 16), Math.floor(y / 16), Math.floor(z / 16));
    if (ex.hua_get_block(w, x, y, z) !== 35) throw new Error('SELECT fixture could not be placed');
    const selected = {
      seed, ticks: 0, frames: 0, steps: [], streams: [], ops: [],
      edits: [{ tick: 0, frame: 0, x, y, z, id: 35, seq: 0 }],
      stateHash: u64(ex.hua_state_hash(w)), playerHash: u64(ex.hua_player_state_hash(p)),
    };
    const bytes = encodeScroll(selected);
    const decodedSelect = decodeScroll(bytes);
    check(String.fromCharCode(...bytes.slice(0, 4)) === 'HUS2'
      && decodedSelect.format === 2 && decodedSelect.declarations.length === 0
      && decodedSelect.edits[0].id === 35 && decodedSelect.edits[0].seq === 0,
    'SELECT-only scroll uses ordered HUS2');
    verify(decodedSelect, 'SELECT-only replay');
  }

  // Pre-V9 HUS2 used id 35 for its first declaration. Keep that old table and
  // its seal intact instead of reinterpreting id 35 as built-in SELECT.
  {
    const legacy = recordDeclarationSession(false, true);
    const legacyBytes = legacyHus2Bytes(legacy);
    const legacyDecoded = decodeScroll(legacyBytes);
    check(legacyDecoded.declarationLayout === 1
      && legacyDecoded.declarations[0].id === 35 && legacyDecoded.edits[0].id === 35,
    'unmarked HUS2 retains the legacy declaration id space');
    check(Buffer.from(encodeScroll(legacyDecoded)).equals(legacyBytes),
      'legacy HUS2 re-encoding preserves its unmarked layout');
    verify(legacyDecoded, 'legacy HUS2 declaration replay');
    check(legacy.stateHash === 0x3c7b51c04f3160b1n
      && legacy.playerHash === 0x71141cfcaf692a1fn,
    'legacy HUS2 zero-frame seal remains byte-for-byte reproducible');

    const legacyFramed = recordDeclarationSession(true, true);
    const legacyFramedDecoded = decodeScroll(legacyHus2Bytes(legacyFramed));
    check(legacyFramedDecoded.declarations.map((d) => d.id).join(',') === '35,36'
      && legacyFramedDecoded.edits.map((e) => e.id).join(',') === '35,36'
      && legacyFramed.stateHash === 0x6487360206168170n
      && legacyFramed.playerHash === 0xb90291f67947efa9n,
    'legacy HUS2 framed declaration ids and seal remain compatible');
    verify(legacyFramedDecoded, 'legacy framed HUS2 declaration replay');

    const legacyReserved = recordDeclarationSession(false, true, 'mux');
    const legacyReservedDecoded = decodeScroll(legacyHus2Bytes(legacyReserved));
    check(legacyReservedDecoded.declarationLayout === 1
      && legacyReservedDecoded.declarations[0].id === 35,
    'legacy reserved-name HUS2 keeps its old declaration id');
    verify(legacyReservedDecoded, 'legacy reserved-name HUS2 replay');

    // A migrated HUA world can legitimately carry the old reserved name. Mark
    // that exception on new HUS2 while leaving ordinary authoring untouched.
    const currentReserved = recordDeclarationSession(false, false, 'select', true);
    const currentReservedDecoded = decodeScroll(encodeScroll(currentReserved));
    check(currentReservedDecoded.declarationLayout === 2
      && currentReservedDecoded.legacyNames === true
      && currentReservedDecoded.declarations[0].id === 36,
    'current HUS2 marks only the legacy-name import');
    verify(currentReservedDecoded, 'current legacy-name HUS2 replay');
    const fresh = ex.hua_world_new(777005);
    check(declareInWorld(fresh, currentReserved.declarations[0].source) < 0,
      'normal declaration authoring still refuses a reserved legacy name');
    ex.hua_world_free(fresh);
  }

  // A separate declaration-aware fixture proves HUS2 carriage and replay without
  // moving the established built-in-only HUS1 session or its sealed hashes.
  {
    const declared = recordDeclarationSession();
    const declaredBytes = encodeScroll(declared);
    const declaredDecoded = decodeScroll(declaredBytes);
    check(String.fromCharCode(...declaredBytes.slice(0, 4)) === 'HUS2'
      && declaredDecoded.format === 2
      && declaredDecoded.declarations.length === 1
      && declaredDecoded.edits[0].id === declared.declarations[0].id,
    `HUS2 declaration round-trip (${declaredBytes.length} bytes)`);
    verify(declaredDecoded, 'declaration replay');

    const framed = recordDeclarationSession(true);
    const framedDecoded = decodeScroll(encodeScroll(framed));
    check(framedDecoded.frames === 1 && framedDecoded.ticks === 1
      && framedDecoded.declarations.length === 2 && framedDecoded.edits.length === 2,
    'HUS2 framed declaration round-trip');
    verify(framedDecoded, 'framed declaration replay');

    const withoutDeclaration = structuredClone(declaredDecoded);
    withoutDeclaration.declarations = [];
    let refused = false;
    try {
      replay(withoutDeclaration);
    } catch (err) {
      refused = String(err.message).includes('unknown material id');
    }
    check(refused, 'HUS2 replay refuses a declared edit when its declaration is absent');

    const wrongOrder = structuredClone(declaredDecoded);
    wrongOrder.declarations[0].seq = 1;
    wrongOrder.edits[0].seq = 0;
    let orderRefused = false;
    try {
      replay(wrongOrder);
    } catch (err) {
      orderRefused = String(err.message).includes('unknown material id');
    }
    check(orderRefused, 'HUS2 sequence order cannot place matter before its declaration exists');

    const tamperedDeclaration = structuredClone(declaredDecoded);
    tamperedDeclaration.declarations[0].source = tamperedDeclaration.declarations[0].source
      .replace('hardness = 90', 'hardness = 91');
    let declarationDiverged = false;
    try {
      declarationDiverged = !verify(tamperedDeclaration, 'tampered declaration', false);
    } catch {
      declarationDiverged = true;
    }
    check(declarationDiverged, 'a tampered declaration is caught by the sealed state hash');
  }
  // V10 truth tables use the same canonical HUS2 declaration path. Keep this
  // fixture separate so the established solid-row and legacy seals stay fixed.
  {
    const program = recordProgramSession();
    const programBytes = encodeScroll(program);
    const programDecoded = decodeScroll(programBytes);
    check(String.fromCharCode(...programBytes.slice(0, 4)) === 'HUS2'
      && programDecoded.declarations.length === 1
      && programDecoded.declarations[0].source.includes('kind = program\n')
      && programDecoded.declarations[0].source.includes('table = 0,0,0,0,0,0,0,1\n'),
    'PROGRAM HUS2 carries its canonical data table');
    verify(programDecoded, 'PROGRAM HUS2 replay');

    const changedTable = structuredClone(programDecoded);
    changedTable.declarations[0].source = changedTable.declarations[0].source
      .replace('table = 0,0,0,0,0,0,0,1', 'table = 0,1,1,1,1,1,1,1');
    let tableDiverged = false;
    try {
      tableDiverged = !verify(changedTable, 'changed PROGRAM table', false);
    } catch {
      tableDiverged = true;
    }
    check(tableDiverged, 'changing a declared PROGRAM table changes the sealed replay state');

    const unknownOpcode = structuredClone(programDecoded);
    unknownOpcode.declarations[0].source = unknownOpcode.declarations[0].source
      .replace('table = 0,0,0,0,0,0,0,1', 'table = 0,0,0,0,0,0,0,3');
    let opcodeRefused = false;
    try {
      replay(unknownOpcode);
    } catch {
      opcodeRefused = true;
    }
    check(opcodeRefused, 'HUS2 replay refuses an unknown PROGRAM opcode');
  }

  // The old HUS1 table ended at id 34. Id 35 was not an undeclared built-in
  // then; it must not acquire SELECT's meaning when an old scroll is replayed.
  {
    let refused = false;
    try {
      replay({
        seed: 777001, ticks: 0, frames: 0, steps: [], streams: [], ops: [],
        edits: [{ tick: 0, frame: 0, x: 0, y: 80, z: 0, id: 35 }],
        stateHash: 0n, playerHash: 0n,
      });
    } catch (err) {
      refused = String(err.message).includes('unknown material id');
    }
    check(refused, 'legacy HUS1 refuses undeclared id 35');
  }
  // A scroll without declaration records cannot silently place an unknown id.
  // HUS1 remains a hard refusal for ids outside the built-in table.
  {
    let refused = false;
    try {
      replay({
        seed: 777001, ticks: 0, frames: 0, steps: [], streams: [], ops: [],
        edits: [{ tick: 0, frame: 0, x: 0, y: 80, z: 0, id: 200 }],
        stateHash: 0n, playerHash: 0n,
      });
    } catch (err) {
      refused = String(err.message).includes('unknown material id');
    }
    check(refused, 'replay refuses an unknown material id');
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
