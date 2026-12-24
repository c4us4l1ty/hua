// The baseline-chip pattern in main.ts, held against a corpus of renderer
// strings. A missed chip is not a cosmetic bug: it keeps multisampling on a
// device that cannot afford it (a 619-class report of 20 fps, 2026-12-24).
// Run: node tools/gpu-smoke.mjs
import { readFileSync } from 'node:fs';

const src = readFileSync(new URL('../web/src/main.ts', import.meta.url), 'utf8');
const m = src.match(/const POTATO_GPU_RE = (\/.*\/i);/);
if (!m) { console.log('FAIL  POTATO_GPU_RE not found in web/src/main.ts'); process.exit(1); }
const re = eval(m[1]);

// [renderer string, isBaseline]
const corpus = [
  ['SwiftShader Device (Subzero)', true],
  ['Mali-G51 MC2', true],
  ['Mali-G52', true],
  ['PowerVR GE8320', true],
  ['Adreno (TM) 505', true],
  ['Adreno (TM) 530', true],
  ['Adreno 610', true],   // Snapdragon 665 — the gap that kept MSAA on
  ['Adreno (TM) 612', true],
  ['Adreno 615', true],
  ['Adreno 619', true],   // Snapdragon 695
  ['Adreno 620', true],
  ['Adreno 630', false],  // Snapdragon 845-class and up are left to the governor
  ['Adreno 640', false],
  ['Adreno (TM) 660', false],
  ['Adreno (TM) 675', false],
  ['Intel UHD Graphics 620', true],
  ['ANGLE (Intel, Intel(R) UHD Graphics 620 Direct3D11 vs_5_0 ps_5_0)', true],
  ['Intel HD Graphics 520', true],
  ['Apple M1', false],
  ['ANGLE (NVIDIA, NVIDIA GeForce GTX 1050)', false],
  ['ANGLE (Apple, ANGLE Metal Renderer: Apple M1)', false],
];

let fail = 0;
for (const [name, want] of corpus) {
  const got = re.test(name);
  console.log(`${got === want ? 'PASS' : 'FAIL'}  ${want ? 'baseline    ' : 'not-baseline'} ${name}`);
  if (got !== want) fail++;
}
console.log(fail ? `\n${fail} FAILURES` : '\nGPU-DETECT OK');
process.exit(fail ? 1 : 0);
