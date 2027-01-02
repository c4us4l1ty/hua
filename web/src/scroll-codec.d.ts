// Types for scroll-codec.js (the HUS1/HUS2 containers; see that file for the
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
  /** HUS2 ordering; HUS1 records leave this absent. */
  seq?: number;
}

export interface StreamRecord {
  frame: number;
  calls: number;
  reach: number;
}

export interface OpRecord {
  frame: number;
  op: number;
  /** HUS2 ordering; HUS1 records leave this absent. */
  seq?: number;
}

export interface DeclarationRecord {
  tick: number;
  frame: number;
  /** Unique ordering across declarations, edits and ops in HUS2. */
  seq: number;
  /** Id returned by the kernel declaration validator when it was recorded. */
  id: number;
  /** Canonical UTF-8 declaration source returned by the kernel. */
  source: string;
}

export interface ScrollData {
  seed: number;
  ticks: number;
  frames: number;
  steps: StepInput[];
  edits: EditRecord[];
  streams: StreamRecord[];
  ops: OpRecord[];
  declarations?: DeclarationRecord[];
  /** HUS1 is the legacy 35-row compatibility format; HUS2 carries declarations or ids 35+. */
  format?: 1 | 2;
  /** HUS2 layout: unmarked/1 is pre-V9, marked/2 is the current 36-row table. */
  declarationLayout?: 1 | 2;
  /** Narrow legacy select/mux declaration-name import, never general authoring. */
  legacyNames?: boolean;
  stateHash: bigint;
  playerHash: bigint;
}

export interface DecodedScrollData extends ScrollData {
  declarations: DeclarationRecord[];
  format: 1 | 2;
  declarationLayout: 1 | 2;
  legacyNames: boolean;
}

export const OP_TOGGLE_FLY: number;
export const OP_RESPAWN: number;

export function encodeScroll(s: ScrollData): Uint8Array;
export function decodeScroll(bytes: Uint8Array): DecodedScrollData;
export function hashHex(h: bigint): string;
