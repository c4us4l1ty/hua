// Hua — entry point. Loads the kernel, makes the textures, runs the loop.

import { HuaKernel } from './wasm';
import { Renderer } from './renderer';
import { Player, RayHit, FOOTSTEP, LANDED, SPLASH } from './player';
import { InputManager } from './input';
import { UI, Book, paintGlyphs } from './ui';
import { MATTER } from './matter';
import { Particles } from './particles';
import { Sfx } from './audio';

const WASM_URL = 'hua_core.wasm';
const DB_NAME = 'hua';
const STORE = 'world';
const SAVE_KEY = 'save2';
const DAY_SECONDS = 240;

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
    try { localStorage.setItem('hua-save2', Array.from(data).join(',')); } catch { /* ignore */ }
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
  const ls = localStorage.getItem('hua-save2');
  if (ls) {
    try { return new Uint8Array(ls.split(',').map(Number)); } catch { /* ignore */ }
  }
  return null;
}

/**
 * The saved world, null if there is none, or undefined if storage has not
 * answered in time: a blocked IndexedDB must not hold the game hostage.
 */
function loadWorldSoon(ms = 8000): Promise<Uint8Array | null | undefined> {
  const late = new Promise<undefined>((resolve) => window.setTimeout(() => resolve(undefined), ms));
  return Promise.race([loadWorld().catch(() => null), late]);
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

  paintGlyphs();

  // Restore before anything is painted or entered: a saved world brings its own
  // seed (which paints the far ranges) and spawn.
  const saved = await loadWorldSoon();
  const restored = !!saved && kernel.load(saved);
  // Storage that never answered may still hold a world: never save over it.
  const canSave = saved !== undefined;

  const renderer = new Renderer(canvas, kernel);
  const ui = new UI();
  const book = new Book($('book-list'), $('book-count'));
  const particles = new Particles(kernel);
  const sfx = new Sfx(kernel);
  const colorOf = (id: number): [number, number, number] => {
    const c = MATTER[id]?.color ?? [180, 180, 180];
    return [c[0] / 255, c[1] / 255, c[2] / 255];
  };

  const player = new Player(kernel);
  const input = new InputManager(canvas);
  ui.onSelect = (i) => { input.currentSlot = i; };
  // `?fps` shows the numbers on devices with no keyboard to ask for them.
  if (new URLSearchParams(location.search).has('fps')) ui.toggleDebug();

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
    sfx.init();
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
  $('enter-label').textContent = 'Enter the valley';

  if (restored) ui.toast('World restored');
  player.unstick();

  const coarsePointer = window.matchMedia?.('(pointer: coarse)').matches ?? false;
  // Quality levels, best first. Desktop starts at 0; touch devices start low
  // (Q5: view distance 3, DPR 1) and may climb to Q2 only with real headroom.
  // Q6 is the potato floor (view distance 2) if even that is not enough.
  // Beyond the view distance the far land stands in, so lowering it costs little.
  // `mp` caps the drawing buffer in megapixels, which matters on large screens.
  const Q_LEVELS = [
    { rd: 5, dpr: 1.5, mp: 2.1, grass: 48, blades: 6, forest: true },
    { rd: 4, dpr: 1.5, mp: 1.8, grass: 44, blades: 6, forest: true },
    { rd: 4, dpr: 1.25, mp: 1.5, grass: 36, blades: 5, forest: true },
    { rd: 3, dpr: 1.25, mp: 1.3, grass: 32, blades: 5, forest: true },
    { rd: 3, dpr: 1.1, mp: 1.1, grass: 28, blades: 5, forest: true },
    { rd: 3, dpr: 1, mp: 0.9, grass: 24, blades: 4, forest: true },
    { rd: 2, dpr: 1, mp: 0.75, grass: 18, blades: 4, forest: false },
    { rd: 2, dpr: 0.75, mp: 0.6, grass: 14, blades: 3, forest: false },
  ];
  let qLevel = coarsePointer ? 5 : 0;
  let qBest = coarsePointer ? 2 : 0;
  let climbedAt = -Infinity;
  let renderDist = Q_LEVELS[qLevel].rd;
  let detail = { renderDist, ...Q_LEVELS[qLevel] };
  const applyQuality = (): void => {
    const q = Q_LEVELS[qLevel];
    renderDist = q.rd;
    detail = { renderDist, ...q };
    renderer.setResolution(q.dpr, q.mp * 1e6);
  };
  applyQuality();
  // The first seconds are spent streaming the land in; do not judge them.
  let qualityCheckAt = performance.now() + 5000;
  let emaDt = 1 / 60;
  let goodChecks = 0;
  const SIM_DT = coarsePointer ? 1 / 10 : 1 / 12;
  let simAcc = 0;
  let tod = 0.32; // morning
  let last = performance.now();
  let fps = 0;
  let frames = 0;
  let fpsT = last;
  let highlight: RayHit | null = null;
  let simTicks = 0;
  let simBroken = false;
  let lastError = '';
  let debugAt = 0;

  const doBreak = () => {
    const at = player.dig();
    if (!at) return;
    particles.breakBurst(at.x + 0.5, at.y + 0.5, at.z + 0.5, colorOf(at.id));
    sfx.breakBlock(at.id);
  };
  const doPlace = () => {
    const at = player.place(ui.selectedBlock());
    if (!at) return;
    particles.placePuff(at.x + 0.5, at.y + 0.5, at.z + 0.5, colorOf(at.id));
    sfx.placeBlock(at.id);
  };

  input.onBreak = doBreak;
  input.onPlace = doPlace;
  input.onSelectSlot = (i) => ui.setSelected(i);
  input.onToggleFly = () => {
    ui.toast(player.toggleFly() ? 'Fly on' : 'Fly off');
  };
  input.onRespawn = () => {
    player.respawn();
    ui.toast('Back at spawn');
  };
  input.onSave = () => doSave();
  input.onToggleMute = () => {
    sfx.init();
    sfx.setMuted(!sfx.muted);
    ui.toast(sfx.muted ? 'Sound off' : 'Sound on');
  };
  const panels = [$('book'), $('laws')];
  const togglePanel = (panel: HTMLElement): void => {
    const open = !panel.classList.contains('show');
    for (const p of panels) p.classList.toggle('show', open && p === panel);
  };
  for (const p of panels) p.addEventListener('click', () => p.classList.remove('show'));
  input.onToggleBook = () => togglePanel(panels[0]);
  input.onToggleLaws = () => togglePanel(panels[1]);
  input.onToggleDebug = () => ui.toggleDebug();
  ui.bindButtons({
    jump: () => input.setTouchJump(true),
    jumpUp: () => input.setTouchJump(false),
    break: doBreak,
    place: doPlace,
    fly: () => input.onToggleFly(),
    save: () => doSave(),
    laws: () => input.onToggleLaws(),
    book: () => input.onToggleBook(),
  });

  const doSave = () => {
    if (!canSave) {
      ui.toast('Not saving: your old world did not open. Reload to try again.');
      return;
    }
    const data = kernel.save();
    saveWorld(data).then(() => ui.toast(`Saved ${(data.length / 1024).toFixed(0)} KB`));
  };

  const gpuText = (): string => {
    if (!renderer.gpuTimer.supported) return 'n/a';
    const ms = renderer.gpuTimer.median();
    return ms === null ? '…' : `${ms.toFixed(1)} ms`;
  };

  /** Inscribe new kinds of change, and let each one leave a puff of its matter. */
  const witness = (): void => {
    const events = kernel.takeEvents();
    for (let i = 0; i < events.length; i += 6) {
      const [x, y, z, from, to, cause] = events.subarray(i, i + 6);
      if (book.witness(from, to, cause)) {
        ui.announce(Book.line(from, to, cause));
        sfx.discovery(from, to);
      }
      if (i < 36) particles.placePuff(x + 0.5, y + 0.5, z + 0.5, colorOf(to || from));
    }
  };

  // Warm up just the spawn neighbourhood (World::new already generated it);
  // the rest streams in over the next seconds under fog.
  kernel.setPlayer(player.pos[0] | 0, player.pos[2] | 0);
  renderer.stream(player.pos[0], player.pos[2], 1, 100000);

  const frame = (now: number) => {
    // Schedule first: one bad frame must never kill input or the loop.
    requestAnimationFrame(frame);
    const rawDt = Math.max(0, (now - last) / 1000);
    const dt = Math.min(rawDt, 0.1);
    last = now;

    try {
      // Landing dust and thud, footsteps, and the splash of entering water.
      const events = player.step(input.input, dt);
      const [x, y, z] = player.pos;
      if (events & LANDED) {
        particles.landDust(x, y + 0.1, z, colorOf(player.landedOn));
        sfx.thud();
      }
      if (events & FOOTSTEP) sfx.step(player.steppedOn);
      if (events & SPLASH) {
        particles.splash(x, y + 0.4, z);
        sfx.splash();
      }
    } catch (err) {
      lastError = `move: ${err instanceof Error ? err.message : String(err)}`;
      console.error('[hua] player update failed', err);
    }
    input.consumeLook();
    particles.update(dt);

    if (!simBroken) {
      try {
        kernel.setPlayer(player.pos[0] | 0, player.pos[2] | 0);
        simAcc += dt;
        while (simAcc >= SIM_DT) {
          kernel.tick(1);
          simTicks++;
          simAcc -= SIM_DT;
          tod = (tod + SIM_DT / DAY_SECONDS) % 1;
        }
        witness();
      } catch (err) {
        simBroken = true;
        lastError = `sim: ${err instanceof Error ? err.message : String(err)}`;
        console.error('[hua] simulation tick failed; simulation paused, movement continues', err);
        ui.toast('Simulation error — movement still works; details in the debug line.');
      }
    }

    try {
      const budgetMs = coarsePointer
        ? (rawDt > 0.04 ? 1.5 : 3)
        : (rawDt > 0.05 ? 2 : 7);
      renderer.stream(player.pos[0], player.pos[2], renderDist, budgetMs);

      highlight = player.aim();
      if (highlight) particles.smoulder(highlight.x, highlight.y, highlight.z);

      renderer.timing = ui.debugShown;
      renderer.render(player, tod, detail, now / 1000, highlight, particles);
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

    // Adaptive quality (pre-decided lever order: view distance, then resolution).
    // Steps down one level per ~2 s below ~43 fps; steps back up after two
    // consecutive checks that hold 60 Hz, never above the device's starting
    // ceiling (Q0 desktop, Q2 touch), and a climb that fails lowers the ceiling,
    // so it settles instead of oscillating.
    emaDt = emaDt * 0.95 + rawDt * 0.05;
    if (now >= qualityCheckAt) {
      qualityCheckAt = now + 2000;
      if (emaDt > 0.023 && qLevel < Q_LEVELS.length - 1) {
        qLevel++;
        goodChecks = 0;
        if (now - climbedAt < 8000) qBest = qLevel; // a climb that did not hold
        applyQuality();
        ui.toast(`Performance mode Q${qLevel}: view distance ${renderDist}, lower resolution`);
      } else if (emaDt < 0.0175 && qLevel > qBest) {   // 60 Hz vsync is 16.7 ms
        goodChecks++;
        if (goodChecks >= 2) {
          goodChecks = 0;
          climbedAt = now;
          qLevel--;
          applyQuality();
        }
      } else {
        goodChecks = 0;
      }
    }
    if (now >= debugAt) {
      debugAt = now + 250;
      // Name the matter under the brush, its live state and its law.
      if (highlight) {
        const { x, y, z, nx, ny, nz } = highlight;
        // Light is read on the face you are looking at; inside solid matter there is none.
        ui.inscribe(kernel.getBlock(x, y, z), kernel.getTemp(x, y, z), kernel.getLight(x + nx, y + ny, z + nz));
      } else {
        ui.inscribe(null);
      }
      ui.setDebug(
        `${fps.toFixed(0)} fps  |  gpu ${gpuText()}  |  ${canvas.width}x${canvas.height}\n` +
        `${renderer.drawnChunks} chunks  |  ${renderer.drawCalls} draws\n` +
        `xyz ${player.pos[0].toFixed(1)} ${player.pos[1].toFixed(1)} ${player.pos[2].toFixed(1)}` +
        `  |  tick ${simTicks}${simBroken ? ' (sim halted)' : ''}\n` +
        `${player.fly ? 'FLY' : player.onGround ? 'ground' : 'air'}  |  ` +
        `${input.locked ? 'mouse-lock' : 'drag-look'}  |  Q${qLevel} rd${renderDist}  |  ` +
        `look ${highlight ? `${highlight.x},${highlight.y},${highlight.z}` : '—'}${lastError ? `\n${lastError}` : ''}`,
      );
    }
  };
  requestAnimationFrame(frame);

  window.addEventListener('beforeunload', () => doSave());
}

main().catch((err) => showFatal(String(err?.message ?? err)));
