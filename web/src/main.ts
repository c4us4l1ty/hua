// Hua — entry point. Loads the kernel, builds the atlas, runs the loop.

import { HuaKernel } from './wasm';
import { Atlas } from './atlas';
import { Renderer, DayState } from './renderer';
import { Player, raycast } from './player';
import { InputManager } from './input';
import { UI } from './ui';
import { Vec3, clamp, lerp } from './math';

const WASM_URL = 'hua_core.wasm';
const DB_NAME = 'hua';
const STORE = 'world';
const SAVE_KEY = 'save';

function $(id: string): HTMLElement {
  const el = document.getElementById(id);
  if (!el) throw new Error(`#${id} missing`);
  return el;
}

function showFatal(msg: string): void {
  const el = $('fatal');
  el.textContent = msg;
  el.style.display = 'flex';
}

// ---------------------------------------------------------------- storage
async function idbOpen(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function saveWorld(data: Uint8Array): Promise<void> {
  try {
    const db = await idbOpen();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE, 'readwrite');
      tx.objectStore(STORE).put(data, SAVE_KEY);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
    db.close();
  } catch {
    try { localStorage.setItem('hua-save', Array.from(data).join(',')); } catch { /* ignore */ }
  }
}

async function loadWorld(): Promise<Uint8Array | null> {
  try {
    const db = await idbOpen();
    const out = await new Promise<Uint8Array | null>((resolve, reject) => {
      const tx = db.transaction(STORE, 'readonly');
      const req = tx.objectStore(STORE).get(SAVE_KEY);
      req.onsuccess = () => resolve((req.result as Uint8Array) ?? null);
      req.onerror = () => reject(req.error);
    });
    db.close();
    if (out) return out;
  } catch { /* fall through */ }
  const ls = localStorage.getItem('hua-save');
  if (ls) {
    try { return new Uint8Array(ls.split(',').map(Number)); } catch { /* ignore */ }
  }
  return null;
}

/** A blocked/slow IndexedDB must never hold the game loop hostage. */
function loadWorldSoon(ms = 1200): Promise<Uint8Array | null> {
  const timeout = new Promise<null>((resolve) => window.setTimeout(() => resolve(null), ms));
  return Promise.race([loadWorld().catch(() => null), timeout]);
}

// ---------------------------------------------------------------- day/night
const DAY_SUN = [1.05, 0.98, 0.86] as Vec3;
const DAY_AMBIENT = [0.36, 0.43, 0.56] as Vec3;
const DAY_TOP = [0.20, 0.38, 0.66] as Vec3;
const DAY_HORIZON = [0.60, 0.69, 0.79] as Vec3;
const DAY_GROUND = [0.20, 0.18, 0.15] as Vec3;
const NIGHT_SUN = [0, 0, 0] as Vec3;
const NIGHT_AMBIENT = [0.05, 0.07, 0.13] as Vec3;
const NIGHT_TOP = [0.015, 0.025, 0.07] as Vec3;
const NIGHT_HORIZON = [0.07, 0.09, 0.15] as Vec3;
const NIGHT_GROUND = [0.015, 0.02, 0.03] as Vec3;

function dayState(tod: number): DayState {
  const a = (tod - 0.25) * Math.PI * 2;
  const sun: Vec3 = [Math.cos(a), Math.sin(a), 0.28];
  const len = Math.hypot(sun[0], sun[1], sun[2]) || 1;
  sun[0] /= len; sun[1] /= len; sun[2] /= len;
  const day = clamp(sun[1] * 1.6 + 0.25, 0, 1);
  const mixv = (d: Vec3, n: Vec3): Vec3 => [
    lerp(n[0], d[0], day), lerp(n[1], d[1], day), lerp(n[2], d[2], day),
  ];
  const horizon = mixv(DAY_HORIZON, NIGHT_HORIZON);
  return {
    sunDir: sun,
    sunColor: mixv(DAY_SUN, NIGHT_SUN),
    skyAmbient: mixv(DAY_AMBIENT, NIGHT_AMBIENT),
    skyTop: mixv(DAY_TOP, NIGHT_TOP),
    skyHorizon: horizon,
    ground: mixv(DAY_GROUND, NIGHT_GROUND),
    fogColor: horizon,
  };
}

// ---------------------------------------------------------------- main
async function main(): Promise<void> {
  const canvas = $('gl') as unknown as HTMLCanvasElement;
  const overlay = $('overlay');
  const enterBtn = $('enter-btn') as unknown as HTMLButtonElement;

  const seed = (Math.floor(Math.random() * 0xffffffff) >>> 0) || 1;
  let kernel: HuaKernel;
  try {
    kernel = await HuaKernel.load(WASM_URL, seed);
  } catch (err) {
    showFatal(
      `Could not load the simulation kernel (${WASM_URL}). ` +
        `Run \u201Cnpm run build:wasm\u201D, then reload. (${String(err)})`,
    );
    return;
  }

  const colors = kernel.blockColors();
  const tiles = kernel.blockTiles();
  const flags = kernel.blockFlags();
  const count = kernel.ex.hua_block_count();
  const solid = new Uint8Array(count);
  for (let i = 0; i < count; i++) solid[i] = flags[i] & 1;

  const atlas = new Atlas(colors, tiles, count);
  const renderer = new Renderer(canvas, kernel, atlas);
  const ui = new UI(colors, tiles, count);

  const spawn = kernel.spawn();
  const player = new Player(spawn as unknown as Vec3);
  const input = new InputManager(canvas);
  ui.onSelect = (i) => { input.currentSlot = i; };

  input.onLockChange = (locked, showOverlay) => {
    if (locked) overlay.classList.add('hidden');
    else if (showOverlay) overlay.classList.remove('hidden');
  };
  input.onLockUnavailable = () => {
    ui.toast('Pointer lock unavailable here — drag with the mouse to look; click to break/place.');
  };

  const enterGame = (): void => {
    overlay.classList.add('hidden');
    canvas.focus({ preventScroll: true });
    input.requestLock();
  };
  enterBtn.addEventListener('click', (e) => {
    e.stopPropagation();
    enterGame();
  });
  overlay.addEventListener('click', () => {
    if (!overlay.classList.contains('hidden')) enterGame();
  });
  enterBtn.disabled = false;
  enterBtn.textContent = 'Click to play';

  // Restore a save if present, but never let storage stall startup.
  const saved = await loadWorldSoon();
  if (saved) {
    if (kernel.load(saved)) {
      const s = kernel.spawn();
      player.pos = [s[0] + 0.5, s[1], s[2] + 0.5];
      ui.toast('World restored');
    }
  }
  player.ensureFree(kernel, solid);

  const RENDER_DIST = 5;
  const SIM_DT = 1 / 12;
  let simAcc = 0;
  let tod = 0.32; // morning
  let last = performance.now();
  let fps = 0;
  let frames = 0;
  let fpsT = last;
  let highlight: { x: number; y: number; z: number } | null = null;
  let simTicks = 0;
  let simBroken = false;
  let lastError = '';
  let debugAt = 0;

  const doBreak = () => {
    const hit = raycast(kernel, solid, player.eye(), player.lookDir(), 6);
    if (!hit) return;
    kernel.setBlock(hit.x, hit.y, hit.z, 0);
    kernel.relight(
      Math.floor(hit.x / 16), Math.floor(hit.y / 16), Math.floor(hit.z / 16),
    );
  };
  const doPlace = () => {
    const hit = raycast(kernel, solid, player.eye(), player.lookDir(), 6);
    if (!hit) return;
    const x = hit.x + hit.nx, y = hit.y + hit.ny, z = hit.z + hit.nz;
    // Do not place inside the player.
    const px = player.pos; 
    const inPlayer =
      x + 1 > px[0] - 0.3 && x < px[0] + 0.3 &&
      y + 1 > px[1] && y < px[1] + 1.8 &&
      z + 1 > px[2] - 0.3 && z < px[2] + 0.3;
    if (inPlayer) return;
    kernel.setBlock(x, y, z, ui.selectedBlock());
    kernel.relight(Math.floor(x / 16), Math.floor(y / 16), Math.floor(z / 16));
  };

  input.onBreak = doBreak;
  input.onPlace = doPlace;
  input.onSelectSlot = (i) => ui.setSelected(i);
  input.onToggleFly = () => {
    player.fly = !player.fly;
    if (player.fly) player.vel[1] = 0;
    ui.toast(player.fly ? 'Fly on' : 'Fly off');
  };
  input.onRespawn = () => {
    player.respawn(kernel, solid);
    ui.toast('Back at spawn');
  };
  input.onSave = () => doSave();
  ui.bindButtons({
    jump: () => input.setTouchJump(true),
    jumpUp: () => input.setTouchJump(false),
    break: doBreak,
    place: doPlace,
    fly: () => input.onToggleFly(),
    save: () => doSave(),
  });

  const doSave = () => {
    const data = kernel.save();
    saveWorld(data).then(() => ui.toast(`Saved ${(data.length / 1024).toFixed(0)} KB`));
  };

  // Warm up just the spawn neighbourhood (World::new already generated it);
  // the rest streams in over the next seconds under fog.
  kernel.setPlayer(player.pos[0] | 0, player.pos[2] | 0);
  renderer.update(player.eye(), 1, 100000);

  const frame = (now: number) => {
    // Schedule first: one bad frame must never kill input or the loop.
    requestAnimationFrame(frame);
    const rawDt = Math.max(0, (now - last) / 1000);
    const dt = Math.min(rawDt, 0.1);
    last = now;

    try {
      player.update(kernel, solid, input.input, dt);
    } catch (err) {
      lastError = `move: ${err instanceof Error ? err.message : String(err)}`;
      console.error('[hua] player update failed', err);
    }
    input.consumeLook();

    if (!simBroken) {
      try {
        kernel.setPlayer(player.pos[0] | 0, player.pos[2] | 0);
        simAcc += dt;
        let stepped = false;
        while (simAcc >= SIM_DT) {
          kernel.tick(1);
          simTicks++;
          simAcc -= SIM_DT;
          stepped = true;
        }
        if (stepped) tod = (tod + dt / 240) % 1;
      } catch (err) {
        simBroken = true;
        lastError = `sim: ${err instanceof Error ? err.message : String(err)}`;
        console.error('[hua] simulation tick failed; simulation paused, movement continues', err);
        ui.toast('Simulation error — movement still works; details in the debug line.');
      }
    }

    try {
      const budget = rawDt > 0.05 ? 1 : rawDt > 0.033 ? 2 : 4;
      renderer.update(player.eye(), RENDER_DIST, budget);
      renderer.evict(player.eye(), RENDER_DIST);

      const hit = raycast(kernel, solid, player.eye(), player.lookDir(), 6);
      highlight = hit ? { x: hit.x, y: hit.y, z: hit.z } : null;

      renderer.render(player.eye(), player.yaw, player.pitch, dayState(tod), RENDER_DIST, highlight);
    } catch (err) {
      lastError = `render: ${err instanceof Error ? err.message : String(err)}`;
      console.error('[hua] render failed this frame', err);
    }

    frames++;
    if (now - fpsT > 500) {
      fps = (frames * 1000) / (now - fpsT);
      frames = 0;
      fpsT = now;
    }
    if (now >= debugAt) {
      debugAt = now + 250;
      ui.setDebug(
        `${fps.toFixed(0)} fps  |  ${renderer.drawnChunks} chunks  |  ${renderer.drawCalls} draws\n` +
        `xyz ${player.pos[0].toFixed(1)} ${player.pos[1].toFixed(1)} ${player.pos[2].toFixed(1)}` +
        `  |  tick ${simTicks}${simBroken ? ' (sim halted)' : ''}\n` +
        `${player.fly ? 'FLY' : player.onGround ? 'ground' : 'air'}  |  ` +
        `${input.locked ? 'mouse-lock' : 'drag-look'}  |  ` +
        `look ${highlight ? `${highlight.x},${highlight.y},${highlight.z}` : '—'}${lastError ? `\n${lastError}` : ''}`,
      );
    }
  };
  requestAnimationFrame(frame);

  window.addEventListener('beforeunload', () => doSave());
}

main().catch((err) => showFatal(String(err?.message ?? err)));
