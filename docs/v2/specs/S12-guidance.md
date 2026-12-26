# S12 — Guidance, upscaling and extras

> Status: accepted (2026-12-08). Types, functions and codes are S01–S10's, except what this
> sheet adds: the text file (§3.1), `upscale::*` and its types (§3.2–3.3), `auto::FRAGMENTS` and `auto::reason_parts`
> (§3.1), the manifest (§3.4), the sidecar (§3.5) and the five `E_UPSCALE_*` codes (§4). It cites as existing the
> parallel amendments: S03 `engine.explain_doc` (`Frame.kind = Explain`), S09 `preview_explain`, the S09 §3.8 row for
> `upscale_run`, S08's `exports.enlarge` and `ExportMeta.enlarge`. The text
> itself is in `docs/v2/guidance-text.md`.

## 1. Purpose

Fix the learning-mode text and tips, explained auto, the upscale feature (tier M, built in Phase 7) and a short,
ordered spec for each N-tier item so that the design does not block it.

## 2. Behaviour

### 2.1 Learning mode (blueprint §3.2a item 3)

1. **One text file**, shipped in Phase 3 as `app/src/text/en.json`, keyed by S10 §2.2 control id plus `tip.*`, `help.*`,
   `auto.*` and `upscale.*` keys. Its content is written now in `docs/v2/guidance-text.md` (one table per group, the
   same keys; Phase 3 converts it; columns marked "documentation" are not converted). Composite controls (`curve`,
   `basic.hsl`, `basic.split_tone`) have one entry each, plus one entry per HSL tab. Per control: `label` (the standard
   term, as S10 §2.2), `sentence` (one, basic English, ≤ 20 words), `example` (one), `push` (the two values the "?"
   before/after uses). Every S10 §2.2 control id and `strength` has an entry; `auto` has no `push` (item 3).
2. **Help line** under the filmstrip. Priority, highest first: an error (S09 §3.4 help-line surface) > the Auto reason
   > the hovered control's text (`label: sentence Example: example`) > a tip. The Auto reason holds the help line for
   8 s after Auto, or until the next hover (S05-A25: it is in the help line once, right after Auto). Control text and
   tips show only while `learning_mode` is true.
3. **"?"** on each control except `auto` (only while `learning_mode` is true): the same text plus two renders of the
   user's photo, each a copy of the current document with that control set to one `push` value. The copy is never
   committed, never enters history and is never saved. Rules for the renders:
   - They come from one S03 `engine.explain_pair_doc(session, request_id, &EditDoc, control, tab)` call (api
     `preview_explain_pair`), which draws both with `explain_doc`'s rules: `ExplainView` = Fit into 480×320 centred at
     (0.5, 0.5). `Frame.kind = Explain` runs in its own latest-wins lane per (session, kind) and never
     changes the session's cached zoom level; a main render never cancels an Explain render. If the pair is superseded
     within its own lane (it is never half-drawn), both panes show `help.updating` ("Updating…") and it asks again
     once the main lane is idle.
   - `detail.*` and `effects.grain.*` instead render a 1:1 crop of 240×160 at the photo's centre on the CPU with S02
     `develop_region`, because a fitted render skips kernels below 0.3 px (S02 §2 item 6).
   - A companion value ("with" in the text file) is set when that field's total over the preset (S10 §2.2a `shown`)
     is 0 (`detail.sharpen.radius`, `.masking`, `effects.grain.size`), so the two renders differ; its own value is
     `with − offset`, clamped to its own range, so the total is the "with" value.
   - Captions: a single-field control (`add` or `replace`, S10 §2.2a) is captioned with that field's total in each
     document (what the render uses over the preset), not the push value.
   - Core makes both documents and both renders: `edit::explain_plan(doc, control, tab)` (the `edit_explain_plan`
     command) and `engine.explain_pair_doc` (the `preview_explain_pair` command). Front ends only lay the result out.
   - `basic.hsl`: the push applies to the open tab's field for all eight hues; `curve`: to `curve.luma`; `wb_picker`:
     to `basic.wb_pick`.
   - **No visible change:** when the two renders, quantised (`quantize8`), differ by at most 2/255 in every channel
     (a RAW-only field on a JPEG, `strength` with no preset, no lens data), the "?" shows the text and
     `help.no_change` ("No visible change on this photo.") with no renders. `explain_pair_doc` signals this by
     returning one frame instead of two.
   - `auto` has no "?": its explanation is S10's "Why this look" (§2.2).
4. **Tips.** One line, rule-based on data the app already has: the S03 luma histogram of the current document (`N` =
   sum of `luma`) and S04 metadata. Each tip has an id, a trigger, a text and "Don't show again". Texts are in the text
   file (`tip.*`); triggers are in code, in integer arithmetic:
   - `tip.highlights_clipped`: `200 × luma[255] > N` (more than 0.5 %) → Highlights;
   - `tip.shadows_clipped`: `200 × luma[0] > N` (the same threshold, added by this sheet) → Shadows;
   - `tip.dark_photo`: median bin `b` (smallest `b` with `2 × (luma[0] + … + luma[b]) ≥ N`) has `b ≤ 50`
     (`b / 255 < 0.2`) → Exposure;
   - `tip.high_iso_noise`: EXIF ISO ≥ 3200 and resolved `detail.nr.luma` = 0 → Noise reduction.
   - Evaluated once per photo when its first histogram after opening arrives; when several trigger, the first in the
     order above wins.
   - Caps: at most one tip on screen, at most one per photo, at most 3 per run (app start to quit). A tip counts toward
     the 3-per-run cap only once it has been visible for ≥ 1 s. A tip goes when the user closes it, chooses "Don't show
     again" or opens another photo; it does not return for that photo in the run.
   - The tip text names the control's path ("Detail › More › Noise reduction, luminance"). When the named control is
     hidden (behind a closed "More" or hidden by the user, S10 §2.4), the tip adds a `tip.show_it` ("Show it") button
     that opens that group's "More".
   - Dismissed ids are stored in local setting `tips_dismissed` (S09 §3.7); a dismissed id never triggers again.
5. **Learning mode off** hides the control text in the help line, every "?" and every tip (tips are not evaluated).
   The help line itself stays as the surface for errors and the Auto reason (item 2); see §7 Q3.

### 2.2 Explained auto

`auto.rs`'s reason string (stored per photo by S05 item 13) is kept for good in S10's "Why this look", whatever the
learning mode, and is in the help line once right after Auto (§2.1 item 2). "Why this look" shows the plain-English
text of each part. Parts are found by `auto::reason_parts` (§3.1), splitting the string as `decide` builds it (auto.rs
267–276): the preset part anchored on `^(.*?) (\d+)% — `; facts after ` · ` split by `, ` (`{n} mm`, `ISO {n}`); the
whys in between, matched left to right against core's `auto::FRAGMENTS` (fragment → text key; longest first, so
`flash, white balance as shot` stays one part), then the pattern `{scene} ({p}%)`. A fixed fragment followed by
` ({p}%)` shows its text with ` ({p}%)` kept as written. A part that matches nothing is shown as it is. The text file
holds only the text for each `auto.*` key. No change to `decide`.

### 2.3 Upscale (blueprint §3.6b; notes from the owner's Backlot tools)

1. **Entry points.** S08's Enlarge hook calls `upscale::enlarge(&Frame32, &EnlargeSpec) -> Result<Frame32,
   UpscaleError>`; S08's `plan` and the dialog call `upscale::output_size` first. The standalone action (S10
   "Upscale…" dialog, CLI `rawflow upscale`) calls `upscale::run_file` (§3.3). It renders the library's current
   document for that photo (S02 `render::frame`; no S08 resize); a path not in the library uses the default document
   (no edit). The CLI does the same: it opens the library and gets S01's `E_LIBRARY_BUSY` while another process holds
   it. Output: JPEG quality 90 with an sRGB ICC profile (S08's encoder); metadata follows `export_settings.metadata`
   (S08 rules, GPS included).
2. **Destination.** `dest_dir` is chosen in the dialog plugin; default the local `export_dest`; a `dest_dir` inside
   `<data_dir>` → `E_ARG` (S09 §3.8). A file written into a library folder is a normal photo on the next scan and
   syncs as an original.
3. **Names and writing.** The name is S08's `-up2` / `-up4` / `-up<long>` suffix on the source stem. It never writes
   over an existing file: when the image name or its `.json` sidecar name is taken, `-2`, `-3`, … is added before the
   extension (added by this sheet). `run_file` takes S08's lock `<dest_dir>/.rawflow-export.lock` (busy →
   `E_EXPORT_BUSY`) for the whole write; at start it removes only `*.rawflow-tmp` files whose run id it recorded in its
   own `.json` sidecar, and any sidecar that has no image; it never deletes a tmp file by pattern (S08 item 11). Each file is written to `<target>.<run id>.rawflow-tmp`, then
   `std::fs::hard_link(tmp, target)` (fails if the target exists), then the tmp is removed. The sidecar is written
   first, then the image.
4. **Spec and size.** `EnlargeSpec { size: Factor(2|4) | LongEdge(u32), method: Standard | Model(Role) }`; `Role` =
   `Fast`, `Detailed`, `Faithful`. `upscale::output_size(w, h, &EnlargeSpec)` (pure): `Factor(f)` → `w·f × h·f`;
   `LongEdge(L)` → long edge `L`, short edge `round(short · L / long)` (half away from zero). `Factor(3)` or any other
   factor → `E_ARG`; `L > 4 ×` the input long edge → `E_ARG`. `L ≤` the input long edge: no enlarge for that photo
   (`(w, h)` returned, frame unchanged, no `-up` suffix, the report says "already large enough"); that photo is exported exactly as with `enlarge = None`
   (S08 §2 item 3): its `exports` row and "already done" key carry `enlarge` NULL.
5. **Colour domain.** The frame is S02's display-encoded (sRGB) `Frame32`: at S08's hook after resize, before
   quantise; in `run_file` the output of `render::frame`. Every step below works in that domain; nothing converts to
   linear.
6. **Standard.** Lanczos-3 resample (separable, `sinc(x)·sinc(x/3)` for `|x| < 3`, coordinates clamped, taps summed in a
   fixed order) of the encoded float frame to the output size (unlike S02's resize, which works in linear light), then unsharp mask on
   encoded luma `Y` (S02 §3.1): radius (Gaussian σ) 0.8 × factor px (`LongEdge`: factor = output long / input long),
   `D = Y − blur(Y)`, `v += 0.8·D` on R, G, B where `|D| > 3/255`, else unchanged; result clamped 0..1. Always
   available, no download.
7. **Model path.** The frame is clamped to 0..1 (already sRGB-encoded, which is what these models are trained on).
   Input tiles are the model's fixed input size `t` from the manifest (128 px for the Real-ESRGAN ONNX files of K6;
   256 px for a model without a fixed size); neighbours overlap by `t/8` px; the last tile in a row or column is moved back
   to end at the edge. An input smaller than a tile is edge-padded to `t`, then the output cropped. Per tile:
   - run the model at its native 4× (`ModelProvider::run4x`); resample that tile's 4× output with Lanczos-3 to the
     target scale `s` = output / input;
   - add it into an output-size accumulator at integer offset `round(x·s)` (`x` = the tile's input origin, per axis)
     and add matching weights. The weight is a linear feather ramp `round(32·s)` output px wide over each overlap (a
     box average leaves a faint seam on gradients); a moved-back last tile ramps over its actual overlap width;
   - at the end divide by the summed weights; output clamped 0..1.
   Peak memory = output px × 16 B (accumulator plus weights) + input px × 12 B + one tile's 4× buffer
   (1024 × 1024 × 12 B). All of it is reserved with `try_reserve` before the first tile; failure → `E_UPSCALE_MEMORY`.
8. **Cap.** Output ≤ 200 MP and long edge ≤ 20,000 px (equal passes), else `E_UPSCALE_TOO_LARGE`, from
   `output_size` before any model call, allocation or write. In an export, photos over the cap are skipped in the plan
   with `E_UPSCALE_TOO_LARGE`, before the run; errors raised during a run go to S08's per-photo "show details".
9. **Models.** A manifest `models/upscale.json` (§3.4) shipped with the app. The first use of a role whose file is not
   in app data (`<data_dir>/models/upscale/<name>.onnx`) shows its size and licence (with a link to `licence_url`),
   both from `models()`, and asks; nothing downloads without a yes (CLI: `--yes`, as `rawflow models fetch`). The
   download reuses the `scene::fetch_model` pattern (`.part` file, hash while streaming, size and hash check, rename)
   but checks SHA-256, as the manifest gives. The file is SHA-256-checked again when first loaded in a run. A build
   without ONNX Runtime (the `clip` feature today) can only run Standard: model methods show `upscale.no_runtime`
   ("This build has no AI models. Choose Standard.") and `upscale_fetch` returns `E_UPSCALE_NO_MODEL` before any
   request. Concrete model per role is `OPEN` until spike K6 (§7 Q1). Not offered: anime / illustration and
   face-restoration models.
10. **Record.** Export: S08's `exports.enlarge` (§3.5), the string S08's Pending/Repeat comparison uses. Standalone:
    a `<output>.json` sidecar (§3.5) with model name, model SHA-256 and rawflow version.
11. **Honesty.** Each AI method shows `upscale.honesty` ("This model invents plausible detail.") beside its choice.
    Model cards (what it is, download size, speed on this machine, best for, avoid for) are the `upscale.*` entries.
    Speed is seconds per output megapixel of the last run of that method in this app run; before one,
    `upscale.speed_unmeasured`.

### 2.4 N-tier items (blueprint §3.1 order; ship if appetite allows; reserved, not built)

S01 §3.2: N-tier fields need a new document version, so every edit field below is a proposed name for that version
(S01 owns the number and the final name), never added to v2. Where an accepted sheet already names the thing, its
name is used; where the owning sheet gives no name, the name is `OPEN`.

1. **Auto-level** — finds the horizon or main vertical lines and sets `geometry.straighten` (S01, S02 §3.9); no new field, a core function `geometry::auto_level(linear) -> f32` (reserved). Rule: it only writes the existing field, within −45..45.
2. **Perspective** — corrects converging verticals and horizontals; extends S02 stage 5. Reserved fields `geometry.perspective_v`, `.perspective_h` (−100..100, default 0). Rule: stage 5 keeps one resample through `output_to_source`, so a perspective term is one more composed map.
3. **3-way colour grading** — separate colour wheels for shadows, midtones and highlights; extends `basic.split_tone` (S02 §3.6). Reserved op `grading` with `shadows`, `midtones`, `highlights`, each `{hue, sat, lum}`. Rule: split tone stays as it is; grading is a new stage-4 step skipped at neutral.
4. **B&W mix** — sets how bright each colour becomes in black and white; extends `basic.monochrome` (S02 §3.3). Reserved field `basic.bw_mix.<hue>` (S01's eight hues, −100..100). Rule: the v1 mix (`0.35R + 0.5G + 0.15B`) stays the neutral, so v1 bytes hold.
5. **Texture** — contrast in fine detail only, between sharpening and clarity; extends `detail` (S02 stage 4). Reserved field `detail.texture` (−100..100). Rule: new kernels follow S02 §2 item 6 (scaled, skipped below 0.3 px).
6. **Dehaze** — removes or adds haze by estimating its colour and depth; stage 2 or 3 of S02, `OPEN` which. Reserved field `detail.dehaze` (−100..100). Rule: the working space of each stage is stated in S02 §2 item 7, so placing it later changes no op.
7. **Glow** — a soft bloom around bright areas; extends `effects` (S02 stage 4). Reserved field `effects.glow` (0..100). Rule: skipped at neutral, no `PIPELINE_VERSION` rise (S02 §2 item 4).
8. **Lensfun profiles** — distortion, vignetting and chromatic aberration from the Lensfun database for any lens; extends `optics` (S02 stage 5, v1 `lens.rs`). Reserved field `optics.profile` (string, `OPEN` format). Rule: `optics.distortion` stays the switch; the Sony knots stay the fallback; the database's licence is read at the primary source first.
9. **Named snapshots** — save a named copy of the edit to return to; a UI over S01's existing `Library::snapshot(hash, label)` and S05's `snapshot` history label (S05 §6 leaves the UI out). No new field or op. Rule: a snapshot is a pinned `EditDoc` entry, so S01 validation applies unchanged.
10. **Match exposure / WB to a reference** — sets the selected photos' exposure and white balance to look like one chosen photo; extends S05's batch (`commit_batch`). No new field: it writes `basic.exposure_ev`, `basic.temp`, `basic.tint`. Rule: it is one batch commit, undoable as S05 says.
11. **Match look** — copies the overall colour and tone of a reference photo; extends S05 and the S03 histogram. Fields `OPEN` (curves or `grading`). Rule: writes only existing or reserved fields; no hidden state.
12. **Colour labels** — red, yellow, green, blue, purple tags in the library; extends S04's photo table (S04 item 21: "tier N, not specified"). Name `OPEN` (S04 owns the library schema). Rule: additive column, like S08's `exports` columns.
13. **Recipe-card image** — a shareable picture of a preset's settings with a thumbnail; extends S06 sharing. Name `OPEN` (S06). Rule: built from the S06 share code, so the card always matches the preset.
14. **8-bit TIFF/PNG and WebP export** — extends S08's `format` (S08 §6 lists them as tier N; S08-A51 refuses `--format webp` and `tiff8` today). Value names `OPEN` (S08 owns `format`); the CLI words `tiff8`, `png8`, `webp` fit S08-A51. Rule: S08's quantise-once rule; `quantize8` already exists.
15. **Watermark** — text or image stamped on exports; extends `ExportSettings` (S08 §3.1). Name `OPEN` (S08 owns the settings). Rule: applied after the Enlarge hook, before quantise, never to the edit document.
16. **Output sharpening** — a choice of sharpening for screen or print on export; extends S08 (§2.3 has one fixed, mild sharpening for shrunk photos). Name `OPEN` (S08). Rule: works in the same encoded domain as Standard (§2.3) and reuses its unsharp mask.
17. **Before/after image** — exports one image with the original and the edit side by side; extends S08 with a second `render::frame` of the empty document. Name `OPEN` (S08). Rule: a new file name suffix, never replacing a normal export.
18. **Histogram coaching** — explains the histogram in one line ("most of the photo is dark"); extends this sheet's tips with `tip.*` ids on the same S03 histogram. Rule: new tips obey the caps of §2.1 item 4.
19. **Colour-blind aids** — clipping overlays and badges that do not rely on red versus green; extends S03 §2 item 20 (today fixed red (255, 0, 0) for highlights and blue (0, 0, 255) for shadows) and S10. Name `OPEN` (S03, S10). Rule: the overlay is never part of an export or the histogram (S03-A24), so changing its colours or adding a pattern changes no output bytes.

## 3. Data and API contract

### 3.1 Text file (`app/src/text/en.json`, JSON) and auto parts

| Item | Contract |
|---|---|
| Top level | `{ "text_v": 1, "lang": "en", "text": { key → entry } }` |
| Control entry (key = S10 §2.2 id or `strength`) | `label`, `sentence`, `example`: non-empty strings; `push` (absent for `auto` only): array of 2 values of the field's S01 type and range, not equal; `with`: optional object field → value |
| `push` special rows | `strength`: S01 §3.1 range 0..1.5; `curve`: two `curve.luma` point lists (S01 rules); `basic.hsl`: two numbers in −100..100 for the open tab's field; `basic.split_tone`: two objects of `basic.split_tone` fields; `wb_picker`: two `basic.wb_pick` values. The validation test checks these by their stated field |
| HSL tab entry (`basic.hsl.tab_hue`, `_saturation`, `_luminance`) | `label`, `sentence`, `example` |
| `tip.*`, `help.*` | `text`. Trigger in code (§2.1 item 4), not in the file. `tip.dont_show_again`, `tip.show_it` are buttons; `help.no_change`, `help.updating` are "?" texts |
| `auto.*` | `text` only; the fragment → key map is core's `auto::FRAGMENTS: &[(&str, &str)]`; the fragment ", people in shadow lifted ~+N.N EV" has no key and is shown as written |
| `upscale.<method>` | `label`, `what`, `size`, `speed`, `best_for`, `avoid_for`; `size` and `speed` are runtime templates (`{size_mb}`, `{s_per_mp}`). `upscale.honesty`, `upscale.speed_unmeasured`, `upscale.no_runtime`: `text`; `upscale.download_prompt`: `text`, a runtime template with `{name}`, `{size_mb}`, `{licence}` |
| Validation test (`app/src/text/en.test.ts`, CI) | every S10 §2.2 id, `strength`, the three HSL tabs, the four tips, the two tip buttons, the two `help.*` texts, the four methods and the four `upscale.*` texts present with every field non-empty (`size`, `speed` excluded); the file's `auto.*` keys equal the key set of `auto::FRAGMENTS` plus `auto.preset`, `auto.scene`, `auto.no_scene`, `auto.rules_only`, `auto.focal`, `auto.iso` (exported to `app/src/bindings/` by `cargo test -p rawflow-app export_bindings`, S09 §2 item 3, so the CI bindings diff covers it); no other key; `sentence` ≤ 20 words; `push` inside S01 ranges (control id → S01 field from S10 §2.2; special rows as above) |
| `auto::reason_parts(reason: &str) -> Vec<(String, Vec<String>)>` | pure, core: (key or `""`, filled values) per part, §2.2 |

### 3.2 Types

| Type | Definition |
|---|---|
| `EnlargeSpec` | `{ size: EnlargeSize, method: Method }`; `EnlargeSize = Factor(u8) \| LongEdge(u32)` (factor 2 or 4, §2.3 item 4); `Method = Standard \| Model(Role)` |
| `Role` | `Fast \| Detailed \| Faithful`; JSON `fast`, `detailed`, `faithful` |
| `UpscaleError` | the seventh error enum (listed in S09 §3.3): `NoModel(Role)`, `Download(String)`, `Hash { expected, got }`, `Memory`, `TooLarge { w, h }` → the five `E_UPSCALE_*` codes; `Arg(EditError)` → `E_ARG`; `Render(RenderError)`, `Library(EditError)`, `Export(ExportError)` keep their inner code (S02, S01, S08) |
| `ModelEntry` | a manifest row (§3.4) plus `installed: bool` (file present with the manifest size) |
| `RunOutcome<T>` | `Done(T) \| Cancelled` |
| `ModelProvider` | `trait ModelProvider { fn run4x(&self, tile: &Frame32) -> Result<Frame32, UpscaleError> }`: one tile in, the same tile 4× each side out; the shipped provider runs the role's ONNX model |

### 3.3 Core API (`upscale` module; CLI and app only call these)

| Function | Contract |
|---|---|
| `upscale::output_size(w, h, &EnlargeSpec) -> Result<(u32, u32), UpscaleError>` | pure; §2.3 items 4 and 8 (`E_ARG`, `TooLarge`) |
| `upscale::enlarge(&Frame32, &EnlargeSpec) -> Result<Frame32, UpscaleError>` | §2.3 items 4–8; `output_size` first; a model role not installed → `NoModel` |
| `upscale::models() -> Vec<ModelEntry>`; `upscale::models_from(path) -> Result<Vec<ModelEntry>, UpscaleError>` | the shipped manifest's rows; `models_from` reads a given manifest (tests inject one); the ask step reads `size` and `licence` here |
| `upscale::fetch_model(entry: &ModelEntry, progress, cancel) -> Result<RunOutcome<()>, UpscaleError>` | called after the user said yes; downloads to app data, checks size and SHA-256 (§2.3 item 9); cancel removes the `.part` and returns `Cancelled` |
| `upscale::run_file(lib: &Library, path, spec: &EnlargeSpec, dest_dir, progress, cancel) -> Result<RunOutcome<PathBuf>, UpscaleError>` | standalone action, §2.3 items 1–3: render, `enlarge`, write sidecar then image; `Done(image path)`; cancel → `Cancelled` with no image, sidecar or tmp left |
| `upscale::set_test_provider(Box<dyn ModelProvider + Send + Sync>)` | `failpoints` feature only: replaces the ONNX provider for every role; export and `run_file` both use it. Under the same feature a manifest `url` may be `http://127.0.0.1:<port>/…`; shipped manifests use https |
| Failpoints (S11 mechanism) | `upscale.after_sidecar` (stop after the sidecar is linked); `upscale.alloc_fail` (the reservation fails) |

| Sheet | Command | Core function | Request | Response | Kind |
|---|---|---|---|---|---|
| S12 | `upscale_models` | `upscale::models` | — | `Vec<ModelEntry>` | Q |
| S12 | `upscale_fetch` | `upscale::fetch_model` | `entry` | `RunOutcome<()>` | J |
| S12 | `upscale_run` | `upscale::run_file` | `path`, `spec`, `dest_dir` | `RunOutcome<PathBuf>` | J |
| S12 | `upscale_output_size` | `upscale::output_size` | `w`, `h`, `spec: EnlargeSpec` | `(u32, u32)` | Q |
| S12 | `auto_reason_parts` | `auto::reason_parts` | `reason: String` | `Vec<(String, Vec<String>)>` | Q |

CLI: `rawflow upscale <in> --to 2x|4x|<long-edge> [--method standard|fast|detailed|faithful] [--dest <dir>] [--yes]`;
defaults `standard` and the local `export_dest`. Output uses the existing envelope `{"schema":1,"command":"upscale","ok":…}`
with `path`, `method`, `model` and `sha256` (the model file's hash; null for Standard). A missing model without
`--yes` in a script → `E_UPSCALE_NO_MODEL`, exit 2.

### 3.4 Manifest `models/upscale.json`

`{ "v": 1, "models": [ { "role", "name", "url", "size", "sha256", "licence", "licence_url" } ] }`: `role` one of
`fast`, `detailed`, `faithful`, at most one row each; `name` `[a-z0-9-]+`, the file stem; `url` https (test
exception §3.3); `size` bytes (u64 > 0); `sha256` 64 lower-case hex; `licence` an SPDX id or the licence's own name;
`licence_url` https to the licence at the primary source. Empty `models` until K6. A test validates the file.

### 3.5 Record and settings

| Item | Contract |
|---|---|
| `exports.enlarge` (S08 §3.4 as amended; `ExportMeta.enlarge`) | `standard` for Standard; `<role>;<name>;<model sha256>` for a model, e.g. `fast;<name>;<64 hex>`; this string is what S08's Pending/Repeat comparison uses; no rawflow version |
| Sidecar `<output file name>.json` (standalone only) | `{ "v": 1, "rawflow": version, "run_id": the run id in the tmp names, "source": input path, "output": file name, "width", "height", "method": "standard"\|role, "model": name or null, "model_sha256": hex or null, "size": { "factor": n } or { "long_edge": n } }` |
| `tips_dismissed` | S09 §3.7 local setting: array of tip id strings, ≤ 100 |
| `learning_mode` | S09 §3.7 synced boolean, default true |
| S09 §3.4 registry gains | S12 (`UpscaleError`): `E_UPSCALE_NO_MODEL`, `E_UPSCALE_DOWNLOAD`, `E_UPSCALE_HASH`, `E_UPSCALE_MEMORY`, `E_UPSCALE_TOO_LARGE`; surfaces in §4 |

## 4. Failure modes

| Code / failure | When | Message | Surface | State left |
|---|---|---|---|---|
| `E_UPSCALE_NO_MODEL` | a model role with no manifest row, no ONNX Runtime (also `upscale_fetch`, before any request), or the file absent and the user (or CLI without `--yes`) did not agree | "The `<role>` model is not on this computer. Download it, or choose Standard."; no runtime: `upscale.no_runtime` | Upscale dialog / export Enlarge setting: inline by the method; CLI: stderr, exit 2 | nothing downloaded or written |
| `E_UPSCALE_DOWNLOAD` | network or disk error during `fetch_model` (a cancel is `Cancelled`, not an error) | "The model could not be downloaded. Check the connection and try again." | toast | `.part` removed; no model file |
| `E_UPSCALE_HASH` | downloaded size or SHA-256 differs from the manifest, or the stored file fails the check at load | "The downloaded model is damaged and was not used. Download it again." | dialog | bad file and `.part` removed; nothing written |
| `E_UPSCALE_MEMORY` | the `try_reserve` of §2.3 item 7 fails, or ONNX Runtime reports out of memory | "Not enough memory to enlarge this photo. Try a smaller size or the Standard method." | export: S08's per-photo "show details"; standalone: dialog | no image written; tmp and sidecar removed |
| `E_UPSCALE_TOO_LARGE` | `output_size` over 200 MP or long edge over 20,000 px | "The enlarged photo would be too large (`<w>` × `<h>`). Choose a smaller size." | dialog: inline by the size control; export: in the plan's `skipped` | nothing started for that photo |
| Missing text key | a key absent from `en.json` | — | the validation test fails in CI; at run time the label alone (or nothing for `tip.*`, the raw part for `auto.*`) | nothing |
| Model file deleted after download | file missing at load | the first-use ask again (size, licence) | dialog | treated as never downloaded; a "no" gives `E_UPSCALE_NO_MODEL` |
| Name taken; killed mid-write; write fails | image or sidecar name exists; process killed; disk full or I/O | — / — / S08's `E_EXPORT_DISK_FULL` or S02's `E_RENDER_IO` text | — / — / dialog | numbered name / next run removes the stray tmp and lone sidecar / tmp and lone sidecar removed |
| `dest_dir` inside `<data_dir>`; library held by another process (CLI); `dest_dir` export lock held | — | S01's `E_ARG` text; S01's `E_LIBRARY_BUSY` text; S08's `E_EXPORT_BUSY` text | `E_ARG` inline by the folder; `E_LIBRARY_BUSY`, `E_EXPORT_BUSY` in a dialog (S09 §3.4); CLI: stderr | nothing written |

## 5. Acceptance cases

| Id | Case |
|---|---|
| S12-A1 | The validation test parses `en.json` and finds, for every id in S10 §2.2 and `strength`, non-empty `label`, `sentence`, `example` and (except `auto`) a two-value `push`; removing `basic.shadows.example` makes it fail naming the key; a `push` on `auto` fails. |
| S12-A2 | The same test checks every `sentence` has ≤ 20 words and every `push` value is inside the S01 range of its field (special rows of §3.1 by their stated field); `basic.exposure_ev` `[-1.5, 1.5]` passes, `[-4, 4]` fails; `strength` `[0.25, 1.6]` fails; top-level `text_v` 1 is required. |
| S12-A3 | The three HSL tab keys exist with `label`, `sentence`, `example`; `curve`, `basic.hsl`, `basic.split_tone` each have exactly one control entry; empty `upscale.fast.size` passes, empty `upscale.fast.what` fails. |
| S12-A4 | With N = 20000: `luma[255]` = 100 (200 × 100 = N) gives no tip, 101 gives `tip.highlights_clipped`. The same pair for `luma[0]` and `tip.shadows_clipped`. |
| S12-A5 | Median luma bin 50 (0.196) gives `tip.dark_photo`; median bin 51 (0.2) gives none. |
| S12-A6 | ISO 3200 with `detail.nr.luma` 0 gives `tip.high_iso_noise`; ISO 3199, or ISO 3200 with `detail.nr.luma` 10, gives none. |
| S12-A7 | A photo triggering highlights and dark shows only `tip.highlights_clipped`; reopening it in the same run shows no tip. |
| S12-A8 | Opening five photos that each trigger a tip, each kept open 2 s, shows tips on the first three only; a photo left after 0.5 s does not count toward the 3; after a restart tips appear again. |
| S12-A9 | "Don't show again" on `tip.dark_photo` stores `["tip.dark_photo"]` in `tips_dismissed`; after a restart a dark photo shows no tip, and a clipped one still does. |
| S12-A10 | `tip.high_iso_noise` with Detail's "More" closed shows "Detail › More › Noise reduction, luminance" and "Show it"; clicking it opens Detail's "More"; with "More" open there is no "Show it". |
| S12-A11 | With `learning_mode` false: hovering Exposure puts no control text in the help line, no "?" is drawn, no tip is evaluated; the Auto reason and an `E_PICK_UNUSABLE` message still appear in the help line. |
| S12-A12 | Help line: right after Auto the reason shows; a hover within 8 s replaces it with the control text; with no hover it leaves after 8 s and a pending tip shows; an `E_PICK_UNUSABLE` error replaces both; "Why this look" still shows the reason afterwards. |
| S12-A13 | "?" on Exposure renders one explain pair (Fit 480×320 at (0.5, 0.5)) with copies at −1.5 and +1.5; over a preset of contrast 30 at strength 0.5, "?" on Contrast is captioned with the totals
"-45" and "75", and a companion whose total is 0 is set so the rendered total is its "with" value; afterwards the photo's `cursor`, history length and `edit_hash` are unchanged and the main view's zoom level is the same. `auto` has no "?". |
| S12-A14 | "?" on `detail.sharpen.radius` with amount 0 renders 240×160 1:1 centre crops with `develop_region` at amount 80, radius 0.5 and 3.0; `effects.grain.size` with amount 0 renders at amount 60, size 0.5 and 4.0. |
| S12-A15 | "?" on `wb_picker` renders with `basic.wb_pick` `[0.8, 1.25]` and `[1.25, 0.8]`; on the HSL Hue, Saturation and Luminance tabs it renders all eight `.h`, `.s`, `.l` at −60 and +60 respectively. |
| S12-A16 | Two renders whose `quantize8` bytes differ by at most 2/255 in every channel show `help.no_change` and no renders; a 3/255 difference shows both. `basic.wb_preset` on a JPEG and `strength` with no preset show `help.no_change`. |
| S12-A17 | A slider drag of 30 steps during the two "?" renders: no main frame is ever replaced by an Explain frame, a superseded Explain pane shows "Updating…", and both panes fill within 1 s of the drag's end. |
| S12-A18 | `reason_parts("Golden Hour Boost 80% — sunset (80%), warm light kept · 35 mm, ISO 100")` returns `auto.preset`, `auto.scene`, `auto.warm_light_kept`, `auto.focal`, `auto.iso` with values `[Golden Hour Boost, 80]`, `[sunset, 80]`, `[]`, `[35]`, `[100]`. |
| S12-A19 | For reasons built by `decide` with the test rules of auto.rs: "no clear scene" → `auto.no_scene`; no scores → `auto.rules_only`; `flash, white balance as shot` → one `auto.flash` part; every fragment of `presets/rules.json` is in `auto::FRAGMENTS`; an unknown fragment "foo" → key `""` shown as "foo"; the text file's `auto.*` keys equal core's set. |
| S12-A20 | Standard 2× of a 128×96 image generated in the test (`R = x/127`, `G = y/95`, `B = (x+y)/222`; inside x 32..95, y 24..71 an 8 px checker of 0 and 1 on all channels, starting with 0 at (32, 24)) gives 256×192; `quantize8` bytes equal the golden recorded at first bless, at 1 and 8 threads. |
| S12-A21 | With `set_test_provider` (4× bilinear, then +2/255 on tile (column i, row j) when i + j is even, −2/255 when odd) on a 600×400 ramp 0.2..0.8, `Factor(4)`: no two neighbouring output pixels differ by more than 1/255. With a box-average blend the same input fails (a 2/255 step at the overlap edges). |
| S12-A22 | Cap, with a test provider counting calls: `Factor(4)` on 6000×4000 → `E_UPSCALE_TOO_LARGE`, 0 calls. `Factor(2)` on 10000×5000 (20000×10000, 200 MP, long edge 20,000) passes; `Factor(2)` on 10000×5001 and `LongEdge(20001)` on 10000×5000 fail. |
| S12-A23 | `Factor(2)` on 6000×4000 reserves 12000·8000·16 + 6000·4000·12 + 1024·1024·12 = 1,836,582,912 B before the first tile; with `upscale.alloc_fail` it returns `E_UPSCALE_MEMORY` and the provider is never called. |
| S12-A24 | `LongEdge(5000)` on 3000×2000 with the test provider gives 5000×3333, 14 × 9 = 126 provider calls; the moved-back last column (origin 2744) ramps over `round(200·5/3)` = 333 px. |
| S12-A25 | A 100×80 input with `Factor(2)` gives 200×160 from one provider call on a 256×256 edge-padded tile. |
| S12-A26 | `output_size`: `Factor(3)` → `E_ARG`; `LongEdge(16001)` on 4000×3000 → `E_ARG`; `LongEdge(3000)` on 4000×3000 → (4000, 3000): the export writes `A.jpg` with no `-up` and an `exports` row with `enlarge` NULL, and reports "already large enough"; `LongEdge(5000)` names the file `A-up5000.jpg`. |
| S12-A27 | An export plan of two photos with `Factor(2)`, one 10000×6000: that one is in `skipped` with `E_UPSCALE_TOO_LARGE`, the other is planned; nothing is rendered for the first. |
| S12-A28 | `fetch_model` on a `models_from` manifest pointing at `http://127.0.0.1:<port>` (failpoints build) serving a file whose SHA-256 differs returns `E_UPSCALE_HASH`; no `.part` and no model file remain; `installed` is false. A non-failpoints build rejects that manifest. |
| S12-A29 | First use of `fast` in the dialog shows `models()`'s size and licence with `licence_url` before any request reaches the test server; "No" gives `E_UPSCALE_NO_MODEL` and the server sees no request. `rawflow upscale a.jpg --to 2x --method fast` in a script without `--yes` exits 2 with that code. |
| S12-A30 | `upscale_models` returns the manifest rows with `installed`; after deleting a downloaded model file, `installed` is false and the next use asks again. |
| S12-A31 | `upscale_fetch` against the test server emits progress and ends `Done(())` with `installed` true; cancel mid-way gives `Cancelled` and no `.part`. In a build without ONNX Runtime it returns `E_UPSCALE_NO_MODEL` and the server sees no request; the dialog shows "This build has no AI models. Choose Standard." |
| S12-A32 | `upscale_run` on a library photo with an edit, Standard 2×, returns `Done` with `A-up2.jpg` (pixels equal `render::frame` of the document then `enlarge`) and `A-up2.jpg.json` with `v` 1, `method` `standard`, `model` null, the size and the rawflow version; a path not in the library renders with the default document. |
| S12-A33 | `upscale_run` with `Model(Fast)` and the test provider writes a sidecar with `method` `fast`, `model` and `model_sha256` from the manifest; an export with the same spec records `exports.enlarge` = `fast;<name>;<sha256>`, and Standard records `standard`. |
| S12-A34 | `upscale_run` twice on one photo and spec writes `A-up2.jpg` then `A-up2-2.jpg` (each with its `.json`); the first pair's bytes and mtime are unchanged; the original is untouched. |
| S12-A35 | With failpoint `upscale.after_sidecar` the process stops leaving `A-up2.jpg.json` with no image and no `*.rawflow-tmp`; the next run removes that lone sidecar and writes a clean `A-up2.jpg` and `A-up2.jpg.json` pair. |
| S12-A36 | Cancel during `upscale_run` returns `Cancelled`; no image, sidecar or `*.rawflow-tmp` remains in `dest_dir`. |
| S12-A37 | `upscale_run` with `dest_dir` inside `<data_dir>` → `E_ARG`, nothing written; the CLI while the app holds the library → `E_LIBRARY_BUSY`. |
| S12-A38 | With `export_settings.metadata` `NoGps` the standalone output has EXIF but no GPS; with `All` it keeps GPS. |
| S12-A39 | `rawflow upscale a.jpg --to 2x --json` prints `{"schema":1,"command":"upscale","ok":true,…}` with `path`, `method` `standard`, `model` null, `sha256` null. |
| S12-A40 | Every AI method in the dialog shows "This model invents plausible detail."; Standard does not; the manifest test rejects a row with an uppercase `sha256` or an `http` URL. |

## 6. Non-goals

Face restoration, anime / illustration models, AI denoise, translations beyond English (the file is keyed for them),
tips that change the edit by themselves, building any N-tier item in v2's first release.

## 7. Open questions

| # | Question | Default | Owner |
|---|---|---|---|
| Q1 | Concrete model per role (K6: per role an ONNX file, its licence read at the primary source, time and memory for a 24 MP photo on the owner's Mac); whether `Detailed` and `Faithful` both survive | manifest empty; model methods unavailable | orchestrator, before Phase 7 |
| Q2 | Added by this sheet: tips read the luma histogram (not R, G, B); the shadows-clipped threshold; tip priority order; numbered names for a taken target; `LongEdge` limit of 4× with `E_ARG` | as written | owner at review |
| Q3 | The skeleton hides "the help line" with learning mode off, but S05 item 13 (Auto reason) and S09 §3.4 (errors) use it as a surface | only control text, "?" and tips hide | owner at review |
| Q4 | `run_file` when `LongEdge(L)` ≤ the input long edge: what it returns | decided (orchestrator, STATE default): nothing written, `Done(source path)`, dialog says "already large enough" | — |
| Q5 | Measured speed is kept for the app run only; keeping it needs a new local setting | run only | owner at review |
| Q6 | Download uses SHA-256 while `scene::fetch_model` uses BLAKE3: a SHA-256 hasher is a new dependency | add it in Phase 7 | owner at review |
