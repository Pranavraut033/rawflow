# S03 — Preview engine

> Status: **accepted 2026-12-07** under the sign-off rule (blueprint §7): reviewer round found 10 findings incl. 2 blockers, all applied; the result was not re-reviewed. Grounded in S02 (pixel pipeline, including its §3.13 region
> functions), `docs/spikes.md` K1 and K2 (measured 2026-12-07, Apple M1 Pro) and `docs/ENGINEERING.md`. Every
> performance figure here is a budget to be measured, not a fact.

## 1. Purpose

Turn an edit document into pixels on screen fast enough to drag a slider. A core module `preview` owns all of it; the
app and the CLI hold no pixel logic (ENGINEERING §2.2). The preview is never exported: export, CLI and goldens use the
S02 CPU reference.

## 2. Behaviour

| # | Rule | Case |
|---|---|---|
| 1 | **Backends.** GPU path uses `wgpu` behind the cargo feature `gpu` (default on). The CPU path runs the same maths through S02's CPU functions. The build with `--no-default-features` compiles and uses the CPU path only. | `S03-A1`, `S03-A2` |
| 2 | **CPU fallback** when any of: no usable adapter; feature `gpu` off; environment variable `RAWFLOW_NO_GPU=1`; `prefer_gpu = false`; a GPU failure (§2.4). `Backend::Cpu.reason` is `"no adapter"`, `"feature off"`, `"RAWFLOW_NO_GPU"`, `"prefer_gpu false"` or `"gpu lost"`. The app never refuses to open for lack of a GPU. | `S03-A1`–`S03-A4` |
| 3 | **Notice.** On the CPU path the user sees one notice per app start: "Using the slower preview (no graphics acceleration)." | `S03-A5` |
| 4 | **GPU failure** (device lost, shader or pipeline failure) during a render is handled inside the call: the engine renders that frame on the CPU and returns it with `Frame.backend = Cpu { reason: "gpu lost" }`. From then until the app restarts the whole engine is on the CPU path: `backend()` returns `Cpu { reason: "gpu lost" }` and later sessions do not retry the GPU. `E_PREVIEW_GPU_LOST` is not returned as an error; it is the code of the one-time notice `{ code: "E_PREVIEW_GPU_LOST", text }` (S09 event `preview_notice { code, text }`), `text` = the §2.3 notice. | `S03-A20` |
| 5 | **Session.** `open` decodes once with `render::decode(path)`, always as shot, keeps the full-resolution `Linear`, and records the file's size and mtime. Auto EV and auto WB gains are measured once at `open` on the full decoded pixels, exactly as export does (S02 §3.3, §3.5), and used for every scale and rectangle; with a `wb_preset` those two are measured once more at its balance and kept for the last preset used, and so is the dehaze map. People are looked for lazily, at the first render whose `subject_lift` is above 0 or that needs a people mask; a failure means "no mask", is logged and is never an error. The model runs without the session's render lock, so other calls on the photo go on; the frame that needs it, and newer frames of its kind, wait. Faces (S02 §3.3d) are looked for the same way, without the render lock, at the first render with a measured auto EV above 0; the exposure they allow is kept for the last `wb_preset` used. All of these are re-measured only on a new decode. | `S03-A6`, `S03-A34`, `S03-A40`, `S03-A67` |
| 6 | **`wb_preset` change** is a render like any other (S02 §3.5): no decode, no file read. The first render with a preset after one without (or the other way round) builds its level, patched copy and GPU upload again, because a preset reads the signed pixels and as shot the clamped ones (`base_key`). The UI shows a spinner on the photo until the new frame arrives. | `S03-A8`, `S03-A33`, `S03-A37` |
| 7 | **Memory.** Decoded images of at most 3 photos are held, within the preview budget in total: `mem::limits().preview_budget` = `clamp(RAM · 3/32, 1 GiB, 4 GiB)` (1.5 GiB on 16 GiB of RAM), with the mask grids of each photo (§2.27) counted, less the bytes of the GPU's uploads (§2.12), which count for at most half the budget; least recently used is dropped first; the active photo is always kept. **Evict before decode:** `open` and a re-decode take an interactive decode permit (`mem` gate: background work never takes the reserved permit), then, under it, drop least recently used decodes (never the session's own) until the others number at most 2 and their bytes leave room for the new decode (its size read from the file header; a DNG's size is not read that way and counts 0), then decode; holding the decode checks the bound again. A decode larger than the whole budget drops nothing and fails with `E_PREVIEW_MEMORY`. After each render the bound is applied again, so a level a render made counts at once; when the active decode alone is still over, its zoom level is dropped and its `Fit` level kept. Decoded images and levels are allocated with `try_reserve`; a failed reservation is `E_PREVIEW_MEMORY` (§4). A render on a session whose image was dropped decodes it again (counted in `Stats.decodes`), unless the file's size or mtime differs from those recorded at `open`: then `E_PREVIEW_SESSION`. | `S03-A9`, `S03-A31`, `S03-A41`, `S03-A48`, `S03-A49`, `S03-A50` |
| 8 | **Rendering model.** Every frame renders a source rectangle at scale `s` (§3.3): `s = min(1, displayed pixels / full-resolution pixels)` of the cropped, rotated output, so a frame's pixel density is never below what is displayed. Above 1:1 the UI magnifies the `s = 1` frame. | `S03-A7`, `S03-A38` |
| 9 | **Source rectangle.** The whole output when it fits the viewport, else the visible part, plus the margin and `lens::max_shift` (§3.3). `View.center` is clamped so the rectangle stays inside the image. | `S03-A17`, `S03-A35`, `S03-A38` |
| 10 | **Levels.** The engine keeps box-downscaled copies of the full decoded image for the scales in use, at most 2 per session (the `Fit` level and the current zoom level), each only while its long edge is ≤ 4096; for a larger level it downscales just the needed rectangle. At `s = 1` it reads the decoded image. Whole-output renders (histogram, hover, look thumbnails) and explain frames read a kept level when one matches but never make or replace one (the same pixels: a level is a box downscale of the decode either way). | `S03-A16`, `S03-A51` |
| 11 | **Region-aware develop.** Every render calls `render::develop_region` (S02 §3.13) with the rectangle's `origin` and the `full` image size; position-dependent steps (clarity radius, vignette centre, grain cells, subject-mask sampling) use `origin`, `full` and `scale`. | `S03-A17` |
| 12 | **GPU render.** The uploaded texture is the source rectangle plus margin at scale `s` (`rgba16float`), re-uploaded when the view (zoom, pan, viewport) or the decode changes, not per slider step. No full-resolution texture is uploaded, so a photo's size never exceeds the adapter's `max_texture_dimension_2d`; the texture is bounded by the viewport plus margin (§3.3). A rectangle above `mem::limits().gpu_max_px` = `clamp(RAM / 256, 16 Mi, 64 Mi)` pixels (64 Mi on 16 GiB) renders on the CPU for that frame. The bytes of the uploaded rectangles with their intermediates, outputs, stage-5 maps and mask grids count against the §2.7 budget (the LUT, subject mask and curve tables, each under 1 MiB, do not). Each render runs S02 stages 2–4 as shader passes, then stage 5 (§2.13), writes `rgba8unorm`, reads it back and returns the bytes. No intermediate stage is cached between renders (default; Q14). | `S03-A1`, `S03-A10`, `S03-A16` |
| 13 | **Geometry.** Stage 5 is one Catmull-Rom resample of the display-encoded float frame through `geometry::output_to_source` (S02 §3.13), on the GPU, on the CPU preview path and in the CPU export alike (blueprint §3.6a: export stays in f32 through geometry and quantises once at the encoder). Preview and export geometry are the same maths. | `S03-A27`, `S03-A35` |
| 14 | **Approximate below `s = 1`:** `nr` drops its finest levels and scales σ by `s`, the clarity radius is rounded, grain cells are clamped to 1 px, sharpen is skipped under sigma 0.3 (S02 §2.6, §3.4, §3.6, §3.8). A frame at `s = 1` equals the CPU export of the same rectangle within S02's tolerance, geometry included. | `S03-A17`, `S03-A35` |
| 15 | **Transport.** Tauri app: the frame goes to the webview as raw bytes over Tauri IPC and is drawn on a canvas (K2 (b)). IPC wrapping is S09's. Native macOS app (owner, 2026-12-12): the frame is written to a slot of a shared-memory ring and only a small header goes over the `rawflow serve` pipe; the app copies it out of the slot (S14 §2 frames). The engine's frame is the same on both routes. | `S03-A11` |
| 16 | **CPU drag mode.** On the CPU path, a request with `dragging = true` renders at `s/2` (frame long edge at least 512), at any zoom. The engine has no timers: the full `s` frame follows when the caller sends `dragging = false`, on release or 150 ms after the last change (S09 owns that scheduling). The GPU path ignores `dragging`. | `S03-A12`, `S03-A13` |
| 17 | **Latest wins, by id.** Per session and per kind (`render` and `hover` have independent id sequences) the engine remembers the highest `request_id` it has accepted; a request with a lower id returns `E_PREVIEW_SUPERSEDED` at once. At most one render is in flight; the one waiting slot always holds the highest id, and a request it replaces returns `E_PREVIEW_SUPERSEDED` (never shown; S09 drops it). The UI drops a frame older than the newest it has shown, and a frame whose `session` is not the active one. | `S03-A14`, `S03-A15`, `S03-A43` |
| 18 | **Before / after.** `before = true` renders the "before" document (S05 defines it). A split view is two frames composed by the UI. | `S03-A19` |
| 19 | **Histogram.** 256 bins each for R, G, B and luma (Rec. 709 weights, S02 §3.1 `Y`, on the display-encoded values; luma bin = `round(Y × 255)` clamped to 0..255) of the whole cropped output, from its own render at `s = min(1, 512 / output long edge)`. It does not read the displayed buffer, because the displayed frame may be part of the image and may carry overlays (Q15). An isolated clipped pixel can be averaged away in it. GPU path: the caller asks on every frame; CPU path: only on idle (150 ms after the last change; S09 schedules). | `S03-A21`, `S03-A22` |
| 20 | **Clipping overlay**, computed on the displayed frame at its own scale. Two independent switches, default off. Highlight: a pixel with any channel ≥ 254 is drawn RGBA (255, 0, 0, 255). Shadow: a pixel with all channels ≤ 1 is drawn (0, 0, 255, 255). Where both would apply, highlights win. Never part of an export. | `S03-A23`, `S03-A24` |
| 21 | **Preset hover** (S06): a render of the active photo with the hovered preset applied, long edge 320 px, latest wins by its own `request_id` sequence. | `S03-A25` |
| 22 | **First frame on photo switch.** The UI shows the photo's base thumbnail (S04) at once, scaled up; for a RAW the engine also returns the camera's embedded JPEG (`rawler` exposes it) as a first `Frame` of `kind` Main with `backend` unchanged and a flag `embedded: true`, before the real frame replaces it. Target to record: open → first image ≤ 110 ms. | `S03-A26` |
| 23 | **Parity** (adds to S02's stages 2–4 test): GPU frame vs CPU preview frame within S02 §3.11 (max ≤ 2/255, mean ≤ 0.25/255) for rotate 90, `flip_h`, straighten 5°, a crop, lens distortion, and all five combined on a hard-edged chart. No adapter → skipped with a logged notice. | `S03-A27` |
| 24 | **Latency budgets** (§3.5) are measured and recorded, never asserted by a test. | `S03-A28` |
| 25 | **Document entry points.** The UI never builds `Params`. `render_doc`, `histogram_doc`, `hover_doc` and `pick_white` (§3.1) take an `EditDoc`, resolve it themselves (load the preset the document names, call `resolve`) and call the `Params`-level functions, which stay for tests and for the `_doc` forms. S09 wraps the `_doc` forms one to one. A document whose preset is not installed gives S01's `E_PRESET_MISSING`. | `S03-A42`, `S03-A44`–`S03-A46` |
| 26 | **Uncropped frames.** `DocRequest.uncropped = true` (default false) renders the whole turned picture on its bounding canvas, the crop ignored (S02 §3.9 "uncropped"), so the UI can fade what lies outside the kept frame while cropping and levelling. A pixel off the turned picture (S02 §3.13 `map_inside`, tested before the lens) has RGBA `[0, 0, 0, 0]`, on the CPU and on the GPU alike; every pixel on the picture has alpha 255. The clipping overlay (§2.20) skips alpha 0. The histogram, hover, look thumbnails and explain frames resolve their own document and never set the flag, so they are unaffected. The flag is part of the GPU's stage-5 map key. `Engine::crop_frame` (§3.1) gives the kept picture's place on the canvas. | `S03-A52`, `S03-A53` |
| 27 | **Masks** (S02 §3.3c) are drawn in every frame, histogram, hover, thumbnail and explain frame, from the grids export uses. **Kept per photo:** the grid of each mask in the list, found again by its parts, `invert` and range, so a slider, `amount`, exposure or a preset builds none; the tones the ranges read; the people found; and, for up to two brushes, the strokes but the newest, so one more or a longer last stroke paints that stroke only. What the list no longer has is dropped, but a `before` frame drops nothing. **GPU:** one `r16float` texture with a layer per mask that acts, binding 9; a changed shape sends its one grid, a slider none, and without such a mask there is no texture. Masks never add a pass. **Left out:** a mask whose model is missing or that found nobody is not in the frame and is in `Frame.skipped_masks`; it is never an error. **`show_mask = n`** tints mask `n` of the document (from 0) on the finished frame, whether it acts, is off or has every slider at 0: `c + (t − c) · weight/2`, `t` = (0, 255, 128), which neither clipping mark uses. The marks of §2.20 are judged on the untinted pixel and drawn over it; alpha 0 stays; no such mask, or one left out: no tint. | `S03-A60`–`S03-A67` |
| 28 | **Mask shapes on the shown frame.** `local_new` places a new shape where the photo is shown, whatever way it is turned: Linear is full at the top centre and ends at the middle; Radial is centred, half the frame wide and high, soft over half its radius; Sky is that Linear with `luma` `[m − 0.3, m − 0.15, 1, 1]`, `m` the median brightness of the top tenth of the frame, and no range when `m` ≤ 0.15; People names this build's model, installed or not. `local_points` takes places on or beside the frame to the decoded frame, lens included, kept only to the −1..2 a mask can store, and reads brightness and hue there as the ranges do (S02 §3.3c). `local_marks` gives handles and outlines as points on the frame, so a lens or a perspective bends them; a lasso has one closed line per loop and a handle where the first one starts. No model runs for any of these. | `S03-A68`–`S03-A70` |

**Preview fidelity rule (blueprint §3.6c).** At rest (`dragging: false`) a frame matches the export of the same
rectangle within S02's parity tolerance; while dragging it may be coarser. One technique is allowed only while
dragging on the CPU path and for thumbnails: a baked 33×33×33 lookup table of the per-pixel colour chain of the
current document (built per photo, since auto exposure and white balance differ; only when clarity is 0 and the
document has no neighbourhood step between the chain's ends), sampled trilinearly. It is never used at rest and never
for export. Slider events are coalesced: the caller sends at most one request per animation frame (S09).

## 3. Data and API contract

### 3.1 API (names fixed; IPC wrapping is S09's)

| Item | Contract |
|---|---|
| `preview::Engine::new(prefer_gpu: bool) -> Engine` | picks the backend (§2.1–2.2); never fails for lack of a GPU |
| `engine.backend() -> Backend` | `Backend { Gpu { adapter: String }, Cpu { reason: String } }`; reasons §2.2 |
| `engine.open(path) -> Result<SessionId, PreviewError>` | decode once and measure (§2.5); `SessionId(u64)` |
| `engine.render(session, &RenderRequest) -> Result<Frame, PreviewError>` | blocking; §2.6–2.20 |
| `engine.histogram(session, &Params, look) -> Result<Histogram, PreviewError>` | §2.19 |
| `engine.hover(session, request_id: u64, &Params, look) -> Result<Frame, PreviewError>` | §2.21, §2.17 |
| `engine.render_doc(session, &DocRequest) -> Result<Frame, PreviewError>` | resolves `doc`, then as `render` |
| `engine.histogram_doc(session, &EditDoc) -> Result<Histogram, PreviewError>` | resolves the document, then as `histogram` |
| `engine.hover_doc(session, request_id: u64, &EditDoc, preset_id: &str) -> Result<Frame, PreviewError>` | the document with that preset applied at strength 1.0, as S05's apply-preset would write it, then as `hover` |
| `engine.look_thumbs_doc(session, request_id: u64, &EditDoc, preset_ids: &[String], long_edge: u32) -> Result<Vec<Frame>, PreviewError>` | one `hover_doc`-style render per id, in order, each at long edge `long_edge`; own Look lane (`kind` 3 on the wire), entered once per batch, so one lane entry per batch and hover and main renders are never cancelled; an unknown id gives `E_PRESET_MISSING` |
| `engine.explain_doc(session, request_id: u64, &EditDoc, ExplainView) -> Result<Frame, PreviewError>` | S12's "?" renders. `ExplainView = Fit { w: 480, h: 320 } \| Crop1to1 { w: 240, h: 160 }`, both centred at (0.5, 0.5); `Crop1to1` is rendered on the CPU with S02 `develop_region`. Its own latest-wins lane per (session, `Explain`); it never changes the session's cached zoom level and never cancels a `Main` render |
| `engine.explain_pair_doc(session, request_id: u64, &EditDoc, control: &str, tab: HslTab) -> Result<Vec<Frame>, PreviewError>` | S12's "?" in one call: `edit::explain_plan`, then both documents drawn as `explain_doc` draws them, the Explain lane entered once. Returns `[a, b]`, or `[a]` alone when both have the same size and differ by at most `NO_CHANGE_MAX` (2) in every colour channel (S12-A16): one frame means "no visible change" |
| `engine.pick_white(session, &EditDoc, u: f32, v: f32) -> Result<[f32; 2], PreviewError>` | `(u, v)` in 0..1 of the displayed image, mapped with `geometry::view_to_source`; calls S02's `pick_white` on the session's decoded image |
| `engine.crop_frame(session, &EditDoc) -> Result<CropFrame, PreviewError>` | `CropFrame { inscribed: [f64; 4], aspect: f64, ratios: Vec<CropRatio> }`: `geometry::crop_space` (S02 §3.13) of the document's geometry on the session's decoded image, and `edit::crop_ratios(aspect)` (S10 §2.7.3); the decode may be made on a cache miss, as for `pick_white`. An unknown session gives `E_PREVIEW_SESSION` |
| `engine.retouch_point(session, &EditDoc, u: f64, v: f64, uncropped: bool) -> Result<RetouchPoint, PreviewError>` | `(u, v)` in 0..1 of the shown frame → `{ x, y }` of the decoded frame, lens correction included; a place off the picture gives the nearest one on it |
| `engine.retouch_source(session, &EditDoc, x: f64, y: f64, r: f64) -> Result<RetouchSource, PreviewError>` | `{ sx, sy }`: where a heal or clone spot there should copy from (`retouch::suggest_source` on the decode without spots) |
| `engine.retouch_marks(session, &EditDoc, uncropped: bool) -> Result<RetouchMarks, PreviewError>` | `{ marks, ow, oh }`: per spot, in order, `{ u, v, r, su?, sv? }` in fractions of the shown frame (`r` of its width: the lens and perspective can stretch a spot more one way than the other, and `r` is the circle with its area), and the full output size |
| `engine.local_new(session, &EditDoc, LocalKind) -> Result<LocalMask, PreviewError>` | §2.28; `LocalKind` = `People \| Sky \| Linear \| Radial`. `local_new_path(&Path, …)` decodes the file for the CLI |
| `engine.local_points(session, &EditDoc, at: &[[f64; 2]], r: f64, uncropped: bool) -> Result<LocalPoints, PreviewError>` | §2.28; `{ points: [{ x, y, luma?, hue? }], r, aspect }`: `luma` and `hue` absent off the photo, `hue` also on grey; `r` goes from a fraction of the shown width to one of the decoded width, at the first place; `aspect` = decoded height ÷ width |
| `engine.local_marks(session, &EditDoc, uncropped: bool) -> Result<LocalMarks, PreviewError>` | §2.28; `{ masks: [[{ handles, lines }]], aspect, ow, oh }`: per mask and shape, points as fractions of the shown frame. Handles: a gradient's two ends; an ellipse's centre and the ends of `rx`, `ry`, −`rx`, −`ry`; a brush's start; none for people and sky. Lines: across the photo at both ends; the ellipse's edge and where it starts to soften |
| `engine.faces(session, &EditDoc) -> Result<Vec<[f64; 4]>, PreviewError>` | Face boxes `[x0, y0, x1, y1]` in 0..1 of the photo as the document renders it (the space of `View.center`), largest first, at most 12: an `explain_doc` `Fit` frame of about 1024 px goes to the YuNet detector of `faces.rs`, loaded once on first use and kept in the engine. Without the `clip` feature, or when the detector cannot load or run, the list is empty, never an error. An unknown session gives `E_PREVIEW_SESSION` |
| `engine.close(session)` | drops the session; later calls with its id → `E_PREVIEW_SESSION` |
| `engine.stats() -> Stats` | `Stats { decodes: u64, uploads: u64, held: Vec<SessionId> }` (Q16); public; used by tests and the diagnostics log |
| S02 §3.13 functions used | `render::develop_region(px, w, h, origin: (u32, u32), full: (u32, u32), auto_ev, p, lut, seed, subject, scale)` (`develop` = `develop_region` with `origin = (0, 0)`, `full = (w, h)`); `geometry::output_to_source(x, y, &Geometry, orientation, knots, full) -> (f32, f32)`; `lens::max_shift(knots, w, h) -> f32` |
| Failpoints (mechanism in S11) | `preview.gpu_fail` forces a GPU failure; `preview.alloc_fail` forces a failed `try_reserve` |

### 3.2 Types

| Field | Type | Range | Default |
|---|---|---|---|
| `RenderRequest.request_id` | `u64` | any; compared per session and kind (§2.17) | none (set by caller) |
| `RenderRequest.params` | `Params` (S02 §3.10) | S01 ranges | none (set by caller) |
| `RenderRequest.look` | `Option<Look>` (S01, S06) | — | `None` |
| `RenderRequest.view` | `View` | below | none (set by caller) |
| `RenderRequest.before`, `dragging` | `bool` | — | `false` |
| `RenderRequest.clip_highlights`, `clip_shadows` | `bool` | — | `false` |
| `RenderRequest.show_mask` | `Option<u32>` | place in `params.local`, from 0; another number shows nothing (§2.27) | `None` |
| `RenderRequest.show_tones` | `Option<[f32; 2]>` | a range of brightness, 0..1, as the histogram's `luma`; on the finished frame every pixel outside it becomes grey at 35 %. The end is outside unless it is 1. Clipping marks go over it, the mask tint is left out, alpha 0 stays (S15 §3.9) | `None` |
| `RenderRequest.tones_before_curve` | `bool` | `show_tones` is judged on a second render of the same view without the photo's own curve and what follows it (clarity, LUT, split tone, fade, vignette, grain), as the names under the curve mean what a point there moves | `false` |
| `DocRequest` | `{ request_id: u64, doc: EditDoc (S01), view: View, before, clip_highlights, clip_shadows, dragging: bool, uncropped: bool, show_mask: Option<u32>, show_tones: Option<[f32; 2]> }` | as the `RenderRequest` fields of the same name; `uncropped` is `#[serde(default)]` (an older request without it reads false), §2.26; so are `show_mask`, §2.27, and `show_tones` | as `RenderRequest`; `uncropped` false |
| `View.zoom` | `Fit \| Fill \| Ratio(f32)` | `Ratio` 0.05..=8.0 (1.0 = 100 %) | `Fit` |
| `View.center` | `(f32, f32)` | each 0..1 of the cropped output; clamped so the rectangle stays inside | `(0.5, 0.5)` |
| `View.viewport` | `(u32, u32)` device pixels | — | long edge 1600 assumed when unknown |
| `Frame.request_id` | `u64` | the request it answers | — |
| `Frame.session` | `SessionId` | the session it belongs to | — |
| `Frame.kind` | `Main \| Hover \| Explain` | `Main` from `render`, `Hover` from `hover`, `Explain` from `explain_doc` | — |
| `Frame.width`, `height` | `u32` | §2.8–2.9, §3.3 | — |
| `Frame.rgba` | `Vec<u8>` | `width·height·4` bytes, 8-bit sRGB, RGBA | — |
| `Frame.backend` | `Backend` | backend that made this frame | — |
| `Frame.ms` | `f32` | ≥ 0; from entry into `render` to the bytes being ready (render plus readback), IPC excluded | — |
| `Frame.embedded` | `bool` | true only for item 22's first frame, the camera's embedded JPEG | false |
| `Frame.skipped_masks` | `Vec<local::Skipped>` | `{ mask, why }` of each mask not in a `Main` frame of `render` or `render_doc` (S02 §3.3c); other kinds leave it empty | empty |
| `Histogram.r`, `g`, `b`, `luma` | `[u32; 256]` | sum of each array = pixels of the histogram render | — |
| `Stats.decodes` | `u64` | `render::decode` calls since `Engine::new`, failed ones included | 0 |
| `Stats.uploads` | `u64` | GPU texture uploads since `Engine::new` | 0 |
| `Stats.held` | `Vec<SessionId>` | sessions whose decoded image is held, at most 3 | empty |

### 3.3 Scale, rectangle and margin

`out` = the cropped, rotated output at full resolution (`out_w × out_h`); `T` = the viewport (`T_w × T_h`) scaled down, if needed, so its long edge is at most 2560; a viewport under 512 on
its long edge is treated as 512.

| Zoom | `s` | Frame |
|---|---|---|
| `Fit` | `min(1, T_w / out_w, T_h / out_h)` (the whole output fits inside the viewport) | the whole output at `s` |
| `Fill` | `min(1, max(T_w / out_w, T_h / out_h))` (the output covers the viewport) | the visible part when the output at `s` exceeds the viewport, else the whole output |
| `Ratio(z)` | `min(z, 1)` | the visible part at `s`, never larger than the viewport (at `z > 1`: `viewport / z` output pixels, magnified by the UI) |
| CPU drag | `s/2`, raised so the frame's long edge is at least 512 | as the zoom above |
| histogram | `min(1, 512 / out_long)` | the whole output |
| hover | `min(1, 320 / out_long)` | the whole output |

**Margin** = `⌈(r + 13)·s⌉ + nr_reach(s)` rendered pixels, `r` = S02 §3.6 clarity radius of the full image
(`max(⌊min(w,h)/150⌋, 2)`; 0 when clarity is off): `r` for clarity, 9 for the sharpen half-width (19 taps), 4 spare, and
the `nr` reach (S02 §3.4, 62 at `s = 1`), counted whether `nr` is on or not so moving its slider never re-uploads.
The `nr` levels run as one pass to float planes and one pass per level writing planes and bands (`rgba32float`, two
targets), 6 passes at `s = 1`; their four textures are made on the first render with `nr` on and count 16 bytes a texel
each. The finished planes stay with the uploaded rectangle, and no `nr` pass runs until something they were made from changes (`S02-A80`).
**Source rectangle** = the bounding box of the frame's four corners mapped through `geometry::output_to_source`, grown by
what a sample reads around a position (1 pixel before, 2 after; S02 §3.9), the margin and by `lens::max_shift(knots, w, h)` of the knots in use (S02 §3.9). **Bound:** the frame is at most `F_w × F_h`
(the viewport, or the `Fit` frame when larger), and the bounding box of a rotated `F_w × F_h` box is at most
`F_w + F_h` on each side, so each side of the texture is ≤ `F_w + F_h + 2·⌈(margin + max_shift)·s⌉` pixels, whatever the
photo's size (Q16 covers a sum above the adapter's `max_texture_dimension_2d`).
`detail.dehaze` adds no margin and no pass: its map (S02 §3.4a, `rg32float`, at most 768 on the long side) is made
on the CPU once per decode and `wb_preset` (the last one is kept), uploaded once per map (binding 8) and sampled per pixel in the scene pass.

### 3.4 Spike evidence (quoted from `docs/spikes.md`, Apple M1 Pro, `wgpu` 31.0.1)

| Measure | Source | p95 |
|---|---|---|
| CPU chain, one slider step | K1 synthetic 1600×1067 / real photo `DSC02341.ARW` 1600×1067 | 137.84 ms / 141.79 ms |
| GPU render (`rgba16float`) | K1 synthetic / real | 6.66 ms / 5.20 ms |
| GPU render + readback to `Vec<u8>` | K1 synthetic / real | 8.15 ms / 6.00 ms |
| GPU setup (adapter, device, pipelines, upload), one-off | K1 synthetic / real | 134.7 ms / 118.8 ms (single runs) |
| 1600×1067 RGBA8 (6.8 MB) raw IPC response → `ArrayBuffer`: fetch / fetch + draw + next animation frame | K2 (b) | 3 ms / 17 ms (±1 ms, webview clock rounded to whole ms) |
| same over a custom URI protocol | K2 (b) | 3 ms / 17 ms (±1 ms) |

K1 ran **four stand-in steps at 1600×1067** (exposure → bilateral NR → unsharp mask → 1024-entry curve LUT → sRGB → 8
bit), not the real S02 chain, and **no geometry pass**. Its CPU chain is a floor, not a tuned figure. K1's four
stand-in steps at 1600×1067 with no cached stage cost 6.66 ms p95 on the GPU (synthetic): this is why no intermediate
stage is cached by default (§2.12, Q14). K1's four stand-in steps at 1600×1067 cost 137.84 ms (synthetic) and 141.79 ms
(real) p95 on the CPU: this is why the CPU path has a half-scale drag mode (§2.16); its cost is unmeasured (Q5).

### 3.5 Latency budgets (p95, owner's M1 Pro; measured in the Phase 1 slice, recorded beside K1 in `docs/spikes.md`)

| Budget | Value | Evidence that it is plausible |
|---|---|---|
| slider step → pixels on screen, 1600 px `Fit` frame | ≤ 50 ms | the two lines below |
| of which GPU render + readback | ≤ 15 ms | K1 8.15 ms synthetic, 6.00 ms real (four stand-in steps at 1600×1067) |
| of which transport + canvas draw + frame wait | ≤ 20 ms | K2 raw IPC 17 ms (±1 ms), measured separately from K1. Tauri route only; the native route's transport budget is re-stated in S14 §4 (unmeasured; K7b read a 5 MB frame off the pipe in p50 37–187 ms under load, `docs/spikes.md` K7b) |
| of which spare | the rest | — |
| histogram render (512 px), per frame on the GPU path | to be measured | unmeasured |
| preset hover render | ≤ 50 ms after the hover | unmeasured |
| first real frame on photo switch, 24-megapixel RAW | ≤ 500 ms (decode dominates) | unmeasured |

A texture is never larger than the adapter's `max_texture_dimension_2d`: a source rectangle that would exceed it on either
side is rendered at the largest `s` that fits and the UI scales it (logged). A re-decode happens only for a session
whose decode was dropped (§2.7). A failed one is remembered: later renders return the same error without decoding, until
the photo is reopened.

**Settled in the Phase 2 build (2026-12-08).**
- §2.6: a session holds one decode. (Until 2026-12-26 a `wb_preset` change decoded again.)
- §2.14: a non-RAW session previews with auto EV 0, no `exposure_target_ev` and no highlight desaturation, as export does. Grain uses the export's seed (from the file's BLAKE3), so `open` hashes the whole file.
- §3.2 `Stats.decodes` counts a failed first decode in `open`.
- Geometry on the GPU samples a map of source positions built on the CPU by `geometry::Mapper` (one Catmull-Rom sample in the shader); the map cache holds 3 maps (main, histogram, hover).

## 4. Failure modes

No error writes a file, touches an original or changes the document. `PreviewError` passes S02's `RenderError` codes
and S01's `E_PRESET_MISSING` through unchanged and adds `E_PREVIEW_MEMORY` (with `context`: `open` or `level`), `E_PREVIEW_SESSION` and `E_PREVIEW_SUPERSEDED`. `E_PREVIEW_GPU_LOST` is
a notice code only (§2.4).

| Code | When | The user sees | State left |
|---|---|---|---|
| `E_DECODE_UNSUPPORTED` | S02 §4, on `open` or a re-decode | "rawflow cannot open this kind of file or camera yet." | `open`: no session created. Re-decode: the error is returned and remembered (§3.3), the session is kept, the last good frame stays on screen with this message |
| `E_DECODE_CORRUPT` | S02 §4 | "This file is damaged or incomplete and could not be read." | as above |
| `E_RENDER_IO`, `E_RENDER_ENCODE` | S02 §4, on `render`, `histogram`, `hover` | S02 §4's text for the code | session open; the last good frame stays |
| `E_LUT_MISSING` | S02 §4, on `render`, `histogram`, `hover` | "The look file of preset `<ref>` is missing. Reinstall the preset." as a banner | session open; the last good frame stays |
| `E_PREVIEW_GPU_LOST` (notice, not returned) | device lost, or a shader or pipeline failure | "Using the slower preview (no graphics acceleration).", once per app start | whole engine on the CPU path until restart; the frame is returned from the CPU; document untouched |
| `E_PRESET_MISSING` (S01) | a `_doc` call whose document names a preset that is not installed | S01's text for the code | session open; the last good frame stays |
| `E_PICK_UNUSABLE` (S02) | `pick_white` at a spot with a channel mean < 1e-4 or > 0.98 | "That spot is too dark or too bright. Pick a grey area that is not clipped." | document unchanged |
| `E_PREVIEW_MEMORY`, `context = open` | `try_reserve` for a decoded image fails at `open` | the base thumbnail with "This photo is too large to preview." | no session created |
| `E_PREVIEW_MEMORY`, `context = level` | `try_reserve` for a level fails | "This photo is too large to preview at this zoom." | session open |
| `E_PREVIEW_SESSION` | unknown or closed session id; or an evicted session's file changed size or mtime | never shown (logged) | the UI opens the photo again |
| `E_PREVIEW_SUPERSEDED` | a request with a lower id than one accepted, or replaced in the waiting slot (§2.17) | never shown (S09 drops it) | none |
| (no code) | the model that finds people is missing or fails | nothing (logged); a mask left out for it is named in `Frame.skipped_masks` | render proceeds with no lift and without that mask |

## 5. Acceptance cases

Unless stated: auto EV 0, no preset, default `Params` (S02 §5 preface); "chart" = the S02 golden chart (256×128);
"6000×4000" = a synthetic linear RGB image of that size with gradients, noise and hard edges (as K1's synthetic input),
opened as a session; "within tolerance" = S02 §3.11 (per-channel max ≤ 2/255, mean ≤ 0.25/255); "CPU preview" = the
engine's CPU path. GPU cases skip with a logged notice when no adapter exists.

| Id | Case |
|---|---|
| S03-A1 | With `RAWFLOW_NO_GPU=1`, `Engine::new(true).backend()` is `Cpu { reason: "RAWFLOW_NO_GPU" }`, and its frame of the 6000×4000 image at `Fit`, viewport (1600, 1000), is within tolerance of the GPU engine's frame for the same request. |
| S03-A2 | The `--no-default-features` build: `Engine::new(true).backend()` is `Cpu { reason: "feature off" }`; `open` + `render` of the chart returns `Ok(Frame)` with `rgba.len() = width·height·4`. |
| S03-A3 | `Engine::new(false).backend()` is `Cpu { reason: "prefer_gpu false" }` on a machine with an adapter. |
| S03-A4 | With no usable adapter, `Engine::new(true).backend()` is `Cpu { reason: "no adapter" }`, and `open` + `render` of the chart succeed. |
| S03-A5 | UI: an app start with `Backend::Cpu` that also gets two `preview_notice` events with `E_PREVIEW_GPU_LOST` shows "Using the slower preview (no graphics acceleration)." exactly once; an app start with `Backend::Gpu` and no event shows it zero times. |
| S03-A6 | Opening a RAW and rendering it 10 times with different `exposure_ev` leaves `stats().decodes = 1`. |
| S03-A7 | 6000×4000 at `Fit`: viewport (800, 600) → frame 800×533; (1600, 1067) → 1600×1067; (5000, 3000) → 2304×1536; (400, 300) → 512×341. A 400×300 image at `Fit`, viewport (1600, 1000) → 400×300 (`s = 1`). |
| S03-A8 | RAW opened with `AsShot`; renders with `wb_preset` `AsShot`, `Tungsten`, `Tungsten`, then `Tungsten` + `exposure_ev = 1` leave `stats().decodes = 1`; `Tungsten` differs from `AsShot`, repeats itself, and `AsShot` afterwards gives the first frame again. A non-RAW ignores it. |
| S03-A9 | Open A, B, C (each 6000×4000, 288 MB as `f32` RGB; `decodes = 3`); render A; open D → `stats().held` = {A, C, D}; render B → `Ok(Frame)`, `decodes = 5`, `held` = {A, D, B}. With a 1.5 GiB budget and four 600 MB images opened in turn, `held` never holds more than 2 and always holds the active one. |
| S03-A10 | GPU: 6000×4000 at `Fit`, viewport (1600, 1067), gives a frame within tolerance of the CPU preview frame for each bundled preset. |
| S03-A11 | App: a 1600×1067 frame returned by `render` is drawn on the canvas with the same bytes (pixel read-back of the canvas equals `Frame.rgba`). |
| S03-A12 | CPU path, 6000×4000, viewport (1600, 1067), `Fit`: `dragging = true` returns 800×533; the next request with `dragging = false` returns 1600×1067. At `Ratio(1.0)`, viewport (800, 600): `dragging = true` returns 512×384. UI: after the last drag step the app sends a `dragging = false` request 150 ms later, and one on release. |
| S03-A13 | CPU path, `Fit`, viewport (800, 600): `dragging = true` returns long edge 512. GPU path, `Fit`, viewport (1600, 1067): `dragging = true` returns long edge 1600. |
| S03-A14 | While request 1 is in flight, requests 2, 3 and 4 arrive in that order: exactly two renders run; 1 and 4 return frames with those `request_id`s; 2 and 3 return `E_PREVIEW_SUPERSEDED`, and the UI shows no message. |
| S03-A15 | UI: after showing the frame of request 5, a frame of request 4 arriving later is not drawn; a frame whose `session` is not the active photo's is not drawn. |
| S03-A16 | GPU, 6000×4000, viewport (1600, 1000): the first `Fit` render makes `stats().uploads = 1`; 20 renders with different `exposure_ev` leave it 1; `Ratio(1.0)` makes it 2; a pan of `center` makes it 3. `Ratio(0.5)` keeps a 3000×2000 level; `Ratio(0.8)` (level 4800 > 4096) keeps no zoom level and downscales only the rectangle. |
| S03-A17 | 6000×4000 (r = 26, margin 39 + 62 = 101), no geometry edits, `nr.color = 100`, `clarity = 50`, `sharpen.amount = 100`, `sharpen.radius = 3.0` (k = 9), `vignette = −50`, `grain.amount = 50`, a hard edge crossing pixel (2600, 1700); `Ratio(1.0)`, viewport (800, 600), center (0.5, 0.5): the 800×600 frame equals pixels x 2600..3400, y 1700..2300 of the CPU export of the same document within tolerance, and frame pixel (0, 0) differs from export pixel (2600, 1700) by ≤ 2/255 per channel. Run on both backends. |
| S03-A18 | A 12000×9000 (108 MP) image at `Ratio(1.0)`, viewport (1600, 1000), returns a 1600×1000 frame; the uploaded texture is at most 1600 + 1000 + 2·(60 + 13 + 62) pixels on each side (r = 60, `nr` reach 62). |
| S03-A19 | `before = true` gives the same bytes as `before = false` with `params` set to the "before" document's (S05); a split view shows both frames side by side. |
| S03-A20 | GPU path, failpoint `preview.gpu_fail` on: that `render` returns `Ok(Frame)` with `backend = Cpu { reason: "gpu lost" }`, within tolerance of the GPU frame of the same request made before; `backend()` then returns `Cpu { reason: "gpu lost" }`; a session opened afterwards renders with `Cpu` and makes no GPU call; one `preview_notice` with `E_PREVIEW_GPU_LOST` is sent; the document file's BLAKE3 is unchanged. |
| S03-A21 | A uniform image whose frame is (118, 118, 118) everywhere: `histogram` gives `r[118] = g[118] = b[118] = luma[118] =` the pixel count of the histogram render, every other bin 0. |
| S03-A22 | UI: during a 10-step drag the GPU-path app asks for 10 histograms; the CPU-path app asks for none during it and one 150 ms after the last step. |
| S03-A23 | A ramp image whose overlay-off frame holds every value 0..255: with `clip_highlights` only, exactly the pixels with any channel ≥ 254 differ from the overlay-off frame and are (255, 0, 0, 255); with `clip_shadows` only, exactly those with all channels ≤ 1 differ and are (0, 0, 255, 255); with both, the union differs. A 6000×4000 image of value 100 with one pixel at 255, at `Ratio(1.0)` with that pixel in view: the overlay marks it. |
| S03-A24 | After renders with both clipping switches on, an S08 export of the same document is byte-identical to one made with both off, and `histogram` output is identical too. |
| S03-A25 | `hover(session, 7, …)` with a preset returns a frame with `request_id = 7`, `kind = Hover`, long edge 320, within tolerance of the CPU preview of the same `Params` + preset at `s = 320 / out_long`. Hovers 8, 9, 10 sent while 7 is in flight: 10 returns a frame, 8 and 9 return `E_PREVIEW_SUPERSEDED`. |
| S03-A26 | UI: switching to a photo shows its base thumbnail (S04) before the first `Frame` arrives, then replaces it with the first `Frame`. |
| S03-A27 | GPU vs CPU preview within tolerance, at `s = 1`: the chart with separately rotate 90, `flip_h`, straighten 5°, crop `[0.25, 0.25, 0.5, 0.5]`; a RAW fixture with camera knots and `distortion = true`; and a hard-edged chart from that camera with all five at once. With no adapter the test passes and logs the skip. |
| S03-A28 | The Phase 1 slice measures p95 for each §3.5 budget and records the numbers as measured in `docs/spikes.md` beside K1; no test asserts them. |
| S03-A29 | `open` of a HEIC file returns `E_DECODE_UNSUPPORTED`, of a truncated JPEG `E_DECODE_CORRUPT`; no session is created and the original's BLAKE3 is unchanged. |
| S03-A30 | `render` with a look whose LUT file is absent returns `E_LUT_MISSING`; the session still renders when the look is `None`; UI: the last good frame stays with the message as a banner. |
| S03-A31 | Failpoint `preview.alloc_fail` at `open`: `E_PREVIEW_MEMORY` with `context = open`, no session; UI shows the base thumbnail with "This photo is too large to preview." At the level allocation of `Ratio(0.5)` on 6000×4000: `E_PREVIEW_MEMORY` with `context = level`, UI shows "This photo is too large to preview at this zoom.", and a later `Fit` render of the session succeeds. |
| S03-A32 | `render` after `close(session)` and with a never-issued id each return `E_PREVIEW_SESSION`; UI: no message, the photo is opened again. |
| S03-A33 | UI: after a `wb_preset` change the photo shows a spinner until the frame answering that change is drawn, and none after it. |
| S03-A34 | RAW with `auto_wb = full` and auto EV: the `Fit` frame at viewport (800, 600) and the `Ratio(1.0)` frame at the centre each match the same rectangle of the CPU preview at `s = 1` fed the auto EV and WB gains measured at `open` on the full decoded image, within tolerance (the `Fit` frame against a CPU render at the same `Fit` scale: the full decode box-downscaled, then developed with those gains). |
| S03-A35 | S03-A17 repeated on a RAW fixture with camera knots, `distortion = true` and straighten 5°: the region frame is within tolerance of the same rectangle of the CPU export (geometry included), edge pixel included. |
| S03-A36 | 6000×4000, `Ratio(1.0)`, viewport (800, 600), `center = (0.99, 0.99)`: the frame is the bottom-right 800×600 pixels of the output (centre clamped). |
| S03-A37 | A RAW whose file is replaced after the open by one that cannot be read: renders with `Tungsten` and `Shade` still give their frames, equal to those before, and `decodes` does not rise. |
| S03-A38 | 6000×4000, viewport (800, 600): `Fit` → 800×533 whole output; `Fill` → 800×600 visible part (`s = 0.15`); `Ratio(0.5)` → 800×600 visible part at `s = 0.5`; `Ratio(1.0)` → 800×600; `Ratio(2.0)` → 400×300 at `s = 1`; a crop of 600×400 at `Ratio(1.0)` → 600×400. |
| S03-A39 | `Frame.ms` is > 0 and below the wall time of the `render` call measured by the test; `Frame.session` is the session passed and `Frame.kind = Main`. |
| S03-A40 | A RAW with `subject_lift = 1` and no subject model available: `render` returns `Ok(Frame)` equal to the frame with `subject_lift = 0`, and one log line records the mask failure. |
| S03-A41 | Open A, B, C, D (A evicted); change A's file mtime; `render` on A returns `E_PREVIEW_SESSION` and `decodes` does not rise. |
| S03-A42 | `render_doc` with a document naming an installed preset gives the same bytes as `render` with the `Params` that `resolve` returns for that document and preset; `histogram_doc` likewise equals `histogram`. |
| S03-A43 | Requests 4 then 3 arrive in that order with nothing in flight: 3 returns `E_PREVIEW_SUPERSEDED` at once and 4's frame is the last one returned. `hover` id 1 after `render` id 10 is accepted. |
| S03-A44 | `hover_doc(session, 3, doc, p)`, `p` the id of a bundled preset, gives the same bytes as `hover(session, 3, …)` with the `Params` resolved from `doc` with `p` applied at strength 1.0 as S05's apply-preset writes it. |
| S03-A45 | `render_doc` with a document naming a preset that is not installed returns `E_PRESET_MISSING`; the session still renders a document with no preset; UI: the last good frame stays. |
| S03-A46 | `pick_white(session, doc, 0.25, 0.1)` with `rotate = 90` returns the same value as S02's `pick_white` at `view_to_source(0.25, 0.1)` = `(0.1, 0.75)` on the decoded image; on a spot whose channel mean is 0.99 it returns `E_PICK_UNUSABLE`. |
| S03-A47 | `explain_doc(session, 1, doc, Fit { w: 480, h: 320 })` returns a `Frame` with `kind = Explain` (long edge at least 512, as every `Fit` level; the pane scales it down; it is rendered on the CPU and neither kept as the session's `Fit` level nor uploaded) equal to `render_doc` of the same document at `Fit` with viewport (480, 320); with a `Main` render in flight, an `explain_doc` call does not cancel it and the session's cached zoom level is unchanged after; `Crop1to1 { w: 240, h: 160 }` equals S02 `develop_region` of the centre 240×160 output pixels at `s = 1`; two `explain_doc` calls with ids 2 then 3 make 2 return `E_PREVIEW_SUPERSEDED` while a `hover` in flight is untouched. |
| S03-A48 | 12 concurrent `open`s of one file through a gate of 2 decode permits: every open takes a permit and at most 2 are held at once. With 1 permit, `stats().held` has at most 2 entries when each decode starts. |
| S03-A49 | Budget 4 decodes, A, B, C open: opening D drops A before D decodes (`held` = {B, C} when the decode starts). Budget 2.5 decodes, A, B open: opening C drops A before C decodes. Budget 2.5 decodes, A, B, C opened (A dropped): a render of A drops B before A decodes again, `held` = {C, A}. Budget 3 decodes, two open: opening a 4-decode image returns `E_PREVIEW_MEMORY` and `held` is unchanged. `render::decoded_px` gives a raster's header size and `None` for an unreadable file. |
| S03-A50 | Budget 2.5 decodes, A, B open: a 0.75 render of B (level 0.56 of a decode) drops A in that render; with the budget at 1.3 decodes a second 0.75 render of B returns the frame and B keeps no zoom level. |
| S03-A51 | After a `Fit` and a 0.5 render, a histogram and a hover leave the two levels as they were, and the histogram equals that of a fresh session with no levels. |
| S03-A52 | A 6000×4000 image with straighten 10° rendered with `uncropped` at `Fit` 800×600: the frame has the aspect of the bounding canvas, its four corner pixels are `[0, 0, 0, 0]` (also with both clipping overlays on), the centre has alpha 255 and no alpha is other than 0 or 255; the document's histogram is the same before and after; with lens knots the corners stay transparent. GPU half: with rotate 90, `flip_h`, straighten 10° and lens knots, the GPU frame equals the CPU frame in alpha byte for byte and is within max 2/255 and mean 0.25/255 in RGB (skip `gpu` without an adapter). |
| S03-A53 | `engine.crop_frame` equals `geometry::crop_space` and `edit::crop_ratios` of the session's decode; an unknown session gives `E_PREVIEW_SESSION`. |
| S03-A54 | `engine.faces` on a synthetic image with no faces returns an empty list; an unknown session gives `E_PREVIEW_SESSION`. |
| S03-A55 | A decode with negative values, as shot, equals the same decode clamped at 0, at 0.5 and 1:1, with and without a heal spot; with `Tungsten` it does not; switching to a preset and back reuses no level, patched copy or upload of the other kind. |
| S03-A56 | A RAW with `subject_lift = 1`: after a render at +3 EV, target +1 and Tungsten, frames at three other edits equal a fresh session's byte for byte and the export within S02's tolerance. Skip `model`, `samples`. |
| S03-A57 | A session opened without the subject model lifts the next frame once the model is installed, without a reopen. Skip `model`. |
| S03-A58 | A decode dropped from memory fails when it is decoded again: the next render returns the same error and `decodes` does not rise, although the file would decode by then. |
| S03-A59 | A coloured patch off the centre, `optics.distortion_amount` −100, −40, 0, 40, 100, with and without camera knots and a crop: in the 1:1 frame the patch lies within 1 px of the place `retouch_marks` gives for it, `retouch_point` there gives the decoded place back within 0.5 px, and `pick_white` there gives the same gains every time. Beside, above and diagonally off the centre, at −100, 0 and 100, the circle of the mark's `r` has the area of the output pixels that map into the spot, within 5 %. |
| S03-A60 | Strokes added, grown, taken back, erased and changed one after the other, and a brush taken away from another: each kept grid equals a fresh one bit for bit; a slider keeps the grid, a range makes a new one, an empty list leaves 0 bytes. |
| S03-A61 | GPU vs CPU preview within tolerance, and at `s = 1` the CPU preview equal to the export: gradient, ellipse, brush with an erased stroke, a mask over everything, both ranges; each of the nine sliders at both ends on top of the photo's own; eight masks alone, with `nr` and straightened. Eight masks with `nr` on 3000×2000 at `Fit` and off centre at 1:1, plain and turned with the lens on, with and without `show_mask`. |
| S03-A62 | GPU, eight masks: the first frame sends 8 grids, a slider and `amount` none, a changed gradient 1 also when it sorts elsewhere; another photo's masks are not mixed up; with no mask 0 bytes, and the passes are the same with and without. |
| S03-A63 | One open RAW with a brightness range: the CPU preview equals the export (max ≤ 1) after changes of exposure and `temp` and to a preset with an exposure target and back. |
| S03-A64 | `show_mask` on a mask that is off and has every slider at 0: at sampled pixels of a straightened, turned, cropped black and white frame with the lens on, cropped and `uncropped`, the tint is that of the weight at the place `retouch_point` gives; the clipping marks are the same pixels as without; a number past the list shows nothing. |
| S03-A65 | An inverted sky mask beside an ellipse: the frame is the one of the ellipse alone, also with `show_mask` on the sky, and `skipped_masks` names it with `no_model`. |
| S03-A66 | A people mask with a made-up answer of the model: GPU within 2 of the CPU; "no person found" named; the held bytes are the decode plus each grid, the tones, the brush and the people, also after a `before` frame, and fall when the masks go. |
| S03-A67 | Failpoint `preview.find_people` holds the model: `crop_frame` and a hover of the same photo return meanwhile. A model that then cannot be loaded gives the frame without the mask, named. |
| S03-A68 | On a straightened, turned, mirrored, cropped photo with perspective and lens, cropped and `uncropped`: a gradient stored from `local_points` at places on the frame and up to 0.6 beside each side comes back from `local_marks` within half a pixel. |
| S03-A69 | `local_points` reads the brightness and hue of S02 §3.3c whatever the exposure; none off the photo, no hue on grey, and always numbers in −1..2, also past a perspective's horizon. |
| S03-A70 | `local_new` for a photo held level, upright and turned: the marks of Linear and Radial are where §2.28 says. Sky equals Linear plus the range of the bright third at the shown top. People is the installed model's id. Nothing but the decode is kept. |
| S03-A71 | With a made-up answer of the face detector, as shot and at a `wb_preset`: the preview's auto EV equals the export's to the bit, the frames agree within 1, and the exposure the masks see is not held back. |
| S03-A72 | On three real photos: a face that washed out gets 0.5 to 1.5 EV less; a face in shade and a photo without one keep the measured EV; preview and export agree. |

## 6. Non-goals

- Display colour management beyond sRGB; soft proof; HDR output; video.
- Tiled or progressive loading of huge images (the rectangle model bounds every texture, §3.3).
- Caching rendered frames on disk.
- The direct-surface route (a `wgpu` surface under a transparent webview): not specified for building (Q10).
- Export, CLI and goldens (S02 CPU reference); IPC wrapping and request scheduling (S09); the failpoint mechanism (S11).

## 7. Open questions

| # | Question | Owner | Default applied in this sheet |
|---|---|---|---|
| Q5 | The half-scale CPU drag cost, the per-frame 512 px histogram render and a 2560 `Fit` frame are unmeasured (K1 and K2 used 1600×1067 only). K2's window was 3024 physical pixels wide, so the owner's `Fit` frame may be above 1600. | Phase 1 slice | the budgets of §3.5 and the scales of §3.3 as written; measured and recorded with S03-A28 |
| Q10 | The direct-surface route stays an option until (a) the owner sees the surface under the HTML (`surface-hold`, K2 (a)) and (b) a build with `macOSPrivateApi` passes notarisation. Mac App Store rules do not matter: distribution is outside the store (blueprint §7). | owner | not built; frames go over the K2 (b) buffer route (§2.15) |
| Q14 | "No intermediate stage is cached" rests on K1's four stand-in steps at 1600×1067. The real chain may cost more. | Phase 1 slice | no cache; revise if the measured real chain misses §3.5 |
| Q15 | The histogram comes from its own 512 px render, not the displayed buffer as the blueprint's wording has it, because the displayed frame may be part of the image and may carry overlays. | owner | own render (§2.19) |
| Q16 | Above a 2560 px viewport long edge, `Fit` and `Fill` frames are below display density (the clamp of §3.3). | Phase 1 slice | keep the clamp; raise it if the measured cost at 2560 leaves room |
