// The conservation-books gate (ENGINE §7): proves the ledger is wired into the
// heat sim, not just sitting on a shelf — and that the same account comes out of
// both build targets.
//
//   node tools/ledger-smoke.mjs            # golden scenario account native == wasm, books balance
//
// The scenario is the golden one, executed through `hua_core::golden::scenario_world`
// on both sides (`hua_golden_ledger_read` / `examples/ledger.rs`). Tool-facing, like
// `hua_golden_hash`; the game never calls these exports.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { ROOT, install, cargoEnv } from './rust-toolchain.mjs';

const SEED = 12345; // GOLDEN_SEED — the account is only comparable on a shared scenario.

function fail(msg) {
  console.error(`FAIL  ${msg}`);
  process.exit(1);
}

// ---------------------------------------------------------------- wasm side
const wasmPath = path.join(ROOT, 'web', 'public', 'hua_core.wasm');
if (!existsSync(wasmPath)) fail(`missing ${wasmPath} — run: npm run build:wasm`);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const ex = instance.exports;

for (const name of ['hua_ledger_stride', 'hua_golden_ledger_read', 'hua_golden_ledger_digest']) {
  if (typeof ex[name] !== 'function') fail(`wasm has no ${name} export — rebuild: npm run build:wasm`);
}
assert.equal(ex.hua_ledger_stride(), 8, 'ledger stride');

const out = ex.hua_alloc(8 * 8);
const written = ex.hua_golden_ledger_read(SEED, out, 8);
assert.equal(written, 8, 'golden ledger read writes the full row');
const row = new Float64Array(ex.memory.buffer, out, 8).slice();
ex.hua_free(out, 8 * 8);
const [net, absorbed, released, open, entropy, faces, openTerms, refusals] = row;
const wasmDigest = BigInt.asUintN(64, BigInt(ex.hua_golden_ledger_digest(SEED))).toString(16).padStart(16, '0');

// The books must balance: conduction is a closed ENERGY book.
assert.ok(Number.isFinite(net) && Number.isFinite(absorbed) && Number.isFinite(released), 'books are finite');
assert.ok(Number.isFinite(open) && Number.isFinite(entropy), 'books are finite');
assert.ok(absorbed > 0, 'no energy was moved — the ledger is not wired into conduction');
const gross = Math.abs(absorbed - released);
assert.ok(gross <= 1e-6 * Math.max(absorbed, 1), `absorbed/released disagree by ${gross} J`);
assert.ok(Math.abs(net) <= 1e-6, `closed book is not zero: net ${net} J`);
assert.ok(faces > 0, 'no conduction was booked — the account is not wired');
assert.ok(openTerms > 0, 'no open term was booked — sources must be declared');
assert.ok(entropy > 0, 'heat crossing a gradient must produce entropy');
assert.equal(refusals, 0, 'the kernel refused a term — non-finite or unnamed');

// -------------------------------------------------------------- native side
const tc = install();
const r = spawnSync(
  tc.cargo,
  ['run', '--release', '--quiet', '--example', 'ledger',
   '--manifest-path', path.join(ROOT, 'crates', 'hua-core', 'Cargo.toml'), String(SEED)],
  { cwd: ROOT, env: cargoEnv(tc), encoding: 'utf8' },
);
if (r.status !== 0) {
  process.stderr.write(r.stderr ?? '');
  fail(`native ledger example failed (exit ${r.status})`);
}
const hits = [...String(r.stdout).matchAll(/LEDGER ([0-9a-f]{16}) faces (\d+) open (\d+) refusals (\d+)/g)];
if (hits.length === 0) fail(`native ledger example printed no receipt:\n${r.stdout}`);
const [, nativeDigest, nativeFaces, nativeOpen, nativeRefusals] = hits[hits.length - 1];

console.log(`wasm    digest ${wasmDigest} faces ${faces} open ${openTerms} refusals ${refusals} net ${net}`);
console.log(`native  digest ${nativeDigest} faces ${nativeFaces} open ${nativeOpen} refusals ${nativeRefusals}`);

if (nativeDigest !== wasmDigest) {
  fail('native and wasm disagree on the conservation account (ENGINE §4 float classification)');
}
assert.equal(Number(nativeFaces), faces, 'face count');
assert.equal(Number(nativeOpen), openTerms, 'open-term count');
assert.equal(Number(nativeRefusals), refusals, 'refusal count');
console.log('PASS  conservation books balance and match across targets');
