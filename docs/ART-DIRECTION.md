# Hua — art direction

Status: **the visual target.** Doctrine, not measurement. Any number here is a calibration target,
not a claim about a build.

## 0. The reference

The user's reference is the **ArdaCraft** modpack gallery. Read from its own page, ArdaCraft is a
Lord of the Rings Middle-earth recreation built on two content mods and a shader:

- **Conquest Reforged** — high-detail, realistic block models and textures.
- **Bliss shader** (edited for saturation and shading) — warm, soft, painterly light.
- Lush, lived-in landscapes; a *warm* key against a *cool* sky; depth haze.

So the target is **"warm painterly realism"**: earthy, saturated, sunlit, with soft shadows and
atmosphere — not flat cartoony voxel colours, and not a photoreal path tracer.

**The attached reference, measured (not eyeballed).** The user supplied a gallery frame
(`image-1.png`, 349×185). Its histogram and palette, computed with Pillow:

| Metric | Value |
| --- | --- |
| mean luma | 0.358 |
| p25 / p50 / p95 | 0.149 / 0.305 / 0.732 |
| dark < 0.15 | 25.3 % |
| hot > 0.85 | 0.0 % |
| mean saturation | 0.424 |
| warm / cool | 29 / 71 |

Dominant palette: slate blue-greys (`#415774`, `#8fa8c0`, `#a0b5c8`, `#afbfcd`, `#8299b3`) and deep
forest greens (`#1b3419`, `#0d230e`, `#08140f`, `#2b3a2d`, `#162619`, `#34483f`).

So the target frame is **cool, low-key and muted**: a slate-blue sky and stone, deep green
vegetation, no blown highlights, moderate saturation. This is the *moody* end of ArdaCraft, not the
warm-sunlit end. The art direction therefore targets **cool atmospheric perspective + deep green
life + one warm accent (the sun/fire)** — see §2. (The agent has no image vision; this table is the
evidence, and a person should still review the first visual pass against the gallery.)

**The honest translation.** We cannot ship Conquest Reforged textures or Bliss (binary assets, GPU
cost, licence). The look is reached instead by the four levers odderon's art direction names, in
this order:

1. **Light ratios** — warm sun vs cool sky fill.
2. **Value structure** — warm where the sun lands, cool where it does not.
3. **Palette** — earthy, near-neutral albedos; one warm accent.
4. **Atmosphere** — distance haze and a structured sky.

## 1. The zero-asset rule (R1)

**No binary image assets in the repository.** No `.png/.jpg/.webp/.dds/.ktx/.obj/.fbx/.gltf/.glb`.
Every surface is a function of its material and its UV.

The texture atlas is **generated at boot** on a `<canvas>`: a grid of 16×16 tiles, one per material,
each painted procedurally (base colour + value noise + a material-specific pattern: plank lines for
wood, speckle for stone, grain for sand, mottle for leaves). One 1024² RGBA texture total, uploaded
once.

This is not a compromise; it is the same capability odderon names: a per-pixel synthesised response
is draw-independent, zero-resampling and exactly tileable.

## 2. Light

Odderon's calibration targets (from its art direction, kept as doctrine):

| Term | Day value | Meaning |
| --- | --- | --- |
| `sun` | warm, ~5500 K, raking | The key light; elevation clamped for a good rake. |
| `skyFill` | `(0.425, 0.495, 0.742)` | Hemispherical blue; the fill on shaded verticals. |
| `groundFill` | `(0.24, 0.20, 0.15)` | Warm bounce from below. |
| `ambient` | `mix(0.66, 1.0, shadowVis)` | Shade is dimmer, never black. |

Rules learned the hard way (worth not re-learning):

- The fill is **less blue than the sky**; a fully saturated fill turns every shaded surface navy.
- A large shaded-vertical bounce **flattens** the scene.
- Match the **histogram**, not the mean. The measured reference: mean 0.358, p25 0.149, p95 0.732,
  25.3 % dark, **0 % hot**, saturation 0.424, cool-dominant. Matching the mean while carrying dark
  pixels produces pastel product renders.
- **Cool-dominant with one warm accent.** Slate-blue atmosphere and deep green life; the sun (and
  fire/lava) supply the only warm notes. Three warm accents is a bazaar.
- **Muted albedos.** The reference's palette is near-neutral blue-greys and dark greens; saturated
  albedos under a warm key turn the world into a cartoon.

## 3. Sky and atmosphere

- An analytic sky: a gradient + a sun/moon disc + a simple cloud deck (a couple of noise octaves).
  Rendered as a full-screen pass at reduced resolution.
- Distance haze (fog) tinted toward the sky colour; far terrain recedes instead of glowing.
- Day/night: the sun and moon orbit; the sky, fog and ambient all follow; lava, fire and the sun are
  the night's light sources.

## 4. What the kit costs

- One terrain shader (vertex colour = baked AO + light; one atlas fetch).
- One sky shader.
- One water/transparent shader.
- One particle shader (points).
- No shadow maps, no SSAO, no bloom, no TAA. The grade is a couple of constants.

## 5. How to iterate

Capture the same fixed view (fixed seed, fixed time of day) and diff its histogram against the
reference targets above. A change in the table is a change in the renderer. Never tune a constant
until a pixel count clears a threshold — derive it from the target distribution.

## 6. Honest limit

The agent producing this build has **no image-vision capability**, so the reference was read from
its page text, not eyeballed. The art direction is therefore specified as ratios and palette, and
the first visual pass must be reviewed by a person against the ArdaCraft gallery.
