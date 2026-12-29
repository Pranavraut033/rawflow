# S02 — Pixel pipeline

> Status: **accepted 2026-12-07** under the sign-off rule (blueprint §7): reviewer pass-with-fixes, all 12 findings applied. Grounded in `render.rs`, `look.rs`, `tests/golden.rs` at `d178220`,
> spikes K1/K2 and `rawler` 0.8.0. Field names, ranges, defaults and neutral values are S01's (§3.2, §3.3).

## 1. Purpose

Fix the v2 pixel maths once, so a Rust CPU function (the reference) and a WGSL shader (the GPU preview) agree.

## 2. Behaviour

1. **CPU is the reference.** Export, CLI, goldens and CI use the CPU pipeline. The GPU preview implements the same
   maths and is never exported. (`S02-A1`)
2. **v1 is byte-identical** for stages 2–4 (`develop` then `quantize8`) and for stage 5 when it is the identity or moves
   whole pixels only, with no resize (§3.9). v1 steps keep their `render.rs` formulas and order exactly (§3.3–3.6); a
   migrated v1 document renders byte-identical, checked by hash (§3.12; S01-A8, S01-A22). (`S02-A2`, `S02-A53`)
3. **Skip at neutral.** An op or sub-step whose resolved parameters are all neutral is not evaluated (CPU and GPU), so
   neutral is bit-exact. v1 steps keep their v1 skip conditions (§3.3, §3.6): v1 bytes win (the gain at 0 EV and `wb_gains(0,0)` are still evaluated). (`S02-A2`, `S02-A3`)
4. **`PIPELINE_VERSION` = 6** (3 when this sheet was written; 4: float stage 5, below; 5: the wavelet `nr` of §3.4,
   2026-12-13, which re-rendered every document with `nr` on and re-blessed the `nr_*` goldens and the presets that set
   `nr` once; 6: 2026-12-26, blown highlights rebuilt (§3.2a), the tone limit (§3.3a), `wb_preset` in the render (§3.5),
   the subject mask as shot (§3.3b), automatic exposure held back for faces (§3.3d), Catmull-Rom and the resize in linear light (§3.9), export sharpening (S08)). It rises only when the CPU output of an existing document changes; new ops skipped at
   neutral do not raise it. New-op constants (§3.4, §3.7, §3.8) may be tuned until their goldens are first blessed in Phase 2 with the owner's contact sheet; any later change raises it. (`S02-A4`)
   **The one planned bump:** float stage 5 (§3.9) changes the bytes of exports with lens distortion, straighten or
   resize, so `PIPELINE_VERSION` becomes 4 when it lands in Phase 2. `edit_hash` includes `PIPELINE_VERSION` (S01
   §3.4), so every exported photo then shows as "changed". The v1 geometry goldens that involve straighten are
   re-blessed once, and the max and mean difference between old and new golden is recorded in `docs/spikes.md` as measured.
5. **f32.** The CPU pipeline stays in f32 through every stage, geometry included, and quantises exactly once, at the
   encoder (blueprint §3.6a). New maths in f32 (curve spline excepted, §3.7). v1 keeps its f64 sums (`wb_assist`, render.rs 322, 332–340;
   `resolve`, look.rs 530–535) and running-sum box blur (render.rs 479–483). Neighbourhood ops clamp coordinates to the
   image. New ops sum taps in a fixed order inside one pixel, never across threads; 1 and 8 threads agree. (`S02-A5`)
6. **Scale.** Pixel sizes (radius, sigma, grain size) × `scale = rendered_width / full_width`, `full_width` = width of
   the decoded buffer (before orientation, rotate, crop); `develop` works on that buffer, so at export `scale = 1`. A
   kernel whose scaled sigma is below 0.3 px is skipped. (`S02-A6`, `S02-A44`)
7. **Order** (new steps in bold; a step runs only if its skip rule does not hold). (`S02-A2`, `S02-A33`, §3.12 goldens)

| Stage | Space | Steps |
|---|---|---|
| 1 Decode | linear sRGB primaries, f32 | RAW: `rawler`, as-shot WB, **blown channels rebuilt before the matrix (§3.2a)**; with a D65 matrix the result keeps its negative values. **Non-RAW: §3.2** |
| 2 Scene-linear | linear; ≥ 0 from the first clamp through `nr` (with a `wb_preset`: from the preset on, the steps before it are signed); the lift step (when `lift > 0`), sat/vibrance (when evaluated) and the sigmoid's `max(x, 0)` clamp at 0 again | measure auto EV, auto WB, subject mask, **mask weights (§3.3c)** on the decoded pixels → **`retouch` spots, in list order (`retouch.rs`); every measurement, noise and haze included, reads the pixels before them** → clamp at 0 → highlight desaturation (only a RAW without a D65 matrix, §3.2a) → **`detail.nr`** → **`wb_preset` (§3.5)** → **`detail.dehaze`** → exposure gain (auto + preset + edit) with subject lift → white balance → **contrast of the masks (`local`, §3.3c; their other sliders add to the photo's at each of these steps)** → tone regions → saturation/vibrance → HSL → monochrome |
| 3 Tone map | linear → display | sigmoid tone curve → sRGB encode |
| 4 Display-encoded | ~0..1, not clamped between steps unless stated; result `Frame32` | **`curve`** → clarity → LUT → split tone → fade → vignette → **`detail.sharpen`** → grain |
| 5 Geometry and output | display-encoded f32 `Frame32` until quantised | **one Catmull-Rom resample through `output_to_source`** (lens distortion if `optics.distortion` and knots, or `optics.distortion_amount` ≠ 0 → EXIF orientation → rotate → **flip_h, flip_v** → straighten → crop) → resize (float, in linear light) → **quantise** → encode (JPEG q90) |

8. **White balance.** `wb_preset` acts in camera space at the start of the gain step (§3.5); the decode is always as shot,
   so changing the preset needs no new decode (S03). (`S02-A62`, `S02-A63`)
   Stage 2 multiplies v1 auto-WB × v1 `wb_gains(temp, tint)` × `wb_pick` as `[r, 1, b]`. (`S02-A22`–`S02-A25`, `S02-A37`–`S02-A39`)
9. **Resolved amounts of new ops are clamped where the op reads them:** `nr_luma`, `nr_color`, `nr_detail`, `dehaze`, `sharpen_amount`,
   `sharpen_masking` to 0..100 (the S01 sum `preset × strength + photo` can exceed 100). (`S02-A46`)
10. **Non-RAW input** (JPEG, PNG, TIFF 8/16 bit). "Ignored" = no pixel change, no error, path in `RenderInfo.ignored` (§3.10).

| Field / step | Non-RAW | Case |
|---|---|---|
| `basic.wb_preset` | ignored (no camera data; UI greys it) | `S02-A12` |
| `normalize.auto_wb` | applies (works on pixels) | `S02-A13` |
| `basic.wb_pick`, `basic.temp`, `basic.tint` | apply | `S02-A14` |
| auto exposure | off: auto EV = 0 | `S02-A15` |
| `normalize.exposure_target_ev` | ignored | `S02-A16` |
| `basic.exposure_ev` | applies | `S02-A17` |
| highlight rebuilding (§3.2a), highlight desaturation | skipped | `S02-A18` |
| `optics.distortion` | ignored (also for a RAW without camera knots) | `S02-A19` |
| `optics.distortion_amount` | applies | `S02-A83` |
| `normalize.subject_lift` | applies | `S02-A20` |
| every other field | applies unchanged | `S02-A21` |

**Speed without changing the picture (blueprint §3.6c; owner's three tiers).** A speed change to the CPU pipeline
is one of: *exact* — output bytes equal, proved by an old/new byte comparison at 1 thread and at the default thread
count (S11's A/B harness; the goldens' tolerance of 3 cannot prove it); *invisible* — at most 1/255 per channel on the
goldens and on both real sample sets, with a measured gain, on by default; *visible* — anything more, only behind a
"Faster processing" setting, off by default (none is planned). Planned here:
- *Exact:* lens undistort and the stage-5 resample compute rows in parallel (rows are independent; each output pixel
  is computed by one thread in a fixed order), and skip-at-neutral (§2.3).
- *Invisible:* the sRGB encode (§3.6) and the sigmoid tone curve per channel (§3.6, the `f(x)` part) are read from
  4096-entry f32 tables with linear interpolation over their input range (encode: 0..1, clamped as the formula does;
  sigmoid: `x'` over 0..16 on a log2-spaced axis), built once per render from the exact formulas. The exact `powf`
  forms stay in the code as the reference (`render::exact_math` switch, used by tests only): the v1 hashes of §3.12
  are checked on the exact path; a sweep test compares table and exact for every f32 bit pattern in each table's
  input range (bound: ≤ 1/4096 after encoding) and an A/B test bounds the full image at ≤ 1/255 per channel.
- They land together with the float geometry of §3.6a under the one `PIPELINE_VERSION` bump to 4 (§2.4) and the one
  re-bless. A faster JPEG encoder (blueprint §3.6c item 11), if S08 §7 adopts it before Phase 2 exit, lands in the
  same bump. Nothing here changes the GPU parity rule (§3.11).

## 3. Data and API contract

### 3.1 Notation

`Y(v) = 0.2126R + 0.7152G + 0.0722B` (`luma`, render.rs 295–297) on whatever space the step works in.
`clamp(x, a, b)`; `smoothstep(a, b, x)`: `u = clamp((x−a)/(b−a), 0, 1)`, `u²(3−2u)`. Gaussian of sigma σ:
`exp(−d²/(2σ²))`. Params are the resolved values (S01 §3.3, `look.rs` 525–588). `w, h` = developed image size.

**Working colour space, stated once** (v2 has one; wide gamut and HDR are tier L, blueprint §3.6a):

| Stage | Primaries and white | Transfer | Range |
|---|---|---|---|
| 1 Decode, 2 Scene-linear | sRGB / Rec. 709 primaries, D65 | linear (scene-referred) | unbounded above 0 |
| 3 Tone map | same | linear in, sRGB encoding out (piecewise curve of §3.6) | about 0..1 |
| 4 Display-encoded, 5 Geometry | same | sRGB-encoded | about 0..1, clamped only at quantise |
| Output files | same | sRGB; every file carries an sRGB ICC profile (S08) | 8 or 16 bit |

Every formula of this sheet names its stage, so adding a wider working space later changes this table and the
decode and encode ends, not the op definitions.

### 3.2 Decode (stage 1)

| Input | Rule |
|---|---|
| RAW | three colours and a D65 matrix: §3.2a. Any other: as v1, `rawler` steps Rescale, Demosaic, CropActiveArea, WhiteBalance, Calibrate, CropDefault. Both → 3-colour linear sRGB primaries; WB coefficients as-shot; orientation from EXIF (default 1). Anything other than a 3-colour result → `E_DECODE_UNSUPPORTED` |
| Panic guard | a function taking a closure (`FnOnce() -> Result<T, RenderError>`) runs it inside `std::panic::catch_unwind`; a panic (for example `imgop/develop.rs` 185, 194, 220 `todo!`/`panic!`, 254 `expect`, 257 `unimplemented!`, 261 `assert_eq!`) → `E_DECODE_UNSUPPORTED`. `decode` runs every rawler call through it. The one sanctioned use of `catch_unwind`: ENGINEERING §2.3, no panic may reach the caller on user data |
| JPEG, PNG, TIFF 8/16 bit | `image` crate; values / 255 or / 65535; alpha applied on the encoded values, `c · alpha` (alpha 0..1), before the sRGB decode `c ≤ 0.04045 → c/12.92`, else `((c+0.055)/1.055)^2.4`. Embedded ICC ignored. EXIF orientation applied as v1 does for RAW |
| EXIF orientation (both) | 3 → rotate 180, 6 → rotate 90, 8 → rotate 270, any other value → unchanged, including the mirrored 2, 4, 5, 7 (render.rs 102–107; Phase 2, STATE 49). A JPEG must end with its EOI marker `FF D9` once trailing zero bytes (camera padding) are skipped, else `E_DECODE_CORRUPT` |

rawler errors (`RawlerError`, `lib.rs` 120–127, two variants) and file errors map to codes as follows:

| Source | Code |
|---|---|
| `RawSource::new` (`rawsource.rs` 29, `std::io::Error`): kind `UnexpectedEof` / any other kind | `E_DECODE_CORRUPT` / `E_RENDER_IO` |
| `image` crate (non-RAW): `ImageError::Unsupported` / `Decoding`, `Limits` / `IoError` of kind `UnexpectedEof` / any other `IoError` | `E_DECODE_UNSUPPORTED` / `E_DECODE_CORRUPT` / `E_DECODE_CORRUPT` / `E_RENDER_IO` |
| `RawlerError::Unsupported { what, model, make, mode }` (no decoder for the make or file, `decoders/mod.rs` 1024, 1055, 1067) | `E_DECODE_UNSUPPORTED` |
| `RawlerError::DecoderFailed(String)`: a decoder failed on the data; rawler also folds read errors on the loaded buffer and panics it catches itself into it (`lib.rs` 141–193, `decoders/mod.rs` 1098, 1121) | `E_DECODE_CORRUPT` |
| panic reaching the guard | `E_DECODE_UNSUPPORTED` |
| writing `<out>.jpg.tmp` or the rename (render.rs 126–127) | `E_RENDER_IO` |
| JPEG encoder error (render.rs 119–124) | `E_RENDER_ENCODE` |

### 3.2a Blown highlights (stage 1, RAW with three colours and a 3×3 D65 matrix)

`rawler` runs Rescale, Demosaic, CropActiveArea and CropDefault only, which gives camera RGB `c` (1.0 = white level).
Per pixel, with the WB coefficients `k` (all 1.0 when the file has none, or one that is not finite and above 0):

1. `v_i = c_i · k_i`; how far channel `i` is clipped: `t_i = smoothstep(0.90, 0.98, c_i / w_i)`, `w_i = min(top_i, 1)`:
   1.0, or the level the sensor stops at in this file when that is under 0.98 (below).
2. For each channel `i` with the other two `a`, `b`: `est = max(√(v_a·v_b), t_b·v_a, t_a·v_b)`,
   `v'_i = v_i + t_i · max(est − v_i, 0)`, all read from step 1's values. For red and blue `est` stops at `v_G` as far
   as green is not clipped: `est ← m + t_G · (est − m)`, `m = min(est, v_G)`.
3. rawler's camera→sRGB matrix on `v'`. **No upper limit**: rawler's soft clip (`clip_euclidean_norm_avg`) does not
   run, so values run well above 1 (5.35 at most on the sample files). **No lower limit either**: a colour outside sRGB
   stays negative in `Linear.px`, because `wb_preset` (§3.5) goes back to camera RGB from there. As shot, stage 2 clamps
   at 0 before anything else, the averaging of a preview level included.
4. On that result, `G = max(G, t_G · min(R, B))`: a clipped green is never the lowest channel (no magenta).

A channel only ever rises. One clipped channel follows the other two, two clipped channels follow the third, and with
all three clipped every channel gets the brightest one, so **only a fully blown pixel fades to neutral**. That is the
fade of this path: it needs the camera values, so it is part of the decode and the highlight desaturation of §3.3
does not run, on the CPU or the GPU (`Linear::fades`). A pixel with no channel above 0.90 and no result above 1.0 has
the bytes of the v1 decode, once clamped at 0.

**Where the sensor stops** (`render::clip_levels` → `CamColor::top`). Some bodies saturate under rawler's white level; the
ramp would miss that and a blown white would stay magenta. So the level is read from the file, per channel, on the
sensor data of the picture area, scaled as Rescale does (a demosaic overshoots at hard edges), in bins of 1/4096:

| Item | Rule |
|---|---|
| `end` | the highest value, without the top 1 in 100,000 of the channel (hot pixels) |
| Pile | the fullest slice of ± 0.1 % between 0.97 · `end` and `end`. It is where the sensor stops when it holds more than 1 in 100,000 values and, against all values in the 5 % below it, at least 0.25 times as many (from 0.85 of the white level on) or at least as many (0.5 to 0.85). Below 0.5: never |
| Channels together | a pile under 0.95 of the highest `end` of the three is the scene's, not the sensor's. A channel without a pile takes the highest one found |
| Result | highest pile under 0.98: the levels as found. Else each at least 1.0. No pile: 1.0 |

A photo that is not clipped has no pile, so nothing changes. Between 0.25 and about 0.7 the file does not say for sure
(an even, almost noise-free surface that fills the top of the range looks the same); there the rebuild runs as a guard: what is
blown fades to neutral, and since a channel only rises to what the others say, a neutral surface moves by its
own noise at most and a green or blue one not at all. (`S02-A68`)

Other RAWs (four colours, or no D65 matrix) keep rawler's calibration and the desaturation of §3.3, keyed on the
brightest channel. (`S02-A58`, `S02-A59`, `S02-A60`)

### 3.3 Scene-linear steps (stage 2, v1 unless bold)

| Step | Formula | render.rs | Skip |
|---|---|---|---|
| clamp | `v = max(v, 0)` per channel | 159 | never; with a `wb_preset` it is the end of that step |
| highlight desat. | `m = max(R,G,B)`, `t = clamp((m−0.75)/0.25, 0, 1)`; `t = t²(3−2t)`; `l = max(Y, 0.9m)`; `v += (l−v)·t` | 301–310 | `t = 0`; skipped on non-RAW and where §3.2a ran |
| **`detail.nr`** | §3.4 | new | §3.4 |
| **`wb_preset`** | §3.5 | `CamWb` | as shot, or ignored |
| **`detail.dehaze`** | §3.4a | new | §3.4a |
| auto EV (measured on the decoded pixels at the white balance of `wb_preset`, before desat. and nr; render.rs 75–84) | over every 16th pixel: `Y(clamp(v,0,1))`, keep `< 0.99`; fewer than 100 → 0; `med`, `p995` (sorted, index `n/2`, `n·995/1000`, each ≥ 1e-4); `ev = min(clamp(log2(0.18/med), −2, 2), log2(4/p995))`; held back for faces (§3.3d); `auto_ev = ev + exposure_target_ev` (f64 sum in `resolve`) | 576–591, 76 | non-RAW: `auto_ev = 0` |
| gain + lift | `lift = subject_ev · sample(mask, x/w, y/h)` (mask: `subject::find` through `render::lift_mask`, §3.3b; 0 without mask); `g = 2^(auto_ev + exposure_ev) · 2^lift`; `v_i = v_i · g · wb_i` (`wb` from §3.5); if `lift > 0`: `v = max(Y + (v−Y)(1 + 0.15·lift), 0)` | 151, 160–174 | lift part when `lift = 0` |
| tone regions | the four totals go through `tone_limits` (§3.3a); `z = log2(max(Y,1e-6)/0.18)`; `b(c,s) = exp(−((z−c)/s)²)`; `ev = 0.015(shadows·b(−2,1.5) + highlights·b(1.5,1.2)) + 0.01(blacks·b(−4.5,1.5) + whites·b(2.8,1.0))`; `v ·= 2^ev` | 362–376 | all four 0 |
| sat / vibrance | `cur = (max−min)/max` if `max > 1e-6` else 0; `f = (1+sat/100)(1 + vib/100·(1−cur))`; `v = max(Y + (v−Y)f, 0)` | 378–391 | both 0 |
| HSL | grey (`max ≤ 1e-6` or `max−min ≤ 1e-6·max`) unchanged; HSV; centres 0, 30, 60, 120, 180, 240, 270, 300°, weights linear between the two neighbouring centres; `hue += h/100·30°` (mod 360); `s = clamp(s(1+s_adj/100), 0, 1)`; `val ·= 2^(l/100 · s_before)` | 393–444 | all 24 values 0 |
| monochrome | `m = 0.35R + 0.5G + 0.15B`; `v += (m−v)·mono` | 180–183 | `mono = 0` |

### 3.3a Tone sliders never invert tones (`render::tone_limits`)

Log2 brightness in to log2 brightness out has the slope `1 + d(ev)/dz`. v1's bumps alone go below 0: Highlights −100
has −0.07, Shadows +100 with Highlights −100 −0.25. The totals `[sh, hi, bl, wh]` of a pixel are therefore scaled first:

| Item | Rule |
|---|---|
| Slopes | `a_i(z)` = minus the slope of one unit of slider `i` at `z`: `ev_i · 2(z − c_i)/s_i² · b(c_i, s_i)`, at the 12 nodes `z` = −5.56, −3.44, −3.06, −0.94, 0.4, 0.55, 0.7, 2.09, 2.2, 2.35, 3.3, 3.45 (each slider's steepest points, and between them where two add up) |
| What falls | `lo(z) = max(sh·a_sh, 0) + max(bl·a_bl, 0)`, `up(z) = max(hi·a_hi, 0) + max(wh·a_wh, 0)`: a slider that rises there never counts against one that falls |
| Shadows, blacks | both × `f_lo = ease(max_z lo/0.88)` |
| Highlights, whites | both × `f_up = ease(max_z up/(0.95 − f_lo·lo))`: shadows have priority, so a highlight mask never changes them |
| `ease(r)` | 1 for `r ≤ 0.91`, else `(0.91 + 0.09(1 − e^(−(r−0.91)/0.09)))/r`: exactly 1, then a smooth approach to `r · ease = 1` |

At the nodes the slope is ≥ 0.05 for **any** finite totals by construction; between them `S02-A61` measures 0.041 at
the lowest over 133,203 sets of totals (±250 all four together, and up to ±100,000). The formula is closed and takes
the totals of one pixel, so a mask adds its amounts to the photo's per pixel (CPU and WGSL alike). Totals within ±30
each, every slider alone up to ±80 and every bundled preset are untouched bit for bit. The largest shifts are in
`docs/spikes.md` § "tone limit". (`S02-A61`, `S02-A63`)

### 3.3b Subject mask

`subject::find` gives the model the decode as shot, at the measured auto EV as shot: no `exposure_target_ev`,
no `exposure_ev`, no `wb_preset`; EV 0 for a non-RAW. Its edge refinement reads the same pixels. So the mask depends on
the photo alone and no preset or slider moves it. With a `wb_preset` the auto EV as shot is measured beside the one §3.3 uses.
It is the measured value **before** §3.3d holds it back for faces, as for the masks (§3.3c): what the models find and which
pixels a mask reaches did not change with that rule.
`subject::Mask.raw_max` is the model's highest value before the mask is stretched to 0..1; near 0 means no person.
(`S02-A66`, `S03-A56`)

`subject::find` runs the model once per photo for both of its uses. Subject light takes the mask whatever `raw_max` is, with
its fade in places far brighter than the person. A people mask (§3.3c) takes it without that fade, and only when `raw_max`
is at least `FOUND_MIN` = 0.5; below that the answer is "no person found". 0.5 is the model's middle value; on 37 photos it
kept every photo with people and turned away 11 of 17 without (`docs/spikes.md` § "Masks"). (`S02-A71`)

### 3.3c Masks (`local`, S01 §3.2.1; `local.rs`)

Each mask that acts becomes one grid of weights 0..1 over the decoded frame. Export, thumbnails, `render` and the
preview (S03 §2.27) sample it. A mask that is `off`, has `amount` 0 or no slider moved is not evaluated and needs no model.

| Item | Rule |
|---|---|
| Grid | the frame's shape, `n = min(1536, long side)` cells on the long side, the other `round(short·n/long)`, at least 1; sampled at pixel centres, `x = (px + 0.5)/w·gw − 0.5`, bilinear, edges clamped |
| Falloff | `f(t) = 1 − t²(3 − 2t)`, `t` clamped to 0..1; `edge(r, soft)` = 0 from `r = 1`, else `f((r − (1 − soft))/soft)`. `soft` is at least one cell of the radius, so no hard edge has steps |
| `linear` | in decoded pixels: `f` of the position between the two ends, along the line that joins them |
| `radial` | `edge` of the distance in the turned ellipse, `soft` = `feather` |
| `brush` | per stroke `edge(distance to its line / r, soft)`; strokes in order: paint `max(w, s)`, erase `w(1 − s)` |
| `lasso` | per loop its share of each cell (8 lines per row, exact along a line; inside = winding number not 0); loops in order: add `max(w, s)`, cut `w(1 − s)` |
| `subject` | §3.3b. `sky`: no build has a model for it |
| Parts, `invert`, `range` | as S01 §3.2.1; `amount` is not in the grid, it scales the sliders |
| What a range reads | per cell the mean of `max(c, 0)` of its pixels as shot × 2^(measured auto EV as shot; 0 for a non-RAW), before retouch. `luma`: `srgb_encode(clamp(Y, 0, 1))`. `colour`: HSV hue as in the HSL step; × `1 − f((sat − 0.05)/0.10)`, because grey has no hue |
| So a mask never moves | with exposure, target, white balance, `wb_preset`, preset or retouch |
| Per pixel | `t = Σ weight × amount × slider` over the masks, in an order of their own (sorted by content), so the list's order changes no bit. No weight above 0: the pixel takes the path without masks, bit for bit |
| Sliders | gain × `2^clamp(t_ev, −4, 4)`; every other total is `clamp(own + t, min(−100, own), max(100, own))`, `own` = the resolved value of preset and photo, and goes once through the existing step: `wb_gains`, `tone_limits` + `tone_regions`, sat/vibrance |
| Contrast | the sigmoid is one curve for the photo, so before the tone regions `v ·= (max(Y, 1e-6)/0.18)^(q − 1)`, `q = clamp(k(total)/k(own), 1/3, 3)`, `k(c) = max(1 + c/200, 0.05)`: on grey the same as the photo's slider at `total` |
| Skipped whole | `no_model`: the document names another model, there is none, or it failed; `no_person`: §3.3b. Listed in `RenderInfo.skipped_masks` as `{ mask, why }`, `mask` its place in the list from 0. `no_model` never becomes an export or a kept thumbnail (S08 item 23, S04 item 25); `no_person` does |

Tones stay in order for any masks whose weight does not itself depend on brightness: contrast is a power above 0 and the
tone totals are limited per pixel. A `luma` range can invert them, as any choice by brightness can. Lifted shadows show their noise, because
`nr` runs before. (`S02-A69`–`S02-A77`)

### 3.3d Automatic exposure stops before a face washes out (`render::spare_faces`)

Only for a RAW whose measured auto EV (§3.3) is above 0. It takes brightening away and does nothing else.

| Step | Rule |
|---|---|
| Find | YuNet (bundled, `mem::EXPOSURE_FACES`: not the pool cull uses, so an opened photo does not queue behind a cull) on the decode as shot at its measured auto EV, averaged down to about 640 px in linear light and turned upright by the EXIF orientation; the boxes are turned back (`faces::in_decode`). The four mirrored orientations are turned and stay mirrored |
| Main faces | score at least 0.8; side (√ of the box area) at least 0.03 of the photo's long side and at least 0.7 of the largest such face's side |
| Skin | per face the median of `Y` over a 48 × 48 grid on the inner 60% of the box, on the decoded pixels at the white balance of `wb_preset`, before retouch |
| Limit | per main face `cap = min(ev, max(0, log2(0.30 / skin)))` and `held = ev·(1 − w) + cap·w` with `w = clamp((side − 0.03) / 0.03, 0, 1)`, so a face under side 0.06 takes only a part away; `ev` = the lowest `held`. So never darker than as shot, never brighter than measured |

`exposure_target_ev`, `exposure_ev`, subject light and masks add on top. No main face, skin that stays under the limit, a detector that
fails, or a build without `clip`: the same bits as without the rule. There is no setting for it. 0.30 is about what the camera's own JPEGs give the
faces that washed out (`docs/spikes.md` § "Faces and automatic exposure"). (`S02-A85`, `S03-A71`, `S03-A72`)

### 3.4 `detail.nr` (scene-linear, after highlight desat., before exposure; input ≥ 0, unbounded above)

With a `wb_preset` the input is signed: `√` and the final square keep the sign (`q = sign(c)·√|c|`, `c = q·|q| + v_c`).


Wavelet shrinkage, `PIPELINE_VERSION` 5 (2026-12-13; it replaced a bilateral filter; findings in `docs/spikes.md`
§ "noise reduction", plan in `docs/v2/denoise-plan.md`). À-trous B3-spline transform (Starck & Murtagh; rawflow's own
code), all sums f32.

| Item | Rule |
|---|---|
| Planes | per pixel `q = √max(c, 0)` per channel; `Y = (q_r+q_g+q_b)/3`, `C1 = (q_r−q_b)/2`, `C2 = (2q_g−q_r−q_b)/4` |
| Noise σ | `render::nr_sigma` on the **full decode** (like auto EV, measured once per photo; the preview caches it per decode, export measures it in `develop`): at every 4th pixel of every 4th row, `|P − B3₂ᴰ(P)|` with the 5×5 B3 kernel, coordinates clamped; σ_P = median / 0.6745 / 0.890, per plane. `Params.nr_sigma`; `None` = measure on the pixels `develop` is given |
| Strengths | `luma = clamp(nr_luma,0,100)/100·3`, `color = clamp(nr_color,0,100)/100·4`, `detail = clamp(nr_detail,0,100)/100` (default 50); both amounts 0 → skipped. Luma weight per full-resolution level `f`: `[1 − detail, 1.0, 0.8, 0.6, 0.4]`; chroma: `color` at every level |
| Levels at `scale` | `skip = min(round(log2(1/scale)), 5)` (0 at `scale ≥ 1`); levels `j = 0..5−skip` run with hole `2^j` rendered pixels and the strengths of full level `f = j + skip`; none left → skipped |
| Thresholds | `t_P,j = k_P,f · σ_P · s · BAND_j`, `s = min(scale, 1)`, `BAND = [0.890, 0.201, 0.086, 0.042, 0.021]` |
| One level | `S = Σ_j B3_j · (Σ_i B3_i · C(x + (i−2)·h, y + (j−2)·h))` (rows then columns, coordinates clamped to the rectangle), `B3 = [1,4,6,4,1]/16`; `A += soft(C − S, t)` with `soft(d,t) = sign(d)·max(|d|−t, 0)`; `C = S` |
| Inverse | `[Y, C1, C2] = C + A`; `q = [Y + C1 − 2C2/3, Y + 4C2/3, Y − C1 − 2C2/3]`; `c = max(q, 0)² + v_c` |
| Add-back `v` | per plane `v_P = Σ_j (σ_P·s·BAND_j)² · g(k_P,f)`, `g(τ) = E[min(|X|,τ)²]` for standard normal X = `2Φ(τ)−1 − 2τφ(τ) + 2τ²(1−Φ(τ))` (Φ by Abramowitz & Stegun 7.1.26); `v_r = v_b = v_Y + v_C1 + 4/9·v_C2`, `v_g = v_Y + 16/9·v_C2`. It replaces the energy the shrink removed, so means hold (`E[q²] = E[q̂]² + Var`) |
| Reach | `2·(2^levels − 1)` rendered pixels (62 at `scale = 1`), `render::nr_reach` |

### 3.4a `detail.dehaze` (scene-linear, after `nr` and `wb_preset`, before exposure; input ≥ 0)

The map is measured and the haze removed at the balance of `wb_preset`: `A` is neutral, and neutral at another balance
would be a colour cast in the picture. (`S02-A62`)

New (2026-12-14; candidates measured in `docs/spikes.md` § "dehaze candidates", fast guided chosen by the owner).
Haze model `I = J·t + A·(1 − t)` (Koschmieder); the transmission comes from the dark channel (after He et al. 2009),
refined by a guided filter whose coefficients are kept at map resolution (He & Sun 2015). rawflow's own code and
constants. No neighbours at full resolution: no preview margin, no extra GPU pass.

| Item | Rule |
|---|---|
| Map | `render::haze_map` on the **full decode**, once per photo and `wb_preset` (the preview keeps the last one of a decode; export makes it in `develop`): box average by `k = max(⌈max(w,h)/768⌉, 1)` of `max(c, 0)`, `c` at the balance of `wb_preset`, to `⌊w/k⌋ × ⌊h/k⌋` (none under 4×4 → skipped); `r = max(⌊min(mw,mh)/40⌋, 2)`. `Params.haze`; `None` = make it from the pixels `develop` is given |
| Airlight `A` | per-pixel `min(R,G,B)`, min-filtered (radius `⌊r/2⌋`, rows then columns, clamped); `A` = mean colour (f64 sums) of the map pixels at or above the value at sorted index `n − 1 − ⌊n/1000⌋`; any channel ≤ 1e-6 → skipped. **Then made neutral: `A = [Y(A); 3]`** (2026-12-15). A coloured `A` is subtracted per channel and the result is multiplied by up to 1/0.3, so a blue sky less blue than `A` lost blue faster than green and turned mint; a grey `A` takes the same amount off R, G and B and keeps their order |
| Dark channel | `d = max(min_c(I_c/A_c), 0)`; min filter radius `max(⌊r/4⌋, 1)`, then mean filter radius `r` |
| Guided filter | guide `g = Y/Y(A)`; with mean filter `μ` of radius `r`: `a = (μ(g·d) − μ(g)μ(d)) / (μ(g²) − μ(g)² + 1e-3)`, `b = μ(d) − a·μ(g)`; stored `(ā, b̄) = (μ(a), μ(b))` |
| Per pixel | at the pixel centre `u = (x+0.5)/W`, `v = (y+0.5)/H` of the full (level) image: `(ā, b̄)` bilinear at map position `(u·mw − 0.5, v·mh − 0.5)`, clamped; `D = clamp(ā·Y(c)/Y(A) + b̄, 0, 1)`; `t = max(1 − 0.95·s·D, 0.3)`, `s = clamp(dehaze,0,100)/100`; `c = max((c − A(1 − t))/t, 0)` |
| Skip | `s = 0` (the map is not made) |

### 3.5 White balance

**Stage 2 multiply** (gain step of §3.3): `wb_i = auto_i · wb_gains(temp, tint)_i · pick_i`, left to right (v1:
`wb_gains · auto`, render.rs 152–153; two f32 factors commute exactly and a factor of 1 is exact, so v1 bytes hold).

| Factor | Rule | Source |
|---|---|---|
| `wb_gains` | `g = [2^(temp/100·0.35), 2^(−tint/100·0.25), 2^(−temp/100·0.35)]`, divided by `Y(g)` | render.rs 352–360 |
| `auto` (`wb_assist`, on the decoded pixels; sums in f64) | `off` or < 64 pixels → 1. Pairs of adjacent pixels (`windows(2)`, every 7th); skip a pair with any channel outside 0.002..0.95; `e_c = sqrt(Σ(a_c − b_c)²)`; any `e_c = 0` → 1; `g_c = mean(e)/e_c`, divided by `Y(g)`; `dev = max|g_c − 1|`; `assist`: `sqrt(g)` if `dev ≤ 0.15` else 1; `full`: `clamp(g, 0.8, 1.25)` | render.rs 316–349 |
| `pick` | `[wb_pick[0], 1, wb_pick[1]]` | S01 §3.2 |

**`wb_preset` (RAW only, start of the gain step, camera space).** The decode is always as shot. `render::CamWb` takes a
decoded pixel back to camera RGB and runs steps 1–4 of §3.2a again with the preset's coefficients, then `max(·, 0)`.
Where nothing clipped that is `M · diag(k_new/k_as-shot) · M⁻¹`, and equals a decode with those coefficients.

| Item | Rule |
|---|---|
| Matrices | `M` = rawler's camera→sRGB matrix (`Linear.cam`), `B = diag(1/k_as-shot) · normalize(XYZ→cam · sRGB→XYZ)`, so `c = B·v` is camera RGB (1.0 = white level). With a `w_i` under 1 (§3.2a), `CamWb` holds `B/w`, `k_new · w` and `top/w`, so the formulas below stay the same |
| Clipped channels | `s = B·v` of the pixel after `nr`: `t_i = smoothstep(0.90, 0.98, s_i)`, and `c_i ← c_i · top_i/max(s_i, top_i)` takes back what stage 1 raised for the as-shot balance. `top_i` (`CamColor::top`) = the level channel `i` stops at in this file (§3.2a), not its highest value: Sony files smear 1.7 % past it |
| Not exact | clipped pixels only, because the decode does not keep which channels clipped: numbers in `docs/spikes.md` § "wb_preset without a decode". A blown pixel is neutral, never the preset's tint |
| Measured where | auto EV, `wb_assist`, `pick_white` and the haze map act after the preset and read the pixels at its balance (as they did when the preset was part of the decode). Noise σ and the subject mask act before it or beside it and read the as-shot pixels, so a preset change measures neither again |
| CCT | daylight 5500 K, cloudy 6500 K, shade 7500 K, tungsten 2850 K, fluorescent 3800 K, flash 6000 K |
| `render::cct_to_xy(kelvin: f32) -> (f32, f32)` | Planckian locus, Kim et al. cubic approximation, one formula for all six. `x`: 1667 ≤ T ≤ 4000: `−0.2661239e9/T³ − 0.2343580e6/T² + 0.8776956e3/T + 0.179910`; 4000 < T ≤ 25000: `−3.0258469e9/T³ + 2.1070379e6/T² + 0.2226347e3/T + 0.240390`. `y`: 1667 ≤ T ≤ 2222: `−1.1063814x³ − 1.34811020x² + 2.18555832x − 0.20219683`; 2222 < T ≤ 4000: `−0.9549476x³ − 1.37418593x² + 2.09137015x − 0.16748867`; 4000 < T ≤ 25000: `3.0817580x³ − 5.87338670x² + 3.75112997x − 0.37001483` (§7 Q1) |
| `render::wb_preset_coeffs(matrix: Option<&[[f32; 3]; 3]>, kelvin: f32) -> Option<[f32; 4]>` | `None` (= ignored) when `matrix` is `None`. Else `(x, y) = cct_to_xy(kelvin)`; `c_T = rawler::imgop::xyz::xy_whitepoint_to_wb_coeff(x, y, matrix)` (`pub`, `xyz.rs` 201–213: `1 / (matrix · xy_to_XYZ(x, y))` per channel, 0 where that product is ≤ 0), divided by its G; `None` if any channel is ≤ 0 or not finite; else `Some([c_T.r, c_T.g, c_T.b, c_T.g])` |
| Matrix | `matrix` = the camera's D65 XYZ→camera matrix (Phase 2, STATE 50: no Bradford adaptation); `Linear.cam` is `Some` exactly when the camera lists a D65 matrix with 3 rows (9 entries); a camera without one keeps as-shot and lists `basic.wb_preset` in `ignored`. A camera with one colour matrix uses it for every CCT (accepted approximation) |
| Ignored | `wb_preset` is ignored (as shot) and listed in `ignored` when the file is non-RAW, `Linear.cam` is `None`, `wb_preset_coeffs` returns `None`, or an as-shot coefficient is not finite and above 0 |

**Grey-point picker** `pick_white(linear, &Params, u, v)`: `(u, v)` in 0..1 of the decoded buffer's frame; pixel
`(⌊u·w⌋, ⌊v·h⌋)` clamped; mean of the 5×5 decoded pixels around it (coordinates clamped), each at the balance of `wb_preset`, × `auto · wb_gains` (no
pick, exposure, lift, desat. or `nr`); result `[G/R, G/B]`, each clamped to 0.25..4; any channel mean `< 1e-4` or
`> 0.98` → `E_PICK_UNUSABLE`. The caller stores it in `basic.wb_pick` (S01).

**`geometry::view_to_source(u, v, &Geometry, orientation, w, h) -> (f32, f32)`** maps a click `(u, v)` in 0..1 on the
displayed image back to the decoded buffer (`w × h`), undoing stage 5 in reverse: crop `[cx, cy, cw, ch]` →
`(cx + u·cw, cy + v·ch)`; straighten (only if `|a| > 0.01`; size `W × H` after rotate, `k`, `ow = W·k`, `oh = H·k` as
render.rs 531–535): `dx = (u − 0.5)·ow`, `dy = (v − 0.5)·oh`, `u = (cos·dx − sin·dy)/W + 0.5`, `v = (sin·dx + cos·dy)/H + 0.5`;
`flip_v`: `v → 1 − v`; `flip_h`: `u → 1 − u`; rotate, then EXIF orientation, each inverted: 90 → `(v, 1 − u)`, 180 →
`(1 − u, 1 − v)`, 270 → `(1 − v, u)` (orientation 6 = 90, 3 = 180, 8 = 270). `Engine::pick_white` then
applies the lens mapping (§3.9), as a manual distortion moves places by far more than the 5×5 mean. (`S02-A40`, `S02-A41`, `S03-A59`)

### 3.6 Tone map and display steps (v1)

| Step | Formula (input: display-encoded unless stated) | render.rs | Skip |
|---|---|---|---|
| sigmoid (linear in) | `c = 1.5(1 + contrast/200)`; `t = clamp(0.18·2^(skew/100), 0.05, 0.5)`; `k = 0.18^c (1−t)/t`; `f(x) = x'^c/(x'^c + k)`, `x' = max(x,0)`; `n = max(R,G,B)`; `n ≤ 1e-9` → 0; else `v_i = 0.6·v_i·f(n)/n + 0.4·f(v_i)` | 593–622 | never |
| sRGB encode | `c ≤ 0.0031308 → 12.92c`, else `1.055c^(1/2.4) − 0.055` | 624–630 | never |
| **`curve`** | §3.7 | new | §3.7 |
| clarity | `r = max(⌊min(w,h)/150⌋, 2)`; `L = Y`; `B` = box blur of L, radius r, horizontal then vertical pass, each a running sum along the row, coordinates clamped; `lc = clamp(L,0,1)`; `v += (L−B)·(clarity/100·0.6)·4·lc(1−lc)` | 187–189, 459–497 | `clarity = 0` |
| LUT | `s = clamp(lut_strength, 0, 1.5)`; `t = Lut::apply(clamp(v,0,1))` (lut.rs, tetrahedral, as v1; Phase 1 verified it reproduces v1's bytes); `v += (t−v)s` | 191, 204–207 | no LUT or `s ≤ 0` |
| split tone ("Colour grading") | `tint(hue,sat) = (hsv(hue mod 360,1,1) − Y(·))·sat/100·0.25`; `bal = balance/100`; `l = clamp(Y,0,1)`; `ws = (1−l)²·clamp(1−bal,0,2)`; `wh = l²·clamp(1+bal,0,2)`; `v += tint_sh·ws + tint_hi·wh`; midtones (2026-12-26): `wm = 2l(1−l)`, `v += tint_mid·wm`, so at balance 0 the weights sum to 1; balance does not move `wm` | 192, 208–213, 446–457 | the three `_sat` 0; midtones alone: `midtone_sat` 0 |
| fade | `f = clamp(fade/100·0.15, 0, 0.15)`; `v = f + v(1−f)` | 193, 214–216 | `f = 0` |
| vignette | `c = (w/2, h/2)`; `r2 = |p−c|²/(cx²+cy²)`; `v ·= max(1 + vignette/100·0.6·r2·sqrt(r2), 0)` | 194, 217–221 | `vignette = 0` |
| **`detail.sharpen`** | §3.8 | new | §3.8 |
| grain | `size = grain_size` if `> 0` else 1; at `scale < 1`, `size = max(size·scale, 1)` (at `scale = 1` the v1 size is used, so v1 bytes hold); cell indices `cx[x] = (x as f32 / size) as u32` for every x and `cy[y]` likewise (v1's expression), computed once on the CPU; `n = noise(seed, cx[x], cy[y])` ∈ −1..1 (splitmix64-style, 499–506); `l = clamp(Y,0,1)`; `v += n·amount/100·0.08·4l(1−l)` | 195–199, 222–231 | `amount ≤ 0` |

### 3.7 `curve` (new; display-encoded, after sRGB encode, before clarity; input clamped to 0..1)

| Item | Rule |
|---|---|
| Spline | per channel curve: monotone cubic Hermite through its points, computed in f64; Fritsch–Carlson tangents (secants `δk`; inner `mk = (δk−1 + δk)/2`, ends one-sided `δ`; `mk = 0` where neighbouring `δ` differ in sign or one is 0; per segment, if `α² + β² > 9` with `α = mk/δk`, `β = mk+1/δk`, both scaled by `3/sqrt(α²+β²)`). S01 requires neighbouring points ≥ 1/1024 apart in x |
| Table | sampled once into 1024 entries at `x = i/1023`, each rounded to f32 when stored; lookup `t = clamp(v,0,1)·1023`, linear between entries `⌊t⌋` and `min(⌊t⌋+1, 1023)` (spike K1's form) |
| Luma first | `Y' = table_luma(Y)`; `v = clamp(v + (Y' − Y), 0, 1)` on all three channels (additive shift, no threshold) |
| Then r, g, b | `R = table_r(R)`, `G = table_g(G)`, `B = table_b(B)` |
| Preset, photo | `curves_preset` (already blended by strength, S01 §3.3) runs first (luma, then r, g, b), then `curves_photo` (luma, then r, g, b) |
| Skip | a channel whose points are `[[0,0],[1,1]]` (after the blend), or whose points all have `x == y`; a channel whose x values do not strictly rise, or with a non-finite point, is the identity |

### 3.8 `detail.sharpen` (new; display-encoded, after vignette, before grain; input not clamped, may leave 0..1)

| Item | Rule |
|---|---|
| Blur | `σ = radius·scale` (radius: photo's, else preset's, else 1.0; S01 §3.3); taps `−k..k`, `k = min(ceil(3σ), 9)`; weights `Gauss(i, σ)` normalised to sum 1; separable on `Y`, horizontal then vertical, coordinates clamped |
| Apply | `amount = clamp(sharpen_amount, 0, 100)`, `masking = clamp(sharpen_masking, 0, 100)` (masking: photo's, else preset's, else 0); `D = Y − blur(Y)`; `m = 1` if `masking = 0`, else `m = smoothstep(t, 2t, |D|)`, `t = 0.08·masking/100`; `v += 1.5·(amount/100)·m·D` on R, G, B; clamp 0..1. Skip: `amount = 0` or `σ < 0.3` |

### 3.9 Geometry and output (stage 5, on the float frame)

Replaces v1's order (quantise, then several 8-bit resamples, render.rs 97–115, 508–549). Preview (S03) and export use
the same function and the same pass, so their geometry is the same maths.

| Step | Rule | Source |
|---|---|---|
| resample | ONE resample of the `Frame32`: each output pixel `(i, j)` takes the Catmull-Rom sample (4 × 4 pixels, indices clamped to the frame, weights `−t/2 + t² − t³/2`, `1 − 5t²/2 + 3t³/2`, `t/2 + 2t² − 3t³/2`, `−t²/2 + t³/2`; then each channel is kept within the smallest and largest of the 2 × 2 pixels around the position, so an edge gets no halo; no rounding; until 2026-12-26 it was bilinear) at `geometry::output_to_source(i, j, …)` (§3.13), which composes lens distortion (`lens.rs`, by the knots of `lens::in_use`, next row), EXIF orientation (§3.2), rotate, **flip_h, flip_v**, straighten, crop. Positions are pixel indices (pixel `(i, j)` is sample `(i, j)`); rotate and flips use the index maps of `image::imageops::rotate90/180/270` and mirroring (`x → W−1−x`, `y → H−1−y`); straighten as v1 (render.rs 532–543: `k = 1/(|cos| + |sin|·max(W,H)/min(W,H))`, `ow = ⌊W·k⌋`, `oh = ⌊H·k⌋`, source `(cos·dx − sin·dy + W/2, sin·dx + cos·dy + H/2)` with `dx = i − ow/2`, `dy = j − oh/2`), applied only if `|straighten| > 0.01` | new |
| lens knots | `lens::in_use(camera, p, (w, h))`: the camera's knots `K` (1 without them or with `optics.distortion` off); with `optics.distortion_amount = a ≠ 0` these 129 instead: `k = 0.25·a/100`, `m(t) = 1/(1 + k·t²)` for `a > 0`, `1 + \|k\|·t²` for `a < 0`, `f(t) = m(t)·K(t·m(t))`, knot at radius `r` = `s·f(s·r)`, with `s` the largest scale (0.25..2) at which no point of the frame's edge maps off the photo. So the picture always fills the frame, and `a = 0` gives the camera's knots, bit for bit. The crop comes after and stays a fixed part of that frame, as with `optics.distortion`, straighten and perspective: a changed amount moves the picture under the crop, more so far from the centre, and never rewrites the stored crop. `w × h` is the full decode at every preview level. rawflow's own formula | new |
| crop rounding | as v1 (render.rs 519–526), on the straightened size `iw × ih`, in f64: `cx = ⌊x·iw⌋`, `cy = ⌊y·ih⌋` (truncation), `cw = min(max(⌊w·iw⌋, 1), iw − cx)`, `ch = min(max(⌊h·ih⌋, 1), ih − cy)`; output pixel `(i, j)` is straightened pixel `(cx + i, cy + j)` | render.rs 519–526 |
| uncropped (preview only) | `Geometry.uncropped = true` (never set by export or `frame`; the crop is ignored): the output is the whole turned picture on its bounding canvas. Without straighten the canvas is the rotated, flipped picture (`after_r`). With straighten, `bw = ⌈W·\|cos\| + H·\|sin\|⌉`, `bh = ⌈W·\|sin\| + H·\|cos\|⌉` (`W × H` = the size after orientation and rotate, `cos` and `sin` the `f32` values of the straighten above), and with `iw × ih` the kept size above, the canvas is `BW = iw + 2·⌈(bw − iw)/2⌉` by `BH = ih + 2·⌈(bh − ih)/2⌉`, so `BW − iw` and `BH − ih` are even. The straightened picture is centred on the canvas: canvas pixel `(i + (BW − iw)/2, j + (BH − ih)/2)` maps to the same source position, bit for bit, as kept pixel `(i, j)` (whole-pixel offset, no half pixel) | new |
| identity | no knots or `distortion` false, `distortion_amount` 0, orientation 1, rotate 0, no flip, straighten 0 (≤ 0.01), full crop: the resample is skipped and the bytes equal v1's | — |
| whole-pixel moves | orientation, rotate 90/180/270, flips and a crop (every crop is whole-pixel by the rounding above): every sample falls on a pixel index, so the bytes equal v1's (the weights are exactly 0, 1, 0, 0) | — |
| lens, straighten, perspective | bytes differ from v1 (one resample before quantising, not two or three after, and Catmull-Rom): §2.4 | — |
| resize | longest side > `max_size` → clamp to 0..1, sRGB decode, `Triangle` filter to fit, sRGB encode, on the float frame, by the formulas (never the tables): the small picture has the mean light of the large one. Differs from v1's 8-bit resize (§2.4). An export that shrank is then sharpened (S08 §2.3); `render` and thumbnails are not | render.rs 109–115 |
| quantise | `render::quantize8(&Frame32) -> image::RgbImage`: `q = ⌊clamp(v,0,1)·255 + 0.5⌋` (v1's rule, render.rs 632–634); `render::quantize16(&Frame32) -> Vec<u16>` (RGB, row-major): `q = ⌊clamp(v,0,1)·65535 + 0.5⌋`. Both read the same float frame; `quantize8` is not derived from `quantize16` (two roundings of one float). Input assumed NaN-free | new |
| encode | JPEG quality 90, EXIF best effort, written to `<out>.jpg.tmp` then renamed. JPEG output is byte-identical to `quantize8` of the reference float frame followed by the JPEG encoder at that quality. Other encoders and file formats (16-bit TIFF/PNG) are S08's | render.rs 116–127 |

### 3.10 API (names fixed)

| Item | Contract |
|---|---|
| `render::render(arw: &Path, look: &Look, edit: &EditDoc, out: &Path, max_size: Option<u32>, seed: u64) -> Result<RenderInfo, RenderError>` | v1's parameters (render.rs 43–50); `arw` is now any supported file. The new steps need no extra parameter: their fields come from `edit`, and `scale = 1`. The wrapper: `frame` → resize → `quantize8` → JPEG. Encoder errors (including a side over 65 535 px) are `E_RENDER_ENCODE`; `.tmp` write, sync and rename errors are `E_RENDER_IO`. `RenderInfo.width/height` are the encoded size (after stage 5 and resize) |
| `render::frame(arw: &Path, look: &Look, edit: &EditDoc, seed: u64) -> Result<(Frame32, RenderInfo), RenderError>` | `render`'s inputs minus `out` and `max_size`; stages 1–5 up to crop (no resize, not quantised) |
| `Frame32 { px: Vec<[f32; 3]>, w: usize, h: usize }` | display-encoded float frame, not clamped |
| `render::develop(px: &mut [[f32; 3]], w: usize, h: usize, auto_ev: f32, p: &Params, lut: Option<&Lut>, seed: u64, subject: Option<(&[f32], f32)>, scale: f32) -> Frame32` | v1's parameters (render.rs 141–150) plus `scale` (§2.6); v1 call sites pass 1.0. Stages 2–4; a pure function of its inputs. The goldens call `develop` then `quantize8`; stage 2–4 maths is unchanged, so their recorded v1 hashes (§3.12) still match exactly |
| `render::quantize8`, `render::quantize16` | §3.9 |
| `render::decode(path) -> Result<Linear, RenderError>` | §3.2, always as shot. `Linear { px: Vec<[f32; 3]>, w: usize, h: usize, orientation: u16, raw: bool, knots: Option<Vec<f32>>, cam: Option<CamColor> }`, `CamColor { xyz2cam, wb, top }` (`knots` as `lens::knots_for` returns) |
| new `Params` fields (from S01 §3.2) | f32: `nr_luma`, `nr_color`, `nr_detail` (default 50), `sharpen_amount`, plus the measured `nr_sigma: Option<[f32; 3]>` (§3.4), `dehaze` with the measured `haze: Option<Arc<HazeMap>>` (§3.4a), `sharpen_radius`, `sharpen_masking`; `wb_pick: [f32; 2]`; `curves_preset: Curves`, `curves_photo: Curves` with `Curves { luma, r, g, b: Vec<[f32; 2]> }`; `distortion: bool`; `wb_preset: WbPreset` (enum of S01's seven values) and `wb_cam: Option<CamWb>`, what it does for this photo's camera (§3.5; `None` = as shot; set by `render` and the preview, like `wb_auto`). `Geometry` gains `flip_h`, `flip_v: bool` |
| `render::pick_white(linear, &Params, u, v) -> Result<[f32; 2], RenderError>`; `geometry::view_to_source`; `render::cct_to_xy`; `render::wb_preset_coeffs`; panic guard | §3.2, §3.5 |
| `render::RenderInfo` | v1 fields plus `ignored: Vec<&'static str>`, set by file kind whatever the field values: non-RAW → `basic.wb_preset`, `normalize.exposure_target_ev`, `optics.distortion`; RAW without camera knots → `optics.distortion`; RAW whose `wb_preset` is ignored (§3.5) → `basic.wb_preset`; else empty; and `skipped_masks` (§3.3c). `RenderError`: one enum, codes §4 |

### 3.11 GPU parity

| Item | Rule |
|---|---|
| Format; evidence | intermediates `rgba16float`. K1 (synthetic 1600×1067, 4 stand-in steps, ±1 EV): `rgba16float` max 1/255, mean 0.0577/255, 5.8 % of values differ by 1, none by 2; `rgba32float` max 1, mean 0.0000182 |
| Tolerance | defined on the 8-bit result: the preview's `rgba8unorm` frame against `quantize8` of the CPU `Frame32`. Every op, every bundled preset, and the geometry chain (lens distortion + rotate 90 + `flip_h` + straighten 5° + crop) on the golden chart: per-channel max ≤ 2/255 and mean ≤ 0.25/255; no adapter → test skipped with a logged notice |
| Grain | the CPU's `cx`, `cy` (§3.6) go to the GPU as two `R32Uint` textures (w×1, h×1); the shader does no division. It computes the same `noise(seed, cx, cy)` (WGSL has no 64-bit integer: the u64 operations are done on u32 pairs) |
| LUT | manual tetrahedral interpolation from a 3D texture read with `textureLoad` (no sampler), the same arithmetic as `Lut::apply` |

### 3.12 Goldens and tests (`crates/core/tests/golden.rs`)

| Item | Rule |
|---|---|
| Charts | `chart` (existing, 256×128). `detail_chart` (256×128, built in `golden.rs`): `chart` × `(1 + n)` per pixel, `n` from the LCG `s = s·1664525 + 1013904223` (u32 wrapping, seed 1, one draw per pixel, row-major), `n = ((s >> 8) as f32 / 16777216.0 − 0.5)·0.1`; plus a 1-pixel 0.9-grey vertical line every 16 px |
| Goldens | one golden and one neutral test per op; v1 ops keep theirs. New on `chart`: `curve_luma`, `curve_luma_lift` (`curve.luma = [[0,0.1],[1,1]]`), `curve_rgb`, `flip_h`, `flip_v`, `wb_pick`, `tone_limit` (Shadows 100, Highlights −100), `grading` (all seven fields of colour grading), `bw_mix` (Black and white, red Luminance 80, blue −80), `distortion` (manual distortion 80), the six `mask_*` of S02-A72 (through `frame_from_linear`), and `nonraw_<edit>` for each v1 single-slider edit (full export of a PNG of `chart`). New on `detail_chart`: `nr_luma`, `nr_color`, `sharpen`, `sharpen_masking`, each also asserting that its output differs from the neutral render by more than the tolerance (max > 3). From a synthetic RAW, eight colours of light through clipping: `blown_as_shot`, `blown_tungsten` |
| Tolerance | a render passes its golden when the maximum per-channel difference is ≤ 3 and the mean ≤ 0.3 (`check`, `golden.rs` 74–86) |
| v1 byte identity | the first task of Phase 1, before any change under `crates/core`, records the BLAKE3 of the 8-bit output of every existing golden render, every S01 migration fixture render, and v1 `apply_geometry` of the 8-bit `chart` render with rotate 90 and with crop `[0.25, 0.25, 0.5, 0.5]` in `crates/core/tests/golden/v1-hashes.json` (committed). `S02-A2` asserts an exact match. The hashes hold for the pinned toolchain on macOS arm64 (the CI platform); elsewhere the test falls back to the tolerance and logs that it did |
| Byte-identical | other "byte-identical" cases (here and in S01) compare two renders made in the same test run |
| RAW samples | `wb_preset` checks on a real RAW run only when `RAWFLOW_SAMPLES` is set (else skipped with a logged notice); they are checks, not committed goldens (owner photos are never committed) |
| Determinism | every golden equal for 1 and 8 rayon threads |

### 3.13 Functions added for the preview (S03; accepted amendment, 2026-12-07)

| Function | Contract |
|---|---|
| `render::develop_region(px, w, h, origin: (u32, u32), full: (u32, u32), auto_ev, p, lut, seed, subject, scale, raw: bool) -> Frame32` | stages 2–4 on a rectangle of the image: `px` is `w × h` pixels whose top-left is `origin` in the full image of size `full` (both at `scale`). Every position-dependent step uses full-image coordinates: clarity radius from `full`, vignette centre `full/2`, grain cells and subject-mask sampling from `origin + (x, y)`. `develop` is `develop_region` with `origin = (0, 0)`, `full = (w, h)`. A region with a margin of at least the chain's reach gives the same pixels as the same rectangle of a whole-image `develop` |
| `geometry::output_to_source(x, y, &Geometry, orientation, knots, full) -> (f32, f32)` | maps a pixel of the oriented, rotated, flipped, straightened, cropped, undistorted output to a position in the decoded buffer (`view_to_source` in pixels, then the lens-distortion mapping of `lens.rs`) |
| `lens::in_use(camera_knots, &Params, (w, h)) -> Option<Cow<[f32]>>` | the knots to draw with (§3.9); every caller of the mapping (export, preview, GPU map and its key, retouch marks and clicks, white balance picker) takes them from here |
| `lens::max_shift(knots, w, h) -> f32` | the largest displacement in pixels that the knots cause anywhere in a `w × h` image; 0 without knots |
| `Mapper::map_inside(x, y) -> ((f32, f32), bool)` | `Mapper::map`, plus whether the position before the lens distortion lies on the turned picture: `−0.5 ≤ ux ≤ W−0.5` and `−0.5 ≤ uy ≤ H−0.5` (`W × H` = the decoded buffer); a NaN position is outside. Used with `Geometry.uncropped` (§3.9): the lens map does not guarantee that an outside position maps outside the sensor, so the test is made before it |
| `geometry::crop_space(&Geometry, orientation, full) -> ([f64; 4], f64)` | `g.crop` and `g.uncropped` ignored. With `iw × ih` the kept output at crop `[0, 0, 1, 1]` and `BW × BH` the uncropped canvas (§3.9): `inscribed = [(BW−iw)/2/BW, (BH−ih)/2/BH, iw/BW, ih/BH]` (the offsets are whole pixels), and `aspect = iw/ih`. Crop fractions refer to this inscribed rectangle of the canvas |

Export uses `output_to_source` for its stage-5 resample (§3.9), the same function and pass as the preview;
`develop_region` (beyond `develop`), `max_shift`, `map_inside` and `crop_space` are preview-only.

## 4. Failure modes

State left by every `RenderError`: nothing written (output file unchanged, `.jpg.tmp` not renamed), original untouched, document unchanged.

| Code | When | The user sees |
|---|---|---|
| `E_DECODE_UNSUPPORTED` | file format or camera not supported (including a RAW that does not decode to 3 colours, or a panic caught by the guard) | "rawflow cannot open this kind of file or camera yet." |
| `E_DECODE_CORRUPT` | file damaged or truncated | "This file is damaged or incomplete and could not be read." |
| `E_RENDER_IO` (cause) | the file could not be opened or read, or the output could not be written or renamed | "The file could not be read or written: `<cause>`." |
| `E_RENDER_ENCODE` | the JPEG encoder failed | "The photo could not be saved as JPEG." |
| `E_PICK_UNUSABLE` | a channel mean at the picked point is below 1e-4 or above 0.98 | "That spot is too dark or too bright. Pick a grey area that is not clipped." |
| `E_LUT_MISSING` | the preset names a LUT file that is absent | "The look file of preset `<ref>` is missing. Reinstall the preset." |

## 5. Acceptance cases

`develop` cases use `auto_ev = 0`, `scale = 1`, no preset and default `Params` unless stated. "chart" = the `golden.rs` chart.

| Id | Case |
|---|---|
| S02-A1 | Export of a PNG of the chart with a GPU adapter present and with none gives identical JPEG bytes. |
| S02-A2 | Every existing golden render and every S01 migration fixture render, from the S01-migrated document through the v2 `develop`, has the BLAKE3 recorded in `v1-hashes.json` (macOS arm64; elsewhere within tolerance, logged). |
| S02-A3 | `develop` with explicitly built neutral `Params` (every new field at its neutral value) gives bytes equal to `Params::default()`, on CPU and GPU; each new op also has its own neutral test. |
| S02-A4 | `PIPELINE_VERSION` is the number of §2.4, the `edit_hash` of each S01 migration fixture equals the value recorded for it, and the version before gives another hash. |
| S02-A5 | Every golden (v1 and new) gives identical bytes with 1 and with 8 rayon threads. |
| S02-A6 | At `scale = 0.5`, `sharpen.radius = 0.5` (σ 0.25) gives the same bytes as `amount = 0`; `radius = 1.0` (σ 0.5) does not. |
| S02-A7 | A linear grey 0.18 patch encodes to 118 with `exposure_ev = 0` and to 166 with `exposure_ev = 1`. |
| S02-A8 | An 8-bit sRGB value 118 decodes to linear 0.18116 ± 1e-4; a 16-bit value 65535 decodes to 1.0; a PNG pixel with alpha 0 decodes to 0. |
| S02-A9 | An 8-bit PNG of uniform grey 118, document with no preset and `auto_wb = off`, exports as 118. |
| S02-A10 | JPEG with EXIF orientation 6 and size W×H exports H×W, rotated 90° as v1's `rotate90`; orientation 2 exports unchanged (not mirrored). |
| S02-A11 | `ignored` for a default document: any JPEG → `basic.wb_preset`, `normalize.exposure_target_ev`, `optics.distortion`; a `Linear` with `raw = true`, `knots = None` → `optics.distortion`; `raw = true` with knots and `cam` → empty. |
| S02-A12 | JPEG: `wb_preset = tungsten` gives the same bytes as `as_shot`; `ignored` contains `basic.wb_preset`. |
| S02-A13 | JPEG of the chart with a +20 % red cast: `auto_wb = full` and `off` give different bytes; `ignored` lacks `normalize.auto_wb`. |
| S02-A14 | JPEG: `wb_pick = [2,1]` doubles R at the WB step output against `[1,1]`; `temp = 50` and `tint = 50` each change the output. |
| S02-A15 | JPEG of a uniform linear grey 0.045 (auto EV on a RAW would be +2): `RenderInfo.auto_ev = 0`. |
| S02-A16 | JPEG: `normalize.exposure_target_ev = 1` gives the same bytes as 0; `ignored` contains `normalize.exposure_target_ev`. |
| S02-A17 | The 118-grey PNG of S02-A9 with `exposure_ev = 1` exports as 167. |
| S02-A18 | Linear `(1.0, 0.8, 0.8)`: with the flag on the desaturation step outputs `(0.9, 0.9, 0.9)`; with it off the step leaves it unchanged. |
| S02-A19 | JPEG, and a `Linear` with `raw = true`, `knots = None`: `optics.distortion = true` gives the same bytes as `false`; `ignored` contains `optics.distortion`. |
| S02-A20 | JPEG with a person, `clip` feature and model present: `subject_lift = 1` gives different bytes than 0. |
| S02-A21 | The full export of a PNG of the chart with each v1 single-slider edit matches its stored golden `nonraw_<edit>`. |
| S02-A22 | With auto off and `wb_pick = [1,1]`: the WB gains equal v1 `wb_gains(temp, tint)` bit for bit for temp, tint ∈ {−100, 0, 100}. |
| S02-A23 | With `RAWFLOW_SAMPLES` set (else skipped, logged): for one ARW, `decode(path)`, clamped at 0, gives the same `px` as the v1 decode at every pixel with no camera value above 0.90 and no result above 1.0 (§3.2a); the mean R/B of the decoded image at each preset (`CamWb::apply`) rises strictly from tungsten 2850 K through fluorescent, daylight, flash, cloudy to shade 7500 K; each preset is identical across two runs. |
| S02-A24 | Picker on a uniform patch whose WB output is `(0.25, 0.2, 0.1)` returns `[0.8, 2.0]`; on `(0.01, 0.2, 0.2)` returns `[4.0, 1.0]` (20 clamped). |
| S02-A25 | Picker: a channel mean of 5e-5 or of 0.99 returns `E_PICK_UNUSABLE`; `(u, v) = (0, 0)` on a uniform image succeeds (clamped window). |
| S02-A26 | `nr` luma 100 and colour 100 on a uniform image leave the 8-bit output unchanged; on a noisy dark patch (means 0.02, 0.03, 0.025) each channel's mean moves by ≤ 1%. A unit test matches `nr_denoise` to an independent f64 loop within 1e-5. |
| S02-A27 | Goldens `nr_luma` and `nr_color` on `detail_chart` pass, each with the other half at 0, and each differs from the neutral render by max > 3. |
| S02-A28 | `curve.r = [[0,0],[1,0.5]]` maps R 0.8 to 0.4 ± 1e-5; `curve.luma = [[0,0],[0.5,0.6],[1,1]]` maps grey 0.5 to 0.6 ± 1e-3. |
| S02-A29 | Property: for any S01-valid curve with non-decreasing y, each table entry ≥ the previous one − 1e-6, `table[0]` = first y and `table[1023]` = last y. |
| S02-A30 | Preset `curve.r = [[0,0],[1,0.5]]` (strength 1) and photo `curve.r = [[0,0],[1,0.5]]` map R 0.8 to 0.2 ± 1e-5; with strength 0 the preset curve is skipped. |
| S02-A31 | `sharpen.amount = 100` leaves a uniform image unchanged in 8 bit; with `masking = 100` an image whose Y spans ≤ 0.04 is unchanged; goldens `sharpen`, `sharpen_masking` on `detail_chart` pass and each differs from the neutral render by max > 3. |
| S02-A32 | `sharpen.radius = 3.0` uses 19 taps (k = 9); `radius = 1.0` uses 7 (k = 3). |
| S02-A33 | A 2×1 image `[A, B]` with `flip_h` gives `[B, A]`; rotate 90 + `flip_h` equals `flip_h(rotate90(img))`; crop `[0,0,0.5,1]` with `flip_h` keeps the mirrored right half; goldens `flip_h`, `flip_v` pass. |
| S02-A34 | GPU parity: every op golden and every bundled preset on the chart is within max 2/255 and mean 0.25/255 of the CPU; with no adapter the test passes and logs that it was skipped. |
| S02-A35 | The shader's `noise(seed, x, y)` equals the CPU's bit for bit for 10⁶ `(seed, x, y)` triples; for `size` ∈ {1, 1.5, 2.7, 4} and widths 1600 and 6000, the cell index the shader reads for every x and y equals the CPU's `(x as f32 / size) as u32`. |
| S02-A36 | A truncated JPEG gives `E_DECODE_CORRUPT`, a HEIC file `E_DECODE_UNSUPPORTED`, a preset whose LUT file is absent `E_LUT_MISSING`; in each case the output path is unchanged and the original's BLAKE3 is unchanged. |
| S02-A37 | `cct_to_xy(6500)` gives x = 0.313 ± 0.002 and y = 0.324 ± 0.003. |
| S02-A38 | `wb_preset_coeffs(None, 2850)` is `None`; with a 3×3 matrix (the sRGB D65 XYZ→RGB matrix) and 6500 K it returns `Some` with every entry finite and > 0, the G entry and the 4th entry equal to 1. |
| S02-A39 | `wb_preset` acts only through `Params.wb_cam`, which the photo's camera gives: `develop` with the same `Linear` and `Params` differing only in `wb_preset` gives identical bytes. |
| S02-A40 | `view_to_source(0.25, 0.1)` with `rotate = 90`, orientation 1, no straighten, full crop → `(0.1, 0.75)`; with orientation 6 and `rotate = 0` → the same. |
| S02-A41 | `view_to_source(0.25, 0.1)` with `flip_h` → `(0.75, 0.1)`; with `rotate = 90` and `flip_h` → `(0.1, 0.25)`; with crop `[0.5, 0, 0.5, 1]` only, `(0.5, 0.5)` → `(0.75, 0.5)`. |
| S02-A42 | The panic guard given a closure that panics returns `E_DECODE_UNSUPPORTED`; no panic reaches the caller. |
| S02-A43 | An 8-bit PNG pixel `(255, 255, 255)` with alpha 128 decodes to linear 0.2159 ± 1e-4 per channel (`c · alpha` on the encoded value, then decode). |
| S02-A44 | Grain: at `scale = 1`, `grain.size = 0.5` gives the v1 bytes; at `scale = 0.25`, `grain.size = 2` uses 1 px cells (equal to `grain.size = 1` at scale 1 on the same pixels). |
| S02-A45 | `nr` level steps are [1, 2, 4, 8, 16] at `scale = 1`, [1, 2, 4, 8] at 0.5, [1, 2, 4] at 0.27, none at 0.02 or with both amounts 0; `nr_reach` is 62, 30, 14, 0 at 1, 0.5, 0.27, 0.01. |
| S02-A46 | `nr_luma = 150` renders as 100; `sharpen_amount = 130` renders as 100; `sharpen_masking = −20` renders as 0. |
| S02-A47 | `curve.luma = [[0,0.1],[1,1]]` maps pixel `(5e-4, 0, 0)` to `(0.1005, 0.1, 0.1)` ± 1e-4 (additive shift, not a saturated colour); golden `curve_luma_lift` passes. |
| S02-A48 | `RawlerError::DecoderFailed(_)` maps to `E_DECODE_CORRUPT`, `RawlerError::Unsupported{..}` to `E_DECODE_UNSUPPORTED`, an `io::Error` of kind `PermissionDenied` from `RawSource::new` to `E_RENDER_IO`; with `RAWFLOW_SAMPLES` set, an ARW truncated to its first 4096 bytes gives `E_DECODE_CORRUPT` or `E_DECODE_UNSUPPORTED` (measured: `E_DECODE_UNSUPPORTED`); it never panics and never gives a frame. |
| S02-A49 | `quantize8` maps 0 → 0, 1 → 255, 0.5 → 128, 0.00196 → 0, 0.00197 → 1, −0.2 → 0, 1.3 → 255; `quantize16` maps 0 → 0, 1 → 65535, 0.5 → 32768, 7.6e-6 → 0, 7.7e-6 → 1, −0.2 → 0, 1.3 → 65535. |
| S02-A50 | A horizontal float ramp `v = i/4095`, `i` = 0..4095: `quantize16` gives 4096 distinct values and `quantize8` 256; `quantize8` equals `round(quantize16/257)` for ≥ 99.9 % of pixels and never differs from it by more than 1 (two roundings of the same float, neither derived from the other). |
| S02-A51 | Float stage 5 on the `develop` frame of `chart` with rotate 90, and with crop `[0.25, 0.25, 0.5, 0.5]`, then `quantize8`, matches the v1 `apply_geometry` hashes in `v1-hashes.json`; `flip_h` only equals v1's 8-bit render mirrored with `image::imageops::flip_horizontal`. |
| S02-A52 | With straighten 5°, the float stage-5 output does not match v1 `apply_geometry`; its re-blessed golden passes, and the old-vs-new max and mean difference is recorded in `docs/spikes.md`. |
| S02-A53 | With identity stage 5 the resample is not run and `frame` returns the `develop` frame bit for bit; `render` with `max_size = None` writes the JPEG of `quantize8` of it. |
| S02-A54 | `render`'s JPEG bytes equal the JPEG encoder at quality 90 applied to `quantize8` of the (resized) `frame` output, for the chart PNG with each §3.12 geometry case. |
| S02-A55 | GPU parity of the geometry chain (lens distortion + rotate 90 + `flip_h` + straighten 5° + crop) on the chart: preview `rgba8unorm` vs `quantize8` of the CPU frame within max 2/255 and mean 0.25/255. |
| S02-A56 | Uncropped canvas (§3.9), on odd and even sizes, at 5° and −30°, with rotate 90, `flip_h` and orientation 6: the output size equals the formula (or the turned size at 0°) whatever the crop; cutting the canvas at the whole-pixel offset gives the kept render with crop full, with bit-equal `Mapper::map` positions and equal `geometry::apply` pixels; `map_inside` is false at the canvas corners, true at the centre and false for a NaN position. |
| S02-A57 | `geometry::crop_space`: at 0° it is `[0, 0, 1, 1]` and the aspect of the turned picture; at 10° it equals the §3.13 formula with whole-pixel offsets, whatever `crop` and `uncropped` are; rotate 90 inverts the aspect. |
| S02-A58 | A white scene from black to 4× the green clip point, sensor saturating at 0.90, 0.93, 0.95, 0.99, 1.0 and 1.069 of the white level, five white balances, on the §3.2a path and on rawler's (there only from 0.99 and where green clips first; else rawler's own soft clip jumps by 0.03): after the desaturation step no pixel is magenta and no step jumps; on the §3.2a path it is neutral and never gets darker. Sky, skin and lamp colours reach white without a jump and without turning magenta (a white balance with red below green, which no sample has, may leave 0.025). Pixels with a channel left keep their shading. |
| S02-A59 | A RAW with nothing clipped decodes to v1's bytes; a RAW without a D65 matrix decodes to rawler's bytes everywhere and keeps the desaturation; missing WB coefficients count as 1.0. With `RAWFLOW_SAMPLES`: the same for every sample pixel with no camera value above 0.90 and no result above 1.0. |
| S02-A60 | GPU parity on a frame with `Linear.cam` and values up to 3.3, plain, at −2 EV, at +3 EV (past the sigmoid table) and with `nr`; the same frame without a matrix is faded on both and differs. |
| S02-A61 | `tone_limits` + `tone_regions` in f32 on grey, brightness steps of 0.01 EV from −12 to +9 EV: over the corners and a grid of ±250, a grid of ±100 and 40,000 random sets each of ±100, ±250 and ±100,000 (all four sliders at once), the slope of log2 out over log2 in is ≥ 0.03. Totals within ±30, each slider alone up to ±80 and every bundled preset come back unchanged bit for bit; any mix within ±50 shifts by less than 0.05 EV. |
| S02-A62 | `wb_preset` against a decode with the preset's coefficients, at tungsten, daylight and shade: on unclipped pixels, negative ones included, the linear pixels agree to 2e-6, auto EV to 1e-4, the grey point to 1e-4 and the frame to 1/255, with dehaze 100 too; on ramps through clipping at five as-shot balances, sensor saturating at 0.90, 0.95 and 1.0, the blown end is neutral, no pixel is more magenta than the decode's, and at daylight balances the ramp is the decode's. As shot, a decode with negative values renders as one clamped at 0. No matrix, a matrix that cannot be inverted or coefficients of 0 or infinity: ignored and named. A file with such coefficients decodes as one with none and honours a preset. One stray pixel at 1.3 in 120,000 moves neither the clip level nor a preset's result. |
| S02-A63 | GPU parity: seven sets of tone totals the limit acts on (up to ±250); three presets alone, with `nr`, with dehaze and with both plus Highlights −100, on a noisy RAW with negative and blown pixels, tungsten and daylight also with a sensor that stops at 0.93, at `Fit` and off centre at 1:1; one session taken from preset to preset with dehaze on equals a fresh one each time. |
| S02-A64 | Stage-5 sample: every turn, flip, orientation and crop copies the float values bit for bit on a hard-edged noisy frame with values outside 0..1; with straighten, perspective and a lens no value leaves the range of the 2 × 2 pixels around its position; a fine wave, straightened 3°, has less than 0.6 of the error bilinear leaves. |
| S02-A65 | A one-pixel black and white pattern shrunk 8× is `srgb_encode(0.5)` ± 0.01, also with white at 1.8; on a smooth frame `resize` equals `image`'s Triangle filter on the decoded values, encoded again, to 2e-6. |
| S02-A66 | On a plain grey image `raw_max` stays under 0.5; on every sample JPEG `raw_max`, 0 to 1, is printed and the stretched mask reaches 1, or is all 0 where the model gave 0. Skip `model`, `samples`. |
| S02-A67 | Goldens `blown_as_shot`, `blown_tungsten` and `tone_limit` (§3.12). |
| S02-A68 | A white scene on a sensor that stops at 0.6, 0.90, 0.93, 0.95 and 0.97 of the white level: the level is found to 1e-3 in each channel, with a hot pixel above it, and in red also when red does not clip. Not found on a gradient that ends at 0.95 or an even surface with 1 % noise; at 0.5 % noise the guard moves a neutral surface by at most 0.04 and a green or blue one by nothing. With `RAWFLOW_SAMPLES` (all files in a release build): a file that clips nothing has none, nor with its brightest value moved to 0.90 and 0.95; a clipped file whose white level is raised so that its sensor stops at 0.90, 0.93 and 0.95 has it to 0.004, and there every fully blown pixel is neutral and none with green blown is magenta, as shot and at Daylight. |
| S02-A69 | Each shape is full and ends where the document says, on a frame twice as wide as high: gradient middle at right angles in pixels, ellipse with its angle, a dot, a line and an erased part; grid sizes for four frames. |
| S02-A70 | Two parts with `subtract`, a part's `invert` and the mask's; a shape with a range, inverted, painted onto and erased from at a dark place, and a mask that is one brush with a range; brightness and hue ranges at, between and beyond their stops, stops on top of each other, hue across 0, grey. |
| S02-A71 | People and sky masks without a model, with another model's id, with `raw_max` just under `FOUND_MIN` and with a person: left out whole and reported by place, also inverted or as one part of several; a mask that is off or has no slider moved is neither drawn nor reported. The model's answer is made up. |
| S02-A72 | Goldens `mask_linear`, `mask_radial`, `mask_brush` (with an erased stroke), `mask_luma`, `mask_colour`, `mask_subtract` (inverted), each differing from the plain render. |
| S02-A73 | Pixels of weight 0 keep every bit; a mask that is off, at `amount` 0 or without a slider changes nothing. |
| S02-A74 | A mask over the whole photo at half `amount` equals the photo's slider moved by half of it, to 2e-4: every slider on grey, all but contrast on colours. |
| S02-A75 | Four overlapping masks in three orders give the same bits; eight masks at every extreme on top of the photo's extremes give only finite values. |
| S02-A76 | A grey ramp from −12 to +9 EV never falls under any bundled preset (its steps after the tone curve and its HSL off) with extreme photo sliders and two, three and eight overlapping masks. |
| S02-A77 | The pixels a mask with both ranges reaches are the same after exposure ±2, `temp`, `wb_preset`, a retouch spot and a change of preset and exposure target, on a RAW. |
| S02-A80 | The GPU runs the `nr` passes only when their input changed: exposure, contrast and temperature leave scene and display (2 passes), an `nr` amount, `nr.detail` or a `wb_preset` runs all 8, and switching `nr` off and on again runs none of them. Every one of these frames has the bytes of a new engine's. |
| S02-A81 | Colour grading: one colour in shadows, midtones and highlights at balance 0 shifts every pixel by the same amount (to 1e-6); a midtone hue without strength changes no byte; golden `grading`; GPU parity with midtones alone and with all three, without a pass of its own. |
| S02-A82 | Black and white mix (`basic.hsl.*.l` with `basic.monochrome`; no field and no step of its own, since HSL runs before the grey mix): the picture stays grey, blue Luminance −80 and 80 make a blue darker and lighter, green Luminance leaves it alone, 0 gives the bytes of plain black and white; golden `bw_mix`; GPU parity. |
| S02-A83 | Manual distortion, −100..100 in steps of 20, on four frame shapes, without camera knots, over barrel, pincushion and mixed ones, and with `optics.distortion` off: no edge position maps more than 0.1 px off the photo, the edge is reached (0.999), the source radius grows all the way to the corner, and `unmap` returns within 0.5 px; 0 gives the camera's own knots. GPU against CPU and preview against export in four of these; 0 adds no GPU pass, and after another amount the frame has the bytes of a new engine's. A crop gives that rectangle of the uncropped render at the same amount, byte for byte. Golden `distortion`. |
| S02-A84 | Clone spot: with a hard edge every pixel of the circle is its source pixel, where a heal takes on the light around the spot; with a soft edge each lies between the two; nothing outside the circle changes, nor anything without a source. Golden `clone`; GPU parity, without a pass of its own. |
| S02-A85 | Faces and automatic exposure: the brightest of several faces sets the limit; skin under it, no face and an EV at or below 0 keep the EV to the bit; never below 0. Small, unsure and clearly smaller faces do not count: a small lit face beside a larger dark one takes nothing away, and alone under side 0.06 only a part. For all 8 EXIF orientations the detector's picture is upright (mirrored for 2, 4, 5, 7) and a box on it covers the same pixels of the decode. |

## 6. Non-goals

- N-tier ops (texture, dehaze, glow, perspective, colour grading, lens profiles); ICC; HEIC; preview caching and tiling (S03); export encoding options (S08).
- 10-bit HEIF/AVIF, JPEG XL, Display P3 and HDR output (tier L; they need colour management).

## 7. Open questions

| # | Question | Owner | Proposed in this sheet |
|---|---|---|---|
| Q1 | **Resolved 2026-12-08:** checked against the patent's MathML and Wikipedia (one digit corrected, STATE 40); S02-A37 asserts 2850, 3800, 6500 and 7500 K. Was: the CCT → `(x, y)` coefficients in §3.5 were written from memory; check them against the primary source before the `wb_preset` checks of S02-A23 are relied on. | orchestrator, Phase 2 | S02-A37 bounds the 6500 K value meanwhile |
