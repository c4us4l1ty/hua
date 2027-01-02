// The DOM layer: the matter bar, inscriptions, the Book of Transformations (化书),
// toasts and touch buttons. The browser composites it off the GPU frame budget.

import { GLYPHS } from './glyphs';
import { CAUSES, MATTER, PALETTE } from './matter';
import {
  ASKS, applyAsk, createAskState, mergeAskState, unlockedIds as askUnlockedIds,
  type Ask, type AskState,
} from './asks.js';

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
  private asks: AskState = createAskState();

  constructor(private list: HTMLElement, private count: HTMLElement, private asksEl: HTMLElement) {
    let savedDone: unknown;
    try {
      const raw = JSON.parse(localStorage.getItem(BOOK_KEY) ?? '[]') as
        | Entry[]
        | { entries?: Entry[]; asks?: unknown };
      // Legacy saves are a bare entries array; current saves carry the asks'
      // completion list beside them. Either way the entries themselves prove
      // completions (mergeAskState), so no discovery is ever lost (D22).
      const savedEntries = Array.isArray(raw) ? raw : raw.entries;
      savedDone = Array.isArray(raw) ? undefined : raw.asks;
      if (Array.isArray(savedEntries)) {
        for (const e of savedEntries) if (MATTER[e.from] && MATTER[e.to] && CAUSES[e.cause]) this.add(e);
      }
    } catch { /* a torn page is an empty book */ }
    this.asks = mergeAskState(savedDone, this.entries);
    this.render();
    this.renderAsks();
  }

  private persist(): void {
    try {
      localStorage.setItem(BOOK_KEY, JSON.stringify({ entries: this.entries, asks: this.asks.done }));
    } catch { /* private mode */ }
  }

  private add(e: Entry): boolean {
    const key = `${e.from}>${e.to}:${e.cause}`;
    if (this.known.has(key)) return false;
    this.known.add(key);
    this.entries.push(e);
    return true;
  }

  /**
   * Inscribe one witnessed transformation. `fresh` is true the first time
   * this kind of change is seen; `completed` is the ask it answered, if any
   * (an ask completes even for an already-inscribed transformation, e.g.
   * the first witness after a legacy save that hydrate already covered —
   * normally null then, since load-time merge completes it first).
   */
  witness(from: number, to: number, cause: number): { fresh: boolean; completed: Ask | null } {
    if (!MATTER[from] || !MATTER[to] || !CAUSES[cause]) return { fresh: false, completed: null };
    const fresh = this.add({ from, to, cause });
    const completed = applyAsk(this.asks, from, to, cause);
    if (fresh || completed) {
      this.persist();
      this.render();
      if (completed) this.renderAsks();
    }
    return { fresh, completed };
  }

  /** Block ids the Book has put in the hand: starter matter plus ask rewards. */
  unlockedIds(): number[] {
    return askUnlockedIds(this.asks);
  }

  private renderAsks(): void {
    const head = el('div', 'asks-head', `The Book asks (${this.asks.done.length}/${ASKS.length})`);
    const rows = ASKS.map((a) => {
      const done = this.asks.done.includes(a.id);
      const reward = a.unlocks !== null
        ? ` — ${MATTER[a.unlocks].name} joins your hand`
        : ' — the Book is satisfied';
      return el(
        'div', done ? 'ask done' : 'ask',
        el('span', 'ask-title', `${done ? '✓ ' : '○ '}${a.title}`),
        el('span', 'ask-hint', done ? reward : a.hint),
      );
    });
    this.asksEl.replaceChildren(head, ...rows);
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
  /** Matter the Book has unlocked; everything until main.ts sets the real set. */
  private unlocked: ReadonlySet<number> = new Set(PALETTE);
  selected = 0;
  onSelect: (i: number) => void = () => {};

  constructor() {
    PALETTE.forEach((id, i) => {
      const mat = MATTER[id];
      const slot = el('button', 'slot', glyph(mat.glyph), el('small', '', mat.name.split(' ')[0]));
      slot.setAttribute('type', 'button');
      const key = "1234567890-=[]\\;',./q"[i];
      slot.title = `${mat.name} (${key})`;
      const [r, g, b] = mat.color;
      slot.style.setProperty('--swatch', `rgb(${r},${g},${b})`);
      slot.addEventListener('click', () => this.setSelected(i));
      this.paletteEl.appendChild(slot);
      this.slots.push(slot);
    });
    this.setSelected(0);
  }

  private select(i: number): void {
    this.selected = i;
    this.slots.forEach((s, k) => s.classList.toggle('sel', k === i));
    this.slots[i]?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    this.onSelect(i);
  }

  /** Choose a slot — unless the Book has not unlocked its matter yet. */
  setSelected(i: number): void {
    if (!this.unlocked.has(PALETTE[i])) {
      this.toast('Locked — the Book asks. Press B to see what it wants.');
      return;
    }
    this.select(i);
  }

  /** Apply the Book's unlocked set: locked slots dim; selection never rests on one. */
  setUnlocked(ids: Iterable<number>): void {
    this.unlocked = new Set(ids);
    this.slots.forEach((s, i) => s.classList.toggle('locked', !this.unlocked.has(PALETTE[i])));
    if (!this.unlocked.has(PALETTE[this.selected])) {
      const first = PALETTE.findIndex((id) => this.unlocked.has(id));
      if (first >= 0) this.select(first);
    }
  }

  selectedBlock(): number {
    const id = PALETTE[this.selected];
    if (this.unlocked.has(id)) return id;
    return PALETTE.find((x) => this.unlocked.has(x)) ?? PALETTE[0];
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
