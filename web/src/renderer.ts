// Raw WebGL2, one forward pass straight to a multisampled canvas: voxel land,
// grass, the far land, the sky behind it all, then water and other clear things.
// The kernel says what to draw and how it is lit (view.rs); this issues the calls.

import { HuaKernel, TUFT_STRIDE, VERTEX_STRIDE } from './wasm';
import { MATTER, type Matter } from './matter';
import { Particles } from './particles';
import { Player, RayHit } from './player';
import { GpuTimer } from './gpu-timer';
import * as glsl from './shaders';

export interface Detail {
  /** How far out voxel chunks are drawn, in chunks. */
  renderDist: number;
  /** How far out grass is drawn, in blocks, and how many blades a tuft has. */
  grass: number;
  blades: number;
  /**
   * How much of the far forest is drawn, 0..1 (per tile outside the walkable
   * world). 0 is the floor: only tiles over unmeshed columns keep their trees.
   */
  forest: number;
  /** Potato floor: the far land takes no texture reads (vertex colour only). */
  flatFar?: boolean;
  /** Potato floor: solid terrain likewise (vertex colour only, no grain fetch). */
  flatTerrain?: boolean;
}

/**
 * The GPU's renderer name, from a throwaway context (`''` if masked or unavailable).
 * Used once at boot to recognise the baseline chips (PERFORMANCE §0).
 */
export function probeRendererName(): string {
  try {
    const probe = document.createElement('canvas');
    const gl = probe.getContext('webgl2');
    if (!gl) return '';
    const ext = gl.getExtension('WEBGL_debug_renderer_info');
    const name = ext ? String(gl.getParameter(ext.UNMASKED_RENDERER_WEBGL)) : '';
    gl.getExtension('WEBGL_lose_context')?.loseContext();
    return name;
  } catch {
    return '';
  }
}

interface GpuMesh {
  vao: WebGLVertexArrayObject;
  buffers: WebGLBuffer[];
}

interface ChunkMesh {
  /** Origin, in blocks. */
  x: number;
  y: number;
  z: number;
  solid: GpuMesh | null;
  blend: GpuMesh | null;
  grass: GpuMesh | null;
}

// The frame the kernel describes (view.rs), as word offsets.
const VP = 0, INV_VP = 16, EYE = 32, RIGHT = 35, UP = 38, NIGHT = 41, SUN = 42, SUN_COLOR = 45;
const AMB_SKY = 48, AMB_GROUND = 51, ZENITH = 54, MIDDLE = 57, HORIZON = 60, AIR = 63, MIST = 66;
const SUN_TAN = 69, PIXEL = 71, SPRITE_SCALE = 72, COUNTS = 73, DRAWS = 76;

class Program {
  readonly id: WebGLProgram;
  private cache = new Map<string, WebGLUniformLocation | null>();

  constructor(private gl: WebGL2RenderingContext, vs: string, fs: string) {
    const compile = (type: number, src: string): WebGLShader => {
      const sh = gl.createShader(type);
      if (!sh) throw new Error('createShader failed');
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
        throw new Error(`shader compile: ${gl.getShaderInfoLog(sh)}`);
      }
      return sh;
    };
    const p = gl.createProgram();
    if (!p) throw new Error('createProgram failed');
    gl.attachShader(p, compile(gl.VERTEX_SHADER, vs));
    gl.attachShader(p, compile(gl.FRAGMENT_SHADER, fs));
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
      throw new Error(`program link: ${gl.getProgramInfoLog(p)}`);
    }
    this.id = p;
  }

  at(name: string): WebGLUniformLocation | null {
    let loc = this.cache.get(name);
    if (loc === undefined) {
      loc = this.gl.getUniformLocation(this.id, name);
      this.cache.set(name, loc);
    }
    return loc;
  }

  use(): void {
    this.gl.useProgram(this.id);
  }

  /** A vec3 read from `words` at `from`. */
  v3(name: string, words: Float32Array, from: number): void {
    this.gl.uniform3fv(this.at(name), words, from, 3);
  }
}

export class Renderer {
  gl: WebGL2RenderingContext;
  private surface: Program;
  private cutout: Program;
  private grass: Program;
  private land: Program;
  private fir: Program;
  private sky: Program;
  private line: Program;
  private spark: Program;
  private albedoTexture: WebGLTexture;
  private screenVao: WebGLVertexArrayObject;
  private lineVao: WebGLVertexArrayObject;
  private particleVao: WebGLVertexArrayObject;
  private particleBufs: WebGLBuffer[] = [];
  private farVao!: WebGLVertexArrayObject;
  private firVaos: WebGLVertexArrayObject[] = [];
  /** The kernel's camera and draw lists. */
  private readonly view: number;
  private dprCap = 2;
  private maxPixels = Infinity;
  /** Time the GPU on each frame (only while someone is looking at the numbers). */
  timing = false;
  readonly gpuTimer: GpuTimer;
  /** Chunk meshes, by the kernel's chunk slot. */
  private chunks: (ChunkMesh | undefined)[] = [];
  drawCalls = 0;
  drawnChunks = 0;
  /** How many `hua_view_stream` calls the last `stream` made (scroll: goes in the log). */
  streamCalls = 0;
  /** Triangles issued last frame, for the debug overlay's accounting. */
  triangles = 0;

  constructor(canvas: HTMLCanvasElement, private kernel: HuaKernel, opts?: { antialias?: boolean }) {
    // Multisampling is a framebuffer property, fixed when the context is made;
    // main.ts turns it off for the baseline GPUs, where it costs ~30% of a frame.
    const gl = canvas.getContext('webgl2', { antialias: opts?.antialias ?? true, alpha: false, powerPreference: 'high-performance' });
    if (!gl) throw new Error('WebGL2 unavailable');
    this.gl = gl;
    this.gpuTimer = new GpuTimer(gl);
    this.view = kernel.ex.hua_view_new();

    this.surface = new Program(gl, glsl.TERRAIN_VS, glsl.SURFACE_FS);
    this.cutout = new Program(gl, glsl.TERRAIN_VS, glsl.CUTOUT_FS);
    this.grass = new Program(gl, glsl.GRASS_VS, glsl.COLOR_FS);
    this.land = new Program(gl, glsl.FAR_VS, glsl.FAR_FS);
    this.fir = new Program(gl, glsl.FIR_VS, glsl.FIR_FS);
    this.sky = new Program(gl, glsl.SCREEN_VS, glsl.SKY_FS);
    this.line = new Program(gl, glsl.LINE_VS, glsl.LINE_FS);
    this.spark = new Program(gl, glsl.PARTICLE_VS, glsl.PARTICLE_FS);

    // Albedo is a 256-texel table, not a compile-time uniform array. This keeps
    // every byte-id (including declared id 255) renderable on small GPUs.
    const albedoTexture = gl.createTexture();
    if (!albedoTexture) throw new Error('albedo texture');
    this.albedoTexture = albedoTexture;
    gl.activeTexture(gl.TEXTURE4);
    gl.bindTexture(gl.TEXTURE_2D, albedoTexture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 256, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);

    const vao = (): WebGLVertexArrayObject => {
      const v = gl.createVertexArray();
      if (!v) throw new Error('vao');
      gl.bindVertexArray(v);
      return v;
    };
    const floats = (loc: number, size: number, data: Float32Array | number, usage: number): WebGLBuffer => {
      const b = gl.createBuffer()!;
      gl.bindBuffer(gl.ARRAY_BUFFER, b);
      gl.bufferData(gl.ARRAY_BUFFER, data as Float32Array, usage);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, size, gl.FLOAT, false, 0, 0);
      return b;
    };

    this.screenVao = vao();
    floats(0, 2, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);

    // The targeted block's outline: a unit cube, slightly inflated.
    this.lineVao = vao();
    const e = 0.004;
    const c = [
      [-e, -e, -e], [1 + e, -e, -e], [1 + e, -e, 1 + e], [-e, -e, 1 + e],
      [-e, 1 + e, -e], [1 + e, 1 + e, -e], [1 + e, 1 + e, 1 + e], [-e, 1 + e, 1 + e],
    ];
    const edges = [0, 1, 1, 2, 2, 3, 3, 0, 4, 5, 5, 6, 6, 7, 7, 4, 0, 4, 1, 5, 2, 6, 3, 7];
    floats(0, 3, new Float32Array(edges.flatMap((i) => c[i])), gl.STATIC_DRAW);

    // Particle attributes, refilled each frame (2048 matches Particles.MAX).
    this.particleVao = vao();
    this.particleBufs = [3, 4, 1].map((n, loc) => floats(loc, n, 2048 * n * 4, gl.DYNAMIC_DRAW));
    gl.bindVertexArray(null);

    // Paintings from the kernel (paint.rs): 0 grain, 1 sprites, 2 cloud, as
    // [size, levels, RGBA levels...].
    const texture = (unit: number, which: number, min: number, mag: number, wrap: number): WebGLTexture => {
      const at = kernel.ex.hua_view_texture(this.view, kernel.seed, which);
      const bytes = kernel.heap.u8;
      const head = new DataView(bytes.buffer, at, 8);
      const size = head.getUint32(0, true), levels = head.getUint32(4, true);
      const t = gl.createTexture();
      if (!t) throw new Error('texture');
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, min);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, mag);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap);
      for (let level = 0, from = at + 8; level < levels; level++) {
        const s = size >> level;
        gl.texImage2D(gl.TEXTURE_2D, level, gl.RGBA, s, s, 0, gl.RGBA, gl.UNSIGNED_BYTE, bytes, from);
        from += s * s * 4;
      }
      if (levels === 1) gl.generateMipmap(gl.TEXTURE_2D);
      else gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, levels - 1);
      kernel.ex.hua_view_release(this.view);
      return t;
    };
    // Blocky texels up close, like the land itself; smooth in the distance.
    const grainTex = texture(0, 0, gl.NEAREST_MIPMAP_LINEAR, gl.NEAREST, gl.REPEAT);
    texture(1, 1, gl.LINEAR_MIPMAP_LINEAR, gl.NEAREST, gl.CLAMP_TO_EDGE);
    texture(3, 2, gl.LINEAR_MIPMAP_LINEAR, gl.LINEAR, gl.REPEAT);
    // The same grain, read smoothly, for water, mottling and molten stone.
    const smooth = gl.createSampler()!;
    gl.samplerParameteri(smooth, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_NEAREST);
    gl.samplerParameteri(smooth, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.activeTexture(gl.TEXTURE2);
    gl.bindTexture(gl.TEXTURE_2D, grainTex);
    gl.bindSampler(2, smooth);

    // Samplers are fixed; the albedo texels are refreshed by refreshMatter.
    for (const p of [this.surface, this.cutout]) {
      p.use();
      gl.uniform1i(p.at('u_grain'), 0);
      gl.uniform1i(p.at('u_sprites'), 1);
      gl.uniform1i(p.at('u_ripple'), 2);
      gl.uniform1i(p.at('u_albedo'), 4);
    }
    this.land.use();
    gl.uniform1i(this.land.at('u_ripple'), 2);
    this.sky.use();
    gl.uniform1i(this.sky.at('u_cloud'), 3);

    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    this.buildFar();
    this.refreshMatter(MATTER);
  }

  /** Upload the world's current presentation colours, including declarations. */
  refreshMatter(rows: readonly Matter[]): void {
    const gl = this.gl;
    const pixels = new Uint8Array(256 * 4);
    for (let id = 0; id < 256; id++) {
      const color = rows[id]?.color ?? [180, 180, 180];
      pixels[id * 4] = color[0];
      pixels[id * 4 + 1] = color[1];
      pixels[id * 4 + 2] = color[2];
      pixels[id * 4 + 3] = 255;
    }
    gl.activeTexture(gl.TEXTURE4);
    gl.bindTexture(gl.TEXTURE_2D, this.albedoTexture);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 256, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  }

  /** Cap the drawing buffer by device-pixel ratio and by total pixel count. */
  setResolution(dprCap: number, maxPixels: number): void {
    this.dprCap = dprCap;
    this.maxPixels = maxPixels;
  }

  /** Upload the far land the kernel builds for this world (layout in far.rs). */
  private buildFar(): void {
    const gl = this.gl;
    const { ex, w } = this.kernel;
    const at = ex.hua_view_far(this.view, w);
    const bytes = this.kernel.heap.u8;
    const data = new DataView(bytes.buffer, at, ex.hua_view_len(this.view));
    const [nTiles, nVerts, nIndices, nTrees] = [0, 4, 8, 12].map((o) => data.getUint32(o, true));
    const verts = at + 16 + nTiles * 44;
    const indices = verts + nVerts * 16;
    const trees = indices + nIndices * 4;

    const buffer = (target: number, from: number, length: number): WebGLBuffer => {
      const b = gl.createBuffer()!;
      gl.bindBuffer(target, b);
      gl.bufferData(target, bytes, gl.STATIC_DRAW, from, length);
      return b;
    };
    this.farVao = gl.createVertexArray()!;
    gl.bindVertexArray(this.farVao);
    buffer(gl.ARRAY_BUFFER, verts, nVerts * 16);
    const attr = (loc: number, size: number, type: number, normalized: boolean, stride: number, offset: number) => {
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, size, type, normalized, stride, offset);
    };
    attr(0, 3, gl.SHORT, false, 16, 0);
    attr(1, 2, gl.UNSIGNED_BYTE, true, 16, 6);
    attr(2, 4, gl.BYTE, true, 16, 8);
    attr(3, 3, gl.UNSIGNED_BYTE, true, 16, 12);
    buffer(gl.ELEMENT_ARRAY_BUFFER, indices, nIndices * 4);

    // One array per tile over the shared tree buffer: there is no base instance.
    gl.bindVertexArray(null);
    const treeBuffer = buffer(gl.ARRAY_BUFFER, trees, nTrees * 12);
    this.firVaos = Array.from({ length: nTiles }, (_, i) => {
      const vao = gl.createVertexArray()!;
      gl.bindVertexArray(vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, treeBuffer);
      const from = data.getUint32(16 + i * 44 + 28, true) * 12; // the tile's first tree
      attr(0, 3, gl.SHORT, false, 12, from);
      attr(1, 2, gl.UNSIGNED_BYTE, false, 12, from + 6);
      attr(2, 2, gl.UNSIGNED_BYTE, true, 12, from + 8);
      attr(3, 2, gl.UNSIGNED_BYTE, false, 12, from + 10);
      for (let loc = 0; loc < 4; loc++) gl.vertexAttribDivisor(loc, 1);
      return vao;
    });
    gl.bindVertexArray(null);
    ex.hua_view_release(this.view);
  }

  private resize(canvas: HTMLCanvasElement): void {
    // Frame cost grows almost linearly with pixels (measured in c4us4l1ty/odderon), so
    // a large screen is drawn at most at the budget and scaled up by the browser.
    const area = Math.max(1, canvas.clientWidth * canvas.clientHeight);
    const dpr = Math.min(window.devicePixelRatio || 1, this.dprCap, Math.sqrt(this.maxPixels / area));
    const w = Math.max(1, Math.floor(canvas.clientWidth * dpr));
    const h = Math.max(1, Math.floor(canvas.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
  }

  private makeMesh(bytes: Uint8Array, verts: number, nVerts: number, indices: number, count: number): GpuMesh | null {
    if (count === 0) return null;
    const gl = this.gl;
    const vao = gl.createVertexArray()!;
    gl.bindVertexArray(vao);
    const vb = gl.createBuffer()!;
    gl.bindBuffer(gl.ARRAY_BUFFER, vb);
    gl.bufferData(gl.ARRAY_BUFFER, bytes, gl.STATIC_DRAW, verts, nVerts * VERTEX_STRIDE);
    // Layout documented in crates/hua-core/src/mesh.rs.
    const attr = (loc: number, size: number, type: number, normalized: boolean, offset: number) => {
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, size, type, normalized, VERTEX_STRIDE, offset);
    };
    attr(0, 3, gl.SHORT, false, 0);
    attr(1, 2, gl.UNSIGNED_BYTE, false, 6);
    attr(2, 3, gl.BYTE, true, 8);
    attr(3, 1, gl.UNSIGNED_BYTE, false, 11);
    attr(4, 4, gl.UNSIGNED_BYTE, true, 12);
    attr(5, 2, gl.UNSIGNED_BYTE, true, 16);
    const ib = gl.createBuffer()!;
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, bytes, gl.STATIC_DRAW, indices, count * 4);
    gl.bindVertexArray(null);
    return { vao, buffers: [vb, ib] };
  }

  private makeGrass(bytes: Uint8Array, tufts: number, count: number): GpuMesh | null {
    if (count === 0) return null;
    const gl = this.gl;
    const vao = gl.createVertexArray()!;
    gl.bindVertexArray(vao);
    const vb = gl.createBuffer()!;
    gl.bindBuffer(gl.ARRAY_BUFFER, vb);
    gl.bufferData(gl.ARRAY_BUFFER, bytes, gl.STATIC_DRAW, tufts, count * TUFT_STRIDE);
    const attr = (loc: number, size: number, type: number, normalized: boolean, offset: number) => {
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, size, type, normalized, TUFT_STRIDE, offset);
      gl.vertexAttribDivisor(loc, 1);
    };
    attr(0, 3, gl.SHORT, false, 0);
    attr(1, 3, gl.UNSIGNED_BYTE, false, 6);
    attr(2, 2, gl.UNSIGNED_BYTE, true, 9);
    attr(3, 1, gl.UNSIGNED_BYTE, false, 11);
    gl.bindVertexArray(null);
    return { vao, buffers: [vb] };
  }

  private drop(slot: number): void {
    const cm = this.chunks[slot];
    if (!cm) return;
    for (const m of [cm.solid, cm.blend, cm.grass]) {
      if (!m) continue;
      this.gl.deleteVertexArray(m.vao);
      for (const b of m.buffers) this.gl.deleteBuffer(b);
    }
    this.chunks[slot] = undefined;
  }

  /** Upload a mesh the kernel made: [slot, origin x, y, z, mesh, length] at `at`. */
  private upload(at: number): void {
    const { u8, i32 } = this.kernel.heap;
    const slot = i32[at], x = i32[at + 1], y = i32[at + 2], z = i32[at + 3], mesh = i32[at + 4] >>> 0;
    // Header and layout: see mesh.rs.
    const head = new DataView(u8.buffer, mesh, 24);
    const [sv, si, bv, bi, , nt] = [0, 4, 8, 12, 16, 20].map((o) => head.getUint32(o, true));
    const solidVerts = mesh + 24;
    const solidIndices = solidVerts + sv * VERTEX_STRIDE;
    const blendVerts = solidIndices + si * 4;
    const blendIndices = blendVerts + bv * VERTEX_STRIDE;
    const tufts = blendIndices + bi * 4;
    this.drop(slot);
    this.chunks[slot] = {
      x, y, z,
      solid: this.makeMesh(u8, solidVerts, sv, solidIndices, si),
      blend: this.makeMesh(u8, blendVerts, bv, blendIndices, bi),
      grass: this.makeGrass(u8, tufts, nt),
    };
  }

  /**
   * Mesh what is missing within `reach` chunks of (x, z), nearest first, within a
   * time budget (ms) so a slow CPU streams the same wall-clock amount per frame
   * (at least one chunk always progresses), and drop what is far behind.
   */
  stream(x: number, z: number, reach: number, budgetMs = 7): void {
    const { ex, w } = this.kernel;
    const deadline = performance.now() + budgetMs;
    this.streamCalls = 0;
    do {
      this.streamCalls++;
      const at = ex.hua_view_stream(this.view, w, x, z, reach) >>> 2;
      if (!at) break;
      this.upload(at);
    } while (performance.now() < deadline);
    const gone = ex.hua_view_evict(this.view, x, z, reach) >>> 2;
    const { u32 } = this.kernel.heap;
    for (let i = 1; i <= u32[gone]; i++) this.drop(u32[gone + i]);
  }

  private lightUniforms(p: Program, f32: Float32Array, at: number): void {
    const gl = this.gl;
    p.use();
    gl.uniformMatrix4fv(p.at('u_vp'), false, f32, at + VP, 16);
    gl.uniform1f(p.at('u_night'), f32[at + NIGHT]);
    p.v3('u_cam', f32, at + EYE);
    p.v3('u_sun', f32, at + SUN);
    p.v3('u_sunColor', f32, at + SUN_COLOR);
    p.v3('u_ambSky', f32, at + AMB_SKY);
    p.v3('u_ambGround', f32, at + AMB_GROUND);
    gl.uniform2f(p.at('u_sunTan'), f32[at + SUN_TAN], f32[at + SUN_TAN + 1]);
    p.v3('u_zenith', f32, at + ZENITH);
    p.v3('u_horizon', f32, at + HORIZON);
    p.v3('u_air', f32, at + AIR);
    p.v3('u_mist', f32, at + MIST);
  }

  render(
    player: Player, tod: number, detail: Detail, time: number,
    highlight: RayHit | null = null, particles?: Particles,
  ): void {
    const gl = this.gl;
    const canvas = gl.canvas as HTMLCanvasElement;
    this.resize(canvas);
    if (this.timing) this.gpuTimer.begin();

    const at = this.kernel.ex.hua_view_frame(
      this.view, player.handle, canvas.width, canvas.height, tod,
      detail.renderDist, detail.grass, Math.round(detail.forest * 1000),
    ) >>> 2;
    const { u32, f32 } = this.kernel.heap;
    // Chunks nearest first, as [slot, surfaces, solid, blend, tufts, width];
    // then the far land's runs, then its trees'.
    const n = u32[at + COUNTS], first = at + DRAWS, last = first + n * 6;

    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LESS);
    gl.depthMask(true);
    gl.clear(gl.DEPTH_BUFFER_BIT);
    this.drawCalls = 0;
    this.drawnChunks = 0;
    this.triangles = 0;

    // ---- the voxel land, nearest first: surfaces, then cut-outs
    const prepare = (p: Program): void => {
      this.lightUniforms(p, f32, at);
      p.v3('u_right', f32, at + RIGHT);
      p.v3('u_up', f32, at + UP);
      gl.uniform1f(p.at('u_time'), time);
    };
    const draw = (p: Program, cm: ChunkMesh, mesh: GpuMesh, from: number, to: number): void => {
      if (to <= from) return;
      gl.uniform3f(p.at('u_chunk'), cm.x, cm.y, cm.z);
      gl.bindVertexArray(mesh.vao);
      gl.drawElements(gl.TRIANGLES, to - from, gl.UNSIGNED_INT, from * 4);
      this.drawCalls++;
      this.triangles += (to - from) / 3;
    };
    prepare(this.surface);
    gl.uniform1f(this.surface.at('u_flat'), detail.flatTerrain ? 1 : 0);
    for (let i = first; i < last; i += 6) {
      const cm = this.chunks[u32[i]];
      if (!cm?.solid) continue;
      draw(this.surface, cm, cm.solid, 0, u32[i + 1]);
      this.drawnChunks++;
    }
    // Boughs and flame are two-sided to the eye; their winding faces the camera.
    prepare(this.cutout);
    gl.enable(gl.SAMPLE_ALPHA_TO_COVERAGE);
    for (let i = first; i < last; i += 6) {
      const cm = this.chunks[u32[i]];
      if (cm?.solid) draw(this.cutout, cm, cm.solid, u32[i + 1], u32[i + 2]);
    }
    gl.disable(gl.SAMPLE_ALPHA_TO_COVERAGE);

    // ---- grass
    if (detail.grass > 0) {
      this.lightUniforms(this.grass, f32, at);
      gl.uniform1f(this.grass.at('u_time'), time);
      gl.uniform1f(this.grass.at('u_reach'), detail.grass);
      gl.disable(gl.CULL_FACE);
      for (let i = first; i < last; i += 6) {
        const cm = this.chunks[u32[i]], tufts = u32[i + 4];
        if (!cm?.grass || tufts === 0) continue;
        gl.uniform1f(this.grass.at('u_wide'), f32[i + 5]);
        gl.uniform3f(this.grass.at('u_chunk'), cm.x, cm.y, cm.z);
        gl.bindVertexArray(cm.grass.vao);
        gl.drawArraysInstanced(gl.TRIANGLES, 0, detail.blades * 3, tufts);
        this.drawCalls++;
        this.triangles += tufts * detail.blades;
      }
      gl.enable(gl.CULL_FACE);
    }

    // ---- the far land beyond the voxels, and its forests
    const landEnd = last + u32[at + COUNTS + 1] * 2;
    const treeEnd = landEnd + u32[at + COUNTS + 2] * 2;
    this.lightUniforms(this.land, f32, at);
    gl.uniform1f(this.land.at('u_flat'), detail.flatFar ? 1 : 0);
    gl.disable(gl.CULL_FACE);
    gl.bindVertexArray(this.farVao);
    for (let i = last; i < landEnd; i += 2) {
      gl.drawElements(gl.TRIANGLES, u32[i + 1], gl.UNSIGNED_INT, u32[i] * 4);
      this.drawCalls++;
      this.triangles += u32[i + 1] / 3;
    }
    this.lightUniforms(this.fir, f32, at);
    gl.uniform1f(this.fir.at('u_pixel'), f32[at + PIXEL]);
    gl.enable(gl.SAMPLE_ALPHA_TO_COVERAGE);
    for (let i = landEnd; i < treeEnd; i += 2) {
      gl.bindVertexArray(this.firVaos[u32[i]]);
      gl.drawArraysInstanced(gl.TRIANGLES, 0, 3, u32[i + 1]);
      this.drawCalls++;
      this.triangles += u32[i + 1]; // one triangle per far tree
    }
    gl.disable(gl.SAMPLE_ALPHA_TO_COVERAGE);
    gl.enable(gl.CULL_FACE);

    // ---- sky, only where nothing stands
    const s = this.sky;
    s.use();
    gl.uniformMatrix4fv(s.at('u_inv_vp'), false, f32, at + INV_VP, 16);
    gl.uniform1f(s.at('u_night'), f32[at + NIGHT]);
    gl.uniform1f(s.at('u_time'), time);
    s.v3('u_cam', f32, at + EYE);
    s.v3('u_sun', f32, at + SUN);
    s.v3('u_sunColor', f32, at + SUN_COLOR);
    s.v3('u_zenith', f32, at + ZENITH);
    s.v3('u_middle', f32, at + MIDDLE);
    s.v3('u_horizon', f32, at + HORIZON);
    gl.depthFunc(gl.LEQUAL);
    gl.depthMask(false);
    gl.bindVertexArray(this.screenVao);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    this.drawCalls++;
    this.triangles++;
    gl.depthFunc(gl.LESS);

    // ---- water, glass, vapour: far to near
    this.surface.use();
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    for (let i = last - 6; i >= first; i -= 6) {
      const cm = this.chunks[u32[i]];
      if (cm?.blend) draw(this.surface, cm, cm.blend, 0, u32[i + 3]);
    }

    if (highlight) {
      this.line.use();
      gl.uniformMatrix4fv(this.line.at('u_vp'), false, f32, at + VP, 16);
      gl.uniform3f(this.line.at('u_origin'), highlight.x, highlight.y, highlight.z);
      gl.bindVertexArray(this.lineVao);
      gl.drawArrays(gl.LINES, 0, 24);
    }

    const sparks = particles?.count ?? 0;
    if (particles && sparks > 0) {
      this.spark.use();
      gl.uniformMatrix4fv(this.spark.at('u_vp'), false, f32, at + VP, 16);
      gl.uniform1f(this.spark.at('u_scale'), f32[at + SPRITE_SCALE]);
      gl.bindVertexArray(this.particleVao);
      [[particles.posAt, 3], [particles.colorAt, 4], [particles.sizeAt, 1]].forEach(([from, size], i) => {
        gl.bindBuffer(gl.ARRAY_BUFFER, this.particleBufs[i]);
        gl.bufferSubData(gl.ARRAY_BUFFER, 0, f32, from, sparks * size);
      });
      gl.drawArrays(gl.POINTS, 0, sparks);
    }
    gl.disable(gl.BLEND);
    gl.depthMask(true);
    gl.bindVertexArray(null);
    this.gpuTimer.end();
  }
}
