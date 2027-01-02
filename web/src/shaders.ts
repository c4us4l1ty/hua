// GLSL. One light, one air: a low warm sun with shadows baked into the meshes,
// cool light from the sky, and a haze that turns distance blue. Lighting and
// haze are settled per vertex, so each pixel pays for little more than one
// texture read.

const HEAD = `#version 300 es
precision highp float;
precision highp int;
`;

// Shared by everything that stands in the world (vertex stage).
const AIR = `
uniform mat4 u_vp;
uniform vec3 u_cam;
uniform vec3 u_sun;        // towards the light
uniform vec3 u_sunColor;
uniform vec3 u_ambSky;
uniform vec3 u_ambGround;
uniform vec2 u_sunTan;     // elevation tangent; azimuth sector 0..4 (N,E,S,W)
uniform vec3 u_zenith;
uniform vec3 u_horizon;
uniform vec3 u_air;
uniform vec3 u_mist;
uniform float u_night;

// Four cardinal horizon tangents are packed as four nibbles in two bytes.
// Decode and interpolate the sector selected by the real light azimuth.
float horizonTangent(vec2 packed) {
  float a = floor(packed.x * 255.0 + 0.5);
  float b = floor(packed.y * 255.0 + 0.5);
  float h0 = mod(a, 16.0);
  float h1 = floor(a / 16.0);
  float h2 = mod(b, 16.0);
  float h3 = floor(b / 16.0);
  float sector = clamp(u_sunTan.y, 0.0, 3.999999);
  float i = floor(sector);
  float f = fract(sector);
  float h = h0;
  if (i < 0.5) h = mix(h0, h1, f);
  else if (i < 1.5) h = mix(h1, h2, f);
  else if (i < 2.5) h = mix(h2, h3, f);
  else h = mix(h3, h0, f);
  return h * (2.0 / 15.0);
}

// 1 in the light, 0 behind a ridge or a tree.
float sunlit(vec2 horizon) {
  float h = horizonTangent(horizon);
  return clamp((u_sunTan.x - h) * 4.0 + 0.6, 0.0, 1.0);
}

vec3 ambient(float up) { return mix(u_ambGround, u_ambSky, up * 0.5 + 0.5); }

// rgb: the light the air adds along the way; a: how much of the surface is left.
vec4 haze(vec3 p, float lum) {
  vec3 to = p - u_cam;
  float d = max(length(to), 0.001);
  // bright things show through it, and the far range keeps some of its own colour
  float air = (1.0 - exp(-max(d - 18.0, 0.0) / 100.0)) * (0.92 - 0.52 * lum)
    * (1.0 - 0.24 * smoothstep(260.0, 640.0, d));
  float mist = clamp((54.0 - p.y) / 20.0, 0.0, 1.0) * (1.0 - exp(-max(d - 30.0, 0.0) / 80.0)) * 0.82;
  float far = 1.0 - exp(-max(d - 190.0, 0.0) / 2400.0);
  float s = max(dot(to / d, u_sun), 0.0);
  s *= s;
  // the farthest air is greyer: blue ridges in front, a slate range behind
  vec3 blue = mix(u_air, u_air * 0.55 + u_horizon * 0.2, smoothstep(260.0, 640.0, d));
  vec3 add = (blue * air * (1.0 - mist) + u_mist * mist) * (1.0 - far)
    + (u_horizon + u_sunColor * s * s * 0.1) * far;
  return vec4(add, (1.0 - air) * (1.0 - mist) * (1.0 - far));
}
`;

// Hides the steps of 8-bit colour in the long gradients of sky and haze.
const DITHER = `
float dither() {
  return fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) / 255.0 - 0.5 / 255.0;
}
`;

export const TERRAIN_VS = `${HEAD}
layout(location=0) in vec3 a_pos;    // 1/1024 block, chunk-local
layout(location=1) in vec2 a_kv;     // kind | corner << 4, variant
layout(location=2) in vec3 a_normal;
layout(location=3) in float a_mat;
layout(location=4) in vec4 a_light;  // sky, occlusion, glow, alpha
layout(location=5) in vec2 a_sun;    // horizons towards sunrise and sunset
uniform vec3 u_chunk;
uniform vec3 u_right;
uniform vec3 u_up;
uniform float u_time;
// A 256x1 texel table avoids a compile-time material count and the GPU's
// uniform-vector limit. The renderer refreshes it when declarations arrive.
uniform highp sampler2D u_albedo;
vec3 matterAlbedo(int m) {
  return texelFetch(u_albedo, ivec2(clamp(m, 0, 255), 0), 0).rgb;
}
${AIR}
out vec3 v_world;
out mediump vec3 v_normal;
out mediump vec2 v_uv;
out mediump vec3 v_top;    // colour in this light and air, where the ground is level
out mediump vec3 v_side;   // and where it is steep
out mediump vec4 v_add;    // the air's own light; a: how much surface survives
flat out int v_kind;
flat out int v_mat;
flat out int v_variant;

void main() {
  int kv = int(a_kv.x + 0.5);
  int kind = kv & 15;
  int corner = kv >> 4;
  int variant = int(a_kv.y + 0.5);
  int m = int(a_mat + 0.5);
  vec3 p = u_chunk + a_pos / 1024.0;
  vec3 n = normalize(a_normal);
  vec2 uv = vec2(corner == 1 || corner == 2 ? 1.0 : 0.0, corner >= 2 ? 1.0 : 0.0);
  float r = float(variant) / 255.0;
  float sky = a_light.x;
  float ao = a_light.y;
  float glow = a_light.z;
  float lit = sunlit(a_sun) * smoothstep(0.05, 0.55, sky);

  if (kind == 2) {
    // A bough: a card that faces the camera, hung a little off the grid.
    vec2 size = (variant & 1) == 1 ? vec2(1.9, 1.75) : vec2(2.1, 1.85);
    vec3 jitter = (vec3(fract(r * 7.13), fract(r * 13.7), fract(r * 3.31)) - 0.5) * 0.42;
    vec2 off = (uv - 0.5) * size * (0.82 + 0.4 * fract(r * 5.7));
    float tilt = (fract(r * 17.9) - 0.5) * 0.34;
    off = mat2(cos(tilt), sin(tilt), -sin(tilt), cos(tilt)) * off;
    if (fract(r * 11.3) > 0.5) uv.x = 1.0 - uv.x;
    p += jitter + u_right * off.x + u_up * off.y;
  } else if (kind == 4) {
    float flick = sin(u_time * 9.0 + float(variant)) * 0.6 + sin(u_time * 14.0 + float(variant) * 3.0) * 0.4;
    if (a_normal.x > 0.5 || a_normal.z > 0.5) {
      // one of the fixed crossed planes: p already holds the corner; keep it
      // nested inside the billboard's silhouette so it never shards past it
      p.x = floor(p.x) + 0.5 + (p.x - floor(p.x) - 0.5) * 0.78;
      p.z = floor(p.z) + 0.5 + (p.z - floor(p.z) - 0.5) * 0.78;
      p.y = floor(p.y) + uv.y * 1.28 * (1.0 + 0.12 * flick);
      p.x += 0.05 * flick * uv.y;
      p.z += 0.04 * flick * uv.y;
    } else {
      p += u_right * ((uv.x - 0.5) * 1.3 + 0.08 * flick * uv.y)
         + vec3(0.0, (uv.y - 0.36) * 1.65 * (1.0 + 0.12 * flick), 0.0);
    }
  } else if (kind == 8) {
    // V12 uses the existing puff card: a broad cloud, a narrow rain streak,
    // or ordinary steam. No additional pass or binary sprite is involved.
    vec2 size = (variant & 64) != 0 ? vec2(0.65, 1.8)
      : ((variant & 128) != 0 ? vec2(2.15, 1.55) : vec2(1.8));
    vec2 off = (uv - 0.5) * size;
    p += u_right * off.x + u_up * off.y;
    p.y += 0.15 * sin(u_time * 1.4 + float(variant));
  } else if (kind == 5 && a_normal.y > 0.5) {
    p.y += 0.025 * sin(u_time * 1.3 + p.x * 1.7 + p.z * 1.1);
  }

  vec3 albedo = matterAlbedo(m);
  vec3 top = albedo;
  vec3 side = albedo;
  vec3 light;
  vec3 warm = vec3(1.6, 0.8, 0.3) * glow * glow * (0.35 + 0.9 * u_night);

  if (kind == 2 || kind == 3) {
    // ---- foliage: lit on the side of the crown that faces the sun, and
    // glowing through when you look towards it
    float wrap = clamp(dot(n, u_sun) * 0.6 + 0.4, 0.0, 1.0) * (0.55 + 0.6 * uv.y);
    float through = max(dot(normalize(p - u_cam), u_sun), 0.0);
    float which = fract(sin(dot(floor(p.xz / 4.0), vec2(12.9898, 78.233))) * 43758.5453);
    vec3 tree = mix(vec3(0.78, 0.92, 1.1), vec3(1.2, 1.04, 0.8), which) * (0.86 + 0.28 * fract(which * 17.3));
    if (kind == 2) top *= tree;
    top *= mix(vec3(1.0), vec3(1.3, 1.08, 0.66), clamp(dot(n, u_sun), 0.0, 1.0) * lit * uv.y);
    light = u_sunColor * mix(0.22, 1.0, lit) * (wrap * 0.75 + through * through * 0.45) * ao
      + ambient(n.y * 0.6 + uv.y - 0.5) * (0.4 + 0.85 * sky) * ao + warm;
  } else if (kind == 4) {
    light = vec3(1.0);
  } else if (kind == 10) {
    // weathered bare wood
    top = vec3(0.40, 0.46, 0.54);
    light = u_sunColor * (0.3 + 0.4 * abs(dot(n, u_sun))) * mix(0.3, 1.0, lit) + ambient(0.2) * (0.55 + 0.6 * sky);
  } else if (kind == 8) {
    light = ambient(1.0) * 1.1 + u_sunColor * 0.5 * lit;
  } else {
    // ---- ground and built things
    // Turf is grass where level and earth or rock where the land is steep.
    if (m == 3) side = kind == 9 ? matterAlbedo(2) : mix(matterAlbedo(2), matterAlbedo(1), 0.75);
    float direct = max(dot(n, u_sun), 0.0);
    light = u_sunColor * direct * lit + ambient(n.y) * (0.38 + 0.62 * sky) * (0.45 + 0.55 * ao) + warm;
    if (m == 16) light = vec3(1.35);
  }

  float lum = dot(top * light, vec3(0.3, 0.55, 0.15));
  vec4 h = haze(p, lum);
  v_world = p;
  v_normal = n;
  v_uv = uv;
  if (kind == 5) {
    // water mixes its own mirror per pixel
    v_top = matterAlbedo(m) * (ambient(1.0) + u_sunColor * 0.4 * lit) + warm;
    v_side = vec3(lit);
  } else if (kind == 4) {
    v_top = vec3(h.a);
    v_side = vec3(0.0);
  } else {
    v_top = top * light * h.a;
    v_side = side * light * h.a;
  }
  v_add = vec4(h.rgb, h.a);
  v_kind = kind;
  v_mat = m;
  v_variant = variant;
  gl_Position = u_vp * vec4(p, 1.0);
}`;

// Colours in mediump (half the cost on phones), positions in highp.
const TERRAIN_IN = `#version 300 es
precision mediump float;
precision highp int;
in highp vec3 v_world;
in mediump vec3 v_normal;
in mediump vec2 v_uv;
in mediump vec3 v_top;
in mediump vec3 v_side;
in mediump vec4 v_add;
flat in int v_kind;
flat in int v_mat;
flat in int v_variant;
uniform highp float u_time;
uniform sampler2D u_grain;
uniform sampler2D u_sprites;
out vec4 outColor;
`;

// Whole surfaces, water, glass and vapour. No 'discard', so hidden pixels are
// skipped early.
export const SURFACE_FS = `${TERRAIN_IN}
uniform sampler2D u_ripple;
uniform float u_flat;
uniform highp vec3 u_cam;
uniform highp vec3 u_sun;
uniform highp vec3 u_sunColor;
uniform highp vec3 u_zenith;
uniform highp vec3 u_horizon;
${DITHER}
void main() {
  int k = v_kind;
  int m = v_mat;
  if (k == 8) {
    float a = texture(u_sprites, (vec2(2.0, 1.0) + vec2(v_uv.x, 1.0 - v_uv.y)) * 0.25).a;
    if ((v_variant & 64) != 0) {
      // A moving streak inside the same card makes rain readable without a
      // new screen pass or texture. The phase comes from the kernel variant.
      float streak = abs(sin(v_uv.y * 9.0 - u_time * 5.0 + float(v_variant) * 0.03));
      outColor = vec4(v_top * vec3(0.72, 0.84, 1.0) + v_add.rgb, a * (0.35 + 0.55 * streak));
    } else if ((v_variant & 128) != 0) {
      outColor = vec4(v_top * 1.08 + v_add.rgb, a * 0.92);
    } else {
      outColor = vec4(v_top + v_add.rgb, a * 0.85);
    }
    return;
  }
  if (k == 5 && v_normal.y > 0.5) {
    // ---- water: a mirror for the sky, broken by two drifting ripples
    highp vec2 st = v_world.xz;
    vec2 a = texture(u_ripple, st / 29.0 + u_time * vec2(0.009, 0.006)).ga;
    vec2 b = texture(u_ripple, st / 11.0 - u_time * vec2(0.011, 0.015)).ag;
    highp vec3 n = normalize(vec3(a.x + b.x - 1.0, 5.0, a.y + b.y - 1.0));
    highp vec3 view = normalize(u_cam - v_world);
    highp vec3 ray = reflect(-view, n);
    float fr = 1.0 - max(dot(n, view), 0.0);
    fr *= fr; fr *= fr; // fresnel's fourth power, without pow
    float fres = 0.04 + 0.96 * fr;
    vec3 mirror = mix(u_horizon, u_zenith, smoothstep(0.0, 0.45, ray.y));
    vec3 c = mix(v_top, mirror * 0.92, fres);
    float gl2 = max(dot(ray, u_sun), 0.0);
    gl2 *= gl2; float gl4 = gl2 * gl2; float gl8 = gl4 * gl4; float gl16 = gl8 * gl8;
    float gl32 = gl16 * gl16; float gl64 = gl32 * gl32;
    c += u_sunColor * (gl64 * gl64 * gl32 * gl16 * gl8) * v_side.x * 1.4; // ^220 by squares
    outColor = vec4(c * v_add.a + v_add.rgb, mix(0.72, 0.96, fres));
    return;
  }

  if (u_flat > 0.5 && k == 0) {
    // potato floor: vertex colour only — the grain is sub-visible at these sizes
    float steep = 1.0 - smoothstep(0.5, 0.68, v_normal.y);
    outColor = vec4(mix(v_top, v_side, steep) + v_add.rgb + dither(), 1.0);
    return;
  }

  // a skin of dew: a cool glassy sheen on upward faces of film-carrying cells
  if ((v_variant & 8) != 0 && v_normal.y > 0.6) {
    mediump vec3 view = normalize(u_cam - v_world);
    float ndv = max(dot(normalize(v_normal), view), 0.0);
    float sparkle = ndv * ndv;
    vec3 sheen = mix(v_top, vec3(0.72, 0.82, 0.94), 0.42);
    outColor = vec4(sheen * (1.0 + 0.55 * sparkle) * v_add.a + v_add.rgb + dither(), 1.0);
    return;
  }
  mediump vec3 an = abs(v_normal);
  highp vec2 st = an.y > 0.55 ? v_world.xz : (an.x > an.z ? v_world.zy : v_world.xy);
  vec4 grain = texture(u_grain, st / 16.0);
  // Beyond ~48 blocks the fine secondary fetches below are under the haze;
  // skipping them there is the distance gate (their features are sub-visible).
  float dist2 = dot(u_cam - v_world, u_cam - v_world);
  if (k == 5) {
    outColor = vec4(v_top * v_add.a + v_add.rgb, 0.8);
    return;
  }
  if (k == 7) {
    // ---- molten stone
    float flow = texture(u_ripple, st / 9.0 + u_time * vec2(0.021, 0.013)).g;
    float crust = texture(u_ripple, st / 4.0 - vec2(u_time * 0.01, 0.0)).r;
    vec3 c = mix(vec3(0.85, 0.22, 0.04), vec3(1.0, 0.78, 0.25), smoothstep(0.4, 0.7, flow));
    c = mix(c, vec3(0.16, 0.06, 0.04), smoothstep(0.52, 0.68, crust) * (1.0 - smoothstep(0.45, 0.65, flow)));
    outColor = vec4(c * v_add.a + v_add.rgb, 1.0);
    return;
  }

  // Which grain suits the matter: 0 turf and soil, 1 rock, 2 wood, 3 fine, 4 pebbles.
  int which = m == 6 || m == 11 ? 2 : (m == 4 || m == 26 || m == 25 || m == 15 || m == 14) ? 3
    : (m == 1 || m == 8 || m == 9 || m == 10 || m == 20) ? 1 : (m == 12 || m == 19) ? 4 : 0;
  if (which == 1 && an.y > 0.55 && dist2 < 2304.0) grain.g = mix(grain.r, texture(u_grain, st / 43.0).r, 0.6);
  float g = which == 1 ? grain.g : which == 2 ? grain.b : which == 4 ? grain.a : grain.r;
  float flat_ = which == 2 ? 0.12 + 1.76 * g : which == 0 ? 0.71 + 0.58 * g
    : which == 3 ? 0.84 + 0.32 * g : which == 4 ? 0.36 + 1.2 * g : 0.42 + 1.16 * g;
  // Steep turf shows rock strata; a sod set by hand hangs over its own soil.
  float steep = 1.0 - smoothstep(0.45, 0.68, v_normal.y + (g - 0.5) * 0.3);
  if (k == 9 && m == 3) steep = 1.0 - max(step(0.7, v_normal.y), step(0.74 + (grain.r - 0.5) * 0.3, fract(v_world.y - 0.01)));
  float rocky = m == 3 && k != 9 ? 0.42 + 1.16 * grain.g : flat_;
  vec3 col = mix(v_top * flat_, v_side * rocky, steep);
  if (m == 1 && k == 0 && v_normal.y > 0.6) {
    // moss and lichen creep over rock that faces the sky
    col *= mix(vec3(1.0), vec3(0.66, 0.9, 0.46), smoothstep(0.42, 0.62, texture(u_grain, st / 29.0).r));
  }

  if ((m == 8 || m == 9 || m == 10) && dist2 < 2304.0) {
    // seams of ore in the rock
    float vein = smoothstep(0.58, 0.68, texture(u_grain, st / 5.0).r);
    vec3 ore = m == 8 ? vec3(0.12) : m == 9 ? vec3(1.5, 0.82, 0.55) : vec3(2.0, 1.55, 0.35);
    col = mix(col, col * ore, vein);
  }

  // ---- built things have edges and joints
  float alpha = 1.0;
  if (k == 1 || k == 6) {
    highp vec2 f = fract(st);
    float edge = min(min(f.x, 1.0 - f.x), min(f.y, 1.0 - f.y));
    float line = 1.0 - smoothstep(0.02, 0.05, edge);
    if (m == 11) line = max(line, 1.0 - smoothstep(0.02, 0.05, abs(fract(st.y * 4.0) - 0.5) * 0.25));
    else if (m == 12) line *= 0.3;
    else if (m == 13) {
      highp vec2 b = vec2(st.x * 2.0 + floor(st.y * 4.0) * 0.5, st.y * 4.0);
      vec2 bf = abs(fract(b) - 0.5);
      float mortar = max(smoothstep(0.38, 0.45, bf.y), smoothstep(0.43, 0.48, bf.x));
      col = mix(col, v_top * vec3(1.15, 1.9, 2.1), mortar);
    }
    col *= 1.0 - line * 0.3;
    if (k == 6) alpha = m == 14 ? 0.16 + line * 0.55 + step(0.8, texture(u_grain, vec2(st.x + st.y, st.x - st.y) / 23.0).b) * 0.2 : 0.8;
  }
  outColor = vec4(col + v_add.rgb + dither(), alpha);
}`;

// Cut-out shapes: foliage, young plants and flame. With multisampling, alpha
// becomes coverage and their edges come out soft.
export const CUTOUT_FS = `${TERRAIN_IN}
void main() {
  int k = v_kind;
  int m = v_mat;
  int cell = 0;
  if (k == 2) cell = v_variant & 1;
  else if (k == 3) cell = m == 22 ? 2 : m == 23 ? 3 : 4;
  else if (k == 4) cell = 5;
  else if (k == 10) cell = 7;
  vec2 uv = v_uv;
  if (k == 4) uv.x = clamp(uv.x + sin(uv.y * 11.0 - u_time * 13.0 + float(v_variant)) * 0.07 * uv.y, 0.0, 1.0);
  vec2 st = (vec2(float(cell % 4), float(cell / 4)) + vec2(uv.x, 1.0 - uv.y)) * 0.25;
  vec4 s = texture(u_sprites, st);
  if (s.a < 0.3) discard;
  vec3 col;
  if (k == 4) {
    float heat = clamp(s.r * 1.25 - v_uv.y * 0.55, 0.0, 1.0);
    col = mix(vec3(0.75, 0.12, 0.02), vec3(1.0, 0.56, 0.08), smoothstep(0.1, 0.5, heat));
    col = mix(col, vec3(1.0, 0.93, 0.62), smoothstep(0.5, 0.9, heat)) * v_top;
    // a hotter core at the centre of the tongue, so the card reads as volume
    col *= 0.82 + 0.4 * (1.0 - abs(v_uv.x - 0.5) * 2.0) * (1.0 - v_uv.y);
  } else {
    col = v_top * (0.45 + 1.05 * s.r);
  }
  outColor = vec4(col + v_add.rgb, smoothstep(0.3, 0.7, s.a));
}`;

// Tufts of grass: each instance is one tuft, and the vertex id picks a blade
// and one of its three corners. No texture and no discard.
export const GRASS_VS = `${HEAD}
layout(location=0) in vec3 a_pos;    // root, 1/1024 block, chunk-local
layout(location=1) in vec3 a_tuft;   // variant, sky, glow
layout(location=2) in vec2 a_sun;    // horizons
layout(location=3) in float a_kind;  // turf, tall, broad, dry
uniform vec3 u_chunk;
uniform float u_time;
uniform float u_reach;
uniform float u_wide;      // thinned grass makes up for it with broader blades
${AIR}
out mediump vec3 v_col;

void main() {
  int blade = gl_VertexID / 3;
  int c = gl_VertexID - blade * 3;
  vec3 root = u_chunk + a_pos / 1024.0;
  float seed = fract((a_tuft.x + float(blade) * 17.31) * 0.1031 + root.x * 0.7133 + root.z * 0.3771);
  float h1 = fract(sin(seed * 91.3458) * 47453.5453);
  float h2 = fract(h1 * 131.73), h3 = fract(h1 * 1031.37), h4 = fract(h1 * 7919.11);
  int kind = int(a_kind + 0.5);
  float turn = h1 * 6.2831853;
  // one tuft in four is a full tussock, its blades fanned from one foot
  bool clump = fract(a_tuft.x * 0.381) < 0.26;
  root.xz += vec2(cos(turn), sin(turn)) * sqrt(h2) * (clump ? 0.16 : 0.48);
  float tall = kind == 1 ? 0.78 : kind == 2 ? 0.40 : kind == 3 ? 0.50 : 0.36;
  float camXZ = distance(root.xz, u_cam.xz);
  float height = tall * (clump ? 0.75 + 0.5 * h3 : 0.45 + h3 * 0.5)
    * (1.0 - smoothstep(u_reach * 0.6, u_reach, camXZ))
    * smoothstep(0.45, 1.7, camXZ); // no tuft swallows the camera standing in it
  float lean = clump ? a_tuft.x * 0.0246 + float(blade) * 2.39996 : h4 * 6.2831853;
  float bend = (kind == 2 ? 0.85 : clump ? 0.35 + 0.75 * h2 : 0.35 + 0.5 * h2) * height;
  float sway = (sin(u_time * 1.7 + root.x * 0.6 + root.z * 0.45 + h2 * 2.0) + 0.5 * sin(u_time * 3.1 + root.z)) * 0.06 * height;
  vec3 tip = root + vec3(cos(lean) * bend + sway, height, sin(lean) * bend + sway * 0.6);
  vec3 to = u_cam - root;
  vec3 side = normalize(vec3(to.z, 0.001, -to.x)) * (kind == 2 ? 0.10 : clump ? 0.082 : 0.052) * (0.7 + h3 * 0.6) * u_wide * step(0.001, height);
  vec3 p = c == 2 ? tip : root + (c == 0 ? -side : side) - vec3(0.0, 0.06, 0.0);

  float up = c == 2 ? 1.0 : 0.0;
  vec3 foot = kind == 3 ? vec3(0.11, 0.13, 0.055) : vec3(0.055, 0.11, 0.035);
  vec3 head = kind == 3 ? vec3(0.28, 0.31, 0.16) : mix(vec3(0.14, 0.28, 0.09), vec3(0.26, 0.38, 0.13), h4 * h4);
  float sky = a_tuft.y / 255.0;
  float glow = a_tuft.z / 255.0;
  float lit = sunlit(a_sun) * smoothstep(0.05, 0.55, sky);
  float through = max(dot(-normalize(to), u_sun), 0.0);
  vec3 light = u_sunColor * lit * (0.3 + up * (0.55 + through * through * 0.9))
    + ambient(up) * (0.38 + 0.62 * sky) * (0.7 + 0.3 * up)
    + vec3(1.6, 0.8, 0.3) * glow * glow * (0.35 + 0.9 * u_night);
  // grass is never far off: the near part of the haze is enough
  float air = (1.0 - exp(-max(length(to) - 18.0, 0.0) / 100.0)) * 0.84;
  v_col = mix(mix(foot, head, up) * light, u_air, air);
  gl_Position = u_vp * vec4(p, 1.0);
}`;

export const COLOR_FS = `${HEAD}
in mediump vec3 v_col;
out vec4 outColor;
${DITHER}
void main() {
  outColor = vec4(v_col + dither(), 1.0);
}`;

// The far land (see far.rs). u_flat: potato floor — vertex colour only, no reads.
export const FAR_VS = `${HEAD}
layout(location=0) in vec3 a_pos;     // 1/8 block, world
layout(location=1) in vec2 a_sun;     // horizons
layout(location=2) in vec4 a_normal;  // xyz, w: water
layout(location=3) in vec3 a_color;
${AIR}
out mediump vec3 v_col;
out mediump vec3 v_add;
out vec2 v_at;
out highp vec3 v_rock;    // across, height, how bare the ground is

void main() {
  vec3 p = a_pos / 8.0;
  vec3 n = normalize(a_normal.xyz);
  float lit = sunlit(a_sun);
  vec3 light = u_sunColor * max(dot(n, u_sun), 0.0) * lit + ambient(n.y) * 0.95;
  vec3 col = a_color * light;
  if (a_normal.w > 0.001) {
    vec3 view = normalize(u_cam - p);
    float fres = 0.04 + 0.96 * pow(1.0 - max(view.y, 0.0), 4.0);
    col = mix(col, mix(u_horizon, u_zenith, smoothstep(0.0, 0.45, view.y)) * 0.92, 0.22 + 0.78 * fres);
  }
  vec4 h = haze(p, dot(col, vec3(0.3, 0.55, 0.15)));
  v_col = col * h.a;
  v_add = h.rgb;
  v_at = p.xz;
  float bare = max(smoothstep(86.0, 116.0, p.y), 1.0 - smoothstep(0.5, 0.72, n.y)) * (1.0 - step(0.001, a_normal.w))
    * (1.0 - 0.6 * smoothstep(260.0, 560.0, distance(p, u_cam)));
  v_rock = vec3(p.x + p.z * 0.7, p.y, bare);
  gl_Position = u_vp * vec4(p, 1.0);
}`;

export const FAR_FS = `${HEAD}
in mediump vec3 v_col;
in mediump vec3 v_add;
in vec2 v_at;
in highp vec3 v_rock;
uniform sampler2D u_ripple;
uniform float u_flat;
out vec4 outColor;
${DITHER}
void main() {
  if (u_flat > 0.5) {
    outColor = vec4(v_col + v_add + dither(), 1.0);
    return;
  }
  // mottle of crowns, scrub and scree
  float mottle = texture(u_ripple, v_at / 61.0).r;
  // ribs and gullies run down the cliffs and peaks, cool in their shade
  float rib = texture(u_ripple, vec2(v_rock.x / 37.0, v_rock.y / 140.0 + v_rock.x / 400.0)).r;
  vec3 col = v_col * (0.56 + 0.88 * mottle);
  col *= 1.0 - v_rock.z * smoothstep(0.45, 0.68, rib) * vec3(0.46, 0.42, 0.32);
  outColor = vec4(col + v_add + dither(), 1.0);
}`;

// Trees on the far land: one triangle each, turned to the camera, holding the
// whole crown. The fragment shader carves the boughs out of it.
export const FIR_VS = `${HEAD}
layout(location=0) in vec3 a_pos;    // foot, 1/8 block, world
layout(location=1) in vec2 a_size;   // height (1/4), width (1/8)
layout(location=2) in vec2 a_sun;    // horizons
layout(location=3) in vec2 a_vary;   // shade, broadleaf
uniform float u_pixel;               // blocks under one pixel, a block away
${AIR}
out mediump vec3 v_col;
out mediump vec3 v_add;
out highp vec4 v_shape;   // across (in half bases), up (in heights), seed, broadleaf
flat out mediump vec3 v_tree;   // tiers, how much of them to show, pixels across a half base

void main() {
  int c = gl_VertexID;     // two feet, then the point above
  vec3 foot = a_pos / 8.0;
  float height = a_size.x / 4.0;
  float width = a_size.y / 8.0;
  bool broad = a_vary.y > 0.5;
  float rag = fract(a_vary.x * 0.618 + dot(foot.xz, vec2(0.137, 0.291)));
  vec3 to = u_cam - foot;
  vec3 side = normalize(vec3(to.z, 0.001, -to.x));
  float top = broad ? 1.6 : 1.04;
  float half_ = width * (broad ? 0.75 : 0.6) * (0.82 + 0.36 * rag);
  float s = c == 0 ? -1.0 : 1.0;
  vec3 p = foot + (c == 2 ? vec3(0.0, height * top, 0.0) : side * s * half_);
  v_shape = vec4(c == 2 ? 0.0 : s, c == 2 ? top : 0.0, rag, broad ? 1.0 : 0.0);
  float span = length(to) * u_pixel;
  float tiers = 5.0 + floor(rag * 3.0);
  // tiers finer than a few pixels would only shimmer
  v_tree = vec3(tiers, 1.0 - smoothstep(0.25, 0.6, tiers * span / height), half_ / span);
  vec3 toward = normalize(vec3(to.x, 0.0, to.z));
  vec3 n = c == 2 ? normalize(toward + vec3(0.0, 0.8, 0.0)) : normalize(side * s + toward * 0.3);
  float wrap = clamp(dot(n, u_sun) * 0.65 + 0.3, 0.0, 1.0);
  vec3 albedo = (broad ? vec3(0.17, 0.27, 0.09) : vec3(0.09, 0.16, 0.09)) * (0.7 + 0.6 * a_vary.x / 255.0);
  vec3 col = albedo * (u_sunColor * wrap * sunlit(a_sun) * 1.1 + ambient(c == 2 ? 0.7 : -0.2) * 0.85);
  vec4 h = haze(foot + vec3(0.0, height * 0.5, 0.0), 0.1);
  v_col = col * h.a;
  v_add = h.rgb;
  gl_Position = u_vp * vec4(p, 1.0);
}`;

export const FIR_FS = `${HEAD}
in mediump vec3 v_col;
in mediump vec3 v_add;
in highp vec4 v_shape;
flat in mediump vec3 v_tree;
out vec4 outColor;
${DITHER}
void main() {
  float x = v_shape.x, y = v_shape.y, rag = v_shape.z;
  float half_, tone = 1.0;
  if (v_shape.w < 0.5) {
    // boughs jut out and draw in again towards the next tier, unevenly by side
    float m = fract(y * v_tree.x + rag * 4.0 + (x < 0.0 ? 0.45 : 0.0));
    half_ = (1.0 - y) * (1.06 - 0.49 * mix(0.5, m, v_tree.y));
    tone = 1.0 + (0.13 - 0.26 * m) * v_tree.y;
    if (y < 0.07) half_ = 0.1;
  } else {
    float d = (y - 0.64) / 0.4;
    half_ = 0.6 * sqrt(max(1.0 - d * d, 0.0)) * (1.0 + 0.16 * sin(y * 33.0 + rag * 17.0 + step(0.0, x) * 2.0));
    tone = 0.86 + 0.3 * smoothstep(0.3, 1.0, y);
    if (y < 0.3) half_ = max(half_, 0.07);
  }
  float edge = (half_ - abs(x)) * v_tree.z + 0.5;
  if (edge <= 0.0) discard;
  vec3 colr = v_col * tone + v_add;
  // a crown only a pixel or two across is mostly air: soften it into the haze
  colr = mix(colr, v_add, (1.0 - smoothstep(0.6, 2.2, v_tree.z)) * 0.45);
  outColor = vec4(colr + dither(), min(edge, 1.0));
}`;

export const SCREEN_VS = `${HEAD}
layout(location=0) in vec2 a_pos;
out vec2 v_ndc;
void main() {
  v_ndc = a_pos;
  gl_Position = vec4(a_pos, 0.99999, 1.0);
}`;

export const SKY_FS = `${HEAD}
in vec2 v_ndc;
uniform mat4 u_inv_vp;
uniform vec3 u_cam;
uniform vec3 u_sun;
uniform vec3 u_sunColor;
uniform float u_night;
uniform float u_time;
uniform vec3 u_zenith;
uniform vec3 u_middle;
uniform vec3 u_horizon;
uniform sampler2D u_cloud;
out vec4 outColor;
${DITHER}
void main() {
  vec4 far = u_inv_vp * vec4(v_ndc, 1.0, 1.0);
  vec3 dir = normalize(far.xyz / far.w - u_cam);
  float h = dir.y;
  vec3 col = mix(u_horizon, u_middle, smoothstep(0.0, 0.22, h));
  col = mix(col, u_zenith, smoothstep(0.16, 0.72, h));

  // the same warmth towards the sun that the haze has, so far ridges melt into it
  float s = max(dot(dir, u_sun), 0.0);
  float s2 = s * s;
  float s4 = s2 * s2;
  float s16 = s4 * s4;
  col += u_sunColor * (s4 * 0.05 + (s16 * s16 * s16) * 0.12) * (1.0 - u_night); // ^48 by squares

  // thin high cloud, drawn out along the horizon (two turns of the sheet to a circle)
  float around = atan(dir.x, -dir.z) * 0.3183099;
  float c = textureLod(u_cloud, vec2(around + u_time * 0.0009, h * 2.3 + sin(around * 3.14159265) * 0.07 + 0.37), 0.0).r;
  float band = smoothstep(0.04, 0.2, h) * (1.0 - smoothstep(0.3, 0.75, h));
  vec3 cloud = mix(u_horizon, u_sunColor * 0.75, 0.25) * 1.06;
  col = mix(col, cloud, smoothstep(0.56, 0.9, c) * band * 0.24);

  // the disc by dot product (cos of the old angular thresholds): no acos by day
  col = mix(col, u_sunColor * 1.1, smoothstep(0.999758, 0.999838, s) * (1.0 - u_night));
  if (u_night > 0.03) {
    float a = acos(min(s, 1.0));
    // the light by night is the moon
    col = mix(col, vec3(0.90, 0.92, 0.95), (1.0 - smoothstep(0.022, 0.026, a)) * u_night);
    col += vec3(0.20, 0.26, 0.40) * exp(-a * 9.0) * 0.5 * u_night;
    vec3 at = dir * 260.0;
    float star = fract(sin(dot(floor(at), vec3(12.9898, 78.233, 37.719))) * 43758.5453);
    float dot_ = 1.0 - smoothstep(0.15, 0.45, length(fract(at) - 0.5));
    col += vec3(0.8, 0.84, 1.0) * step(0.985, star) * dot_ * fract(star * 91.7)
      * smoothstep(0.55, 0.95, u_night) * smoothstep(0.03, 0.25, h);
  }
  outColor = vec4(col + dither(), 1.0);
}`;

export const LINE_VS = `${HEAD}
layout(location=0) in vec3 a_pos;
uniform mat4 u_vp;
uniform vec3 u_origin;
void main() {
  gl_Position = u_vp * vec4(a_pos + u_origin, 1.0);
}`;

export const LINE_FS = `${HEAD}
out vec4 outColor;
void main() {
  outColor = vec4(0.05, 0.05, 0.05, 0.7);
}`;

export const PARTICLE_VS = `${HEAD}
layout(location=0) in vec3 a_pos;
layout(location=1) in vec4 a_col;
layout(location=2) in float a_size;
uniform mat4 u_vp;
uniform float u_scale;
out vec4 v_col;
void main() {
  vec4 clip = u_vp * vec4(a_pos, 1.0);
  gl_Position = clip;
  gl_PointSize = clamp(a_size * u_scale / max(1.0, clip.w), 1.0, 64.0);
  v_col = a_col;
}`;

// Square crumbs, like the matter they break from.
export const PARTICLE_FS = `${HEAD}
in vec4 v_col;
out vec4 outColor;
void main() {
  outColor = vec4(v_col.rgb * (1.15 - 0.45 * gl_PointCoord.y), v_col.a);
}`;
