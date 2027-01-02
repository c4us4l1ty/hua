// The Book's Forge (造): authoring is delegated to HuaKernel.declareMatter.
// This module only renders the validated world table and reports ABI refusals;
// it never keeps a second declaration parser or a mutable global matter list.

import type { DeclaredMatter } from './matter';
import { glyph } from './ui';

const el = (tag: string, cls: string, ...children: (Node | string)[]): HTMLElement => {
  const node = document.createElement(tag);
  node.className = cls;
  node.append(...children);
  return node;
};

const REFUSAL: Record<number, string> = {
  [-1]: 'the world or source buffer is unavailable',
  [-2]: 'the declaration is not valid UTF-8',
  [-3]: 'invalid declaration: check its keys, kind and values',
  [-4]: 'that name is already declared or reserved by a built-in row',
  [-5]: 'the 256-row material table is full',
};

export class Forge {
  constructor(
    private source: HTMLTextAreaElement,
    private button: HTMLButtonElement,
    private status: HTMLElement,
    private list: HTMLElement,
    private declare: (source: string) => number,
    private declarations: () => readonly DeclaredMatter[],
  ) {
    this.button.addEventListener('click', (event) => {
      event.stopPropagation();
      this.submit();
    });
    // The Book closes on a panel click. Authoring clicks must not close it.
    this.source.addEventListener('click', (event) => event.stopPropagation());
    this.source.addEventListener('keydown', (event) => event.stopPropagation());
    this.button.addEventListener('keydown', (event) => event.stopPropagation());
    this.render(this.declarations());
  }

  private submit(): void {
    let id: number;
    try {
      id = this.declare(this.source.value);
    } catch (error) {
      this.status.classList.add('error');
      this.status.textContent = `Forge could not read the world: ${error instanceof Error ? error.message : String(error)}`;
      return;
    }
    if (id < 0) {
      this.status.classList.add('error');
      this.status.textContent = `Declaration refused (${id}): ${REFUSAL[id] ?? 'unknown kernel error'}`;
      return;
    }
    const row = this.declarations().find((d) => d.id === id);
    this.status.classList.remove('error');
    this.status.textContent = `Declared ${row?.name ?? `id ${id}`} as matter id ${id}. It is now in the palette.`;
    this.source.value = '';
    this.render(this.declarations());
  }

  private render(rows: readonly DeclaredMatter[]): void {
    if (rows.length === 0) {
      this.list.replaceChildren(el('p', 'forge-empty', 'No declared matter yet. The kernel will validate each row before it joins the palette.'));
      return;
    }
    this.list.replaceChildren(...rows.map((row) => el(
      'div', 'forge-row',
      glyph(row.matter.glyph),
      el('div', 'forge-row-text',
        el('b', '', `${row.name} · ${row.kind} · id ${row.id}`),
        el('pre', '', row.source),
      ),
    )));
  }
}
