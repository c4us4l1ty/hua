// Run the kernel's native unit tests with the repository's pinned toolchain.
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { ROOT, install, cargoEnv } from './rust-toolchain.mjs';

const tc = install();
const result = spawnSync(
  tc.cargo,
  ['test', '--manifest-path', path.join(ROOT, 'crates', 'hua-core', 'Cargo.toml')],
  { cwd: ROOT, env: cargoEnv(tc), stdio: 'inherit' },
);
process.exit(result.status ?? 1);
