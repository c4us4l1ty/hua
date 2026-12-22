// Procedural texture atlas, generated at boot on a canvas. Zero binary assets.
//
// The atlas is a 16x16 grid of 16x16 px tiles (256x256 px). Each tile is painted from
// the block's material colour plus a material-specific pattern, so a new block is a
// new row in the material table and a new tile here — never a shipped image.

export const ATLAS_TILES = 16;
export const ATLAS_PX = 256;
export const TILE_PX = 16;

// Tile indices must match crates/hua-core/src/blocks.rs.
export const T = {
  GRASS_TOP: 0, GRASS_SIDE: 1, DIRT: 2, STONE: 3, SAND: 4, WATER: 5,
  LOG_SIDE: 6, LOG_TOP: 8, LEAVES: 9, COAL: 10, IRON: 11, GOLD: 12,
  PLANKS: 13, COBBLE: 14, BRICK: 15, GLASS: 16, ICE: 17, LAVA: 18,
  FIRE: 19, GRAVEL: 20, BEDROCK: 21, TALLGRASS: 22, SEED: 23, PLANT1: 24,
  PLANT2: 25, ASH: 26, SNOW: 27,
};

/** Deterministic per-pixel hash in [0,1). */
function h2(x: number, y: number, s: number): number {
  let h = (x * 374761393 + y * 668265263 + s * 2246822519) | 0;
  h = (h ^ (h >>> 13)) | 0;
  h = Math.imul(h, 1274126177);
  h = (h ^ (h >>> 16)) >>> 0;
  return h / 4294967296;
}

function clamp(v: number, a: number, b: number): number {
  return v < a ? a : v > b ? b : v;
}

type Rgb = [number, number, number];

const CUTOUT = new Set<number>([T.TALLGRASS, T.SEED, T.PLANT1, T.PLANT2, T.FIRE]);

function shade(c: Rgb, f: number): string {
  return `rgb(${clamp(Math.round(c[0] * f), 0, 255)},${clamp(Math.round(c[1] * f), 0, 255)},${clamp(
    Math.round(c[2] * f),
    0,
    255,
  )})`;
}

export class Atlas {
  readonly canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;

  constructor(colors: Uint8Array, tiles: Uint8Array, blockCount: number) {
    this.canvas = document.createElement('canvas');
    this.canvas.width = ATLAS_PX;
    this.canvas.height = ATLAS_PX;
    const ctx = this.canvas.getContext('2d');
    if (!ctx) throw new Error('2d context unavailable');
    this.ctx = ctx;
    ctx.clearRect(0, 0, ATLAS_PX, ATLAS_PX);
    for (let id = 0; id < blockCount; id++) {
      const top = tiles[id * 3];
      const side = tiles[id * 3 + 1];
      const bottom = tiles[id * 3 + 2];
      const color: Rgb = [colors[id * 3], colors[id * 3 + 1], colors[id * 3 + 2]];
      this.paintTile(top, color, id, true);
      if (side !== top) this.paintTile(side, color, id, false);
      if (bottom !== top && bottom !== side) this.paintTile(bottom, color, id, false);
    }
  }

  private tileOrigin(t: number): [number, number] {
    return [(t % ATLAS_TILES) * TILE_PX, Math.floor(t / ATLAS_TILES) * TILE_PX];
  }

  private paintTile(t: number, color: Rgb, id: number, isTop: boolean): void {
    const [ox, oy] = this.tileOrigin(t);
    const ctx = this.ctx;
    ctx.save();
    ctx.beginPath();
    ctx.rect(ox, oy, TILE_PX, TILE_PX);
    ctx.clip();
    const seed = id * 7919 + t * 104729;

    if (CUTOUT.has(t)) {
      this.paintCutout(t, color, ox, oy, seed);
      ctx.restore();
      return;
    }

    // Base fill with per-pixel value variation.
    for (let y = 0; y < TILE_PX; y++) {
      for (let x = 0; x < TILE_PX; x++) {
        const n = h2(x, y, seed);
        ctx.fillStyle = shade(color, 0.86 + n * 0.26);
        ctx.fillRect(ox + x, oy + y, 1, 1);
      }
    }

    switch (t) {
      case T.GRASS_TOP:
        this.speckle(ox, oy, seed, color, 0.20, 0.9, 1.12);
        break;
      case T.GRASS_SIDE: {
        // Dirt body with a grass cap.
        for (let x = 0; x < TILE_PX; x++) {
          const depth = 3 + Math.floor(h2(x, 0, seed) * 3);
          for (let y = 0; y < TILE_PX; y++) {
            const isGrass = y < depth;
            const n = h2(x, y, seed + 1);
            ctx.fillStyle = isGrass ? shade([63, 90, 46], 0.85 + n * 0.3) : shade([107, 90, 67], 0.85 + n * 0.3);
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      }
      case T.DIRT:
        this.speckle(ox, oy, seed, color, 0.22, 0.85, 1.15);
        break;
      case T.STONE:
        this.speckle(ox, oy, seed, color, 0.30, 0.82, 1.18);
        this.cracks(ox, oy, seed, [70, 78, 88]);
        break;
      case T.SAND:
        this.speckle(ox, oy, seed, color, 0.18, 0.92, 1.1);
        break;
      case T.WATER:
        for (let y = 0; y < TILE_PX; y++) {
          for (let x = 0; x < TILE_PX; x++) {
            const n = h2(x, y, seed);
            ctx.fillStyle = `rgba(47,95,122,${0.82 + n * 0.16})`;
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      case T.LOG_SIDE:
        for (let x = 0; x < TILE_PX; x++) {
          const stripe = h2(x, 0, seed);
          for (let y = 0; y < TILE_PX; y++) {
            const n = h2(x, y, seed + 2);
            ctx.fillStyle = shade(color, 0.75 + stripe * 0.3 + n * 0.15);
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      case T.LOG_TOP:
        for (let y = 0; y < TILE_PX; y++) {
          for (let x = 0; x < TILE_PX; x++) {
            const dx = x - 7.5;
            const dy = y - 7.5;
            const r = Math.sqrt(dx * dx + dy * dy);
            const ring = 0.5 + 0.5 * Math.sin(r * 1.6);
            ctx.fillStyle = shade(color, 0.7 + ring * 0.4);
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      case T.LEAVES:
        for (let y = 0; y < TILE_PX; y++) {
          for (let x = 0; x < TILE_PX; x++) {
            const n = h2(x, y, seed);
            ctx.fillStyle = n < 0.12 ? 'rgba(0,0,0,0)' : shade(color, 0.7 + n * 0.6);
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      case T.COAL:
      case T.IRON:
      case T.GOLD:
        this.speckle(ox, oy, seed, color, 0.3, 0.82, 1.18);
        this.veins(ox, oy, seed, t === T.COAL ? [26, 28, 32] : t === T.IRON ? [196, 158, 128] : [246, 214, 110]);
        break;
      case T.PLANKS:
        for (let y = 0; y < TILE_PX; y++) {
          for (let x = 0; x < TILE_PX; x++) {
            const plank = Math.floor(y / 4);
            const seam = y % 4 === 3;
            const n = h2(x, y, seed + plank);
            ctx.fillStyle = seam ? shade(color, 0.55) : shade(color, 0.85 + n * 0.25);
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      case T.COBBLE:
        this.cells(ox, oy, seed, color);
        break;
      case T.BRICK:
        for (let y = 0; y < TILE_PX; y++) {
          for (let x = 0; x < TILE_PX; x++) {
            const row = Math.floor(y / 4);
            const off = row % 2 === 0 ? 0 : 4;
            const seam = y % 4 === 3 || (x + off) % 8 === 7;
            const n = h2(x, y, seed + row);
            ctx.fillStyle = seam ? shade([70, 62, 58], 0.8 + n * 0.2) : shade(color, 0.85 + n * 0.25);
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      case T.GLASS:
        ctx.clearRect(ox, oy, TILE_PX, TILE_PX);
        ctx.fillStyle = 'rgba(190,208,220,0.30)';
        ctx.fillRect(ox, oy, TILE_PX, TILE_PX);
        ctx.fillStyle = 'rgba(230,240,248,0.85)';
        ctx.fillRect(ox, oy, TILE_PX, 1);
        ctx.fillRect(ox, oy + TILE_PX - 1, TILE_PX, 1);
        ctx.fillRect(ox, oy, 1, TILE_PX);
        ctx.fillRect(ox + TILE_PX - 1, oy, 1, TILE_PX);
        break;
      case T.ICE:
        for (let y = 0; y < TILE_PX; y++) {
          for (let x = 0; x < TILE_PX; x++) {
            const n = h2(x, y, seed);
            ctx.fillStyle = `rgba(168,200,216,${0.75 + n * 0.2})`;
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      case T.LAVA:
        for (let y = 0; y < TILE_PX; y++) {
          for (let x = 0; x < TILE_PX; x++) {
            const n = h2(x, y, seed) * 0.6 + h2(x >> 1, y >> 1, seed + 5) * 0.4;
            ctx.fillStyle = n > 0.62 ? shade([250, 190, 80], 0.9 + n * 0.3) : shade([200, 90, 30], 0.8 + n * 0.4);
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
        break;
      case T.GRAVEL:
        this.cells(ox, oy, seed, color);
        break;
      case T.BEDROCK:
        this.speckle(ox, oy, seed, color, 0.4, 0.6, 1.4);
        break;
      case T.ASH:
        this.speckle(ox, oy, seed, color, 0.25, 0.85, 1.1);
        break;
      case T.SNOW:
        this.speckle(ox, oy, seed, color, 0.12, 0.94, 1.06);
        break;
      default:
        break;
    }
    ctx.restore();
    void isTop;
  }

  private speckle(ox: number, oy: number, seed: number, color: Rgb, amount: number, lo: number, hi: number): void {
    for (let y = 0; y < TILE_PX; y++) {
      for (let x = 0; x < TILE_PX; x++) {
        if (h2(x, y, seed + 99) < amount) {
          const f = lo + h2(x, y, seed + 7) * (hi - lo);
          this.ctx.fillStyle = shade(color, f);
          this.ctx.fillRect(ox + x, oy + y, 1, 1);
        }
      }
    }
  }

  private cracks(ox: number, oy: number, seed: number, color: Rgb): void {
    const ctx = this.ctx;
    ctx.fillStyle = shade(color, 1);
    for (let i = 0; i < 3; i++) {
      let x = Math.floor(h2(i, 0, seed) * 16);
      let y = 0;
      while (y < 16) {
        ctx.fillStyle = shade(color, 0.8);
        ctx.fillRect(ox + x, oy + y, 1, 1);
        x = clamp(x + (h2(x, y, seed + i) < 0.5 ? 1 : -1), 0, 15);
        y++;
      }
    }
  }

  private veins(ox: number, oy: number, seed: number, color: Rgb): void {
    for (let i = 0; i < 4; i++) {
      const x = Math.floor(h2(i, 3, seed) * 16);
      const y = Math.floor(h2(i, 5, seed) * 16);
      this.ctx.fillStyle = shade(color, 1);
      this.ctx.fillRect(ox + x, oy + y, 2, 2);
      this.ctx.fillRect(ox + clamp(x - 1, 0, 15), oy + y, 1, 1);
    }
  }

  private cells(ox: number, oy: number, seed: number, color: Rgb): void {
    const ctx = this.ctx;
    for (let cy = 0; cy < 4; cy++) {
      for (let cx = 0; cx < 4; cx++) {
        const f = 0.7 + h2(cx, cy, seed) * 0.5;
        ctx.fillStyle = shade(color, f);
        ctx.fillRect(ox + cx * 4 + 1, oy + cy * 4 + 1, 3, 3);
      }
    }
  }

  private paintCutout(t: number, color: Rgb, ox: number, oy: number, seed: number): void {
    const ctx = this.ctx;
    ctx.clearRect(ox, oy, TILE_PX, TILE_PX);
    if (t === T.FIRE) {
      for (let y = 0; y < TILE_PX; y++) {
        for (let x = 0; x < TILE_PX; x++) {
          const dx = x - 7.5;
          const dy = 15 - y;
          const r = Math.sqrt(dx * dx + dy * dy * 0.5);
          const n = h2(x, y, seed);
          if (r < 6.5 - n * 2) {
            ctx.fillStyle = n > 0.5 ? 'rgba(250,200,80,0.95)' : 'rgba(230,120,30,0.9)';
            ctx.fillRect(ox + x, oy + y, 1, 1);
          }
        }
      }
      return;
    }
    // Grass-like plants: a few blades.
    for (let i = 0; i < 7; i++) {
      const bx = 1 + Math.floor(h2(i, 0, seed) * 14);
      const hgt = 6 + Math.floor(h2(i, 1, seed) * 8);
      const lean = h2(i, 2, seed) < 0.5 ? -1 : 1;
      for (let y = 0; y < hgt; y++) {
        const x = clamp(bx + (y > hgt / 2 ? lean : 0), 0, 15);
        const f = 0.7 + (y / hgt) * 0.5;
        ctx.fillStyle = shade(color, f);
        ctx.fillRect(ox + x, oy + 15 - y, 1, 1);
      }
    }
  }
}
