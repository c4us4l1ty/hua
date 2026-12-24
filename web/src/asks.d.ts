// Types for asks.js (the Book's asks; see that file for the rules).

export interface Ask {
  id: string;
  title: string;
  hint: string;
  from: number;
  to: number;
  cause: number;
  /** Block id joining the hand on completion, or null for the capstone. */
  unlocks: number | null;
}

export interface AskState {
  done: string[];
}

export const STARTER_UNLOCKS: number[];
export const ASKS: Ask[];

export function createAskState(): AskState;
export function askById(id: string): Ask | null;
export function isDone(state: AskState, id: string): boolean;
export function unlockedIds(state: AskState): number[];
export function applyAsk(state: AskState, from: number, to: number, cause: number): Ask | null;
export function hydrateAsks(entries: unknown): AskState;
export function mergeAskState(savedDone: unknown, entries: unknown): AskState;
