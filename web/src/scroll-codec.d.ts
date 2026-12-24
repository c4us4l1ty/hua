// Types for scroll-codec.js (the HUS1 container; see that file for the
// byte-level spec). The implementation is shared verbatim with
// tools/replay-smoke.mjs, so this declaration is the game's view of it.

export interface StepInput {
  keys: number;
  lookDX: number;
  lookDY: number;
  dt: number;
  /** Ticks run during this frame (recorded, never re-derived). */
  ticks: number;
}

export interface EditRecord {
  tick: number;
  frame: number;
  x: number;
  y: number;
  z: number;
  /** The resulting block id (a dig records 0). */
  id: number;
}

export interface StreamRecord {
  frame: number;
  calls: number;
  reach: number;
}

export interface OpRecord {
  frame: number;
  op: number;
}

export interface ScrollData {
  seed: number;
  ticks: number;
  frames: number;
  steps: StepInput[];
  edits: EditRecord[];
  streams: StreamRecord[];
  ops: OpRecord[];
  stateHash: bigint;
  playerHash: bigint;
}

export const OP_TOGGLE_FLY: number;
export const OP_RESPAWN: number;

export function encodeScroll(s: ScrollData): Uint8Array;
export function decodeScroll(bytes: Uint8Array): ScrollData;
export function hashHex(h: bigint): string;
