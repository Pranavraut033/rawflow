# Feature gaps against Lightroom Classic, Capture One, darktable and RawTherapee (2026-12-13)

**Scope.** This audits the edit ops and library features a photographer expects from a RAW editor against the current
core. Every "has" cell was checked in the code; file:line refs are at commit `d9da362`.
- **Starting point:** the tiers the owner already set in `docs/v2/BLUEPRINT.md` §3.1 (M/N/L). Where I would move an
  item, the "tier" column says so.
- **Not used:** `research/v2-features.md` (2026-12-07). It predates sharpen, NR, curves, flips, WB presets and
  snapshots, which all exist now.
- **Owner's workflow, which the "value" column assumes:** Sony a6100 with Sony lenses; travel and family photos, many
  indoors at high ISO; JPEG out; an app that is easy to learn (blueprint §3.2a).

**Effort** (core plus spec; UI not counted, since every view still needs a wireframe and an OK):
- **S** = one session.
- **M** = a few sessions.
- **L** = a phase cluster (edit-model change, CPU and GPU stages, parity tests).
- **XL** = a phase or more.

## Ranked: value for the owner ÷ effort

| # | Feature | What rawflow has | What's missing | Effort | Value | Tier (blueprint → proposed) |
|---|---|---|---|---|---|---|
| 1 | **Sony vignetting + lateral CA from the ARW** | Distortion only: knots from SubIFD 0x7037 (`lens.rs:10`, `lens.rs:50`), used in the one stage-5 resample (`geometry.rs:212` `Mapper`) | Every a6100 ARW also carries `VignettingCorrParams` (0x7032, verified with exiftool on DSC02773) and `ChromaticAberrationCorrParams` (0x7035), in the same format. Missing: a radial gain in stage 2 for vignetting, and a per-channel radial scale in `Mapper` for CA (R and B sampled at slightly different radii). darktable's embedded-metadata mode reads all three (GPL-3.0, notice kept as for distortion). | S–M | **High**: every photo, no profiles to ship | not listed → **M** |
| 2 | **Better noise reduction** | Bilateral `detail.nr` (`render.rs:1696`, `preview.wgsl:175`) | Wavelet NR with noise-aware sliders and a `detail` control. Measured in `docs/spikes.md`, plan in `docs/v2/denoise-plan.md`. | M | **High**: indoor ISO 3200–6400 | M (have) → upgrade |
| 3 | **Highlight reconstruction** | Highlight desaturation only (`render.rs:1482`) | Rebuild clipped channels from the unclipped ones (blown windows indoors, skies, sunsets). Today a clipped area goes flat white. | M | High | not listed → **N** |
| 4 | **Local adjustments: linear and radial gradients, then a subject or sky mask** | A person mask exists and drives `subject_lift` only (`render.rs:980`, `subject.rs:59` refine, `subject.rs:163` feather) | A mask op in `EditDoc` (S01: a new op kind can be appended without a migration), per-mask exposure/temp/sat/clarity, mask evaluation on CPU and GPU, parity. Gradients first (pure maths), then the person mask that already exists, then sky (needs a model). | L | High: darken skies, lift faces on travel shots | L → **N** |
| 5 | **Dehaze** | Clarity only (`render.rs:1211`) | Estimate the haze colour and amount, then remove a share of it (dark-channel style, rawflow's own formula), in scene-linear | M | Medium–high (travel landscapes) | N |
| 6 | **Texture** (finer than clarity) | Clarity: one box-blur radius (`render.rs:1211`) | Boost or cut the mid-frequency wavelet bands. Nearly free once #2's à-trous code exists. | S (after #2) | Medium | N |
| 7 | **3-way colour grading** | 2-way split tone with balance (`render.rs:1198`) | A midtones wheel plus a global wheel. Presets would use it a lot. | S | Medium | N |
| 8 | **Perspective (keystone) + auto-level** | Rotate, flips, straighten, crop in one `Mapper` (`geometry.rs:12`, `:199`, `:212`) | A homography in `Mapper` (CPU and GPU already share positions, so one place); auto-level from detected lines is a second step | M | Medium (buildings on trips) | N |
| 9 | **Virtual copies** (two edits of one photo, e.g. colour and B&W) | Named snapshots (`library.rs:2535`), history (`library.rs:2558`) | A second `EditDoc` per photo hash, which the filmstrip, export and sync each see as an item | M | Medium | not listed → N |
| 10 | **Spot removal / healing** | None | A patch op (source and target circles), clone or heal blend, CPU and GPU, plus a canvas tool. For dust on an interchangeable-lens sensor, and blemishes. | L | Medium | L |
| 11 | **Camera profiles (DCP)** | rawler's D65 `ColorMatrix` only (`render.rs:238`), no dual-illuminant blend, no look table | Read DCP (HueSatMap, LookTable, interpolation between two illuminants). Better colour than one matrix, especially under tungsten. | L | Medium | not listed → L |
| 12 | **Wide-gamut export (Display P3) and soft proofing** | sRGB only, ICC embedded (`export.rs:23`, `export.rs:1285`) | P3 output with its ICC (Macs and iPhones show it). Soft proof for print comes after that. | M | Low–medium | L |
| 13 | **B&W channel mixer** | `monochrome` with fixed weights 0.35/0.5/0.15 (`render.rs` scene pass); HSL lightness can act as a mix (`render.rs:1142`) | Six-colour mix sliders when mono is on | S | Low–medium | N |
| 14 | **Defringe (purple and green fringes on edges)** | None (lateral CA would come with #1) | Hue-limited desaturation near high-contrast edges | M | Low–medium | L |
| 15 | **Export extras: output sharpening, watermark, WebP** | JPEG / 16-bit TIFF / 16-bit PNG (`export.rs:29`), resize, metadata strip | Each is small | S each | Low–medium | N |
| 16 | **Library: colour labels, keywords** | Ratings, pick/reject (`library.rs:122`), filters (`library.rs:178`), EXIF incl. GPS (`exif.rs:75`) | Labels: one column plus a filter. Keywords: a table plus search. | S / M | Low (trip folders already sort the work) | N / L |
| 17 | **Lens profiles for other makers (Lensfun)** | Sony embedded data only | Parse the Lensfun XML database (data CC-BY-SA; the library is LGPL, so read the data, don't link). Only matters for non-Sony lenses or cameras. | M–L | Low for the owner | N → L |
| 18 | **Hot pixels** | None | Remove a pixel brighter than k× its neighbours (`docs/v2/denoise-plan.md`). No long exposures in the samples to check against. | S | Low until seen | not listed |
| 19 | **HDR merge (bracketed RAWs)** | None | Align, then a weighted merge in linear, then one document over a merged DNG/TIFF | L | Low–medium | not listed → L |
| 20 | **Red-eye** | Face detector exists for cull (`faces.rs`) | Pupil detection plus desaturation | S–M | Low | L |
| 21 | **Panorama stitch** | None | Feature matching, projection, seams | XL | Low | not listed → L |
| 22 | **AI denoise / AI masks** | ONNX pool exists (`mem.rs` pools, `subject.rs`) | Models, licences, speed | L–XL | Medium, later | L |

## Already there (no gap)

- **Sharpening:** unsharp mask on Y with amount, radius and masking (`render.rs:1810`). Deconvolution "capture
  sharpening" is the only thing beyond it, and it is not worth it on the a6100.
- **Light:** exposure, contrast, highlights, shadows, whites and blacks (`render.rs:1112`).
- **Tone curve:** luma plus RGB (`render.rs:1625`).
- **Colour:** HSL over 8 hues (`render.rs:1142`); saturation and vibrance (`render.rs:1123`).
- **White balance:** WB presets (`render.rs:228`), the grey-point picker and auto WB (`render.rs:1060`).
- **Effects:** LUT with strength, vignette, grain and fade (`render.rs` display pass).
- **Geometry:** crop, rotate, flips and straighten (`geometry.rs`).
- **Workflow:** undo/redo and history, snapshots, copy/paste with groups and batch paste (`workflow.rs:22`,
  `workflow.rs:209`).
- **Auto look:** with reasons (`auto.rs`); cull suggestions (`cull.rs`).
- **Export:** 16-bit export.

## Recommendation

Do the first three, in order.
1. **Sony vignetting + CA.** Small, every photo benefits, and the infrastructure (TIFF walk, knots, `Mapper`) exists.
2. **NR upgrade.** Plan ready, waiting on the questions in `docs/v2/denoise-plan.md`.
3. **Highlight reconstruction.** High value for indoor and sunset shots.

After those:
- Local adjustments (#4) is the biggest step up in what the app can do. It needs a design round first (edit-model op,
  mask storage, GPU cost), so it would go through a spec sheet like S01–S03.
- Texture (#6) is a cheap add-on once the wavelet code from #2 exists.
