// WebGL2 renderer: chunk terrain, sky, and a transparent pass. No engine, no framework.
//
// Budget rules (docs/PERFORMANCE.md): one draw call per chunk, frustum culling, baked
// AO + light in a vertex colour, one atlas texture, no shadow maps and no post chain.

import { Atlas } from './atlas';
import { Particles } from './particles';
import { HuaKernel, MeshData } from './wasm';
import { Mat4, Vec3, mat4Perspective, mat4LookAt, mat4Mul, mat4Invert, frustumPlanes, aabbVisible } from './math';

const TERRAIN_VS = `#version 300 es
precision highp float;
layout(location=0) in vec3 a_pos;
layout(location=1) in vec3 a_nrm;
layout(location=2) in float a_tile;
layout(location=3) in vec2 a_uv;
layout(location=4) in vec4 a_col;
uniform mat4 u_vp;
uniform vec3 u_chunk;
uniform vec3 u_cam;
uniform float u_fog_near;
uniform float u_fog_far;
out vec2 v_uv;
out vec4 v_col;
out vec3 v_nrm;
out float v_fog;
void main() {
  vec3 world = a_pos + u_chunk;
  gl_Position = u_vp * vec4(world, 1.0);
  float tx = mod(a_tile, 16.0);
  float ty = floor(a_tile * 0.0625);
  v_uv = (vec2(tx, ty) + vec2(0.03) + a_uv * 0.94) / 16.0;
  v_col = a_col;
  v_nrm = a_nrm;
  float d = length(world - u_cam);
  v_fog = clamp((d - u_fog_near) / (u_fog_far - u_fog_near), 0.0, 1.0);
}`;

const TERRAIN_FS = `#version 300 es
precision highp float;
in vec2 v_uv;
in vec4 v_col;
in vec3 v_nrm;
in float v_fog;
uniform sampler2D u_atlas;
uniform vec3 u_sun;
uniform vec3 u_sun_color;
uniform vec3 u_sky_ambient;
uniform vec3 u_fog_color;
out vec4 outColor;
void main() {
  vec4 tex = texture(u_atlas, v_uv);
  if (tex.a < 0.4) discard;
  // v_nrm is an exact axis unit vector and u_sun arrives normalized: no normalize() per pixel.
  float ndl = max(dot(v_nrm, u_sun), 0.0);
  vec3 light = v_col.rgb * (u_sky_ambient + u_sun_color * ndl);
  vec3 c = tex.rgb * light;
  c = mix(c, u_fog_color, v_fog);
  outColor = vec4(c, tex.a * v_col.a);
}`;

const SKY_VS = `#version 300 es
precision highp float;
layout(location=0) in vec2 a_ndc;
out vec2 v_ndc;
void main() {
  v_ndc = a_ndc;
  gl_Position = vec4(a_ndc, 0.9999, 1.0);
}`;

const SKY_FS = `#version 300 es
precision highp float;
in vec2 v_ndc;
uniform mat4 u_inv_vp;
uniform vec3 u_cam;
uniform vec3 u_sun;
uniform vec3 u_sun_color;
uniform vec3 u_sky_top;
uniform vec3 u_sky_horizon;
uniform vec3 u_ground;
uniform float u_night;
out vec4 outColor;
void main() {
  vec4 far = u_inv_vp * vec4(v_ndc, 1.0, 1.0);
  vec3 dir = normalize(far.xyz / far.w - u_cam);
  float h = dir.y;
  vec3 sky = mix(u_sky_horizon, u_sky_top, pow(max(h, 0.0), 0.55));
  vec3 sunDir = normalize(u_sun);
  float s = max(dot(dir, sunDir), 0.0);
  // Cheap glow: s^16 by squaring (pow() is expensive on mobile GPUs).
  float s2 = s * s;
  float glow = s2 * s2; glow *= glow; glow *= glow;
  sky += u_sun_color * (smoothstep(0.9990, 0.9997, s) * 1.4 + glow * 0.10);
  sky = mix(u_ground, sky, smoothstep(-0.12, 0.06, h));
  // Moon + stars, night only (uniform-coherent branch: skipped fragments on mobile).
  if (u_night > 0.03) {
    float m = max(dot(dir, -sunDir), 0.0);
    float m2 = m * m;
    float mglow = m2 * m2; mglow *= mglow; mglow *= mglow;
    sky += vec3(0.55, 0.60, 0.70) * (smoothstep(0.9990, 0.9997, m) * 0.9 + mglow * 0.05) * u_night;
    vec3 cell = floor(dir * 220.0);
    float sh = fract(dot(cell, vec3(0.1031, 0.1137, 0.1375)) * 43758.5453);
    float star = step(0.9985, sh) * u_night * smoothstep(0.02, 0.30, h);
    sky += vec3(0.80, 0.85, 1.0) * star * 0.85;
  }
  outColor = vec4(sky, 1.0);
}`;

const LINE_VS = `#version 300 es
precision highp float;
layout(location=0) in vec3 a_pos;
uniform mat4 u_vp;
uniform vec3 u_origin;
void main() {
  gl_Position = u_vp * vec4(a_pos + u_origin, 1.0);
}`;

const LINE_FS = `#version 300 es
precision highp float;
uniform vec3 u_color;
out vec4 outColor;
void main() {
  outColor = vec4(u_color, 1.0);
}`;

const PARTICLE_VS = `#version 300 es
precision highp float;
layout(location=0) in vec3 a_pos;
layout(location=1) in vec4 a_col;
layout(location=2) in float a_size;
uniform mat4 u_vp;
uniform float u_scale;
out vec4 v_col;
void main() {
  vec4 clip = u_vp * vec4(a_pos, 1.0);
  gl_Position = clip;
  gl_PointSize = clamp(a_size * u_scale / max(1.0, clip.w), 1.0, 72.0);
  v_col = a_col;
}`;

const PARTICLE_FS = `#version 300 es
precision highp float;
in vec4 v_col;
out vec4 outColor;
void main() {
  vec2 c = gl_PointCoord - 0.5;
  if (dot(c, c) > 0.25) discard;
  outColor = v_col;
}`;

export interface DayState {
  night: number;
  sunDir: Vec3;
  sunColor: Vec3;
  skyAmbient: Vec3;
  skyTop: Vec3;
  skyHorizon: Vec3;
  ground: Vec3;
  fogColor: Vec3;
}

interface ChunkMesh {
  cx: number; cy: number; cz: number;
  solidVao: WebGLVertexArrayObject;
  solidCount: number;
  blendVao: WebGLVertexArrayObject;
  blendCount: number;
}

function compile(gl: WebGL2RenderingContext, type: number, src: string): WebGLShader {
  const sh = gl.createShader(type);
  if (!sh) throw new Error('createShader failed');
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(sh);
    gl.deleteShader(sh);
    throw new Error(`shader compile: ${log}`);
  }
  return sh;
}

function program(gl: WebGL2RenderingContext, vs: string, fs: string): WebGLProgram {
  const p = gl.createProgram();
  if (!p) throw new Error('createProgram failed');
  gl.attachShader(p, compile(gl, gl.VERTEX_SHADER, vs));
  gl.attachShader(p, compile(gl, gl.FRAGMENT_SHADER, fs));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
    throw new Error(`program link: ${gl.getProgramInfoLog(p)}`);
  }
  return p;
}

export class Renderer {
  gl: WebGL2RenderingContext;
  kernel: HuaKernel;
  atlas: Atlas;
  private terrainProg: WebGLProgram;
  private skyProg: WebGLProgram;
  private lineProg: WebGLProgram;
  private particleProg: WebGLProgram;
  private skyVao: WebGLVertexArrayObject;
  private lineVao: WebGLVertexArrayObject;
  private particleVao: WebGLVertexArrayObject;
  private particlePosBuf: WebGLBuffer;
  private particleColBuf: WebGLBuffer;
  private particleSizeBuf: WebGLBuffer;
  private dprCap = 2;
  private atlasTex: WebGLTexture;
  private chunks = new Map<string, ChunkMesh>();
  private vp: Mat4 = new Float32Array(16);
  private invVp: Mat4 = new Float32Array(16);
  private planes: Float32Array = new Float32Array(24);
  readonly chunkSize = 16;
  drawCalls = 0;
  drawnChunks = 0;

  constructor(canvas: HTMLCanvasElement, kernel: HuaKernel, atlas: Atlas) {
    const gl = canvas.getContext('webgl2', { antialias: false, alpha: false, powerPreference: 'high-performance' });
    if (!gl) throw new Error('WebGL2 unavailable');
    this.gl = gl;
    this.kernel = kernel;
    this.atlas = atlas;

    this.terrainProg = program(gl, TERRAIN_VS, TERRAIN_FS);
    this.skyProg = program(gl, SKY_VS, SKY_FS);
    this.lineProg = program(gl, LINE_VS, LINE_FS);
    this.particleProg = program(gl, PARTICLE_VS, PARTICLE_FS);

    // Full-screen quad.
    const skyVao = gl.createVertexArray();
    if (!skyVao) throw new Error('vao');
    gl.bindVertexArray(skyVao);
    const qb = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, qb);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    this.skyVao = skyVao;

    // Selection-box edges for the targeted block (unit cube, slightly inflated).
    const lineVao = gl.createVertexArray();
    if (!lineVao) throw new Error('vao');
    gl.bindVertexArray(lineVao);
    const e = 0.002;
    const corners: number[][] = [
      [-e, -e, -e], [1 + e, -e, -e], [1 + e, -e, 1 + e], [-e, -e, 1 + e],
      [-e, 1 + e, -e], [1 + e, 1 + e, -e], [1 + e, 1 + e, 1 + e], [-e, 1 + e, 1 + e],
    ];
    const edges = [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5], [5, 6], [6, 7], [7, 4], [0, 4], [1, 5], [2, 6], [3, 7]];
    const linePos = new Float32Array(edges.length * 6);
    edges.forEach(([a, b], i) => {
      linePos.set(corners[a], i * 6);
      linePos.set(corners[b], i * 6 + 3);
    });
    const lb = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, lb);
    gl.bufferData(gl.ARRAY_BUFFER, linePos, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    this.lineVao = lineVao;

    // Particle buffers (dynamic, refilled each frame from the CPU pool).
    const particleVao = gl.createVertexArray();
    if (!particleVao) throw new Error('vao');
    gl.bindVertexArray(particleVao);
    const mkDyn = (loc: number, n: number): WebGLBuffer => {
      const b = gl.createBuffer();
      if (!b) throw new Error('buffer');
      gl.bindBuffer(gl.ARRAY_BUFFER, b);
      // 2048 vertices, matching Particles.MAX in particles.ts.
      gl.bufferData(gl.ARRAY_BUFFER, 2048 * n * 4, gl.DYNAMIC_DRAW);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, n, gl.FLOAT, false, 0, 0);
      return b;
    };
    this.particlePosBuf = mkDyn(0, 3);
    this.particleColBuf = mkDyn(1, 4);
    this.particleSizeBuf = mkDyn(2, 1);
    gl.bindVertexArray(null);
    this.particleVao = particleVao;

    const tex = gl.createTexture();
    if (!tex) throw new Error('texture');
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, atlas.canvas);
    // Mipmaps matter on mobile GPUs: distant terrain otherwise samples full-res
    // texels with huge footprints (cache thrash + shimmer). UVs are inset inside
    // each tile, which keeps cross-tile bleed at far mips mostly invisible.
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    this.atlasTex = tex;

    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    gl.clearColor(0.05, 0.07, 0.1, 1);
  }

  setDprCap(cap: number): void {
    this.dprCap = cap;
  }

  resize(canvas: HTMLCanvasElement): void {
    const dpr = Math.min(window.devicePixelRatio || 1, this.dprCap);
    const w = Math.floor(canvas.clientWidth * dpr);
    const h = Math.floor(canvas.clientHeight * dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    this.gl.viewport(0, 0, w, h);
  }

  private upload(data: MeshData, chunk: string): ChunkMesh {
    const gl = this.gl;
    let cm = this.chunks.get(chunk);
    if (cm) {
      gl.deleteVertexArray(cm.solidVao);
      if (cm.blendVao) gl.deleteVertexArray(cm.blendVao);
      this.chunks.delete(chunk);
    }
    const makeVao = (verts: Uint8Array, indices: Uint32Array): WebGLVertexArrayObject => {
      const vao = gl.createVertexArray();
      if (!vao) throw new Error('vao');
      gl.bindVertexArray(vao);
      const vb = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, vb);
      gl.bufferData(gl.ARRAY_BUFFER, verts, gl.STATIC_DRAW);
      const S = 16;
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 3, gl.UNSIGNED_BYTE, false, S, 0);
      gl.enableVertexAttribArray(1);
      gl.vertexAttribPointer(1, 3, gl.BYTE, true, S, 4);
      gl.enableVertexAttribArray(2);
      gl.vertexAttribPointer(2, 1, gl.UNSIGNED_BYTE, false, S, 8);
      gl.enableVertexAttribArray(3);
      gl.vertexAttribPointer(3, 2, gl.UNSIGNED_BYTE, false, S, 9);
      gl.enableVertexAttribArray(4);
      gl.vertexAttribPointer(4, 4, gl.UNSIGNED_BYTE, true, S, 12);
      const ib = gl.createBuffer();
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);
      gl.bindVertexArray(null);
      return vao;
    };
    const solidVao = makeVao(data.solidVerts, data.solidIndices);
    const blendVao = data.blendIndices.length > 0 ? makeVao(data.blendVerts, data.blendIndices) : null;
    const [cx, cy, cz] = chunk.split(',').map(Number);
    cm = { cx, cy, cz, solidVao, solidCount: data.solidIndices.length, blendVao: blendVao!, blendCount: data.blendIndices.length };
    this.chunks.set(chunk, cm);
    return cm;
  }

  /**
   * Ensure visible chunks are generated and meshed, nearest-first, within a
   * *time* budget (ms) rather than a chunk count — so a slow CPU streams the
   * same wall-clock amount per frame instead of spiking on expensive chunks.
   * At least one chunk always progresses.
   */
  update(camPos: Vec3, renderDist: number, budgetMs = 7): void {
    const pcx = Math.floor(camPos[0] / 16);
    const pcz = Math.floor(camPos[2] / 16);
    const deadline = performance.now() + budgetMs;
    let done = 0;
    const over = (): boolean => done >= 1 && performance.now() >= deadline;
    for (let r = 0; r <= renderDist && !over(); r++) {
      for (let dz = -r; dz <= r; dz++) {
        for (let dx = -r; dx <= r; dx++) {
          if (Math.max(Math.abs(dx), Math.abs(dz)) !== r) continue;
          for (let cy = 0; cy < 6; cy++) {
            const cx = pcx + dx;
            const cz = pcz + dz;
            const key = `${cx},${cy},${cz}`;
            const dirty = this.kernel.isDirty(cx, cy, cz);
            if (!this.chunks.has(key)) {
              this.kernel.ensureChunk(cx, cy, cz);
              const data = this.kernel.meshChunk(cx, cy, cz);
              if (data) this.upload(data, key);
              this.kernel.clearDirty(cx, cy, cz);
              done++;
              if (over()) return;
            } else if (dirty) {
              this.kernel.relight(cx, cy, cz);
              const data = this.kernel.meshChunk(cx, cy, cz);
              if (data) this.upload(data, key);
              this.kernel.clearDirty(cx, cy, cz);
              done++;
              if (over()) return;
            }
          }
        }
      }
    }
  }

  /** Drop meshes far from the camera (bounded memory). */
  evict(camPos: Vec3, renderDist: number): void {
    const lim = (renderDist + 3) * 16;
    for (const [key, cm] of this.chunks) {
      const dx = cm.cx * 16 + 8 - camPos[0];
      const dz = cm.cz * 16 + 8 - camPos[2];
      if (Math.abs(dx) > lim || Math.abs(dz) > lim) {
        this.gl.deleteVertexArray(cm.solidVao);
        if (cm.blendVao) this.gl.deleteVertexArray(cm.blendVao);
        this.chunks.delete(key);
      }
    }
  }

  render(
    camPos: Vec3, yaw: number, pitch: number, day: DayState, renderDist: number,
    highlight: { x: number; y: number; z: number } | null = null,
    particles?: Particles,
  ): void {
    const gl = this.gl;
    const canvas = gl.canvas as HTMLCanvasElement;
    this.resize(canvas);

    const eye: Vec3 = [camPos[0], camPos[1], camPos[2]];
    const cp = Math.cos(pitch), sp = Math.sin(pitch);
    const cy = Math.cos(yaw), sy = Math.sin(yaw);
    const forward: Vec3 = [sy * cp, sp, -cy * cp];
    const center: Vec3 = [eye[0] + forward[0], eye[1] + forward[1], eye[2] + forward[2]];
    const view = mat4LookAt(new Float32Array(16), eye, center, [0, 1, 0]);
    const proj = mat4Perspective(new Float32Array(16), (70 * Math.PI) / 180, canvas.width / Math.max(1, canvas.height), 0.1, 400);
    mat4Mul(this.vp, proj, view);
    mat4Invert(this.invVp, this.vp);
    this.planes = frustumPlanes(this.vp);

    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);

    // ---- opaque terrain first; the sky pass below then only shades pixels
    // no terrain covered (fill-rate matters most on potato mobile GPUs).
    gl.useProgram(this.terrainProg);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.atlasTex);
    gl.uniform1i(gl.getUniformLocation(this.terrainProg, 'u_atlas'), 0);
    const tu = (n: string) => gl.getUniformLocation(this.terrainProg, n);
    gl.uniformMatrix4fv(tu('u_vp'), false, this.vp);
    gl.uniform3fv(tu('u_cam'), eye);
    gl.uniform3fv(tu('u_sun'), day.sunDir);
    gl.uniform3fv(tu('u_sun_color'), day.sunColor);
    gl.uniform3fv(tu('u_sky_ambient'), day.skyAmbient);
    gl.uniform3fv(tu('u_fog_color'), day.fogColor);
    gl.uniform1f(tu('u_fog_near'), renderDist * 16 * 0.55);
    gl.uniform1f(tu('u_fog_far'), renderDist * 16 * 1.05);

    this.drawCalls = 0;
    this.drawnChunks = 0;
    const fogNear = renderDist * 16 * 0.55;
    void fogNear;

    for (const cm of this.chunks.values()) {
      if (cm.solidCount === 0 && cm.blendCount === 0) continue;
      const x0 = cm.cx * 16, y0 = cm.cy * 16, z0 = cm.cz * 16;
      if (!aabbVisible(this.planes, x0, y0, z0, x0 + 16, y0 + 16, z0 + 16)) continue;
      if (cm.solidCount > 0) {
        gl.uniform3f(tu('u_chunk'), x0, y0, z0);
        gl.bindVertexArray(cm.solidVao);
        gl.drawElements(gl.TRIANGLES, cm.solidCount, gl.UNSIGNED_INT, 0);
        this.drawCalls++;
        this.drawnChunks++;
      }
    }

    // ---- sky into the holes the terrain left (depth test does the masking)
    gl.useProgram(this.skyProg);
    gl.depthMask(false);
    gl.depthFunc(gl.LEQUAL);
    gl.bindVertexArray(this.skyVao);
    const su = (n: string) => gl.getUniformLocation(this.skyProg, n);
    gl.uniformMatrix4fv(su('u_inv_vp'), false, this.invVp);
    gl.uniform3fv(su('u_cam'), eye);
    gl.uniform3fv(su('u_sun'), day.sunDir);
    gl.uniform3fv(su('u_sun_color'), day.sunColor);
    gl.uniform3fv(su('u_sky_top'), day.skyTop);
    gl.uniform3fv(su('u_sky_horizon'), day.skyHorizon);
    gl.uniform3fv(su('u_ground'), day.ground);
    gl.uniform1f(su('u_night'), day.night);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.depthFunc(gl.LESS);
    gl.depthMask(true);
    this.drawCalls++;

    // ---- transparent pass (water/glass/plants), distance-culled past the fog
    gl.useProgram(this.terrainProg);
    const blendCull2 = (renderDist * 16 * 0.85) * (renderDist * 16 * 0.85);
    for (const cm of this.chunks.values()) {
      if (cm.blendCount === 0 || !cm.blendVao) continue;
      const x0 = cm.cx * 16, y0 = cm.cy * 16, z0 = cm.cz * 16;
      if (!aabbVisible(this.planes, x0, y0, z0, x0 + 16, y0 + 16, z0 + 16)) continue;
      const dx = x0 + 8 - eye[0];
      const dz = z0 + 8 - eye[2];
      if (dx * dx + dz * dz > blendCull2) continue;
      gl.uniform3f(tu('u_chunk'), x0, y0, z0);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      gl.bindVertexArray(cm.blendVao);
      gl.drawElements(gl.TRIANGLES, cm.blendCount, gl.UNSIGNED_INT, 0);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
      this.drawCalls++;
    }
    if (highlight) {
      gl.useProgram(this.lineProg);
      const lu = (n: string) => gl.getUniformLocation(this.lineProg, n);
      gl.uniformMatrix4fv(lu('u_vp'), false, this.vp);
      gl.uniform3f(lu('u_origin'), highlight.x, highlight.y, highlight.z);
      gl.uniform3f(lu('u_color'), 0.92, 0.95, 1.0);
      gl.bindVertexArray(this.lineVao);
      gl.drawArrays(gl.LINES, 0, 24);
    }

    if (particles && particles.count > 0) {
      const gl2 = gl;
      gl2.useProgram(this.particleProg);
      const pu = (n: string) => gl2.getUniformLocation(this.particleProg, n);
      gl2.uniformMatrix4fv(pu('u_vp'), false, this.vp);
      // 70° vertical FOV: point scale = height / (2 tan(35°)).
      gl2.uniform1f(pu('u_scale'), canvas.height * 0.7141);
      gl2.bindVertexArray(this.particleVao);
      gl2.bindBuffer(gl2.ARRAY_BUFFER, this.particlePosBuf);
      gl2.bufferSubData(gl2.ARRAY_BUFFER, 0, particles.positions.subarray(0, particles.count * 3));
      gl2.bindBuffer(gl2.ARRAY_BUFFER, this.particleColBuf);
      gl2.bufferSubData(gl2.ARRAY_BUFFER, 0, particles.colors.subarray(0, particles.count * 4));
      gl2.bindBuffer(gl2.ARRAY_BUFFER, this.particleSizeBuf);
      gl2.bufferSubData(gl2.ARRAY_BUFFER, 0, particles.sizes.subarray(0, particles.count));
      gl2.enable(gl2.BLEND);
      gl2.blendFunc(gl2.SRC_ALPHA, gl2.ONE_MINUS_SRC_ALPHA);
      gl2.depthMask(false);
      gl2.drawArrays(gl2.POINTS, 0, particles.count);
      gl2.depthMask(true);
      gl2.disable(gl2.BLEND);
    }
    gl.bindVertexArray(null);
  }
}
