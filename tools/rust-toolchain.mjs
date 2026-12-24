// Assemble a Rust→WASM toolchain from npm's @rustbin packages.
//
// Why: this sandbox cannot reach static.rust-lang.org or crates.io, but it can reach
// registry.npmjs.org, which carries the official toolchain as packages. See
// docs/BUILD-PLAN.md §2.1 and docs/REFERENCE.md §4.
//
//   node tools/rust-toolchain.mjs --install   # install into .rustbin/ (idempotent)
//   import { install } from './rust-toolchain.mjs'   # get paths for a child process

import { execSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
export const PREFIX = path.join(ROOT, '.rustbin');

export const RUST_VERSION = '1.88.0';
// Host triple -> @rustbin package triple (the names follow rustup's). Anything else
// fails loudly here instead of installing binaries this host cannot execute.
const HOST_TRIPLES = {
  'linux-x64': 'x86_64-unknown-linux-gnu',
  'linux-arm64': 'aarch64-unknown-linux-gnu',
  'darwin-x64': 'x86_64-apple-darwin',
  'darwin-arm64': 'aarch64-apple-darwin',
};
const hostTriple = HOST_TRIPLES[`${process.platform}-${process.arch}`];
if (!hostTriple) {
  throw new Error(
    `rust-toolchain: unsupported host ${process.platform}/${process.arch}. ` +
    'Install Rust from https://rustup.rs and put cargo on PATH, or build on x86_64/arm64 Linux or macOS.',
  );
}
const RUSTC_PKG = `@rustbin/rustc-${RUST_VERSION}-${hostTriple}`;
const CARGO_PKG = `@rustbin/cargo-${RUST_VERSION}-${hostTriple}`;
const STD_WASM_PKG = `@rustbin/rust-std-${RUST_VERSION}-wasm32-unknown-unknown`;
// The rustc package ships no std at all (verified 2026-12-24: lib/rustlib/<host>/lib
// is empty). The host std is needed by the native golden example (DECISIONS D18);
// the wasm std by the game build. Both are copied into the one sysroot below.
const STD_HOST_PKG = `@rustbin/rust-std-${RUST_VERSION}-${hostTriple}`;
const PKGS = [RUSTC_PKG, CARGO_PKG, STD_WASM_PKG, STD_HOST_PKG];

function rustcPrefix() {
  return path.join(PREFIX, 'node_modules', RUSTC_PKG, 'rustc');
}

export function isInstalled() {
  return fs.existsSync(path.join(rustcPrefix(), 'bin', 'rustc'));
}

export function install() {
  fs.mkdirSync(PREFIX, { recursive: true });
  // Fetch when anything is missing — not only when rustc is: earlier versions
  // installed fewer packages, and an already-present rustc must not mask a
  // std package added later (verified 2026-12-24 with the host std).
  const missing = !isInstalled() || PKGS.some((p) => !fs.existsSync(path.join(PREFIX, 'node_modules', p)));
  if (missing) {
    console.log('[rust] installing @rustbin toolchain into .rustbin/ (one-time, ~400 MB)…');
    execSync(`npm install --prefix "${PREFIX}" ${PKGS.join(' ')} --no-audit --no-fund`, {
      stdio: 'inherit',
      env: { ...process.env },
    });
  }

  // Copy each std into the rustc sysroot under its target triple, so both
  // `cargo build --target wasm32-unknown-unknown` (the game) and a plain host
  // `cargo run` (the native golden example) resolve core/std. Presence is
  // tested by a libstd* file, not the directory: the rustc package ships an
  // empty lib/rustlib/<host>/lib directory.
  const sysroot = path.join(rustcPrefix(), 'lib', 'rustlib');
  const hasStd = (dst) => {
    try {
      return fs.readdirSync(path.join(dst, 'lib')).some((f) => f.startsWith('libstd'));
    } catch {
      return false;
    }
  };
  for (const [pkg, triple] of [[STD_WASM_PKG, 'wasm32-unknown-unknown'], [STD_HOST_PKG, hostTriple]]) {
    const src = path.join(PREFIX, 'node_modules', pkg, `rust-std-${triple}`, 'lib', 'rustlib', triple);
    const dst = path.join(sysroot, triple);
    if (!hasStd(dst)) {
      if (!fs.existsSync(src)) throw new Error(`std for ${triple} not found at ${src}`);
      fs.cpSync(src, dst, { recursive: true });
    }
  }

  const cargoBin = path.join(PREFIX, 'node_modules', CARGO_PKG, 'cargo', 'bin');
  const rustcBin = path.join(rustcPrefix(), 'bin');
  return {
    rustc: path.join(rustcBin, 'rustc'),
    cargo: path.join(cargoBin, 'cargo'),
    cargoHome: path.join(PREFIX, 'cargo-home'),
    sysroot: rustcPrefix(),
    pathPrefix: `${rustcBin}:${cargoBin}`,
    version: RUST_VERSION,
  };
}

// Child-process environment for cargo.
export function cargoEnv(tc) {
  return {
    ...process.env,
    RUSTC: tc.rustc,
    CARGO_HOME: tc.cargoHome,
    PATH: `${tc.pathPrefix}:${process.env.PATH ?? ''}`,
    CARGO_NET_OFFLINE: 'true',
    CARGO_TARGET_DIR: path.join(ROOT, 'target'),
  };
}

if (process.argv[1] && process.argv[1].endsWith('rust-toolchain.mjs')) {
  const tc = install();
  console.log(`[rust] rustc ${tc.version} ready: ${tc.rustc}`);
}
