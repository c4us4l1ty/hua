// The DOM layer: the matter bar, inscriptions, the Book of Transformations (化书),
// toasts and touch buttons. The browser composites it off the GPU frame budget.

import { GLYPHS } from './glyphs';
import { CAUSES, MATTER, PALETTE } from './matter';

/** A brush character as inline SVG. */
export function glyph(ch: string, cls = 'g'): SVGSVGElement {
  const NS = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(NS, 'svg');
  svg.setAttribute('viewBox', '0 0 500 500');
  svg.setAttribute('class', cls);
  svg.setAttribute('aria-label', ch);
  const path = document.createElementNS(NS, 'path');
  path.setAttribute('d', GLYPHS[ch] ?? '');
  svg.appendChild(path);
  return svg;
}

/** Fill every `<i data-glyph="x">` in the page with its brush character. */
export function paintGlyphs(root: ParentNode = document): void {
  root.querySelectorAll<HTMLElement>('[data-glyph]').forEach((el) => {
    el.replaceChildren(...[...el.dataset.glyph!].map((ch) => glyph(ch)));
  });
}

const el = (tag: string, cls: string, ...children: (Node | string)[]): HTMLElement => {
  const node = document.createElement(tag);
  node.className = cls;
  node.append(...children);
  return node;
};

interface Entry {
  from: number;
  to: number;
  cause: number;
}

const BOOK_KEY = 'hua.book';

/** 化书: every kind of transformation witnessed so far, in order of discovery. */
export class Book {
  private entries: Entry[] = [];
  private known = new Set<string>();

  constructor(private list: HTMLElement, private count: HTMLElement) {
    try {
      const saved = JSON.parse(localStorage.getItem(BOOK_KEY) ?? '[]') as Entry[];
      for (const e of saved) if (MATTER[e.from] && MATTER[e.to] && CAUSES[e.cause]) this.add(e);
    } catch { /* a torn page is an empty book */ }
    this.render();
  }

  private add(e: Entry): boolean {
    const key = `${e.from}>${e.to}:${e.cause}`;
    if (this.known.has(key)) return false;
    this.known.add(key);
    this.entries.push(e);
    return true;
  }

  /** Returns true the first time this kind of change is seen. */
  witness(from: number, to: number, cause: number): boolean {
    if (!MATTER[from] || !MATTER[to] || !CAUSES[cause]) return false;
    if (!this.add({ from, to, cause })) return false;
    try { localStorage.setItem(BOOK_KEY, JSON.stringify(this.entries)); } catch { /* private mode */ }
    this.render();
    return true;
  }

  static line(from: number, to: number, cause: number): HTMLElement {
    return el(
      'div', 'line',
      glyph(MATTER[from].glyph), el('span', 'by', glyph(CAUSES[cause].glyph), el('i', 'arrow')), glyph(MATTER[to].glyph),
      el('span', 'gloss', `${MATTER[from].name} became ${MATTER[to].name}, ${CAUSES[cause].text}`),
    );
  }

  private render(): void {
    this.count.textContent = this.entries.length
      ? `${this.entries.length} transformation${this.entries.length === 1 ? '' : 's'} inscribed`
      : 'Nothing inscribed yet. Make things meet, and watch what they become.';
    this.list.replaceChildren(...this.entries.map((e) => Book.line(e.from, e.to, e.cause)));
  }
}

export class UI {
  private paletteEl = document.getElementById('palette')!;
  private debugEl = document.getElementById('debug')!;
  private toastEl = document.getElementById('toast')!;
  private inscriptionEl = document.getElementById('inscription')!;
  private discoveryEl = document.getElementById('discovery')!;
  private pending: Node[] = [];
  private announcing = false;
  private inscribed = -1;
  private toastTimer = 0;
  private slots: HTMLElement[] = [];
  selected = 0;
  onSelect: (i: number) => void = () => {};

  constructor() {
    PALETTE.forEach((id, i) => {
      const mat = MATTER[id];
      const slot = el('button', 'slot', glyph(mat.glyph), el('small', '', mat.name.split(' ')[0]));
      slot.setAttribute('type', 'button');
      const key = '1234567890-='[i];
      slot.title = `${mat.name} (${key})`;
      const [r, g, b] = mat.color;
      slot.style.setProperty('--swatch', `rgb(${r},${g},${b})`);
      slot.addEventListener('click', () => this.setSelected(i));
      this.paletteEl.appendChild(slot);
      this.slots.push(slot);
    });
    this.setSelected(0);
  }

  setSelected(i: number): void {
    this.selected = i;
    this.slots.forEach((s, k) => s.classList.toggle('sel', k === i));
    this.slots[i]?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    this.onSelect(i);
  }

  selectedBlock(): number {
    return PALETTE[this.selected];
  }

  setDebug(text: string): void {
    this.debugEl.textContent = text;
  }

  toggleDebug(): void {
    this.debugEl.classList.toggle('show');
  }

  get debugShown(): boolean {
    return this.debugEl.classList.contains('show');
  }

  /** Name the matter under the brush; `null` clears it. */
  inscribe(id: number | null, temp = 0, light = 0): void {
    if (id === null || !MATTER[id]) {
      this.inscriptionEl.classList.remove('show');
      this.inscribed = -1;
      return;
    }
    const mat = MATTER[id];
    if (this.inscribed !== id) {
      this.inscribed = id;
      this.inscriptionEl.replaceChildren(
        glyph(mat.glyph, 'g great'),
        el('div', '', el('b', '', mat.name), el('span', 'state', ''), el('em', '', mat.law)),
      );
    }
    this.inscriptionEl.querySelector('.state')!.textContent = `${temp} K, light ${light}`;
    this.inscriptionEl.classList.add('show');
  }

  toast(content: string | Node): void {
    this.toastEl.replaceChildren(content);
    this.toastEl.classList.add('show');
    window.clearTimeout(this.toastTimer);
    this.toastTimer = window.setTimeout(() => this.toastEl.classList.remove('show'), 3200);
  }

  /** A newly witnessed transformation, shown one at a time. */
  announce(line: Node): void {
    this.pending.push(line);
    if (!this.announcing) this.nextAnnouncement();
  }

  private nextAnnouncement(): void {
    const line = this.pending.shift();
    this.announcing = !!line;
    if (!line) return;
    this.discoveryEl.replaceChildren(el('span', 'new', 'Inscribed in the', glyph('化'), glyph('书')), line);
    this.discoveryEl.classList.add('show');
    window.setTimeout(() => {
      this.discoveryEl.classList.remove('show');
      window.setTimeout(() => this.nextAnnouncement(), 300);
    }, 3600);
  }

  bindButtons(handlers: {
    jump: () => void; jumpUp: () => void; break: () => void; place: () => void;
    fly: () => void; save: () => void; laws: () => void; book: () => void;
  }): void {
    const bind = (id: string, down: () => void, up?: () => void) => {
      const button = document.getElementById(id);
      if (!button) return;
      button.addEventListener('touchstart', (e) => { e.preventDefault(); e.stopPropagation(); down(); }, { passive: false });
      button.addEventListener('mousedown', (e) => { e.stopPropagation(); down(); });
      if (up) {
        button.addEventListener('touchend', (e) => { e.preventDefault(); up(); }, { passive: false });
        button.addEventListener('touchcancel', () => up());
        button.addEventListener('mouseup', () => up());
        button.addEventListener('mouseleave', () => up());
      }
    };
    bind('btn-jump', handlers.jump, handlers.jumpUp);
    bind('btn-break', handlers.break);
    bind('btn-place', handlers.place);
    bind('btn-fly', handlers.fly);
    bind('btn-save', handlers.save);
    bind('btn-laws', handlers.laws);
    bind('btn-book', handlers.book);
  }
}
