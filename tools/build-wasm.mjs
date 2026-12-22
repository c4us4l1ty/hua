// Build the Rust kernel to wasm and copy the artifact where the web app can fetch it.
//
//   node tools/build-wasm.mjs          # release build
//   node tools/build-wasm.mjs --dev    # faster, unoptimized (for iteration)

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, install, cargoEnv } from './rust-toolchain.mjs';

const dev = process.argv.includes('--dev');
const tc = install();
const env = cargoEnv(tc);

const args = ['build', '--target', 'wasm32-unknown-unknown', '--manifest-path', path.join(ROOT, 'crates', 'hua-core', 'Cargo.toml')];
if (!dev) args.push('--release');

console.log(`[wasm] cargo ${args.join(' ')}`);
const r = spawnSync(tc.cargo, args, { cwd: ROOT, env, stdio: 'inherit' });
if (r.status !== 0) process.exit(r.status ?? 1);

const profile = dev ? 'debug' : 'release';
const artifact = path.join(ROOT, 'target', 'wasm32-unknown-unknown', profile, 'hua_core.wasm');
if (!fs.existsSync(artifact)) {
  console.error(`[wasm] build reported success but ${artifact} is missing`);
  process.exit(1);
}

const outDir = path.join(ROOT, 'web', 'public');
fs.mkdirSync(outDir, { recursive: true });
const out = path.join(outDir, 'hua_core.wasm');
fs.copyFileSync(artifact, out);
const kb = (fs.statSync(out).size / 1024).toFixed(1);
console.log(`[wasm] wrote ${out} (${kb} KB)`);
