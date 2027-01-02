// The Book's asks (DECISIONS D22): transformations the world is invited to
// perform, each unlocking matter for the hand. Pure data + pure functions —
// no DOM, no storage — so tools/asks-smoke.mjs can pin the whole progression
// headlessly, the way scroll-codec.js is shared with the replay verifier.
// The Book (ui.ts) owns persistence; this module owns the rules.
//
// Block ids and cause ids are the kernel's (blocks.rs / sim.rs `cause`):
//   AIR 0, STONE 1, DIRT 2, SAND 4, WATER 5, LOG 6, PLANKS 11, GLASS 14,
//   ICE 15, LAVA 16, FIRE 17, STEAM 18, SEED 22, PLANT1 23, SIGNAL 27, LAMP 28, GATE 29, LATCH 30, COUNTER 31, NOT 32, DISPLAY 33, REGISTER 34, SELECT 35
//   HEAT 1, MEET 3, KINDLE 4, QUENCH 6, GROW 7, EVAPORATE 12, CONDENSE 13, RAIN 14,
//   ERODE 15, DEPOSIT 16
//
// Every ask is achievable with the starter matter plus what the natural
// world provides (lava lakes are the wild heat source; the laws panel says
// as much). tools/asks-smoke.mjs asserts the starter set, the unlock map,
// and that starter ∪ unlockable is exactly the hotbar palette.

/** Matter in the hand from the first minute. */
export const STARTER_UNLOCKS = [2, 1, 4, 5, 6, 22, 11, 27, 28, 29, 30, 31, 32, 33, 34, 35]; // dirt stone sand water log seed planks pulse lamp gate latch counter inverter display register select

/**
 * The asks, in the order the Book teaches them (completion is order-free).
 * `unlocks` is a block id joining the hand, or null for the capstone.
 * Seven asks; the seventh (it-condenses, D41) answers the D31/D35 steam arc
 * the world was always going to perform.
 */
export const ASKS = [
  { id: 'stone-from-sea', title: 'Stone from the sea', hint: 'Pour water into a lava lake.', from: 16, to: 1, cause: 3, unlocks: 17 },
  { id: 'it-catches', title: 'It catches', hint: 'Rest a log against lava, or against flame.', from: 6, to: 17, cause: 4, unlocks: 16 },
  { id: 'a-garden', title: 'A garden', hint: 'Plant a seed on soil, in the light, with water near.', from: 22, to: 23, cause: 7, unlocks: 15 },
  { id: 'glass-from-sand', title: 'Glass from sand', hint: "Bury sand in lava's heat until it shines.", from: 4, to: 14, cause: 1, unlocks: 14 },
  { id: 'it-boils', title: 'It boils', hint: 'Hold water against great heat.', from: 5, to: 18, cause: 1, unlocks: 12 },
  { id: 'it-condenses', title: 'It condenses', hint: 'Hold steam against cold stone until it pays its price.', from: 18, to: 5, cause: 2, unlocks: 18 },
  { id: 'quenched', title: 'Quenched', hint: 'Drown a flame.', from: 17, to: 0, cause: 6, unlocks: null },
];

/** @typedef {{done: string[]}} AskState */

/** A fresh progression: nothing asked-and-answered yet. */
export function createAskState() {
  return { done: [] };
}

export function askById(id) {
  return ASKS.find((a) => a.id === id) ?? null;
}

export function isDone(state, id) {
  return state.done.includes(id);
}

/** Every block id currently in the hand: starter matter plus ask rewards. */
export function unlockedIds(state) {
  const out = new Set(STARTER_UNLOCKS);
  for (const id of state.done) {
    const ask = askById(id);
    if (ask?.unlocks !== null && ask?.unlocks !== undefined) out.add(ask.unlocks);
  }
  return [...out];
}

/**
 * Feed one witnessed transformation. If it answers an open ask, the ask
 * completes (state.done grows) and the ask is returned; otherwise null.
 * Re-witnessing a completed ask's triple returns null — completion is once.
 */
export function applyAsk(state, from, to, cause) {
  const ask = ASKS.find((a) => a.from === from && a.to === to && a.cause === cause && !state.done.includes(a.id));
  if (!ask) return null;
  state.done.push(ask.id);
  return ask;
}

/**
 * Rebuild a state from inscribed Book entries alone (the pre-ask save
 * format): any ask whose transformation was ever witnessed is complete.
 * This is the migration path — existing players keep everything they had
 * already discovered, asks included.
 */
export function hydrateAsks(entries) {
  const state = createAskState();
  if (Array.isArray(entries)) {
    for (const e of entries) {
      if (e && typeof e.from === 'number' && typeof e.to === 'number' && typeof e.cause === 'number') {
        applyAsk(state, e.from, e.to, e.cause);
      }
    }
  }
  return state;
}

/**
 * Load-time merge: the persisted completion list union whatever the
 * inscribed entries prove. Unknown ids in a torn save are dropped.
 */
export function mergeAskState(savedDone, entries) {
  const state = hydrateAsks(entries);
  if (Array.isArray(savedDone)) {
    for (const id of savedDone) {
      if (typeof id === 'string' && askById(id) && !state.done.includes(id)) state.done.push(id);
    }
  }
  return state;
}
