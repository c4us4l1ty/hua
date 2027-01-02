// What each kind of matter looks like, what it is called, and the law it obeys.
// Ids match the kernel's table (crates/hua-core/src/blocks.rs). Colours are
// albedo: the light of the hour is applied on top of them.

/** 五行, the five phases. Each has its note in the sound. */
export type Phase = 'earth' | 'metal' | 'wood' | 'fire' | 'water' | 'none';

export interface Matter {
  glyph: string;
  name: string;
  /** sRGB albedo. */
  color: [number, number, number];
  phase: Phase;
  law: string;
}

const m = (glyph: string, name: string, hex: number, phase: Phase, law: string): Matter => ({
  glyph,
  name,
  color: [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255],
  phase,
  law,
});

export const MATTER: Matter[] = [
  m('虚', 'the void', 0x000000, 'none', 'unformed space; matter can take its place here'),
  m('石', 'stone', 0x8e867a, 'earth', 'earth at rest; no fire here can melt it'),
  m('土', 'soil', 0x664a30, 'earth', 'plants take root in it'),
  m('草', 'turf', 0x496a26, 'wood', 'living skin of the land'),
  m('沙', 'sand', 0xbba576, 'earth', 'falls when nothing holds it'),
  m('水', 'water', 0x1f3c50, 'water', 'flows and falls; boils at 368 K up here'),
  m('木', 'wood', 0x4d3a2a, 'wood', 'burns'),
  m('叶', 'leaves', 0x2b441e, 'wood', 'burns'),
  m('炭', 'coal seam', 0x7b7773, 'fire', 'stone veined with black'),
  m('铁', 'iron seam', 0x8b8078, 'metal', 'stone veined with iron'),
  m('金', 'gold seam', 0x8f877a, 'metal', 'stone veined with gold'),
  m('板', 'planks', 0xa27a4d, 'wood', 'worked wood; burns'),
  m('磊', 'cobble', 0x807d76, 'earth', 'heaped stones'),
  m('砖', 'brick', 0x964e3b, 'earth', 'fired clay'),
  m('璃', 'glass', 0xcfe0e4, 'metal', 'light passes, bodies do not'),
  m('冰', 'ice', 0xa9cbe2, 'water', 'melts at 274 K'),
  m('熔', 'molten stone', 0xd4462c, 'fire', '1300 K; kindles what can burn, turns water to steam'),
  m('火', 'fire', 0xe2642c, 'fire', 'a process, not a thing; it ends when its fuel does'),
  m('汽', 'steam', 0xe4e8ee, 'water', 'condenses at 368 K'),
  m('砾', 'gravel', 0x86765f, 'earth', 'falls when nothing holds it'),
  m('磐', 'bedrock', 0x35363a, 'earth', 'the floor of the world'),
  m('茅', 'tall grass', 0x56782a, 'wood', 'grown; burns'),
  m('种', 'seed', 0x8a7434, 'wood', 'sleeps until light and soil or water agree'),
  m('芽', 'sprout', 0x6f9438, 'wood', 'growing'),
  m('苗', 'seedling', 0x4f7c2c, 'wood', 'growing'),
  m('灰', 'ash', 0x5d5955, 'earth', 'what fire leaves behind; falls'),
  m('雪', 'snow', 0xe6ebf4, 'water', 'melts at 274 K'),
  m('脉', 'pulse', 0xd0602a, 'fire', 'the pulse is a level; it thins one step with every cell'),
  m('灯', 'lamp', 0x6f747c, 'fire', 'it answers the pulse beside it'),
  m('门', 'gate', 0x405260, 'metal', 'it opens only where two pulses meet'),
  m('闩', 'latch', 0x3a4654, 'metal', 'a rising edge flips it; it holds until the next edge'),
  m('计', 'counter', 0x4a3f54, 'metal', 'a rising edge steps it; its high bit holds for two counts'),
  m('非', 'inverter', 0x5b6470, 'metal', 'set against a block, it faces away: lit while nothing reaches it from behind'),
  m('显', 'display', 0x8a6a2e, 'metal', 'shows the counter or register beside it as its brightness'),
  m('存', 'register', 0x3d5a4a, 'metal', 'counts rising edges to fifteen; loads a nibble from its clock and data faces'),
  m('择', 'select', 0x4b5d67, 'metal', 'control chooses input B when high, otherwise input A; four directed faces'),
];

export const WATER = 5;
export const LAVA = 16;
export const FIRE = 17;
export const STEAM = 18;

/** Why something became something else; index = the kernel's cause code. */
export const CAUSES: { glyph: string; text: string }[] = [
  { glyph: '化', text: '' },
  { glyph: '热', text: 'by heat' },
  { glyph: '寒', text: 'by cold' },
  { glyph: '合', text: 'where water met molten stone' },
  { glyph: '燃', text: 'kindled' },
  { glyph: '尽', text: 'fuel spent' },
  { glyph: '灭', text: 'quenched' },
  { glyph: '长', text: 'by growth' },
  { glyph: '散', text: 'dispersed' },
  { glyph: '灭', text: 'by decay' },
  { glyph: '散', text: 'by reproduction' },
  { glyph: '消', text: 'by thinning' },
  { glyph: '气', text: 'by evaporation' },
  { glyph: '气', text: 'by saturation into a cloud' },
  { glyph: '水', text: 'by rain impact' },
  { glyph: '沙', text: 'by flowing-water erosion' },
  { glyph: '沉', text: 'by sediment deposition' },
];

/** What the player can bring into being, in palette order. */
export const PALETTE = [2, 1, 4, 5, 16, 17, 6, 22, 15, 11, 12, 14, 27, 28, 29, 30, 18, 31, 32, 33, 34, 35];

/** The small part of the kernel ABI needed to rebuild this world's client table. */
export interface DeclarationKernel {
  blockCount(): number;
  declarationCount(): number;
  declarationSource(index: number): string | null;
  declareMatter(source: string): number;
}

/** A declaration and the presentation metadata derived from its validated row. */
export interface DeclaredMatter {
  id: number;
  /** Canonical source returned by the kernel, not the author's formatting. */
  source: string;
  name: string;
  kind: string;
  matter: Matter;
}

function sourceField(source: string, key: string): string {
  for (const raw of source.split('\n')) {
    const line = raw.split('#', 1)[0].trim();
    const at = line.indexOf('=');
    if (at >= 0 && line.slice(0, at).trim() === key) return line.slice(at + 1).trim();
  }
  return '';
}

/**
 * Presentation is deliberately separate from simulation data. The declaration
 * language has no colour or glyph fields, so declared rows use a common Forge
 * glyph and a fixed kind colour. These are client labels, not physical claims;
 * the kernel remains the authority for the row and its Unknown SI quantities.
 */
function declaredMatter(id: number, source: string): DeclaredMatter {
  const name = sourceField(source, 'name') || `declared-${id}`;
  const kind = sourceField(source, 'kind') || 'solid';
  const phase: Phase = kind === 'liquid' ? 'water' : kind === 'fire' || kind === 'lamp' ? 'fire' : 'none';
  const color: [number, number, number] = kind === 'liquid' ? [31, 60, 80]
    : kind === 'gas' ? [190, 200, 210]
      : kind === 'fire' ? [210, 90, 45]
        : kind === 'lamp' ? [220, 180, 80]
          : kind === 'solid' ? [142, 134, 122]
            : [100, 110, 120];
  return {
    id,
    source,
    name,
    kind,
    matter: {
      glyph: kind === 'program' ? '序' : '造',
      name,
      color,
      phase,
      law: kind === 'program'
        ? 'declared data-only eight-entry process table; control/A/B wiring; SI quantities Unknown'
        : `declared ${kind} row; author-supplied gameplay constants; SI quantities Unknown`,
    },
  };
}

/**
 * A world's client-side matter table. Built-in rows and the asks palette stay
 * immutable; declarations append in kernel id order and are rebuilt atomically
 * from canonical ABI sources after a declare or a save load.
 */
export class MatterTable {
  private table: Matter[] = MATTER.slice();
  private declared: DeclaredMatter[] = [];

  at(id: number): Matter | undefined {
    return this.table[id];
  }

  rows(): readonly Matter[] {
    return this.table;
  }

  get palette(): number[] {
    return [...PALETTE, ...this.declared.map((d) => d.id)];
  }

  declarations(): readonly DeclaredMatter[] {
    return this.declared;
  }

  declaredIds(): number[] {
    return this.declared.map((d) => d.id);
  }

  /** Replace the table only after every canonical row has been read successfully. */
  sync(kernel: DeclarationKernel): void {
    const count = kernel.declarationCount();
    if (!Number.isInteger(count) || count < 0) throw new Error('invalid declaration count');
    const rows = MATTER.slice();
    const declared: DeclaredMatter[] = [];
    for (let i = 0; i < count; i++) {
      const source = kernel.declarationSource(i);
      if (source === null) throw new Error(`could not read declaration ${i}`);
      const id = MATTER.length + i;
      const row = declaredMatter(id, source);
      rows.push(row.matter);
      declared.push(row);
    }
    if (kernel.blockCount() !== rows.length) {
      throw new Error(`world table has ${kernel.blockCount()} rows but ${rows.length} client rows`);
    }
    this.table = rows;
    this.declared = declared;
  }

  /** Route authoring through the kernel validator; a refusal changes nothing. */
  declare(kernel: DeclarationKernel, source: string): number {
    const id = kernel.declareMatter(source);
    if (id >= 0) this.sync(kernel);
    return id;
  }
}
