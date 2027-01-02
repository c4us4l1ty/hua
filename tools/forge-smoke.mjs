// V4 Forge client smoke. This runs the actual TypeScript HuaKernel and
// MatterTable modules against the real WASM declaration validator. TypeScript
// is already a development dependency; transpiling in memory keeps this smoke
// dependency-free at runtime and leaves no generated source in the repository.
import { readFileSync } from 'node:fs';
import ts from 'typescript';

const wasmUrl = new URL('../web/public/hua_core.wasm', import.meta.url);
const wasm = readFileSync(wasmUrl);
const wasmDataUrl = `data:application/wasm;base64,${wasm.toString('base64')}`;

async function importTypeScript(relativePath) {
  const source = readFileSync(new URL(relativePath, import.meta.url), 'utf8');
  const output = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
    fileName: relativePath,
  }).outputText;
  return import(`data:text/javascript;base64,${Buffer.from(output).toString('base64')}`);
}

const [{ HuaKernel }, { MatterTable, PALETTE }] = await Promise.all([
  importTypeScript('../web/src/wasm.ts'),
  importTypeScript('../web/src/matter.ts'),
]);

let fail = 0;
const check = (condition, message) => {
  console.log(`${condition ? 'PASS' : 'FAIL'}  ${message}`);
  if (!condition) fail++;
};

// The wrapper's error paths can be exercised with a tiny fake export table;
// the constructor is TypeScript-private, but this JS smoke intentionally tests
// the same runtime boundary without adding a test-only production API.
function wrapperWithExports(overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  let next = 1024;
  const ex = {
    memory,
    hua_alloc(n) { const p = next; next += Math.max(1, n); return p; },
    hua_free() {},
    hua_world_free() {},
    hua_save: () => 0,
    hua_load: () => 0,
    ...overrides,
  };
  const k = new HuaKernel(ex, 1);
  k.w = 1;
  return k;
}

const kernel = await HuaKernel.load(wasmDataUrl, 424242);
const table = new MatterTable();
table.sync(kernel);
check(table.declarations().length === 0 && table.palette.length === PALETTE.length,
  'a fresh world starts with the built-in palette only');

const authoring = '# authored in the Book\n'
  + 'name = forge-client-solid\n'
  + 'kind = solid\n'
  + 'solid = true\n'
  + 'opaque = true\n'
  + 'hardness = 90\n';
const id = table.declare(kernel, authoring);
check(id === 35, `client authoring reaches the kernel validator (id ${id})`);
check(table.declarations().length === 1 && table.declarations()[0].id === id,
  'the validated declaration is present in the client table');
check(table.declarations()[0].name === 'forge-client-solid'
  && table.declarations()[0].kind === 'solid',
  'canonical declaration fields drive the client name and kind');
check(table.declarations()[0].source.includes('conductivity = 0\n')
  && !table.declarations()[0].source.includes('authored in the Book'),
  'the client stores canonical kernel source, not author formatting');
check(table.at(id)?.glyph === '造' && table.at(id)?.name === 'forge-client-solid',
  'the declared row has a live glyph and matter entry');
check(table.palette.at(-1) === id && table.palette.includes(id),
  'the declared id is appended to the live palette');
check(kernel.declarationSource(0) === table.declarations()[0].source
  && kernel.declarationSource(99) === null,
  'the WASM wrapper reads canonical declaration source and refuses invalid indices');

// Prove that the row is not merely a display item: the real world accepts it.
kernel.ex.hua_ensure_chunk(kernel.w, 0, 5, 0);
kernel.ex.hua_set_block(kernel.w, 0, 80, 0, id);
check(kernel.getBlock(0, 80, 0) === id, 'the declared palette id can be placed in the world');

const beforeBad = table.palette.join(',');
check(table.declare(kernel, 'name = bad\nkind = plasma\n') === -3
  && table.palette.join(',') === beforeBad,
  'an invalid declaration is refused without changing the palette');
check(table.declare(kernel, authoring) === -4
  && table.declare(kernel, 'name = stone\nkind = solid\n') === -4,
  'duplicate and built-in-reserved names are refused by the same validator');
check(table.declare(kernel, '') === -3,
  'empty authoring reaches the validator as invalid input, not a null-pointer error');
check(table.declarations().length === 1 && table.palette.join(',') === beforeBad,
  'all refused authoring attempts are atomic');

// A HUA4 save restores the declaration table before the client Book is built.
const saved = kernel.save();
const restored = await HuaKernel.load(wasmDataUrl, 999);
check(restored.load(saved), 'the declared HUA4 save loads through the client wrapper');
const restoredTable = new MatterTable();
restoredTable.sync(restored);
check(restoredTable.declarations().length === 1
  && restoredTable.declarations()[0].source === table.declarations()[0].source
  && restoredTable.palette.at(-1) === id,
  'a restored world rebuilds its declared palette entries');

// Buffer failures must be explicit, never a write at null or a sliced save.
{
  let threw = false;
  try { wrapperWithExports().save(); } catch { threw = true; }
  check(threw, 'an empty serialization result is a save error');

  let allocationThrew = false;
  try { wrapperWithExports({ hua_alloc: () => 0 }).declareMatter('name = no-buffer\nkind = solid\n'); }
  catch { allocationThrew = true; }
  check(allocationThrew, 'a null allocation is refused before the input write');

  let saves = 0;
  let shortThrew = false;
  try {
    wrapperWithExports({ hua_save: (_w, _p, cap) => { saves++; return cap + 1; } }).save();
  } catch { shortThrew = true; }
  check(shortThrew && saves === 2, 'a still-short retry buffer is refused, not returned truncated');
}

console.log(fail === 0 ? 'FORGE OK' : `FORGE FAIL (${fail})`);
process.exit(fail === 0 ? 0 : 1);
