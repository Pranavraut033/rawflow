# Core: render pipeline, preview, export

How a RAW becomes pixels. Specs: S02 (pipeline), S03 (preview), S08 (export) in `docs/v2/specs/`.
Edit documents and presets that feed `Params` are in [core-edit-model.md](core-edit-model.md).

## Invariants

- **One pixel reference: the CPU pipeline in `render.rs`.** Export, the CLI and the golden tests all use
  it. The preview engine is never exported; its GPU path must match the CPU path within the S03 parity
  tolerance (`crates/core/tests/parity.rs`: max ≤ 2/255, mean ≤ 0.25/255).
- **Pipeline order is fixed and written at the top of `render.rs`.** Read it there before changing a
  stage: rawler linear develop (blown highlights rebuilt) → scene-linear adjustments → sigmoid tone curve → sRGB encode →
  display stage (clarity, `.cube` LUT × strength, split tone, fade, vignette, grain) → lens distortion →
  orientation, rotate, straighten, crop, resize → JPEG q90 + EXIF. Moving a stage changes every golden.
- **Blown highlights are rebuilt at decode, in camera space** (`render::rebuild_highlights`, S02 §3.2a), for RAWs with
  a 3×3 D65 matrix (`Linear::cam`). Only there is it known which channel clipped, so the fade to neutral of fully
  blown pixels is part of it. Every other RAW keeps rawler's calibration and the max-channel fade in stage 2.
  `Linear::fades()` is the one switch between the two, for the CPU and the GPU; never re-key the stage-2 fade or run it on
  a rebuilt file. "Clipped" is relative to `CamColor::top`, the level the sensor stops at, read from each file
  (`clip_levels`): below 0.98 the ramp moves down with it, else it is 0.90 to 0.98 of the white level. Decoded values run well above 1 (5.35 at most on the samples), so a new measurement must cope with that.
- **A decode is always as shot and signed.** For files with `Linear::cam`, `px` keeps negative (out of sRGB) values;
  only the way back to camera RGB needs them. As shot, everything clamps at 0 first (`stages`, `box_rect`, the patched
  copy), so read `px` through `render::balanced` or a clamp in a new measurement, never raw.
- **`wb_preset` acts at the start of the gain step** (`render::CamWb` in `Params::wb_cam`, S02 §3.5): camera RGB again,
  then stage 1's own rebuild and matrix with the preset's coefficients. No second decode. What acts after it (auto EV, auto
  WB, `pick_white`, dehaze) is measured through it; σ and the subject mask stay as shot. Preview levels, the patched copy and
  the GPU upload are keyed on signed or clamped (`base_key`).
- **Tone sliders go through `render::tone_limits`** (S02 §3.3a), a closed form on one pixel's four totals: the slope never
  falls to 0 for any totals, so a mask can add its amounts per pixel. Never apply `tone_regions` to unlimited totals. The
  shader has the same code and gets the node slopes from `tone_slopes()`; change a bump in `TONE` and both follow,
  except the bump constants written out in the two `tone_regions`.
- `develop()` in `render.rs` is the pure pixel function the goldens exercise; `render()` wraps it with
  decode and encode.
- **Stage 5 (geometry) is one Catmull-Rom resample** (`geometry::bicubic`, `fs_geo`), each value kept within the 2×2 pixels
  around its position. It reads `floor − 1` to `floor + 2`; `plan`'s `need` covers exactly that. `geometry::Mapper` maps each output pixel to a source
  position (lens → EXIF orientation → rotate → flips → straighten → crop). The CPU path and the GPU path
  use the same positions. A geometry that moves no pixel adds no pass.
- **Uncropped mode (preview only, S02 §3.9, S03 §2.26).** `Geometry.uncropped` (set from `DocRequest.uncropped`,
  never by export or `frame`, so the goldens are unchanged) renders the whole turned picture on its bounding
  canvas, crop ignored. The canvas is rounded up so that `BW − iw` and `BH − ih` are even: the kept picture sits at a
  whole-pixel offset and its source positions are bit-identical to the cropped render's. `Mapper::map_inside`
  tests the position **before** the lens (the lens map does not keep outside positions outside); NaN is outside.
  `source_map` writes the `OUTSIDE` sentinel (`-1.0e9`) for such pixels; the CPU zeroes them (RGBA 0) and `fs_geo`
  returns 0 on `raw.x < -1.0e8`. The GPU readback skips its alpha = 255 loop only when `resample && uncropped`, and
  `overlay()` skips alpha 0. `geometry::crop_space` gives the kept picture's place (`inscribed`) on the canvas.
- **`map_key` (preview.rs) is the GPU's stage-5 map cache key and its field list is hand-maintained.** A new
  geometry input that changes `source_map` must be added to it, or the GPU keeps a stale map.
- **`geometry::resize` works in linear light**, for exports, `render --size` and edited thumbnails. Only `export::produce`
  sharpens after it (`render::sharpen_shrunk`), and only when the photo got smaller.
- **Masks (`local.rs`, S02 §3.3c) are one weight grid each**, at most 1,536 cells long, built in Rust from the decode as shot at
  the measured auto EV, before retouch. Never feed them `auto_ev` of the render or edited pixels, or a mask moves with a
  slider. `Params.local` is what the document says; only `Params.local_layers` (`local::layers`) is drawn. `amount` is in the layer's sliders and not in the grid, so dragging a slider needs no new grid.
  A pixel sums the masks' sliders onto the photo's totals and runs the existing formulas once; weight 0 keeps every bit.
  A mask whose model is missing is skipped whole and is in `RenderInfo.skipped_masks`; whatever stores a picture must
  refuse `Skip::NoModel`, as `export::produce` and `library::render_image` do.
- **Masks in the preview (S03 §2.27):** `Decoded.masks` (`local::Kept`) holds the grids, a brush without its newest stroke and
  the tones; a grid is found again by parts, `invert` and range. The GPU has them in binding 9, a texture array; a grid keeps
  its layer by identity (`Gpu::set_layers`), as the drawing order changes with a slider. The model runs in `Decoded::people`
  **without** the session's `work` lock; keep it out of there. `show_mask` is a tint on the finished frame (`overlay`).
- **The subject mask depends on the photo alone** (`subject::find`, used through `render::lift_mask` for the light, S02 §3.3b): it is fed the auto EV measured as
  shot. Never pass it `auto_ev` of the render, which holds the preset's target and `wb_preset`; the preview keeps one answer per decode.
  A missing model is not kept, a failed one is.
- **Automatic exposure stops before a face washes out** (`render::spare_faces`, S02 §3.3d): the one rule for export (`stages`) and preview
  (`Decoded::auto_ev`). `Measured.auto_ev` and `seen_ev` stay the value **before** it; finders and masks read those. Never use
  `Measured.auto_ev` to develop. Faces are found in `draw_masks` without the `work` lock, once per decode.
- **A neutral op adds no GPU pass** (S02 §2.3). Keep it that way when adding a control.
- Preview is "latest request wins": a newer render request for a session supersedes an older one.
- Export never replaces a file it did not write (exit code 4 in the CLI, see `docs/cli.md`).
- `export::sample` (the Export page's picture and size) shares `developed`, `exif_block` and `encode_jpeg` with the export, so its JPEG is
  the exported file byte for byte. Change those, never a copy of them. It keeps one 8-bit picture; `SampleCache::clear` gives it back.
- Export presets (`export/presets.rs`) are not looks: a name for format, quality, size, location and folder in `local_settings`.
- Slider maths are rawflow's own formulas. Lens correction follows darktable (GPL-3.0, notice kept).
  Never port code from RapidRAW (AGPL-3.0).
- **Every full-resolution decode takes a decode permit** (`mem::acquire`, `crates/core/src/mem.rs`):
  `Class::Interactive` for the photo open in the editor, `Class::Background` for export, thumbnails and
  cull, so a running export never blocks the editor. Counts and budgets come from the Mac's RAM, never
  pixels. **Never take a second permit while holding one**, and in fan-out work take the permit inside
  each worker, not around the batch (the reasons and lock order are at the top of `mem.rs`).
- **`detail.nr` is a 5-level à-trous wavelet on √RGB opponent planes** (S02 §3.4). Its noise σ is measured once per
  decode (`Decoded::nr_sigma`, like auto EV) and passed in `Params::nr_sigma`, so a preview rectangle and the export
  shrink by the same amount. It reaches `render::nr_reach(s)` pixels (62 at `s = 1`), which the preview margin always
  includes. On the GPU it is `fs_nr_in` plus one `fs_nr_level` pipeline per level (override constant `LEVEL`).
  The finished planes stay on the upload's slot and are read again while `Uni::nr_key` is the same: a new uniform those passes read must go in it.
- **`detail.dehaze` is also measured once per decode and `wb_preset`** (`render::haze_map`, the last one kept beside the decode, passed in
  `Params::haze`), so a preview rectangle and the export remove the same haze. The airlight is **neutral on purpose**:
  a coloured one shifts hue (a blue sky turned mint). Do not "restore" its colour (S02 §3.4a).
  The map is a fast guided filter on a decode shrunk to at most 768 px on the long side, sampled bilinearly, so dehaze needs no
  preview margin and no extra GPU pass (binding 8). Never use a plain box-blurred dark channel: it leaves halos at
  tree tops against the sky (`docs/spikes.md`, dehaze candidates).
- **Retouch spots (`retouch.rs`) patch the decoded linear pixels, after every measurement.** Auto EV, auto WB, subject,
  noise σ and haze read the unpatched pixels in preview and export alike; a new measurement must too. The preview keeps
  one patched copy on `Decoded`, and the spot hash is in the level lookup and the GPU upload `Key`. No spots: no copy, no pass.
  A `before` render keeps the copy and its levels, so hold-before and the split view do not patch again each time.
- `Engine::hover_doc` renders at the main view when the request carries one (`PreviewHoverReq.view`), so a zoomed hover
  lines up with the photo; without it, the whole picture at long edge 320.
- `Engine::faces` finds faces on a render of the document, so its boxes are already in output space: never map them
  through the geometry again. Empty without `clip`.
- `RAWFLOW_NO_GPU=1` forces the CPU preview backend. It is process-wide, so tests that set it hold a lock.

## Files

| Path | Purpose |
|---|---|
| `crates/core/src/render.rs` | RAW → JPEG pipeline, `develop()`, `render()`; stage order in the header |
| `crates/core/src/preview.rs` | Preview engine (S03): decode once per photo, render the visible rect at display scale; `render`, `render_doc` |
| `crates/core/src/preview/masks.rs` | New mask shapes, picker points, handles and outlines on the shown frame (S03 §2.28) |
| `crates/core/src/preview/gpu.rs` | wgpu path: S02 stages 2–5 as fragment passes (feature `gpu`) |
| `crates/core/src/shaders/preview.wgsl` | The GPU shader |
| `crates/core/src/local.rs` | Masks: the weight grid of each, and why one is skipped |
| `crates/core/src/geometry.rs` | Stage 5: `Mapper` and `apply` (one resample, then resize) |
| `crates/core/src/level.rs` | Straighten by drawn lines: one line, or two to four with vertical and horizontal (S15 §3.5) |
| `crates/core/src/lens.rs` | Sony distortion knots from the ARW (SubIFD tag 0x7037); `in_use` puts the manual amount over them and is the only source of knots for a mapping |
| `crates/core/src/lut.rs` | `.cube` parser, tetrahedral interpolation; display-referred input only |
| `crates/core/src/tiff.rs` | Minimal TIFF walk for ARW tags rawler doesn't expose |
| `crates/core/src/exif.rs` | Reads EXIF from the original; writes a fresh APP1 (S08 fields only, no serials) |
| `crates/core/src/export.rs` | `plan` (writes nothing) and `run` (JPEG, 16-bit TIFF, 16-bit PNG) |
| `crates/core/src/export/sample.rs` | One photo as an export would write it, and a size estimate for all |
| `crates/core/src/mem.rs` | RAM-sized `limits()`, the decode gate (`acquire`, `Permit`) and the shared ONNX model `Pool`s |
| `crates/core/assets/` | `sRGB-v2-magic.icc` and its README |
| `crates/core/tests/golden/` | Expected PNGs for the golden test |

## Features

- `gpu` (default): wgpu preview. Without it the preview uses the CPU path only.
- A test half that a feature compiles out is absent, never a skip (see [testing.md](testing.md)).

## Goldens

`crates/core/tests/golden.rs` renders a synthetic linear chart through every bundled preset and a set of
single-slider edits and compares with `crates/core/tests/golden/*.png` within a tolerance. They guard the
maths against regressions. Whether a look is *good* is judged by the owner on real photos, never by an
agent.

After an **intended** look change, regenerate and review the diff of the PNGs:

```bash
RAWFLOW_BLESS=1 cargo test -p rawflow-core --test golden
```

Never bless to make an unexplained failure go away.

## Tests

| Test file | Covers |
|---|---|
| `crates/core/tests/golden.rs` | Pixel regressions of presets and sliders |
| `crates/core/tests/pipeline.rs` | Pipeline stages and timings |
| `crates/core/tests/masks.rs` | Masks: untouched pixels, order, finite, monotone, not moved by the edit |
| `crates/core/tests/geometry.rs` | Rotate, straighten, crop, flips |
| `crates/core/tests/preview.rs` | Preview engine behaviour |
| `crates/core/tests/parity.rs` | GPU vs CPU frames (feature `gpu`; skips `gpu` without an adapter) |
| `crates/core/tests/export.rs` | Export plan and run |
| `crates/core/tests/decode.rs` | RAW decode |
| `crates/core/tests/mem.rs` | Limits, decode gate, model pools |
| `crates/core/tests/fp_preview.rs`, `fp_export.rs`, `fp_mem.rs` | Failpoint cases (see [testing.md](testing.md)) |

```bash
cargo test -p rawflow-core --test golden
cargo test -p rawflow-core geometry_rotate_straighten_crop   # unit test in render.rs
```

Measured speed numbers go in `docs/spikes.md` as measured.
