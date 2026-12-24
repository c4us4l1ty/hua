// The HUS1 transformation-scroll container (DECISIONS D21). Plain JS on
// purpose: the game (scroll.ts) and the headless verifier
// (tools/replay-smoke.mjs) share this one implementation, so the bytes the
// Book exports are exactly the bytes the tool replays. The module above
// this paragraph is the format spec; if it changes, the version byte does.
//
// Layout (all little-endian):
//   header, 52 bytes:
//     0  magic "HUS1"
//     4  version u8 (= 1), 5..7 reserved zero
//     8  seed u32            the world the session began from
//     12 ticks u32           total ticks at seal (= sum of step ticks)
//     16 frames u32          frames stepped (= steps.length)
//     20 nSteps, 24 nEdits, 28 nStreams, 32 nOps (u32 each)
//     36 stateHash u64       hua_state_hash at seal
//     44 playerHash u64      hua_player_state_hash at seal
//   steps, 20 bytes each:
//     keys u32, lookDX i32 (micro-radians), lookDY i32, dtUs u32, ticks u32
//     (ticks run during that frame — the one scheduling decision replay
//     refuses to re-derive, since the live accumulator floats)
//   edits, 24 bytes each:
//     tick u32, frame u32, x i32, y i32, z i32, id u32
//     (the resulting block id: a dig records 0, a place the placed id;
//     tick/frame are the counters when the edit was made, between frames)
//   streams, 12 bytes each:
//     frame u32, calls u32, reach i32
//     (hua_view_stream calls that frame, then one evict at the same reach —
//     residency is part of the hashed state, so it is part of the scroll)
//   ops, 8 bytes each:
//     frame u32, op u32   (1 = toggle fly, 2 = respawn; applied before the
//     step of that frame, in recorded order, as are same-frame edits)

/** Quantization: look deltas to micro-radians, frame dt to micro-seconds. */
const LOOK_Q = 1e6;
const DT_Q = 1e6;

export const OP_TOGGLE_FLY = 1;
export const OP_RESPAWN = 2;

const MAGIC = [0x48, 0x55, 0x53, 0x31]; // "HUS1"
const VERSION = 1;
const HEADER_LEN = 52;

/**
 * @typedef {{keys:number, lookDX:number, lookDY:number, dt:number, ticks:number}} StepInput
 * @typedef {{tick:number, frame:number, x:number, y:number, z:number, id:number}} EditRecord
 * @typedef {{frame:number, calls:number, reach:number}} StreamRecord
 * @typedef {{frame:number, op:number}} OpRecord
 * @typedef {{seed:number, ticks:number, frames:number, steps:StepInput[],
 *   edits:EditRecord[], streams:StreamRecord[], ops:OpRecord[],
 *   stateHash:bigint, playerHash:bigint}} ScrollData
 */

/** Serialize a sealed scroll into the HUS1 container. */
export function encodeScroll(s) {
  const out = [];
  const w32 = (v) => out.push(v & 0xff, (v >>> 8) & 0xff, (v >>> 16) & 0xff, (v >>> 24) & 0xff);
  const w64 = (v) => {
    let x = BigInt.asUintN(64, v);
    for (let i = 0; i < 8; i++) {
      out.push(Number(x & 0xffn));
      x >>= 8n;
    }
  };
  out.push(...MAGIC, VERSION, 0, 0, 0);
  w32(s.seed);
  w32(s.ticks);
  w32(s.frames);
  w32(s.steps.length);
  w32(s.edits.length);
  w32(s.streams.length);
  w32(s.ops.length);
  w64(s.stateHash);
  w64(s.playerHash);
  for (const st of s.steps) {
    w32(st.keys | 0);
    w32(Math.round(st.lookDX * LOOK_Q) | 0);
    w32(Math.round(st.lookDY * LOOK_Q) | 0);
    w32(Math.round(st.dt * DT_Q) | 0);
    w32(st.ticks | 0);
  }
  for (const e of s.edits) {
    w32(e.tick);
    w32(e.frame);
    w32(e.x | 0);
    w32(e.y | 0);
    w32(e.z | 0);
    w32(e.id | 0);
  }
  for (const r of s.streams) {
    w32(r.frame);
    w32(r.calls);
    w32(r.reach | 0);
  }
  for (const r of s.ops) {
    w32(r.frame);
    w32(r.op);
  }
  return new Uint8Array(out);
}

/** Parse a HUS1 scroll. Throws with a plain message on anything malformed. */
export function decodeScroll(bytes) {
  if (bytes.length < HEADER_LEN) throw new Error('scroll too short');
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const magic = bytes[0] === MAGIC[0] && bytes[1] === MAGIC[1] && bytes[2] === MAGIC[2] && bytes[3] === MAGIC[3];
  if (!magic) throw new Error('not a HUS1 scroll');
  if (bytes[4] !== VERSION) throw new Error(`scroll version ${bytes[4]} is not supported`);
  let p = 8;
  const r32 = () => {
    const v = dv.getUint32(p, true);
    p += 4;
    return v;
  };
  const ri32 = () => {
    const v = dv.getInt32(p, true);
    p += 4;
    return v;
  };
  const r64 = () => {
    let v = 0n;
    for (let i = 0; i < 8; i++) {
      v |= BigInt(bytes[p + i]) << BigInt(8 * i);
    }
    p += 8;
    return v;
  };
  const seed = r32();
  const ticks = r32();
  const frames = r32();
  const nSteps = r32();
  const nEdits = r32();
  const nStreams = r32();
  const nOps = r32();
  const stateHash = r64();
  const playerHash = r64();
  const expect = HEADER_LEN + nSteps * 20 + nEdits * 24 + nStreams * 12 + nOps * 8;
  if (bytes.length !== expect) {
    throw new Error(`scroll length ${bytes.length} does not match its counts (${expect})`);
  }
  const steps = [];
  for (let i = 0; i < nSteps; i++) {
    steps.push({ keys: r32(), lookDX: ri32() / LOOK_Q, lookDY: ri32() / LOOK_Q, dt: r32() / DT_Q, ticks: r32() });
  }
  const edits = [];
  for (let i = 0; i < nEdits; i++) {
    edits.push({ tick: r32(), frame: r32(), x: ri32(), y: ri32(), z: ri32(), id: r32() });
  }
  const streams = [];
  for (let i = 0; i < nStreams; i++) {
    streams.push({ frame: r32(), calls: r32(), reach: ri32() });
  }
  const ops = [];
  for (let i = 0; i < nOps; i++) {
    ops.push({ frame: r32(), op: r32() });
  }
  // Structural invariants every honest seal satisfies (the recorder cannot
  // produce anything else); rejecting here keeps failures precise.
  if (steps.length !== frames) {
    throw new Error(`scroll header says ${frames} frames but carries ${steps.length} steps`);
  }
  for (const s of streams) {
    if (s.calls < 1) throw new Error(`stream record at frame ${s.frame} has ${s.calls} calls (a frame always streams at least once)`);
    if (s.frame > frames) throw new Error(`stream record frame ${s.frame} beyond ${frames} frames`);
  }
  for (const e of edits) {
    if (e.frame > frames) throw new Error(`edit frame ${e.frame} beyond ${frames} frames`);
    if (e.tick > ticks) throw new Error(`edit tick ${e.tick} beyond ${ticks} total ticks`);
  }
  for (const o of ops) {
    if (o.frame > frames) throw new Error(`op frame ${o.frame} beyond ${frames} frames`);
  }
  return { seed, ticks, frames, steps, edits, streams, ops, stateHash, playerHash };
}

/** The canonical short form of a hash, as the Book and the tools print it. */
export function hashHex(h) {
  return h.toString(16).padStart(16, '0');
}
