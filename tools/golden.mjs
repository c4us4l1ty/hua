// The golden-hash determinism gate (ENGINE §4, DECISIONS D18).
//
// Runs the identical Rust scenario (`hua_core::golden::scenario_hash`) on two
// targets — native (via `cargo run --example golden`) and wasm (via the
// `hua_golden_hash` export) — and compares both against the committed hash in
// `tools/golden.txt`. One differing bit anywhere fails the gate: that is the
// point.
//
//   node tools/golden.mjs            # check native == wasm == golden.txt
//   node tools/golden.mjs --update   # re-bootstrap golden.txt (intentional
//                                    # worldgen/sim changes only — and say so
//                                    # in the same commit's docs)
//
// Requires the wasm artifact (`npm run build:wasm`) and the @rustbin
// toolchain (`npm run rust:install`, via tools/rust-toolchain.mjs).
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { ROOT, install, cargoEnv } from './rust-toolchain.mjs';

const GOLDEN_FILE = path.join(ROOT, 'tools', 'golden.txt');
const SEED = 12345; // GOLDEN_SEED in crates/hua-core/src/golden.rs — changing it is a new golden.
const update = process.argv.includes('--update');

function fail(msg) {
  console.error(`FAIL  ${msg}`);
  process.exit(1);
}

// ---------------------------------------------------------------- wasm side
function wasmHash() {
  const wasmPath = path.join(ROOT, 'web', 'public', 'hua_core.wasm');
  if (!existsSync(wasmPath)) fail(`missing ${wasmPath} — run: npm run build:wasm`);
  return WebAssembly.instantiate(readFileSync(wasmPath), {}).then(({ instance }) => {
    const ex = instance.exports;
    if (typeof ex.hua_golden_hash !== 'function') {
      fail('wasm has no hua_golden_hash export — rebuild: npm run build:wasm');
    }
    // u64 crosses as i64: JS sees a signed BigInt, so reinterpret unsigned —
    // a hash with the top bit set would otherwise print negative and never
    // match the native hex (found by S1's re-bootstrap, 2026-12-24).
    return BigInt.asUintN(64, BigInt(ex.hua_golden_hash(SEED))).toString(16).padStart(16, '0');
  });
}

// --------------------------------------------------------------- native side
function nativeHash() {
  const tc = install();
  const r = spawnSync(
    tc.cargo,
    ['run', '--release', '--quiet', '--example', 'golden',
     '--manifest-path', path.join(ROOT, 'crates', 'hua-core', 'Cargo.toml'), String(SEED)],
    { cwd: ROOT, env: cargoEnv(tc), encoding: 'utf8' },
  );
  if (r.status !== 0) {
    process.stderr.write(r.stderr ?? '');
    fail(`native golden example failed (exit ${r.status})`);
  }
  const hits = [...String(r.stdout).matchAll(/GOLDEN ([0-9a-f]{16})/g)];
  if (hits.length === 0) fail(`native golden example printed no hash:\n${r.stdout}`);
  return hits[hits.length - 1][1];
}

// ------------------------------------------------------------------- compare
const [wasm, native] = await Promise.all([wasmHash(), Promise.resolve().then(nativeHash)]);
console.log(`wasm    ${wasm}`);
console.log(`native  ${native}`);
if (wasm !== native) {
  fail('native and wasm disagree — a STATE-path float or libm call differs between targets (ENGINE §4)');
}
console.log('PASS  native == wasm');

function committedHash() {
  if (!existsSync(GOLDEN_FILE)) return null;
  for (const line of readFileSync(GOLDEN_FILE, 'utf8').split('\n')) {
    const tok = line.trim().split(/\s+/)[0];
    if (/^[0-9a-f]{16}$/.test(tok)) return tok;
  }
  return null;
}

const committed = committedHash();
if (update || committed === null) {
  const why = update ? '--update requested' : 'no committed hash found';
  writeFileSync(GOLDEN_FILE, [
    '# Golden-scenario hash (ENGINE §4, DECISIONS D18).',
    '# Produced by tools/golden.mjs from crates/hua-core/src/golden.rs (seed 12345).',
    '# An intentional worldgen/sim/light change updates this file in the same commit,',
    '# with the reason recorded in the docs. An unintentional change is a bug with a number attached.',
    wasm,
    '',
  ].join('\n'));
  console.log(`PASS  golden bootstrapped (${why}) -> ${wasm}`);
  process.exit(0);
}
if (committed !== wasm) {
  fail(`golden.txt holds ${committed}, gate computed ${wasm}\n` +
       '      intentional change? re-bootstrap: node tools/golden.mjs --update (and record why in the docs)');
}
console.log(`PASS  golden == ${committed}`);
