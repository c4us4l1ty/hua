// The Book's asks, pinned headlessly (ENGINE §4, DECISIONS D22, D41).
//
// Progression is knowledge: seven transformations answer seven asks, each
// putting new matter in the hand. This checks the whole arc as pure logic
// (web/src/asks.js, shared with the game): the starter set, that every ask
// completes on exactly its witnessed triple and grants exactly its unlock,
// that completion is once-only and order-free, that legacy Book entries
// (the pre-ask save format) migrate into completed asks, and that
// starter ∪ unlockable is precisely the hotbar palette — so no matter is
// unreachable and none is double-gated. Achievability in the live world
// (sandbox heat sources, growth conditions) is by construction + the
// kernel's own closure battery; this pins the rules those plays feed.
import { STARTER_UNLOCKS, ASKS, createAskState, unlockedIds, applyAsk, hydrateAsks, mergeAskState, isDone } from '../web/src/asks.js';

let fail = 0;
const check = (cond, msg) => {
  console.log(`${cond ? 'PASS' : 'FAIL'}  ${msg}`);
  if (!cond) fail++;
};
const sameSet = (a, b) => a.length === b.length && [...a].sort((x, y) => x - y).every((v, i) => v === [...b].sort((x, y) => x - y)[i]);

// Mirror of PALETTE in web/src/matter.ts (keep in step).
const PALETTE = [2, 1, 4, 5, 16, 17, 6, 22, 15, 11, 12, 14, 27, 28, 29, 30, 18, 31, 32, 33, 34, 35];

check(new Set(STARTER_UNLOCKS).size === STARTER_UNLOCKS.length, 'starter unlocks have no duplicates');
check(STARTER_UNLOCKS.every((id) => PALETTE.includes(id)), 'every starter id is in the palette');
const unlockable = ASKS.filter((a) => a.unlocks !== null).map((a) => a.unlocks);
check(new Set(unlockable).size === unlockable.length, 'no matter is unlocked by two asks');
check(sameSet([...STARTER_UNLOCKS, ...unlockable], PALETTE),
  'starter ∪ unlockable is exactly the palette (nothing unreachable, nothing double-gated)');

{
  const fresh = createAskState();
  check(sameSet(unlockedIds(fresh), STARTER_UNLOCKS), 'a fresh book holds only starter matter');
  check(unlockedIds(fresh).every((id) => PALETTE.includes(id)), 'fresh unlocks ⊆ palette');
}

for (const ask of ASKS) {
  const state = createAskState();
  const got = applyAsk(state, ask.from, ask.to, ask.cause);
  check(got === ask, `ask "${ask.id}" completes on its triple (${ask.from}→${ask.to} cause ${ask.cause})`);
  check(isDone(state, ask.id), `ask "${ask.id}" is marked done`);
  if (ask.unlocks !== null) {
    check(unlockedIds(state).includes(ask.unlocks), `ask "${ask.id}" unlocks ${ask.unlocks}`);
    check(unlockedIds(state).filter((id) => id === ask.unlocks).length === 1, `unlock ${ask.unlocks} granted exactly once`);
  } else {
    check(sameSet(unlockedIds(state), STARTER_UNLOCKS), `capstone "${ask.id}" unlocks nothing`);
  }
  check(applyAsk(state, ask.from, ask.to, ask.cause) === null, `ask "${ask.id}" completes only once`);
}

{
  // Wrong triples must not complete anything: swapped direction, wrong cause.
  const state = createAskState();
  check(applyAsk(state, 1, 16, 3) === null, 'reversed triple (stone→lava) does not answer stone-from-sea');
  check(applyAsk(state, 16, 1, 1) === null, 'right pair, wrong cause (HEAT≠MEET) does not answer stone-from-sea');
  check(applyAsk(state, 5, 18, 3) === null, 'water→steam by MEET does not answer it-boils (HEAT)');
  check(state.done.length === 0, 'non-matching witnesses leave the state untouched');
}

{
  // Migration: a legacy Book (bare entries, no ask state) keeps its discoveries.
  const legacy = [
    { from: 16, to: 1, cause: 3 },
    { from: 22, to: 23, cause: 7 },
    { from: 6, to: 17, cause: 4 },
  ];
  const migrated = hydrateAsks(legacy);
  check(isDone(migrated, 'stone-from-sea') && isDone(migrated, 'a-garden') && isDone(migrated, 'it-catches'),
    'legacy entries hydrate into completed asks');
  const held = unlockedIds(migrated);
  check(held.includes(17) && held.includes(16) && held.includes(15), 'migration grants the earned unlocks');
  check(!held.includes(14) && !held.includes(12), 'migration does not grant unearned unlocks');
}

{
  // Load-time merge: persisted completions ∪ entry-proven ones; garbage dropped.
  const merged = mergeAskState(['it-boils', 'bogus-ask', 42], [{ from: 16, to: 1, cause: 3 }]);
  check(isDone(merged, 'it-boils') && isDone(merged, 'stone-from-sea'), 'merge unions saved and entry-proven completions');
  check(merged.done.length === 2, 'merge drops unknown ids');
  const torn = mergeAskState(undefined, 'nonsense');
  check(torn.done.length === 0 && sameSet(unlockedIds(torn), STARTER_UNLOCKS), 'torn save falls back to a fresh book');
  const torn2 = mergeAskState(null, [null, {}, { from: 'x' }]);
  check(torn2.done.length === 0, 'garbage entries hydrate to nothing');
}

{
  // Full arc, out of order: every ask completes, the whole palette ends up in hand.
  const state = createAskState();
  for (const ask of [...ASKS].reverse()) applyAsk(state, ask.from, ask.to, ask.cause);
  check(state.done.length === ASKS.length, 'all asks complete (reverse order)');
  check(sameSet(unlockedIds(state), PALETTE), 'the finished book holds the entire palette');
}

console.log(fail === 0 ? 'ASKS OK' : `ASKS FAIL (${fail})`);
process.exit(fail === 0 ? 0 : 1);
