// Keyboard / mouse / touch input.
//
// Pointer lock is preferred, but never required: if the browser or embedding
// page refuses it, drag-to-look takes over. A click without a drag still means
// break/place in that fallback mode.

import { Input } from './player';
import { PALETTE } from './matter';

type Action = 'forward' | 'back' | 'left' | 'right' | 'jump' | 'sprint';

export class InputManager {
  readonly input: Input = {
    forward: false, back: false, left: false, right: false,
    jump: false, down: false, sprint: false, lookDX: 0, lookDY: 0,
  };
  locked = false;
  hadLock = false;
  fallbackLook = false;
  isTouch = false;
  currentSlot = 0;

  onSelectSlot: (i: number) => void = () => {};
  onBreak: () => void = () => {};
  onPlace: () => void = () => {};
  onToggleFly: () => void = () => {};
  onSave: () => void = () => {};
  onRespawn: () => void = () => {};
  onToggleMute: () => void = () => {};
  onToggleLaws: () => void = () => {};
  onToggleBook: () => void = () => {};
  onToggleDebug: () => void = () => {};
  onLockChange: (locked: boolean, showOverlay: boolean) => void = () => {};
  onLockUnavailable: () => void = () => {};

  private canvas: HTMLCanvasElement;
  private stickKnob: HTMLElement | null;
  private keysDown = new Set<Action>();
  private touchDir = { forward: false, back: false, left: false, right: false };
  private touchJump = false;
  /** The "pointer lock unavailable" warning has already been shown once. */
  private lockWarned = false;
  private lookPointerId = -1;
  private movePointerId = -1;
  private lookLastX = 0;
  private lookLastY = 0;
  private lookDownX = 0;
  private lookDownY = 0;
  private lookMoved = 0;
  private lookButton = -1;
  private lookDownAt = 0;
  private lockedAt = 0;
  private mouseWasDown = false;
  private moveStartX = 0;
  private moveStartY = 0;

  constructor(canvas: HTMLCanvasElement, private palette: () => readonly number[] = () => PALETTE) {
    this.canvas = canvas;
    this.stickKnob = document.getElementById('stick-knob');

    window.addEventListener('keydown', (e) => this.key(e, true));
    window.addEventListener('keyup', (e) => this.key(e, false));
    window.addEventListener('blur', () => this.clearAll());
    document.addEventListener('visibilitychange', () => {
      if (document.hidden) this.clearAll();
    });

    document.addEventListener('pointerlockchange', () => {
      const wasLocked = this.hadLock;
      this.locked = document.pointerLockElement === canvas;
      if (this.locked) {
        this.hadLock = true;
        this.lockedAt = performance.now();
        this.fallbackLook = false;
      } else {
        this.hadLock = false;
      }
      this.onLockChange(this.locked, !this.locked && wasLocked);
    });
    document.addEventListener('pointerlockerror', () => this.handleLockUnavailable());

    canvas.addEventListener('pointerdown', (e) => this.pointerDown(e));
    canvas.addEventListener('pointermove', (e) => this.pointerMove(e));
    canvas.addEventListener('pointerup', (e) => this.pointerUp(e, false));
    canvas.addEventListener('pointercancel', (e) => this.pointerUp(e, true));
    canvas.addEventListener('contextmenu', (e) => e.preventDefault());
    canvas.addEventListener('click', () => {
      canvas.focus({ preventScroll: true });
      if (!this.locked && !this.isTouch) this.requestLock();
    });

    window.addEventListener('wheel', (e) => {
      if (this.isEditable(e.target) || (e.target as HTMLElement).closest?.('.panel')) return;
      const d = e.deltaY > 0 ? 1 : -1;
      this.selectSlot(this.currentSlot + d);
    }, { passive: true });
  }

  // --------------------------------------------------------------- pointer lock
  requestLock(): boolean {
    if (this.locked) return true;
    if (this.isTouch) return false;
    if (!('requestPointerLock' in this.canvas)) {
      this.handleLockUnavailable();
      return false;
    }
    try {
      const result = this.canvas.requestPointerLock() as unknown;
      if (result instanceof Promise) {
        result.catch(() => this.handleLockUnavailable());
      }
      return true;
    } catch {
      this.handleLockUnavailable();
      return false;
    }
  }

  private handleLockUnavailable(): void {
    this.locked = false;
    this.hadLock = false;
    this.fallbackLook = true;
    // A refusal is often transient — Chrome rejects a re-lock for ~1.25 s after
    // leaving one — so warn once but let the next click retry. Only a success
    // clears fallbackLook (in pointerlockchange).
    if (!this.lockWarned) {
      this.lockWarned = true;
      this.onLockUnavailable();
    }
  }

  // --------------------------------------------------------------- keyboard
  private isEditable(target: EventTarget | null): boolean {
    const el = target as HTMLElement | null;
    return !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable);
  }

  private actionFor(e: KeyboardEvent): Action | null {
    const code = e.code;
    const key = e.key.toLowerCase();
    if (code === 'KeyW' || code === 'ArrowUp' || key === 'w') return 'forward';
    if (code === 'KeyS' || code === 'ArrowDown' || key === 's') return 'back';
    if (code === 'KeyA' || code === 'ArrowLeft' || key === 'a') return 'left';
    if (code === 'KeyD' || code === 'ArrowRight' || key === 'd') return 'right';
    if (code === 'Space' || key === ' ') return 'jump';
    if (code === 'ShiftLeft' || code === 'ShiftRight' || key === 'shift') return 'sprint';
    return null;
  }

  private key(e: KeyboardEvent, down: boolean): void {
    if (this.isEditable(e.target)) return;
    const action = this.actionFor(e);
    if (action) {
      if (down) this.keysDown.add(action); else this.keysDown.delete(action);
      if (action === 'jump' || e.code.startsWith('Arrow')) e.preventDefault();
      this.sync();
    }
    if (!down || e.repeat) return;

    const code = e.code;
    if (code === 'KeyF') this.onToggleFly();
    else if (code === 'KeyE') this.onSave();
    else if (code === 'KeyR') this.onRespawn();
    else if (code === 'KeyM') this.onToggleMute();
    else if (code === 'KeyL') this.onToggleLaws();
    else if (code === 'KeyB') this.onToggleBook();
    else if (code === 'Backquote') this.onToggleDebug();
    else {
      const slot = this.slotFor(code);
      if (slot >= 0) this.selectSlot(slot);
    }
  }

  private slotFor(code: string): number {
    if (code === 'Minus') return 10;
    if (code === 'Equal') return 11;
    if (code === 'BracketLeft') return 12;
    if (code === 'BracketRight') return 13;
    if (code === 'Backslash') return 14;
    if (code === 'Semicolon') return 15;
    if (code === 'Quote') return 16;
    if (code === 'Comma') return 17;
    if (code === 'Period') return 18;
    if (code === 'Slash') return 19;
    if (code === 'KeyQ') return 20;
    if (code === 'KeyP') return 21;
    const m = /^(?:Digit|Numpad)([0-9])$/.exec(code);
    return m ? (Number(m[1]) + 9) % 10 : -1;
  }

  selectSlot(i: number): void {
    const n = this.palette().length;
    if (n === 0) return;
    this.currentSlot = ((i % n) + n) % n;
    this.onSelectSlot(this.currentSlot);
  }

  private sync(): void {
    this.input.forward = this.keysDown.has('forward') || this.touchDir.forward;
    this.input.back = this.keysDown.has('back') || this.touchDir.back;
    this.input.left = this.keysDown.has('left') || this.touchDir.left;
    this.input.right = this.keysDown.has('right') || this.touchDir.right;
    this.input.jump = this.keysDown.has('jump') || this.touchJump;
    this.input.sprint = this.keysDown.has('sprint');
    this.input.down = this.keysDown.has('sprint');
  }

  clearAll(): void {
    this.keysDown.clear();
    this.touchDir = { forward: false, back: false, left: false, right: false };
    this.touchJump = false;
    this.lookPointerId = -1;
    this.movePointerId = -1;
    this.mouseWasDown = false;
    this.setKnob(0, 0);
    this.sync();
  }

  /** Consume accumulated look delta (call once per frame). */
  consumeLook(): void {
    this.input.lookDX = 0;
    this.input.lookDY = 0;
  }

  // --------------------------------------------------------------- touch state
  setTouchMove(x: number, y: number): void {
    this.touchDir = {
      forward: y < -0.25,
      back: y > 0.25,
      left: x < -0.25,
      right: x > 0.25,
    };
    this.sync();
  }

  setTouchJump(down: boolean): void {
    this.touchJump = down;
    this.sync();
  }

  private setKnob(dx: number, dy: number): void {
    if (!this.stickKnob) return;
    const len = Math.hypot(dx, dy);
    const cl = len > 42 ? 42 / len : 1;
    this.stickKnob.style.transform = `translate(-50%, -50%) translate(${dx * cl}px, ${dy * cl}px)`;
  }

  // --------------------------------------------------------------- pointer look / stick
  private pointerDown(e: PointerEvent): void {
    if (e.pointerType === 'touch') this.isTouch = true;
    this.canvas.focus({ preventScroll: true });
    try { this.canvas.setPointerCapture(e.pointerId); } catch { /* capture is best-effort */ }

    if (e.pointerType === 'touch' && e.clientX < window.innerWidth / 2 && this.movePointerId === -1) {
      this.movePointerId = e.pointerId;
      this.moveStartX = e.clientX;
      this.moveStartY = e.clientY;
      this.setTouchMove(0, 0);
      this.setKnob(0, 0);
      return;
    }

    if (this.lookPointerId !== -1) return;
    this.lookPointerId = e.pointerId;
    this.lookLastX = e.clientX;
    this.lookLastY = e.clientY;
    this.lookDownX = e.clientX;
    this.lookDownY = e.clientY;
    this.lookMoved = 0;
    this.lookButton = e.button;
    this.lookDownAt = performance.now();
    this.mouseWasDown = e.pointerType === 'mouse';

    // In pointer-lock mode movement is relative and clicks act immediately.
    if (this.locked && e.pointerType === 'mouse') {
      if (e.button === 0) this.onBreak();
      else if (e.button === 2) this.onPlace();
    }
    if (e.pointerType !== 'mouse') e.preventDefault();
  }

  private pointerMove(e: PointerEvent): void {
    if (e.pointerId === this.movePointerId) {
      const dx = e.clientX - this.moveStartX;
      const dy = e.clientY - this.moveStartY;
      const len = Math.hypot(dx, dy) || 1;
      const cl = Math.min(len, 60) / 60;
      this.setTouchMove((dx / len) * cl, (dy / len) * cl);
      this.setKnob(dx, dy);
      return;
    }
    if (e.pointerId !== this.lookPointerId) {
      // Pointer lock can deliver moves whose pointerId was not tracked.
      if (!this.locked) return;
    }

    if (this.locked) {
      const mx = e.movementX || 0;
      const my = e.movementY || 0;
      // The cursor's jump to the lock point can arrive as one huge first move.
      if (performance.now() - this.lockedAt < 500 && Math.hypot(mx, my) > 150) return;
      this.input.lookDX += mx;
      this.input.lookDY += my;
      return;
    }
    if (e.pointerId !== this.lookPointerId) return;
    const dx = e.clientX - this.lookLastX;
    const dy = e.clientY - this.lookLastY;
    this.lookLastX = e.clientX;
    this.lookLastY = e.clientY;
    this.lookMoved = Math.abs(e.clientX - this.lookDownX) + Math.abs(e.clientY - this.lookDownY);
    const scale = e.pointerType === 'mouse' ? 1.5 : 2.3;
    this.input.lookDX += dx * scale;
    this.input.lookDY += dy * scale;
  }

  private pointerUp(e: PointerEvent, cancelled: boolean): void {
    if (e.pointerId === this.movePointerId) {
      this.movePointerId = -1;
      this.setTouchMove(0, 0);
      this.setKnob(0, 0);
    }
    if (e.pointerId !== this.lookPointerId) return;

    const wasMouse = this.mouseWasDown;
    const button = this.lookButton;
    const moved = this.lookMoved;
    const quick = performance.now() - this.lookDownAt < 600;
    this.lookPointerId = -1;
    this.mouseWasDown = false;
    this.lookButton = -1;

    // Fallback mode: a short, nearly stationary click breaks/places; a drag only looks.
    if (!cancelled && !this.locked && wasMouse && quick && moved < 10) {
      if (button === 0) this.onBreak();
      else if (button === 2) this.onPlace();
    }
  }

  /** Buttons are wired by the UI layer. */
  bindButton(el: HTMLElement, down: () => void, up?: () => void): void {
    el.addEventListener('touchstart', (e) => { e.preventDefault(); e.stopPropagation(); down(); }, { passive: false });
    if (up) el.addEventListener('touchend', (e) => { e.preventDefault(); up(); }, { passive: false });
    el.addEventListener('mousedown', (e) => { e.stopPropagation(); down(); });
    if (up) el.addEventListener('mouseup', up);
  }
}
