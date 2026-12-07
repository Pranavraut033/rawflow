# v2 feature research: basic editing tools and extras (2026-12-07)

Input for `docs/v2/BLUEPRINT.md`. Compared apps: Lightroom (LR), Apple Photos (AP), Snapseed (SS),
darktable (dt), RapidRAW (RR). "Have" was checked against the code (`crates/core/src/look.rs`,
`render.rs`), not against the v1 spec. Tiers are a recommendation: **M** must-have for v2,
**N** nice-to-have (v2 if time allows), **L** later.

Limits of this research: several Adobe help pages returned 403, so some Lightroom cells rest on
search snippets; Reddit and app-store reviews were not reachable. Items marked *unverified* must be
checked before a spec depends on them.

## 1. Editing tools

| Tool | Who has it | rawflow today | Tier |
|---|---|---|---|
| **Geometry** | | | |
| Crop, free | all five | have | — |
| Crop aspect presets (1:1, 4:5, 3:2, 16:9, original), lock, swap orientation | all five | missing | M |
| Rotate 90° left/right | all five | have (`rotate` 0/90/180/270) | — |
| Flip horizontal / vertical | LR, dt, RR; SS and AP unverified | missing | M |
| Straighten (angle slider) | all five | have | — |
| Auto-level | LR, SS | missing | N |
| Perspective (vertical/horizontal keystone) | LR, SS, dt, RR | missing | N |
| **Light** | | | |
| Exposure, contrast, highlights, shadows, whites, blacks | all five | have | — |
| Tone curve (luma + R/G/B points) | AP, SS, dt, RR, LR | missing (only a sigmoid with contrast/skew) | M |
| Levels | AP, dt | missing | L (curve covers it) |
| **Colour** | | | |
| WB temperature / tint | all five | have | — |
| WB presets (As shot, Auto, Daylight, Cloudy, Shade, Tungsten, Fluorescent, Flash) | LR, dt | partly (`auto_wb` off/assist/full) | M |
| WB grey-point picker | AP, SS, dt, LR | missing | M |
| Saturation, vibrance | all five | have | — |
| HSL, 8 hues | AP, SS, dt, LR, RR | have | — |
| Colour grading, 3-way (shadows/mids/highlights) | SS, dt, LR, RR | partly (split tone, 2-way) | N |
| Black and white with channel mix | AP, SS, dt, LR | partly (`monochrome` flag; HSL lightness acts as mix) | N |
| **Detail** | | | |
| Sharpening (amount, radius, masking) | all five | missing | M |
| Noise reduction (luminance, colour) | LR, AP, dt, RR | missing | M |
| Clarity | LR, SS, dt | have | — |
| Texture (finer than clarity) | LR, dt | missing | N |
| Dehaze | LR, SS, dt, RR | missing | N |
| AI denoise | LR | missing | L |
| **Effects** | | | |
| Vignette, grain, fade | AP, SS, dt, LR, RR | have | — |
| LUT (.cube) with strength | SS, dt, RR | have | — |
| Glow / bloom / halation | SS, dt | missing | N |
| Borders / frames | SS | missing | L |
| **Optics** | | | |
| Distortion correction | dt, RR, LR | have (Sony in-camera data only) | — |
| Lens profiles for other cameras (Lensfun: distortion, vignetting, CA) | dt, RR | missing | N |
| Defringe | LR | missing | L |
| **Retouch** | | | |
| Spot heal / clone (dust, blemishes) | all five | missing | N (needs a mask/patch model; design the op now, build later) |
| Red-eye | LR, AP | missing | L |
| **Local adjustments** | | | |
| Linear and radial gradient | LR, dt, RR | missing | L (edit model must not block it) |
| Brush, AI subject/sky masks | LR, SS, dt, RR | missing | L |

## 2. Workflow features

| Feature | Who has it | rawflow today | Tier |
|---|---|---|---|
| Filmstrip under the photo, arrow-key navigation | LR, dt, RR | review page only | M |
| Open a folder of photos (no SD card needed) | all | import from card or folder | M |
| JPEG / PNG / TIFF input, not only RAW | all | RAW only | M |
| HEIC input | LR, AP | missing | L (HEVC licensing) |
| Other cameras' RAW (rawler supports many) | all | tested on Sony A6100 only | M to test on 3+ makers |
| Zoom, pan, 1:1, fit | all | missing (no app) | M |
| Before/after: hold key, split view | AP, RR, dt | review page slider | M |
| Undo / redo, edit history list | LR, SS, dt, RR | missing | M |
| Reset one slider (double-click), reset all | LR, AP, SS | `edit reset` | M |
| Copy / paste edits with a "what to paste" dialog | all five | missing | M |
| Sync edits to selected photos | LR, dt, RR | `look set <ids>` | M |
| Snapshots / versions (named, kept) | LR, dt (session only), RR | missing | N |
| Ratings (0–5), flags (pick/reject), colour labels | LR, RR, dt | flags only | M (ratings + flags), N (labels) |
| Sort and filter (rating, flag, edited, exported) | LR, dt, RR | count filters in spec | M |
| Histogram (RGB + luma) | AP, dt, RR, LR | missing | M |
| Clipping warnings (highlight/shadow overlay) | dt, RR, LR | missing | M |
| EXIF panel | LR, dt, RR | reads EXIF | M |
| Auto (one button) | LR, AP, SS, RR | have (`look auto`, explained) | — |
| Preset hover preview, strength, favourites, search | LR, RR | strength only | M |
| Export: format, quality, resize, naming, metadata strip, sRGB | all | JPEG q90 only | M (JPEG + resize + naming + strip), N (TIFF/PNG/WebP) |
| Output sharpening | LR, dt | missing | N |
| Watermark | dt, RR, LR | missing | N |
| Keyboard shortcut map (`?`) | LR, dt | missing | M |
| Display colour management beyond sRGB | LR, dt | sRGB only | L |
| Soft proof | dt | missing | L |

## 3. Preset sharing

| App | How presets are shared | Credit shown |
|---|---|---|
| Lightroom | file (`.xmp`, DNG on mobile); in-app Community with "allow remix" | unverified |
| Snapseed | QR "look" | no |
| Polarr | QR and short code (code implies a server) | optional |
| darktable | `.dtstyle` file | no |
| Capture One | `.costyle` file; breaks when a referenced ICC profile is missing | no |
| RapidRAW | in-app community page fed by a Git repo with a manifest | yes |
| Fuji X Weekly | published recipes, single author, no open licence — do not bundle | author |

Recommended for rawflow, all serverless:
1. **File**: one `.rawflowpreset` (JSON, or a zip when it carries a LUT). Double-click or drag to import.
2. **Code**: the preset JSON, compressed and base64url-encoded with a version prefix; also shown as
   a **QR code** and a recipe card image. Parametric presets only; a LUT does not fit, so LUT presets
   share as files. The payload size against QR capacity is unmeasured (blueprint spike).
3. **Community gallery** from a Git repo index: later, shown in v2 as "coming soon".

Sharing excludes crop, rotation, straighten, lens correction and per-photo normalisation by default.

Built-in set of 50+ (19 exist today). Proposed split, to be confirmed by the owner:

| Category | Count |
|---|---|
| Film-inspired colour | 10 |
| Black and white | 8 |
| Portrait | 6 |
| Landscape / nature | 6 |
| Cinematic | 5 |
| Vintage / faded | 5 |
| Travel / street / urban | 5 |
| Food / lifestyle | 3 |
| Night / low light | 3 |
| Warm / cool / golden hour | 3 |
| Utility (neutral, soft, punchy, auto base) | 4 |
| **Total** | **58** |

Only two redistributable LUT sources are verified (v1 research), so the ~39 new presets are
original parametric recipes owned by the project. No film-stock or brand names.

## 4. Sync facts (rclone, checked 2026-12-07)

| Topic | Finding | Status |
|---|---|---|
| Google Drive hashes | MD5 on every file; `rclone check` verifies | verified (rclone docs) |
| OneDrive hashes | QuickXorHash only is guaranteed (Microsoft Graph docs); SHA1 phased out | verified |
| `rclone check` local ↔ OneDrive by QuickXorHash | expected to work | **unverified**; fallback `check --download` |
| SharePoint / OneDrive Business | may modify uploaded files, breaking hash checks | verified (rclone docs); support Personal first |
| rclone's built-in Google client ID | being retired during 2026 | verified (rclone docs); **ship our own client** |
| Drive scope `drive.file` | non-sensitive; app sees only files it created | verified |
| `drive.file` avoids the 100-user cap and unverified screen | inferred | **unverified**; test with an outside account |
| OneDrive app | register as multitenant + personal accounts; publisher verification needs a partner account | verified; effect on personal accounts **unverified** |
| `rclone bisync` | stable since v1.71 (2025-08), still "use with care": first run can resurrect deletions, stale locks, conflict copies | verified |
| rclone licence | MIT, fine to bundle with notices | verified |
| Other editors | darktable and RapidRAW use a sidecar per photo; neither has built-in multi-device sync | verified |

Conclusion used by the blueprint: two-way sync is built on rawflow's own merge rules over small
versioned files, with rclone as transport only. `rclone bisync` is not used.

## 5. Extras (differentiators)

| # | Feature | Similar elsewhere | Cost | Tier |
|---|---|---|---|---|
| 1 | Recipe card: preset as code + QR + preview image | Snapseed, Polarr | S | M (it is the selling point) |
| 2 | Remix lineage: a shared preset keeps its parent and credits | none found | S | M |
| 3 | Explained auto: what auto changed and why, in words | none found | S (reasons exist) | M |
| 4 | Guided mode: plain-language hint per slider, staged slider sets | none in RAW editors | S–M | M |
| 5 | Histogram coaching: "highlights are clipping, lower Highlights" | none found | S | N |
| 6 | Filmstrip consistency: match exposure/WB to a reference frame | LR Classic | S–M | N |
| 7 | Match look from a reference photo (statistical colour transfer, no ML) | Capture One | M | N |
| 8 | Named snapshots that persist | LR versions | S–M | N |
| 9 | Before/after export image for social posts | plugin only in LR | S | N |
| 10 | Colour-blind-safe tools: text hue labels, RGB readout | none found | S | N |
| 11 | No rawflow account, works offline; cloud is optional | darktable, RR | — | M (state it as a guarantee) |
| 12 | CLI and agent automation over the same core | RR headless export | have | — |
| 13 | Culling assist (blur, blink, burst) | RR | have | — |
| 14 | Subject/sky-aware adaptive presets | LR | L | L |

Rows 2, 3 and 5 have no user-request evidence behind them; they are design bets.

## 6. Layout notes (Lightroom-style, owner decision 2026-12-07)

- Filmstrip along the bottom; photo in the centre on neutral grey; presets on the left; edit panel
  on the right in collapsible groups (Light, Colour, Detail, Effects, Geometry, Optics).
- A small tool strip for canvas tools (crop, straighten, WB picker, before/after, zoom).
- Fixed workspaces (Library, Edit, Export) instead of free docking: cheaper to build, clearer for beginners.
- A help line at the bottom for the hovered control (home of guided mode and histogram coaching).

Full source lists are in the research run of 2026-12-07; key primary sources: rclone.org/drive,
rclone.org/onedrive, rclone.org/bisync, learn.microsoft.com/graph/api/resources/hashes,
developers.google.com/workspace/drive/api/guides/api-specific-auth,
docs.darktable.org (processing and utility modules), github.com/CyberTimon/RapidRAW.
