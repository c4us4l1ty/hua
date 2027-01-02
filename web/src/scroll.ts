// The Proof-of-Transformation recorder (DECISIONS D21/D58). The frame loop in
// main.ts feeds it what the kernel actually received — each step's packed
// input (Player.lastStep), the ticks that frame ran, the edits with the
// counters at the moment they were made, stream activity, fly/respawn ops, and
// matter declarations. Sealed with the kernel's state and player hashes, it
// encodes to HUS1 for the original built-in-only id space or HUS2 for
// declarations and post-V8 ids (scroll-codec.js), which tools/replay-smoke.mjs
// replays headlessly.

import type {
  DeclarationRecord, EditRecord, OpRecord, ScrollData, StepInput, StreamRecord,
} from './scroll-codec.js';

export { encodeScroll, decodeScroll, hashHex, OP_TOGGLE_FLY, OP_RESPAWN } from './scroll-codec.js';
export type {
  DeclarationRecord, EditRecord, OpRecord, ScrollData, StepInput, StreamRecord,
} from './scroll-codec.js';

/** The session recorder. Fed from the frame loop; plain data until sealed. */
export class ScrollRecorder {
  steps: StepInput[] = [];
  edits: EditRecord[] = [];
  streams: StreamRecord[] = [];
  ops: OpRecord[] = [];
  declarations: DeclarationRecord[] = [];
  private nextSeq = 0;

  step(s: StepInput): void {
    this.steps.push(s);
  }

  edit(tick: number, frame: number, x: number, y: number, z: number, id: number): void {
    this.edits.push({ tick, frame, x, y, z, id, seq: this.nextSeq++ });
  }

  stream(frame: number, calls: number, reach: number): void {
    this.streams.push({ frame, calls, reach });
  }

  op(frame: number, op: number): void {
    this.ops.push({ frame, op, seq: this.nextSeq++ });
  }

  /** Record a kernel-validated declaration and the id it actually received. */
  declaration(tick: number, frame: number, id: number, source: string): void {
    this.declarations.push({ tick, frame, seq: this.nextSeq++, id, source });
  }

  seal(seed: number, ticks: number, frames: number, stateHash: bigint, playerHash: bigint): ScrollData {
    return {
      seed: seed >>> 0,
      ticks,
      frames,
      steps: this.steps,
      edits: this.edits,
      streams: this.streams,
      ops: this.ops,
      declarations: this.declarations,
      format: this.declarations.length === 0 && !this.edits.some((edit) => edit.id >= 35) ? 1 : 2,
      stateHash,
      playerHash,
    };
  }
}
