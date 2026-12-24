// The Proof-of-Transformation recorder (DECISIONS D21). The frame loop in
// main.ts feeds it what the kernel actually received — each step's packed
// input (Player.lastStep), the ticks that frame ran, the edits with the
// counters at the moment they were made, the stream activity that decided
// which chunks existed, and fly/respawn ops. Sealed with the kernel's state
// and player hashes, it encodes to a shareable HUS1 scroll (scroll-codec.js)
// that tools/replay-smoke.mjs replays headlessly to the same hashes — or
// says it does not. Nothing the renderer draws is recorded; residency is,
// because residency is part of the state the hash folds.

import type { EditRecord, OpRecord, ScrollData, StepInput, StreamRecord } from './scroll-codec.js';

export { encodeScroll, decodeScroll, hashHex, OP_TOGGLE_FLY, OP_RESPAWN } from './scroll-codec.js';
export type { EditRecord, OpRecord, ScrollData, StepInput, StreamRecord } from './scroll-codec.js';

/** The session recorder. Fed from the frame loop; plain data until sealed. */
export class ScrollRecorder {
  steps: StepInput[] = [];
  edits: EditRecord[] = [];
  streams: StreamRecord[] = [];
  ops: OpRecord[] = [];

  step(s: StepInput): void {
    this.steps.push(s);
  }

  edit(tick: number, frame: number, x: number, y: number, z: number, id: number): void {
    this.edits.push({ tick, frame, x, y, z, id });
  }

  stream(frame: number, calls: number, reach: number): void {
    this.streams.push({ frame, calls, reach });
  }

  op(frame: number, op: number): void {
    this.ops.push({ frame, op });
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
      stateHash,
      playerHash,
    };
  }
}
