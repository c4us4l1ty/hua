// Hua — entry point. Loads the kernel, makes the textures, runs the loop.

import { HuaKernel } from './wasm';
import { Renderer, probeRendererName } from './renderer';
import { Player, RayHit, FOOTSTEP, LANDED, SPLASH } from './player';
import { InputManager } from './input';
import { UI, Book, paintGlyphs } from './ui';
import { Forge } from './forge';
import { MatterTable } from './matter';
import { Particles } from './particles';
import { Sfx } from './audio';
import { ScrollRecorder, encodeScroll, hashHex, OP_TOGGLE_FLY, OP_RESPAWN } from './scroll';

const WASM_URL = 'hua_core.wasm';
const DB_NAME = 'hua';
const STORE = 'world';
const SAVE_KEY = 'save2';
/** Where a save the kernel would not open is set aside, not written over. */
const UNOPENED_KEY = 'save2-unopened';
/** Holds the latest save only while IndexedDB is refusing it. */
const FALLBACK_KEY = 'hua-unsynced';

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
// Kept open: a save made as the page closes must start its write at once, with
// no time to wait for a database to open.
let database: IDBDatabase | undefined;

async function idbOpen(): Promise<IDBDatabase> {
  if (database) return database;
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => {
      database = req.result;
      database.onclose = () => { database = undefined; };
      resolve(database);
    };
    req.onerror = () => reject(req.error);
  });
}

function idbPut(key: string, data: Uint8Array): Promise<void> {
  const write = (db: IDBDatabase) => new Promise<void>((resolve, reject) => {
    const tx = db.transaction(STORE, 'readwrite');
    tx.objectStore(STORE).put(data, key);
    // Do not wait for the next turn of the event loop: a closing page has none.
    tx.commit?.();
    tx.oncomplete = () => resolve();
    // A full disk aborts the transaction without firing `onerror`.
    tx.onabort = tx.onerror = () => reject(tx.error);
  });
  return database ? write(database) : idbOpen().then(write);
}

/** False if the browser would not keep it anywhere. */
async function saveWorld(data: Uint8Array): Promise<boolean> {
  try {
    await idbPut(SAVE_KEY, data);
    try { localStorage.removeItem(FALLBACK_KEY); } catch { /* storage is off */ }
    return true;
  } catch {
    try {
      localStorage.setItem(FALLBACK_KEY, Array.from(data).join(','));
      return true;
    } catch {
      return false;
    }
  }
}

/** The saved world, or null if there is none. Rejects if it cannot tell. */
async function loadWorld(): Promise<Uint8Array | null> {
  // Present only if it is newer than what IndexedDB holds.
  let ls: string | null = null;
  try { ls = localStorage.getItem(FALLBACK_KEY); } catch { /* storage is off */ }
  if (ls) return new Uint8Array(ls.split(',').map(Number));
  let db: IDBDatabase;
  try {
    db = await idbOpen();
  } catch {
    return null; // no database here, so nothing in it to write over
  }
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE, 'readonly');
    const req = tx.objectStore(STORE).get(SAVE_KEY);
    req.onsuccess = () => resolve((req.result as Uint8Array) ?? null);
    req.onerror = () => reject(req.error);
  });
}

/**
 * The saved world, null if there is none, or undefined if storage failed or has
 * not answered in time: a blocked IndexedDB must not hold the game hostage.
 */
function loadWorldSoon(ms = 8000): Promise<Uint8Array | null | undefined> {
  const late = new Promise<undefined>((resolve) => window.setTimeout(() => resolve(undefined), ms));
  return Promise.race([loadWorld().catch(() => undefined), late]);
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
  // Never write over a world that was not read. Storage that never answered may
  // hold one; one the kernel will not open is first set aside.
  let canSave = saved !== undefined;
  if (saved && !restored) {
    canSave = await idbPut(UNOPENED_KEY, saved).then(() => true, () => false);
  }

  // Rebuild client presentation from the world that was actually restored.
  // This happens before the renderer and Book are constructed, so a HUA4/HUA5 save
  // brings its declared palette rows with it.
  const matter = new MatterTable();
  matter.sync(kernel);

  const coarsePointer = window.matchMedia?.('(pointer: coarse)').matches ?? false;
  // The baseline chips (PERFORMANCE §0): Intel HD/UHD, Mali-G51-class, Adreno 5xx and budget 6xx, and
  // software rasterizers, recognised by renderer name. On them multisampling costs
  // about 30% of a frame (measured) and buys little at the resolutions they run, so
  // the context is made without it; `?potato` forces the same path for testing.
  const params = new URLSearchParams(location.search);
  const gpuName = probeRendererName();
  // Adreno's budget 6xx (610-629) belongs with the 5xx: narrowed to 5xx only, a
  // 619-class chip passed as strong, kept MSAA, and reported 20 fps at the floor.
  const POTATO_GPU_RE = /SwiftShader|Mali|PowerVR|Adreno\s*(?:\(TM\)\s*)?(?:[1-5]\d\d|6[0-2]\d)|Intel(?:\(R\))?\s+(?:HD|UHD)/i;
  const potatoGpu = params.has('potato') || POTATO_GPU_RE.test(gpuName);
  const renderer = new Renderer(canvas, kernel, { antialias: !potatoGpu });
  renderer.refreshMatter(matter.rows());
  const ui = new UI(matter);
  const book = new Book($('book-list'), $('book-count'), $('book-asks'), matter);
  ui.setUnlocked(book.unlockedIds());
  const particles = new Particles(kernel);
  const sfx = new Sfx(kernel, matter);
  const colorOf = (id: number): [number, number, number] => {
    const c = matter.at(id)?.color ?? [180, 180, 180];
    return [c[0] / 255, c[1] / 255, c[2] / 255];
  };

  const player = new Player(kernel);
  const input = new InputManager(canvas, () => matter.palette);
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
    entered = true;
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
  else if (saved && canSave) ui.toast('Your saved world could not be opened. A copy is set aside.');
  else if (!canSave) ui.toast(saved === undefined
    ? 'Storage did not answer, so this visit will not be saved. Reload to try again.'
    : 'Your saved world could not be opened, and no copy could be set aside either. This visit will not be saved.');
  player.unstick();

  // Quality levels, best first. Desktop starts at 0; touch devices start low
  // (Q5: view distance 3, DPR 1) and may climb to Q2 only with real headroom.
  // `forest` is the far forest's share; from Q6 it is gone beyond the walkable
  // world and the far land is drawn flat. Q8-Q9 are the potato floor (view
  // distance 2, a third of a megapixel) if even that is not enough.
  // Beyond the view distance the far land stands in, so lowering it costs little.
  // `mp` caps the drawing buffer in megapixels, which matters on large screens.
  const Q_LEVELS = [
    { rd: 5, dpr: 1.5, mp: 2.1, grass: 48, blades: 6, forest: 1 },
    { rd: 4, dpr: 1.5, mp: 1.8, grass: 44, blades: 6, forest: 1 },
    { rd: 4, dpr: 1.25, mp: 1.5, grass: 36, blades: 5, forest: 1 },
    { rd: 3, dpr: 1.25, mp: 1.3, grass: 32, blades: 5, forest: 0.75 },
    { rd: 3, dpr: 1.1, mp: 1.1, grass: 28, blades: 5, forest: 0.6 },
    { rd: 3, dpr: 1, mp: 0.9, grass: 24, blades: 4, forest: 0.5 },
    { rd: 2, dpr: 1, mp: 0.75, grass: 18, blades: 4, forest: 0, flatFar: true },
    { rd: 2, dpr: 0.75, mp: 0.6, grass: 14, blades: 3, forest: 0, flatFar: true },
    { rd: 2, dpr: 0.6, mp: 0.45, grass: 12, blades: 3, forest: 0, flatFar: true, flatTerrain: true },
    { rd: 2, dpr: 0.5, mp: 0.35, grass: 8, blades: 2, forest: 0, flatFar: true, flatTerrain: true },
    // The basement below the floor (Q10): no grass at all. Reached only when Q9
    // still misses the frame budget; the governor finds it on its own.
    { rd: 2, dpr: 0.4, mp: 0.25, grass: 0, blades: 0, forest: 0, flatFar: true, flatTerrain: true },
  ];
  let qLevel = coarsePointer ? 5 : 0;
  let qBest = coarsePointer ? 2 : 0;
  if (potatoGpu && coarsePointer) { qLevel = 6; qBest = 4; }
  else if (potatoGpu) { qLevel = 4; qBest = 2; }
  // `?q=N` pins a level (and stops the governor): for measuring one level at a time.
  const qRaw = Number.parseInt(params.get('q') ?? '', 10);
  const pinnedQ = Number.isFinite(qRaw) ? Math.min(Q_LEVELS.length - 1, Math.max(0, qRaw)) : -1;
  if (pinnedQ >= 0) { qLevel = pinnedQ; qBest = pinnedQ; }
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
  let entered = false;
  // The sun the renderer draws is the sun the laws feel: the time of day is
  // the kernel's own clock, derived from its tick counter. It is held at dawn
  // on the title screen because the kernel does not tick until the valley is
  // entered (below), so a saved world opens at its own saved hour.
  let tod = kernel.tod();
  let last = performance.now();
  let fps = 0;
  let frames = 0;
  // The scroll's frame counter (D21): monotonic for the whole session. This
  // must NOT be `frames` — the FPS meter below resets that one every 500 ms,
  // which would wrap every recorded frame index (found in the S4 audit; the
  // headless tool never used the FPS counter, so CI could not see it).
  let scrollFrame = 0;
  let fpsT = last;
  let highlight: RayHit | null = null;
  let simTicks = 0;
  // The transformation scroll (DECISIONS D21): every step, edit, stream and
  // control op of the session, so it can be replayed headlessly to the same
  // state hash. Fed from the loop below; sealed by the Book's export.
  const scrollLog = new ScrollRecorder();
  // A restored HUA4/HUA5 world already owns these rows. Carry their canonical sources
  // into this visit's scroll so a later declared edit never becomes an unknown id.
  for (const row of matter.declarations()) scrollLog.declaration(0, 0, row.id, row.source);
  // Periodic autosave (120 s, only when the world changed since the last save):
  // the hidden-tab and unload saves cover the common exits; this covers a crash.
  let dirtySinceSave = false;
  let lastSaveAt = performance.now();
  let simBroken = false;
  let lastError = '';
  let debugAt = 0;

  // The Forge is a thin client over the same validator used by the kernel ABI.
  // Only a nonnegative id is recorded or shown; refusals leave the world and
  // palette untouched (including duplicate/reserved names and a full table).
  new Forge(
    $('forge-source') as HTMLTextAreaElement,
    $('btn-declare') as HTMLButtonElement,
    $('forge-status'),
    $('forge-declarations'),
    (source) => {
      const id = matter.declare(kernel, source);
      if (id < 0) return id;
      const row = matter.declarations().find((d) => d.id === id);
      if (!row) throw new Error('kernel declaration missing from the client table');
      scrollLog.declaration(simTicks, scrollFrame, id, row.source);
      dirtySinceSave = true;
      ui.refreshPalette();
      renderer.refreshMatter(matter.rows());
      ui.toast(`${row.name} declared as matter id ${id}`);
      return id;
    },
    () => matter.declarations(),
  );

  const doBreak = () => {
    const at = player.dig();
    if (!at) return;
    scrollLog.edit(simTicks, scrollFrame, at.x, at.y, at.z, 0);
    dirtySinceSave = true;
    particles.breakBurst(at.x + 0.5, at.y + 0.5, at.z + 0.5, colorOf(at.id));
    sfx.breakBlock(at.id);
  };
  const doPlace = () => {
    const at = player.place(ui.selectedBlock());
    if (!at) return;
    scrollLog.edit(simTicks, scrollFrame, at.x, at.y, at.z, at.id);
    dirtySinceSave = true;
    particles.placePuff(at.x + 0.5, at.y + 0.5, at.z + 0.5, colorOf(at.id));
    sfx.placeBlock(at.id);
  };

  input.onBreak = doBreak;
  input.onPlace = doPlace;
  input.onSelectSlot = (i) => ui.setSelected(i);
  input.onToggleFly = () => {
    scrollLog.op(scrollFrame, OP_TOGGLE_FLY);
    ui.toast(player.toggleFly() ? 'Fly on' : 'Fly off');
  };
  input.onRespawn = () => {
    scrollLog.op(scrollFrame, OP_RESPAWN);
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
  // Authoring and reading declaration source are not a request to close Book.
  $('forge').addEventListener('click', (event) => event.stopPropagation());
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
      ui.toast('Not saving: storage is unavailable, or your old world did not open. Reload to try again.');
      return;
    }
    lastSaveAt = performance.now();
    const data = kernel.save();
    saveWorld(data).then((kept) => {
      if (kept) dirtySinceSave = false;
      ui.toast(kept ? `Saved ${(data.length / 1024).toFixed(0)} KB` : 'Could not save: the browser refused it.');
    });
  };

  // The Book's export (DECISIONS D21): seal the session so far — seed, every
  // step, edit, stream and op, and the hashes replay must reproduce — and
  // offer it as a file. `npm run check:replay` is the verifier.
  const exportScroll = (): void => {
    const data = scrollLog.seal(kernel.seed, simTicks, scrollFrame, kernel.stateHash(), player.stateHash());
    const bytes = encodeScroll(data);
    const blob = new Blob([bytes.buffer as ArrayBuffer], { type: 'application/octet-stream' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `hua-scroll-${data.seed.toString(16)}-${data.ticks}t.hus`;
    a.click();
    // Revoking at once can cancel the download before the browser takes the
    // blob (seen in Firefox); a few seconds' grace costs nothing.
    window.setTimeout(() => URL.revokeObjectURL(url), 4000);
    ui.toast(
      `Scroll exported (${(bytes.length / 1024).toFixed(1)} KB, ${data.frames} frames, ${data.ticks} ticks) — ` +
      `state ${hashHex(data.stateHash)}` +
      // A restored world did not begin at its seed, so a replay from the seed
      // alone cannot reproduce it; say so at export, not at verification.
      (restored ? ' — note: this visit began from a saved world, so replay-from-seed will not match.' : ''),
    );
  };
  $('btn-scroll').addEventListener('click', (e) => {
    e.stopPropagation(); // the panel itself closes on click; the export must not
    exportScroll();
  });

  const gpuText = (): string => {
    if (!renderer.gpuTimer.supported) return 'n/a';
    const ms = renderer.gpuTimer.median();
    return ms === null ? '…' : `${ms.toFixed(1)} ms`;
  };

  /** Inscribe new kinds of change, and let each one leave a puff of its matter. */
  const witness = (): void => {
    const events = kernel.takeEvents();
    if (events.length > 0) dirtySinceSave = true;
    for (let i = 0; i < events.length; i += 6) {
      const [x, y, z, from, to, cause] = events.subarray(i, i + 6);
      const res = book.witness(from, to, cause);
      if (res.completed) {
        ui.announce(Book.line(from, to, cause, matter));
        sfx.discovery(from, to);
        ui.setUnlocked(book.unlockedIds());
        const unlock = res.completed.unlocks;
        ui.toast(unlock !== null
          ? `The Book asks no more: ${res.completed.title} — ${matter.at(unlock)?.name ?? 'matter'} joins your hand.`
          : `The Book asks no more: ${res.completed.title}. The Book is satisfied — for now.`);
      } else if (res.fresh) {
        ui.announce(Book.line(from, to, cause, matter));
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

    let steppedOk = false;
    try {
      // Landing dust and thud, footsteps, and the splash of entering water.
      const events = player.step(input.input, dt);
      steppedOk = true;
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

    let ticksThisFrame = 0;
    if (entered && !simBroken) {
      const ticksBefore = simTicks;
      try {
        kernel.setPlayer(player.pos[0] | 0, player.pos[2] | 0);
        simAcc += dt;
        while (simAcc >= SIM_DT) {
          kernel.tick(1);
          simTicks++;
          simAcc -= SIM_DT;
        }
        ticksThisFrame = simTicks - ticksBefore;
        const t = kernel.tod();
        if (Number.isFinite(t)) tod = t;
        witness();
      } catch (err) {
        simBroken = true;
        lastError = `sim: ${err instanceof Error ? err.message : String(err)}`;
        console.error('[hua] simulation tick failed; simulation paused, movement continues', err);
        ui.toast('Simulation error — movement still works; details in the debug line.');
      }
    }

    if (steppedOk) scrollLog.step({ ...player.lastStep, ticks: ticksThisFrame });

    try {
      const budgetMs = coarsePointer
        ? (rawDt > 0.04 ? 1.5 : 3)
        : (rawDt > 0.05 ? 2 : 7);
      renderer.stream(player.pos[0], player.pos[2], renderDist, budgetMs);
      scrollLog.stream(scrollFrame, renderer.streamCalls, renderDist);

      highlight = player.aim();
      if (highlight) particles.smoulder(highlight.x, highlight.y, highlight.z);

      renderer.timing = ui.debugShown;
      renderer.render(player, tod, detail, now / 1000, highlight, particles);
    } catch (err) {
      lastError = `render: ${err instanceof Error ? err.message : String(err)}`;
      console.error('[hua] render failed this frame', err);
    }

    frames++;
    scrollFrame++;
    if (now - fpsT > 500) {
      fps = (frames * 1000) / (now - fpsT);
      frames = 0;
      fpsT = now;
    }

    // Adaptive quality (pre-decided lever order: view distance, then resolution).
    // Checked every second after the streaming-in ends: one level down below
    // ~43 fps, two below ~29 fps, so a potato device reaches its floor in
    // seconds, not tens of seconds. Steps back up after two consecutive checks
    // that hold 60 Hz, never above the device's starting ceiling (Q0 desktop,
    // Q2 touch), and a climb that fails lowers the ceiling, so it settles
    // instead of oscillating.
    // `dt`, not `rawDt`: one long gap (a hidden tab) is not a slow device.
    emaDt = emaDt * 0.95 + dt * 0.05;

    if (canSave && dirtySinceSave && now - lastSaveAt >= 120000) {
      lastSaveAt = now;
      try {
        void saveWorld(kernel.save()).then((kept) => { if (kept) dirtySinceSave = false; });
      } catch { dirtySinceSave = true; }
    }

    if (pinnedQ < 0 && now >= qualityCheckAt) {
      qualityCheckAt = now + 1000;
      const down = emaDt > 0.034 ? 2 : emaDt > 0.023 ? 1 : 0;
      if (down && qLevel < Q_LEVELS.length - 1) {
        qLevel = Math.min(Q_LEVELS.length - 1, qLevel + down);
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
        `${renderer.drawnChunks} chunks  |  ${renderer.drawCalls} draws  |  ${Math.round(renderer.triangles / 1000)}k tris\n` +
        `xyz ${player.pos[0].toFixed(1)} ${player.pos[1].toFixed(1)} ${player.pos[2].toFixed(1)}` +
        `  |  tick ${simTicks}${simBroken ? ' (sim halted)' : ''}\n` +
        `${player.fly ? 'FLY' : player.onGround ? 'ground' : 'air'}  |  ` +
        `${input.locked ? 'mouse-lock' : 'drag-look'}  |  Q${qLevel} rd${renderDist}  |  ` +
        `look ${highlight ? `${highlight.x},${highlight.y},${highlight.z}` : '—'}${lastError ? `\n${lastError}` : ''}` +
        `\n${gpuName.slice(0, 44)}`,
      );
    }
  };
  requestAnimationFrame(frame);

  window.addEventListener('beforeunload', () => doSave());
  // Phones often drop a hidden tab without ever firing `beforeunload`.
  document.addEventListener('visibilitychange', () => {
    if (canSave && document.visibilityState === 'hidden') {
      lastSaveAt = performance.now();
      void saveWorld(kernel.save()).then((kept) => { if (kept) dirtySinceSave = false; });
    }
  });
}

main().catch((err) => showFatal(String(err?.message ?? err)));
