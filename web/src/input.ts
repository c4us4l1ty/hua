// Keyboard / mouse / touch input, and pointer lock.

import { Input } from './player';

export class InputManager {
  readonly input: Input = {
    forward: false, back: false, left: false, right: false,
    jump: false, down: false, sprint: false, lookDX: 0, lookDY: 0,
  };
  locked = false;
  private el: HTMLElement;
  private keys = new Set<string>();
  private touchLookId = -1;
  private touchLookX = 0;
  private touchLookY = 0;
  onSelectSlot: (i: number) => void = () => {};
  onBreak: () => void = () => {};
  onPlace: () => void = () => {};
  onToggleFly: () => void = () => {};
  onSave: () => void = () => {};

  constructor(canvas: HTMLCanvasElement, el: HTMLElement) {
    this.el = el;
    window.addEventListener('keydown', (e) => this.key(e, true));
    window.addEventListener('keyup', (e) => this.key(e, false));
    canvas.addEventListener('click', () => {
      if (!this.locked && this.isTouch === false) canvas.requestPointerLock();
    });
    document.addEventListener('pointerlockchange', () => {
      this.locked = document.pointerLockElement === canvas;
    });
    document.addEventListener('mousemove', (e) => {
      if (!this.locked) return;
      this.input.lookDX += e.movementX;
      this.input.lookDY += e.movementY;
    });
    canvas.addEventListener('mousedown', (e) => {
      if (!this.locked) return;
      if (e.button === 0) this.onBreak();
      if (e.button === 2) this.onPlace();
    });
    canvas.addEventListener('contextmenu', (e) => e.preventDefault());
    window.addEventListener('wheel', (e) => {
      const d = e.deltaY > 0 ? 1 : -1;
      const cur = this.currentSlot;
      this.onSelectSlot((cur + d + 9) % 9);
    }, { passive: true });
    this.bindTouch();
  }

  isTouch = false;
  currentSlot = 0;

  private key(e: KeyboardEvent, down: boolean): void {
    if (e.repeat) return;
    const c = e.code;
    this.keys.add(c);
    if (!down) this.keys.delete(c);
    switch (c) {
      case 'KeyW': this.input.forward = down; break;
      case 'KeyS': this.input.back = down; break;
      case 'KeyA': this.input.left = down; break;
      case 'KeyD': this.input.right = down; break;
      case 'Space': this.input.jump = down; e.preventDefault(); break;
      case 'ShiftLeft': this.input.down = down; this.input.sprint = down; break;
      case 'KeyF': if (down) this.onToggleFly(); break;
      case 'KeyE': if (down) this.onSave(); break;
      default:
        if (down && c.startsWith('Digit')) {
          const n = Number(c.slice(5));
          if (n >= 1 && n <= 9) this.onSelectSlot(n - 1);
        }
    }
  }

  /** Consume accumulated look delta (call once per frame). */
  consumeLook(): void {
    this.input.lookDX = 0;
    this.input.lookDY = 0;
  }

  setTouchMove(x: number, y: number): void {
    this.input.forward = y < -0.25;
    this.input.back = y > 0.25;
    this.input.left = x < -0.25;
    this.input.right = x > 0.25;
  }

  private bindTouch(): void {
    const touchLayer = this.el;
    touchLayer.addEventListener('touchstart', (e) => {
      this.isTouch = true;
      for (const t of Array.from(e.changedTouches)) {
        const half = window.innerWidth / 2;
        if (t.clientX < half && this.touchLookId === -1) {
          // Left half: movement stick (tracked as a virtual joystick).
          this.touchMoveStart = [t.clientX, t.clientY];
          this.touchMoveId = t.identifier;
        } else if (this.touchLookId === -1) {
          this.touchLookId = t.identifier;
          this.touchLookX = t.clientX;
          this.touchLookY = t.clientY;
        }
      }
      e.preventDefault();
    }, { passive: false });
    touchLayer.addEventListener('touchmove', (e) => {
      for (const t of Array.from(e.changedTouches)) {
        if (t.identifier === this.touchLookId) {
          this.input.lookDX += (t.clientX - this.touchLookX) * 2.2;
          this.input.lookDY += (t.clientY - this.touchLookY) * 2.2;
          this.touchLookX = t.clientX;
          this.touchLookY = t.clientY;
        } else if (t.identifier === this.touchMoveId) {
          const dx = t.clientX - this.touchMoveStart[0];
          const dy = t.clientY - this.touchMoveStart[1];
          const len = Math.hypot(dx, dy) || 1;
          const cl = Math.min(len, 60) / 60;
          this.setTouchMove((dx / len) * cl, (dy / len) * cl);
        }
      }
      e.preventDefault();
    }, { passive: false });
    const end = (e: TouchEvent) => {
      for (const t of Array.from(e.changedTouches)) {
        if (t.identifier === this.touchLookId) this.touchLookId = -1;
        if (t.identifier === this.touchMoveId) {
          this.touchMoveId = -1;
          this.setTouchMove(0, 0);
        }
      }
    };
    touchLayer.addEventListener('touchend', end);
    touchLayer.addEventListener('touchcancel', end);
  }

  private touchMoveId = -1;
  private touchMoveStart: [number, number] = [0, 0];

  /** Touch buttons (jump / break / place / fly) are wired by the UI. */
  bindButton(el: HTMLElement, down: () => void, up?: () => void): void {
    el.addEventListener('touchstart', (e) => { e.preventDefault(); e.stopPropagation(); down(); }, { passive: false });
    if (up) el.addEventListener('touchend', (e) => { e.preventDefault(); up(); }, { passive: false });
    el.addEventListener('mousedown', (e) => { e.stopPropagation(); down(); });
    if (up) el.addEventListener('mouseup', up);
  }
}
