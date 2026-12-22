// DOM-based HUD: hotbar, debug overlay, toasts, touch buttons. The browser's
// compositor draws this, off the GPU frame budget.

export const HOTBAR_BLOCKS = [3, 2, 1, 12, 11, 6, 7, 4, 14];

export const BLOCK_NAMES = [
  'air', 'stone', 'dirt', 'grass', 'sand', 'water', 'log', 'leaves', 'coal ore', 'iron ore',
  'gold ore', 'planks', 'cobble', 'brick', 'glass', 'ice', 'lava', 'fire', 'steam', 'gravel',
  'bedrock', 'tallgrass', 'seed', 'plant', 'plant', 'ash', 'snow',
];

/** One line of law per material id — the inspector's observation text. */
export const LAW_TEXT = [
  'unformed space — matter can take its place here',
  'earth at rest · melts at 1500 K',
  'soft earth · plants root in it',
  'living surface · plants root in it',
  'falls under gravity',
  'freezes ≤270 K · boils ≥373 K · carries heat',
  'wood · burns',
  'canopy · burns fast',
  'stone veined with fuel · burns',
  'stone veined with iron',
  'stone veined with gold',
  'worked wood · burns',
  'broken stone · melts at 1500 K',
  'fired clay',
  'transparent — light passes, bodies don’t',
  'frozen water · melts ≥274 K',
  '1300 K · ignites the flammable · sets water to stone',
  'a process, not a thing · dies to ash',
  'risen vapor · condenses ≤368 K',
  'falls under gravity',
  'the floor of the world — unchanging',
  'grown · needs light ≥8 with soil nearby',
  'sleeps until light, soil and water agree',
  'growing · light ≥8 with soil or water',
  'growing · light ≥8 with soil or water',
  'what fire leaves behind',
  'melts ≥274 K',
];

export class UI {
  private hotbarEl: HTMLElement;
  private debugEl: HTMLElement;
  private toastEl: HTMLElement;
  private inspectorEl: HTMLElement | null;
  private slots: HTMLElement[] = [];
  selected = 0;
  onSelect: (i: number) => void = () => {};

  constructor(colors: Uint8Array, tiles: Uint8Array, blockCount: number) {
    this.hotbarEl = document.getElementById('hotbar')!;
    this.debugEl = document.getElementById('debug')!;
    this.toastEl = document.getElementById('toast')!;
    this.inspectorEl = document.getElementById('inspector');
    for (let i = 0; i < HOTBAR_BLOCKS.length; i++) {
      const id = HOTBAR_BLOCKS[i];
      const d = document.createElement('div');
      d.className = 'slot';
      const c = document.createElement('span');
      c.className = 'swatch';
      const r = colors[id * 3], g = colors[id * 3 + 1], b = colors[id * 3 + 2];
      c.style.background = `rgb(${r},${g},${b})`;
      const n = document.createElement('span');
      n.className = 'label';
      n.textContent = BLOCK_NAMES[id] ?? String(id);
      d.appendChild(c);
      d.appendChild(n);
      d.addEventListener('click', () => this.setSelected(i));
      this.hotbarEl.appendChild(d);
      this.slots.push(d);
    }
    void tiles;
    void blockCount;
    this.setSelected(0);
  }

  setSelected(i: number): void {
    this.selected = i;
    this.slots.forEach((s, k) => s.classList.toggle('sel', k === i));
    this.onSelect(i);
  }

  selectedBlock(): number {
    return HOTBAR_BLOCKS[this.selected];
  }

  setDebug(text: string): void {
    this.debugEl.textContent = text;
  }

  /** Show/hide the aimed-material inspector (null hides). */
  setInspector(text: string | null): void {
    if (!this.inspectorEl) return;
    if (text) {
      this.inspectorEl.textContent = text;
      this.inspectorEl.style.display = 'block';
    } else {
      this.inspectorEl.style.display = 'none';
    }
  }

  toast(msg: string): void {
    this.toastEl.textContent = msg;
    this.toastEl.classList.add('show');
    window.clearTimeout((this.toastEl as unknown as { _t: number })._t);
    (this.toastEl as unknown as { _t: number })._t = window.setTimeout(
      () => this.toastEl.classList.remove('show'),
      2600,
    );
  }

  bindButtons(handlers: {
    jump: () => void; jumpUp?: () => void; break: () => void; place: () => void; fly: () => void; save: () => void; laws?: () => void;
  }): void {
    const bind = (id: string, down: () => void, up?: () => void) => {
      const el = document.getElementById(id);
      if (!el) return;
      el.addEventListener('touchstart', (e) => { e.preventDefault(); e.stopPropagation(); down(); }, { passive: false });
      el.addEventListener('mousedown', (e) => { e.stopPropagation(); down(); });
      if (up) {
        el.addEventListener('touchend', (e) => { e.preventDefault(); up(); }, { passive: false });
        el.addEventListener('touchcancel', () => up());
        el.addEventListener('mouseup', () => up());
        el.addEventListener('mouseleave', () => up());
      }
    };
    bind('btn-jump', handlers.jump, handlers.jumpUp);
    bind('btn-break', handlers.break);
    bind('btn-place', handlers.place);
    bind('btn-fly', handlers.fly);
    bind('btn-save', handlers.save);
    if (handlers.laws) bind('btn-laws', handlers.laws);
  }
}
