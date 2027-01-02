// Transformation-scroll containers (DECISIONS D21, D58). Plain JS on purpose:
// the game (scroll.ts) and the headless verifier (tools/replay-smoke.mjs) share
// this one implementation, so the bytes the Book exports are exactly the bytes
// the tool replays.
//
// HUS1 is the original built-in-only format and is emitted byte-for-byte when
// there are no declarations and no edit uses the post-V8 id space (id 35+):
//   header, 52 bytes:
//     0 magic "HUS1"; 4 version u8 (= 1), 5..7 reserved zero
//     8 seed u32; 12 ticks u32; 16 frames u32
//     20 nSteps, 24 nEdits, 28 nStreams, 32 nOps (u32 each)
//     36 stateHash u64; 44 playerHash u64
//   steps, 20 bytes each: keys u32, lookDX i32, lookDY i32, dtUs u32, ticks u32
//   edits, 24 bytes each: tick u32, frame u32, x i32, y i32, z i32, id u32
//   streams, 12 bytes each: frame u32, calls u32, reach i32
//   ops, 8 bytes each: frame u32, op u32
//
// HUS2 adds declarations and an ordering sequence. It is emitted for declaration-
// bearing sessions, an explicit HUS2 request, or any edit using id 35+; the
// declaration count can therefore be zero for a SELECT-only session. Its header
// is 56 bytes:
//   0 magic "HUS2"; 4 version u8 (= 2), 5 layout flags, 6..7 reserved zero
//   8 seed, 12 ticks, 16 frames, 20 nSteps, 24 nEdits, 28 nStreams,
//   32 nOps, 36 nDeclarations (u32 each)
//   40 stateHash u64; 48 playerHash u64
// Sections follow in this order: steps (20 bytes), edits (28 bytes: the HUS1
// fields plus seq u32), streams (12 bytes), ops (12 bytes: frame, op, seq), then
// declarations. A declaration is 20 bytes plus UTF-8 source:
//   tick u32, frame u32, seq u32, expectedId u32, sourceLen u32, source bytes.
// seq is unique across declarations, edits and ops. Replay applies same-frame
// events in seq order, so a declaration precedes every later edit that uses its
// id. Source is canonical kernel source; the verifier still calls the real
// declaration validator (or its marked narrow legacy import), not the container.
// HUS2 byte 5 bit 0 marks the current 36-row id space; an unmarked header is
// the pre-V9 35-row layout. Bit 1 permits only the narrow legacy select/mux
// declaration-name import when a migrated world is replayed. New encoders set
// bit 0, so old unmarked scrolls and new current-layout scrolls are unambiguous.
//
// Quantization: look deltas to micro-radians, frame dt to micro-seconds.
const LOOK_Q = 1e6;
const DT_Q = 1e6;
// The on-disk length is u32. The kernel has no smaller declaration-language
// limit, so do not reject an otherwise valid declaration at an arbitrary 1 MiB.
const MAX_DECLARATION_BYTES = 0xffffffff;

export const OP_TOGGLE_FLY = 1;
export const OP_RESPAWN = 2;

const MAGIC1 = [0x48, 0x55, 0x53, 0x31]; // "HUS1"
const MAGIC2 = [0x48, 0x55, 0x53, 0x32]; // "HUS2"
const HEADER1_LEN = 52;
const HEADER2_LEN = 56;
const HUS2_LAYOUT_CURRENT = 0x01;
const HUS2_LEGACY_NAMES = 0x02;

function hasLegacyDeclarationName(source) {
  for (const raw of source.split('\n')) {
    const line = raw.split('#', 1)[0].trim();
    const at = line.indexOf('=');
    if (at >= 0 && line.slice(0, at).trim() === 'name') {
      const name = line.slice(at + 1).trim();
      if (name === 'select' || name === 'mux') return true;
    }
  }
  return false;
}

/**
 * @typedef {{keys:number, lookDX:number, lookDY:number, dt:number, ticks:number}} StepInput
 * @typedef {{tick:number, frame:number, x:number, y:number, z:number, id:number, seq?:number}} EditRecord
 * @typedef {{frame:number, calls:number, reach:number}} StreamRecord
 * @typedef {{frame:number, op:number, seq?:number}} OpRecord
 * @typedef {{tick:number, frame:number, seq:number, id:number, source:string}} DeclarationRecord
 * @typedef {{seed:number, ticks:number, frames:number, steps:StepInput[],
 *   edits:EditRecord[], streams:StreamRecord[], ops:OpRecord[],
 *   declarations?:DeclarationRecord[], format?:1|2,
 *   declarationLayout?:1|2, legacyNames?:boolean,
 *   stateHash:bigint, playerHash:bigint}} ScrollData
 */

function encodeHus1(s) {
  const out = [];
  const w32 = (v) => out.push(v & 0xff, (v >>> 8) & 0xff, (v >>> 16) & 0xff, (v >>> 24) & 0xff);
  const w64 = (v) => {
    let x = BigInt.asUintN(64, v);
    for (let i = 0; i < 8; i++) {
      out.push(Number(x & 0xffn));
      x >>= 8n;
    }
  };
  out.push(...MAGIC1, 1, 0, 0, 0);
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

function encodeHus2(s, declarations) {
  const out = [];
  const w32 = (v) => out.push(v & 0xff, (v >>> 8) & 0xff, (v >>> 16) & 0xff, (v >>> 24) & 0xff);
  const w64 = (v) => {
    let x = BigInt.asUintN(64, v);
    for (let i = 0; i < 8; i++) {
      out.push(Number(x & 0xffn));
      x >>= 8n;
    }
  };
  const encoder = new TextEncoder();
  const sources = declarations.map((d) => {
    if (!Number.isInteger(d.seq) || d.seq < 0 || !Number.isInteger(d.id) || d.id < 0 || typeof d.source !== 'string') {
      throw new Error('HUS2 declaration needs seq, a nonnegative id, and source text');
    }
    const bytes = encoder.encode(d.source);
    if (bytes.length === 0 || bytes.length > MAX_DECLARATION_BYTES) {
      throw new Error('HUS2 declaration source has an invalid length');
    }
    return bytes;
  });
  const sequences = new Set();
  const sequence = (value, label) => {
    if (!Number.isInteger(value) || value < 0) throw new Error(`HUS2 ${label} needs a nonnegative seq`);
    if (sequences.has(value)) throw new Error(`HUS2 duplicate event seq ${value}`);
    sequences.add(value);
  };
  for (const d of declarations) sequence(d.seq, 'declaration');
  for (const e of s.edits) sequence(e.seq, 'edit');
  for (const o of s.ops) sequence(o.seq, 'op');

  const legacyLayout = s.declarationLayout === 1;
  const legacyNames = legacyLayout
    ? s.legacyNames === true
    : s.legacyNames === true || declarations.some((d) => hasLegacyDeclarationName(d.source));
  const flags = (legacyLayout ? 0 : HUS2_LAYOUT_CURRENT)
    | (legacyNames ? HUS2_LEGACY_NAMES : 0);
  out.push(...MAGIC2, 2, flags, 0, 0);
  w32(s.seed);
  w32(s.ticks);
  w32(s.frames);
  w32(s.steps.length);
  w32(s.edits.length);
  w32(s.streams.length);
  w32(s.ops.length);
  w32(declarations.length);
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
    w32(e.seq);
  }
  for (const r of s.streams) {
    w32(r.frame);
    w32(r.calls);
    w32(r.reach | 0);
  }
  for (const r of s.ops) {
    w32(r.frame);
    w32(r.op);
    w32(r.seq);
  }
  declarations.forEach((d, i) => {
    const bytes = sources[i];
    w32(d.tick);
    w32(d.frame);
    w32(d.seq);
    w32(d.id);
    w32(bytes.length);
    for (const byte of bytes) out.push(byte);
  });
  return new Uint8Array(out);
}

/** Serialize a sealed scroll without moving the old built-in-only HUS1 bytes. */
export function encodeScroll(s) {
  const declarations = s.declarations ?? [];
  // HUS1 predates SELECT. A declaration-free session containing id 35 or a
  // later id needs HUS2's explicit id space and event ordering instead of
  // silently acquiring a new meaning in an old container.
  const needsHus2 = s.format === 2 || declarations.length > 0
    || s.edits.some((edit) => edit.id >= 35);
  return needsHus2 ? encodeHus2(s, declarations) : encodeHus1(s);
}

/** Parse a HUS1 or HUS2 scroll. Throws with a plain message on malformed input. */
export function decodeScroll(bytes) {
  if (bytes.length < 8) throw new Error('scroll too short');
  const magic1 = bytes[0] === MAGIC1[0] && bytes[1] === MAGIC1[1] && bytes[2] === MAGIC1[2] && bytes[3] === MAGIC1[3];
  const magic2 = bytes[0] === MAGIC2[0] && bytes[1] === MAGIC2[1] && bytes[2] === MAGIC2[2] && bytes[3] === MAGIC2[3];
  if (!magic1 && !magic2) throw new Error('not a HUS scroll');
  const format = magic2 ? 2 : 1;
  const layoutFlags = format === 2 ? bytes[5] : 0;
  const version = format === 2 ? 2 : 1;
  if (bytes[4] !== version) throw new Error(`scroll version ${bytes[4]} is not supported`);
  const headerLen = format === 2 ? HEADER2_LEN : HEADER1_LEN;
  if (bytes.length < headerLen) throw new Error('scroll header is truncated');
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let p = 8;
  const need = (n) => {
    if (!Number.isSafeInteger(n) || n < 0 || p + n > bytes.length) throw new Error('scroll is truncated');
  };
  const r32 = () => {
    need(4);
    const v = dv.getUint32(p, true);
    p += 4;
    return v;
  };
  const ri32 = () => {
    need(4);
    const v = dv.getInt32(p, true);
    p += 4;
    return v;
  };
  const r64 = () => {
    need(8);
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
  const nDeclarations = format === 2 ? r32() : 0;
  const stateHash = r64();
  const playerHash = r64();
  // Every record has at least one byte; this bound also prevents a corrupt
  // count from causing an effectively unbounded parse loop.
  if ([nSteps, nEdits, nStreams, nOps, nDeclarations].some((n) => n > bytes.length)) {
    throw new Error('scroll counts exceed the input length');
  }
  if (format === 1) {
    const expect = HEADER1_LEN + nSteps * 20 + nEdits * 24 + nStreams * 12 + nOps * 8;
    if (bytes.length !== expect) {
      throw new Error(`scroll length ${bytes.length} does not match its counts (${expect})`);
    }
  }
  const steps = [];
  for (let i = 0; i < nSteps; i++) {
    steps.push({ keys: r32(), lookDX: ri32() / LOOK_Q, lookDY: ri32() / LOOK_Q, dt: r32() / DT_Q, ticks: r32() });
  }
  const edits = [];
  for (let i = 0; i < nEdits; i++) {
    const e = { tick: r32(), frame: r32(), x: ri32(), y: ri32(), z: ri32(), id: r32() };
    if (format === 2) e.seq = r32();
    edits.push(e);
  }
  const streams = [];
  for (let i = 0; i < nStreams; i++) {
    streams.push({ frame: r32(), calls: r32(), reach: ri32() });
  }
  const ops = [];
  for (let i = 0; i < nOps; i++) {
    const o = { frame: r32(), op: r32() };
    if (format === 2) o.seq = r32();
    ops.push(o);
  }
  const declarations = [];
  const decoder = new TextDecoder('utf-8', { fatal: true });
  for (let i = 0; i < nDeclarations; i++) {
    const tick = r32();
    const frame = r32();
    const seq = r32();
    const id = r32();
    const length = r32();
    if (length === 0 || length > MAX_DECLARATION_BYTES) throw new Error('declaration source has an invalid length');
    need(length);
    const source = decoder.decode(bytes.subarray(p, p + length));
    p += length;
    declarations.push({ tick, frame, seq, id, source });
  }
  if (format === 2 && p !== bytes.length) {
    throw new Error(`scroll length ${bytes.length} does not match its records (${p})`);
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
  for (const d of declarations) {
    if (d.frame > frames) throw new Error(`declaration frame ${d.frame} beyond ${frames} frames`);
    if (d.tick > ticks) throw new Error(`declaration tick ${d.tick} beyond ${ticks} total ticks`);
  }
  if (format === 2) {
    const sequences = new Set();
    for (const r of [...declarations, ...edits, ...ops]) {
      if (sequences.has(r.seq)) throw new Error(`duplicate event seq ${r.seq}`);
      sequences.add(r.seq);
    }
  }
  const declarationLayout = format === 2 && (layoutFlags & HUS2_LAYOUT_CURRENT) !== 0 ? 2 : 1;
  const legacyNames = format === 2 && (layoutFlags & HUS2_LEGACY_NAMES) !== 0;
  return {
    seed, ticks, frames, steps, edits, streams, ops, declarations, format,
    declarationLayout, legacyNames, stateHash, playerHash,
  };
}

/** The canonical short form of a hash, as the Book and the tools print it. */
export function hashHex(h) {
  return h.toString(16).padStart(16, '0');
}
