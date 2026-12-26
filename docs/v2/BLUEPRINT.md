# rawflow v2 — Blueprint (2026-12-07)

> Status: plan only. Nothing in v2 is built. Sections 1–7 are decided unless marked **Owner**.
> Build starts with Phase 0 (spec sheets, §6), in a separate session.
> Inputs: `docs/SPEC.md` (v1), `research/v2-features.md`, `design/HANDOVER.md`, `docs/ENGINEERING.md`.

## 1. Context and objective

v1 (P0–P4, done) is a Rust core plus the `rawflow` CLI: import, cull suggestions, auto looks with
reasons, 19 presets, export, hash-verified backup, free-card. The desktop app (v1 P5) was never built.

**v2 is a desktop photo editor for beginners to intermediates**, laid out like Adobe Lightroom:
filmstrip editing across a set of photos plus full single-photo editing, on the existing core.

- **Main selling point:** shareable presets, with 50+ built in. Share as a file, a text code or a
  QR code. A community gallery is shown as "coming soon".
- **Backup and two-way sync** through rclone: Google Drive and OneDrive first, "more coming soon".
- **Quality bar:** the code must read as the work of a strict senior team. `docs/ENGINEERING.md`
  turns that into checks; the `rawflow-reviewer` agent reads every cluster.
- **Core first, and designed once.** Formats, the edit model and sync rules are specified in
  Phase 0 so later phases add features without reworking them.

Appetite (time or effort budget): **not stated — Owner**. Until it is, Phase 0 is the only
committed work, and tier N items (§3.1) are cut first.

## 2. Invariants, superseded v1 rules, non-goals

**Still fixed from v1** (see `docs/SPEC.md` decisions log):
- GPL-3.0-or-later; Rust core; macOS first. The macOS front end is native SwiftUI over `rawflow serve`
  (owner, 2026-12-12; `docs/v2/specs/S14-native-shell.md`). The Tauri 2 app stays buildable and tested for
  Windows and Linux; it is not shipped in v2 (non-goals below).
- Core owns all logic. Every operation is a core function, then a CLI command, then an app command.
  Every front end reaches the core through the one command table (S09 §3.1): Tauri commands, and the same
  names as `rawflow serve` messages (S14). No front end holds logic the core lacks.
- Originals are never modified. Deletion is plan → hash verify → human confirm → apply (§3c of v1).
- Presets are data, never code. Only licence-verified presets, LUTs and models are bundled. No
  brand, game or film-stock names in preset names. No RapidRAW (AGPL) code.
- AI only suggests; the user confirms.
- No rawflow account, ever. The app works fully offline; cloud is optional.

**v1 rules that v2 supersedes** (owner, 2026-12-07: v2 is a photo editor; features useful to the
user go in, and v1 "never" rules give way):

| v1 rule | v2 |
|---|---|
| §2a "Not a gallery… never a browsing UI" | v2 has a Library view (folders, filmstrip, grid, ratings, filters). Still out: albums-as-social, sharing feeds, face search, timelines. |
| §2a feature test "only if it shortens card → done" | Replaced by: useful to a beginner-to-intermediate editor, and inside the tiers of §3.1. |
| §4 "advanced mode (curves…) out of scope" | Tone curve is must-have. Spot heal and red-eye are in v2 (owner, 2026-12-23), and so are masks and brush (owner, 2026-12-25). |
| §4 "GPU acceleration out" | **GPU preview** (`wgpu`; Metal on macOS). The CPU pipeline stays the reference for export, CLI, goldens and CI (§3.6). (Owner, 2026-12-07.) |
| §3 "one-way backup" | Two-way sync (§3.4). One-way backup stays as a mode. |
| §3 "Working copy" in a purgeable cache, one SQLite index per shoot | v2 edits photos **in place** in folders the user opens (referenced, never moved or copied by the editor) and keeps **one library database** in app data; v1 per-shoot indexes are migrated. Importing from a card copies to a folder the user chooses, not to a purgeable cache. (Owner, 2026-12-07.) |
| §3 "ARW only in practice" | Any RAW that `rawler` decodes, plus JPEG, PNG, TIFF. |
| §3 success bar (≥80 % no fix, ≤15 min) | Kept for the auto-look path only; not the measure of v2. |
| P5–P7 roadmap | Replaced by §5 here. Card restore stays CLI-only in v2. Trips (S13), and restoring a backup to this computer, are in the app (owner, 2026-12-12 and 2026-12-23). |
| §2 Architecture: Tauri 2 desktop app on the core (decisions log 2026-11-26 "Rust core + Tauri 2"), and this blueprint's Tauri-only app (2026-12-07) | On macOS the shipped app is native SwiftUI (`mac/`) over `rawflow serve`, which shares the Tauri command table through `crates/api` (S14). The Tauri app stays buildable and tested. (Owner, 2026-12-12.) |

**Non-goals for v2:** mobile; Windows and Linux builds (keep the code portable, do not ship; the
Tauri app is kept buildable and its tests pass, but it is not shipped, owner 2026-12-12);
hosted community gallery (placeholder only); AI denoise; HEIC;
display colour management beyond sRGB; plugins or scripting; tethering, HDR, panorama, stacking;
video.

## 3. Design

### 3.1 Feature tiers

The full comparison is `research/v2-features.md`. **M = must ship in v2. N = ship if the appetite
allows, in this order. L = later; the design must not block it.**

| Area | M | N | L |
|---|---|---|---|
| Geometry | crop + aspect presets, rotate 90, **flip H/V**, straighten | auto-level, perspective | — |
| Light | exposure, contrast, highlights, shadows, whites, blacks (have), **tone curve** (luma + RGB) | — | levels |
| Colour | WB temp/tint (have), **WB presets, grey-point picker**, saturation, vibrance, HSL (have) | 3-way colour grading, B&W mix | — |
| Detail | **sharpening, noise reduction** (luma, colour), clarity (have) | texture, dehaze | AI denoise |
| Effects | vignette, grain, fade, LUT (have) | glow | borders |
| Optics | Sony distortion, manual distortion (have) | Lensfun profiles | defringe |
| Retouch / local | **spot heal, red-eye** (owner, 2026-12-23) | clone spots, gradients, brush, subject and sky masks (owner, 2026-12-25; the edit format holds them, S01 §3.2.1) | — |
| Viewing | zoom/pan/1:1, before/after (hold + split), **histogram, clipping warnings**, EXIF panel | — | soft proof |
| Editing workflow | **undo/redo + history**, reset per slider/all, **copy/paste edits with a picker**, apply to selected | named snapshots, match exposure/WB to a reference, match look | — |
| Library | open folder, filmstrip, grid, ratings 0–5, pick/reject, sort, filter, **JPEG/PNG/TIFF input** | colour labels | HEIC |
| Presets | 50+ built in, hover preview, strength, favourites, search, save own, **share by file / code / QR**, remix lineage and credit, "Community — coming soon" | recipe-card image | community gallery |
| Sync | two-way sync of edits, ratings, presets and originals; Google Drive, OneDrive Personal; any existing rclone remote | — | OneDrive Business (sync) |
| Upscale | enlarge with Standard or a downloaded local model, with model cards (§3.6b) | — | AI denoise, face restoration |
| Export | JPEG, quality, resize, naming, metadata/GPS strip, only-what-changed, **16-bit TIFF and 16-bit PNG** (§3.6a) | 8-bit TIFF/PNG/WebP, watermark, a choice of output sharpening (a mild fixed one is built), before/after image | — |
| Guidance | explained auto (have), essentials-first panel with "More", adaptive panel with reset, learning mode (§3.2a), shortcut map | histogram coaching, colour-blind aids | — |
| v1 workflow | import from card, cull suggestions, backup (RAWs, edits, exports), free-card stay available as app screens over the existing core; trips with one next step, past backups and restore to this computer (S13 §3.8–3.11; owner, 2026-12-23) | — | restore to a card in the app |

### 3.2 Layout (Lightroom-style; owner 2026-12-07)

Three fixed workspaces, no free docking: **Library** (grid + filters), **Edit** (photo centre on
neutral grey, filmstrip bottom, presets left, edit groups right: Light, Colour, Detail, Effects,
Geometry, Optics; small canvas-tool strip; help line at the bottom), **Export / Sync**.
Tokens, badges and accessibility rules come from `design/HANDOVER.md`. The Stitch mockups in
`design/screens/` predate v2 and show tone only. **Each view needs a wireframe and the owner's OK
before it is built.**

### 3.2a Ease of use (owner 2026-12-07: gentle learning curve, not another darktable)

The bar: as approachable as Apple Photos, without hiding the tools an intermediate needs. A new
user must get a good result in the first minute; depth appears as they use it.

1. **Essentials first.** The Edit panel opens with a short default set (Auto, Exposure, Contrast,
   Highlights, Shadows, Temperature, Vibrance, plus crop/rotate and presets). Every other control
   lives behind a "More" row in its group, one click away, never removed. S10 fixes the exact set.
2. **Adaptive panel.** The app counts, on this device only, how often each control is used.
   A control behind "More" that the user keeps reaching for is moved to the front of its group.
   Guard rails, because a layout that moves by itself breaks muscle memory:
   - changes apply only when the app starts, never mid-session;
   - a promoted control is added at the end of its group; nothing already visible changes place;
   - one quiet notice says what was added, with Undo;
   - controls are not hidden automatically; the user can pin and unpin anything by hand;
   - **Reset layout** returns to the default set; "Show everything" exists for intermediates;
   - usage counts stay local and are never sent anywhere.
   S10 sets the promotion threshold (start: used in 3 separate sessions).
3. **Learning mode**, on at first run, one switch to turn off. It never blocks or opens a dialog:
   - the help line under the filmstrip explains the hovered control in basic English, one
     sentence plus one example ("Highlights: brings back detail in the brightest parts. Example:
     a white sky turns blue again when you drag left.");
   - a small "?" on each control shows the same text and a before/after of the user's own photo
     with that control pushed each way;
   - occasional one-line tips tied to what is on screen ("The sky is clipped; try Highlights"),
     each with "don't show again".
   Text is written once in a single file so it can be reviewed and translated.
4. **Keep the real names.** Controls use the standard terms (Exposure, not "Brightness") with the
   plain explanation beside them, so what a user learns here carries to other editors.
5. **One obvious next step** on every screen, everything undoable, no setting required before the
   first edit.

Adaptive layout and learning mode are tier M. The layout and learning-mode state are small local
settings; whether they sync between devices is decided in S07 (default: yes, as one small file).

### 3.3 Edit model v2 (the contract everything else hangs on)

Today: `EditDoc { v, strength, normalize, ops: [Basic | Geometry] }`, `deny_unknown_fields`
(`crates/core/src/look.rs`). v2 keeps the shape and extends it. Rules to be fixed in spec sheet S01:

1. **One versioned document per photo**, keyed by the original's BLAKE3 hash, never by path.
2. **Ops are typed and independent** (`basic`, `curve`, `detail`, `geometry`, `optics`, `effects`, `retouch`, `local`;
   reserved names for `heal`, `mask`). Pipeline order is fixed by the core, not by list order,
   except inside `retouch`, whose spots apply in list order. The masks of `local` add up, in any order.
3. **Version rule:** a document carries the schema version it needs. The app reads every older
   version (migration + fixture test per version). A newer document than the app understands is
   shown read-only with "update rawflow", never silently truncated. Same rule for presets and
   share codes.
4. **Preset = a partial edit document** plus attribution. A preset never contains geometry
   or optics. It may carry its exposure target (`normalize`) as part of the look, as v1 presets
   do; only the per-photo subject brightening (`subject_lift`) is forbidden in a preset.
5. **History** is a bounded list of immutable documents per photo: an entry is never changed, a
   new edit after an undo drops the redo entries, and the oldest entries fall off at the bound.
   It gives undo/redo,
   snapshots and the "loser copy" that sync needs (§3.4) from one mechanism.
6. Every field has a range, default and neutral value; neutral changes no pixel.
7. **Per-photo state** = preset reference (`id@version`, stored beside the edit document today:
   `resolve(preset, edit)` takes them separately) + strength + edit document + rating + flag.
   S01 decides whether the preset reference moves inside the document; either way the sidecar
   (§3.4) carries all five.
8. **Storage:** photos stay where the user keeps them; the library database (app data) maps
   content hash → known paths, so a moved or renamed file keeps its edits. A file that is absent
   locally is "offline", never "deleted".

### 3.4 Two-way sync (owner chose full two-way, 2026-12-07)

Research finding: `rclone bisync` is stable but can resurrect deletions and leaves conflict copies;
no comparable editor ships two-way sync. **Decision: rawflow owns the merge rules; rclone is only
the transport (list, copy, check). `bisync` is not used.** Outline, to be fixed in spec sheet S07:

| Data | Nature | Merge rule |
|---|---|---|
| Originals | immutable, addressed by BLAKE3 | set union: a file missing on either side is copied; never overwritten |
| Edit sidecar (one small JSON per photo: preset reference, strength, edit doc, rating, flag, history tail) | mutable | per field group, highest revision wins; tie broken by device id; the losing edit is kept as a history entry "from <device>" so no edit is ever lost |
| User presets | mutable, small | same as sidecars |
| Deletions | tombstone files | a delete on one device is **proposed** on the others and needs confirmation there; remote deletes go to a remote trash folder first |

- Revisions are counters (Lamport style) plus a device id, **not wall-clock time**.
- Merge must be commutative and idempotent, so an interrupted or repeated sync converges
  (property-tested, `docs/ENGINEERING.md` §4).
- Each device keeps a state file of what it last saw; the remote holds no lock.
- **Absence is never a delete.** Only a tombstone deletes. A file missing on one side (unmounted
  drive, purged cache, offline folder) is copied or left alone, never propagated as a removal.
- Verification by hash stays mandatory before anything is deleted anywhere (v1 §3c).
- Auth: rawflow ships its own Google (scope `drive.file`) and Microsoft client IDs; rclone's
  built-in Google ID is being retired during 2026. A remote the user already configured in
  rclone can be chosen instead, with two limits S07 must state in the UI: under `drive.file` a
  sign-in sees only files created with the same client ID, so the two routes cannot see each
  other's files; and a remote on rclone's default Google ID stops working when that ID is retired.
- Modes: Off · Backup only (one-way, v1 behaviour) · Sync.

### 3.5 Preset sharing

- **File** `.rawflowpreset`: JSON, or a zip when a `.cube` LUT rides along.
- **Code**: compressed, base64url, versioned prefix; the same payload as a **QR code**. Parametric
  presets only. Decoding is strict: size cap, schema validation, ranges; a code is data, never run.
- Carries name, author, links, licence, and `derived_from` (lineage). Importing shows the credit.
- **Community tab** exists as a "coming soon" panel. The v1 design (§3d, Git repo index) is the plan for later.
- **50+ built in:** 19 exist. About 39 new, original, parametric recipes owned by the project
  (CC0), in the category split of `research/v2-features.md` §3 (**Owner** to confirm the split).
  Each needs: validator pass, trademark list pass, a golden, and the owner's approval on a contact
  sheet of real photos. Review in batches of about 10; the owner's eye is the bottleneck.

### 3.6 Preview engine (GPU preview, CPU reference; owner 2026-12-07)

The v1 pipeline is CPU + rayon and renders whole images for export. An editor needs a slider drag
to update the photo at interactive speed, and sharpening and noise reduction are the slow steps
on a CPU. Decision:

- **Preview renders on the GPU** through `wgpu` (MIT/Apache-2.0; Metal on macOS, Vulkan/DX12 later).
- **The CPU pipeline is the reference.** Export, the CLI, golden tests and CI use it and stay
  deterministic. GPU output is never exported.
- **One spec, two implementations.** S02 defines each op as maths (inputs, colour space, formula,
  kernel size, edge handling) that the Rust function and the shader both implement.
- **Parity test:** for every op and every bundled preset, the GPU result must match the CPU
  result within a stated tolerance (S02 sets it; start at max channel error ≤ 2/255 on the golden
  chart). It runs where a GPU exists (the owner's Mac, a pre-release gate) and is skipped with a
  logged notice on CI runners without one.
- **CPU preview fallback** when no usable GPU adapter exists: view-size render, lower resolution
  while dragging. The app never refuses to open for lack of a GPU.
- Also for S03: decode once and cache the linear image (uploaded as a texture); histogram and
  clipping from the preview buffer.

Unverified until spike K1: that `wgpu` on the owner's Mac meets the latency target, and the cost
of reading the preview back versus presenting it directly to the window (K2).

### 3.6a Bit depth (owner asked 2026-12-07: more than 8 bit)

- **Input** is already more than 8 bit: the A6100's RAW is 14-bit (`docs/spikes.md`), and the
  pipeline works in 32-bit float.
- **Today's loss:** v1 quantises to 8 bit before lens distortion and geometry
  (`apply_geometry` takes an 8-bit `image::RgbImage`) and only writes 8-bit JPEG.
- **v2:** the CPU pipeline stays in float through every stage, geometry included, and quantises
  once, at the encoder. Export offers 8-bit JPEG (default) and **16-bit TIFF and 16-bit PNG**
  (sRGB). JPEG output must stay byte-identical to the float-then-quantise reference defined in
  S02; because v1 quantised earlier, the v1 goldens for geometry are re-blessed once, with the
  measured difference recorded.
- The GPU preview already uses 16-bit float intermediates (K1).
- **Later (tier L):** 10-bit HEIF/AVIF or JPEG XL output, wide-gamut (Display P3) and HDR display.
  These need colour management, which is a v2 non-goal. To keep the door open: S02 states the
  working colour space explicitly, and every export embeds an sRGB ICC profile.

### 3.6b Upscale with a local model (owner 2026-12-07; tier M, built in Phase 7)

Enlarge a photo for print or cropping, on the user's machine, nothing uploaded.

- **Where it sits:** an export-time step ("Enlarge": 2×, 4×, or a target long edge) and a
  standalone "Upscale…" action and CLI command (`rawflow upscale`). It always writes a **new
  file**; it is not part of the edit document or the live preview, and originals are untouched.
- **Always available, no download:** "Standard" (Lanczos resample plus light sharpening).
- **Local models, downloaded on request:** the first use of a model shows its size and licence
  and asks; the file is SHA-256-checked and kept in app data. Runs through ONNX Runtime (`ort`,
  already used for scene detection, with the existing `rawflow models fetch` pattern).
- **A model card for each choice**, in plain English: what it is, download size, speed on this
  machine, **best for**, and **avoid for**. Provisional line-up (S12 fixes it after spike K6):

| Choice | Model family (to verify) | Best for | Avoid for |
|---|---|---|---|
| Standard | none (Lanczos + sharpen) | small enlargements (up to about 1.5×); when the result must stay truthful | big enlargements: stays soft |
| Fast | compact general model (`realesr-general-x4v3` class) | everyday photos, phone or compressed JPEGs, noisy shots; quick batches | fine natural texture (foliage, fabric, skin) that must stay real: it smooths |
| Detailed | Real-ESRGAN x4plus class | landscapes, buildings, old low-resolution files | close portraits (waxy skin), text and regular patterns (invented detail), sharp high-ISO RAW (smears grain) |
| Faithful | transformer model (SwinIR / Swin2SR class) | clean, well-exposed photos going to print | noisy or heavily compressed input; large batches (slow) |

- **Not offered:** illustration/anime models and face-restoration models (they change how a
  person looks; several have non-commercial licences).
- **Rules taken from the owner's Backlot tools** (`/Volumes/ExtSSD/Backlot/tools/upscale_panels_neural.py`,
  `doc_upscale.py`): run the model at its native factor (4×) and resample down to the requested
  size, rather than asking it for an odd ratio; process in overlapping tiles blended at the seams
  (hard tile edges show as a grid on flat areas); keep the no-model path so the feature never
  depends on a download; record the model name and file hash with each result.
- **Honesty:** every AI choice carries a one-line notice that the model invents plausible detail.
  Output size is capped (S12 sets it; a 24 MP photo at 4× is 384 MP).
- **Unknown until spike K6:** which of these models exist as ONNX files with a licence that allows
  bundling a download link in a GPL-3.0 app (v1 rule: every model's licence is read at the primary
  source); time and memory for a 24 MP photo on the owner's Mac.

### 3.6c Performance plan (study of 2026-12-07; owner: "lightning fast without compromising quality")

Source: a code audit of the v1 hot paths, a survey of how other editors stay fast, and a sceptic's
pass over both. **Nothing was profiled; every gain below is an estimate until measured.**

**Rule 0: measure first.** Phase 2 starts by adding per-stage timers to `render()` and sweeping
`export --jobs` on the 124-photo labelled set. v1 baseline: 390 s for 259 photos at 3 jobs. No
optimisation lands without a before and after number in `docs/spikes.md`.

**Owner's quality rule (2026-12-07), three tiers:**

| Tier | Definition | Default |
|---|---|---|
| Exact | output bytes identical, proved by a byte-equal old/new comparison at 1 thread and at the default thread count (the goldens cannot prove this: they tolerate a difference of 3) | always on |
| Invisible | differs by at most 1 level in 255 per channel on the goldens and on both real sample sets, and the measured gain is large | on by default; goldens re-blessed once |
| Visible but small | anything beyond that | behind a "Faster processing" setting, off by default, with a plain warning |

Preview-only techniques cannot change an export (GPU and preview output is never exported). Their
rule is different: at 1:1 and at rest the preview must match the export within the parity
tolerance; while a slider is moving it may be coarser.

**What gets built, in order of value:**

| # | Technique | Tier | Where | Target to measure |
|---|---|---|---|---|
| 1 | Decode once, keep the linear image per open photo (as a GPU texture) | exact / preview | S03 | slider step p95 ≤ 50 ms pass bar, ≤ 16 ms goal, on the real pipeline at view size |
| 2 | Render only the latest request; coalesce slider events | preview | S03, S09 | no stale frame queued during a drag |
| 3 | Show the camera's embedded JPEG at once, replace with the real render (`rawler` exposes it) | preview | S03, S04 | open → first image ≤ 110 ms; real render time recorded |
| 4 | Thumbnail cache on disk keyed by content hash + edit hash; filmstrip and grid draw only visible items; decode off the UI thread; prefetch neighbours | preview | S04, S10 | 1,000-photo folder scrolls with no dropped frames (frame time recorded) |
| 5 | Parallel rows in lens undistort; export split so the serial tail (rotate, resize, encode) uses all cores | exact | S02, S08 | export wall time; keep if ≥ 5 % |
| 6 | `look auto`: load presets and LUTs once, decode the preview lazily, one transaction | exact | Phase 2 | ≥ 3× on that command |
| 7 | Release profile: LTO, one codegen unit | exact (byte-compare) | Phase 2 | keep if ≥ 5 % |
| 8 | Skip work that cannot change a pixel (zero-weight tone regions, no-subject lift, repeated max-channel curve) and fuse the two full-frame passes when clarity is 0 | exact | Phase 2, after timers | only if the timers show the stage matters |
| 9 | **Lookup tables in the CPU pipeline** for the sRGB encode and the tone curve (a 4096-entry table with interpolation in place of three to seven `powf` calls per pixel) | invisible (estimated error far below 1/255 per value, at most ±1 on under 1 % of values; to be proved by an exhaustive sweep of each function plus an A/B on goldens and real photos) | S02 | estimated 3–5× on the main per-pixel pass |
| 10 | One composed geometry resample (lens + straighten + crop in one step, on float) instead of up to two; resize stays its own pass, because a single bilinear sample cannot shrink by more than 2× without aliasing (S02) | invisible or better (sharper); owner judges the look | S02, with the float-geometry change of §3.6a | saves a full 24 MP pass |
| 11 | Faster JPEG encode on Apple Silicon (the current encoder runs scalar there) | invisible (decoded difference ±1), only if the candidate's licence is read at source and encode time is first measured alone | S08 | estimated 3–6× on encode |
| 12 | One baked 3D lookup table for the whole per-pixel colour chain | preview only, and only while dragging and for thumbnails on the CPU fallback (a frame at rest must match export, which a table is not proved to do). Not for export | S03 | CPU fallback slider step |

Items 9–11 change exported pixels slightly. They ship **together with** the float-geometry change
(§3.6a) under a single `PIPELINE_VERSION` bump and one re-bless, so existing exports show as
"changed" once, not three times.

**Limits of lookup tables (so nobody over-reaches):** steps that look at neighbouring pixels
cannot be baked: sharpening, noise reduction, clarity, vignette, grain, lens correction, geometry.
A whole-chain table is per photo (auto exposure and white balance differ per photo), and clarity
sits in the middle of the chain, so it is one table only when clarity is off.

**Rejected or deferred:** `synchronous=NORMAL` on the database (a lost "exported" mark makes the
next export refuse to overwrite; batching transactions is fine); mozjpeg (smaller files, much
slower); 4:2:0 chroma subsampling by default (would be the first candidate for the "Faster
processing" setting if export size ever matters); region-of-interest tiling on the CPU (large;
the GPU path makes it unnecessary for now). The "Faster processing" setting is built only when a
measured candidate lands in the third tier; none does yet.

### 3.7 Alternatives rejected

| Rejected | Why |
|---|---|
| `rclone bisync` for sync | deletion resurrection, conflict copies, no per-field merge |
| Fork RapidRAW | AGPL; decided in v1 |
| Free dockable panels (Illustrator style) | owner meant Lightroom; fixed workspaces are simpler |
| Server-backed share codes | needs hosting and accounts; breaks "no account" |
| Build the UI before the spec sheets | owner: Phase 0 is spec sheets; core must not be reworked |

## 4. Architecture and file mapping

| Path | Exists | v2 |
|---|---|---|
| `crates/core` | yes (17 modules) | extended: edit model v2, new ops, preview engine, library, history, share codes, sync |
| `crates/cli` | yes | gains a command for every new core operation |
| `crates/api` | no (Phase N1) | Tauri-free crate holding the command table, jobs, `IpcError` and log rules moved out of `app/src-tauri`; one `registry!` table expands to the Tauri wrappers and to the `dispatch` used by serve; module `api::serve` (feature `serve`) holds the serve envelope, threads and shared-memory frame ring (S14 §2.1, §2.5) |
| `crates/cli` `serve` | no (Phase N1) | `rawflow serve`: the front door only, running `api::serve` on stdin/stdout (S14 §2.1 item 5); `--schema` writes the JSON Schema behind the `schema` feature |
| `app/` | no | Tauri 2 app. Proposal: `app/src-tauri` (Rust commands calling core) + `app/src` (web UI). UI stack proposal: React + TypeScript + Vite + Tailwind v4 (**Owner** confirms in S09). From 2026-12-12 kept buildable and tested for Windows/Linux, not shipped. |
| `mac/` | no (Phase N1) | SwiftPM package: `RawflowProtocol` (generated `Codable` types), `RawflowKit` (serve client, frame ring, theme and key loaders; no photo logic), the `Rawflow` app, `Tests/`; `mac/scripts/bundle.sh` builds `Rawflow.app` (S14) |
| `presets/` | 19 presets, 5 LUTs | grows to 50+; schema v2 |
| `docs/v2/specs/` | no | spec sheets S01–S12 (Phase 0), S14 (Phase N1) |
| `docs/v2/STATE.md` | no | one-page status the orchestrator updates between sessions |
| `docs/ENGINEERING.md` | yes (2026-12-07) | quality bar, lent to every worker |
| `.claude/agents/rawflow-reviewer.md` | yes (2026-12-07) | read-only reviewer |
| `design/` | tokens, mockups, handover | new wireframes per view, owner-approved |

## 5. Roadmap

Each phase ends with a checkable exit criterion. Measured numbers are recorded as measured.

| Phase | Scope | Exit criterion |
|---|---|---|
| **0 Spec sheets + two spikes** | S01–S12 (§6.2), each reviewed and cross-checked. Beside wave 1, in the throwaway `spikes/` crate only: **K1** preview latency, measured for both a CPU and a `wgpu` implementation of the same steps (exposure, curve, and stand-ins for sharpening and noise reduction, since neighbourhood ops dominate and v1 has neither), plus the CPU-vs-GPU pixel difference and **K2** getting the preview on screen in Tauri 2: GPU surface presented to the window versus a buffer passed to the webview. S02 and S03 are written after K1/K2 report. | K1/K2 numbers in `docs/spikes.md`, recorded as measured. K1 target: p95 ≤ 50 ms per slider step at a 1600 px view on the owner's Mac (M1 Pro); the GPU path must meet it; the CPU number sets what the no-GPU fallback can offer. If the GPU path misses, the owner decides the next step **before** S02/S03 are written. Every sheet passes `rawflow-reviewer` with no blocker; a cross-sheet consistency pass finds no contradiction; each sheet is accepted under the sign-off rule in §7; the verified/assumed table (§7) has no Unknown that blocks Phase 1. |
| **1 Remaining spikes + thin slice** | K6 upscale models (ONNX availability, licence, time and memory at 24 MP); K3 share-code size vs QR capacity; K4 OneDrive hash check; K5 Google/Microsoft sign-in with own client IDs. Then the slice: app opens a folder → filmstrip → select photo → drag Exposure → export one JPEG. | Numbers in `docs/spikes.md`; a failed K3–K5 reopens only S06 or S07. Owner runs the slice on real photos; slider latency in the real app is recorded next to the K1 number. |
| **2 Core v2** | Edit model v2 + migrations; new ops (flip, aspect crop, curve, sharpen, noise reduction, WB presets/picker); history; JPEG/PNG/TIFF input; CLI commands | All gates in `docs/ENGINEERING.md` §1; every op has golden + neutral test; v1 edit docs and presets still load (fixture tests); owner approves a contact sheet per new op. |
| **3 Editor** | Edit workspace: all M tools, undo/redo, copy/paste, before/after, histogram, clipping, zoom | Every acceptance case in S05, S09, S10 has a passing test; owner and two people who have never used a RAW editor each complete five set tasks (open a folder, fix a dark photo, apply and adjust a preset, crop, export) without help, with time and stumbles recorded; owner edits 20 real photos without the CLI and lists defects; no open blocker. |
| **4 Library + workflow screens** | Library workspace, ratings, filters, batch apply; import, cull, backup, free-card screens over the v1 core | A 300-photo folder opens and scrolls smoothly (frame time recorded); S04 cases pass; free-card refusal tests still pass. |
| **5 Presets** | Schema v2, 50+ presets, hover preview, save, share file/code/QR, lineage, "coming soon" tab | `presets validate` passes; 50+ presets each owner-approved; a preset shared by code from one machine imports identically on another (hash of rendered golden equal). |
| **N1 Native macOS shell** (owner, 2026-12-12; runs after 5, before 6) | S14 sheet with the owner's sign-off; `crates/api` extraction; `rawflow serve` with shared-memory frames; `edit::panel()` and `edit_panel`; the `mac/` SwiftPM package and the native Edit view to the compact mockup. Built on branch `feat/serve` (decisions log). | The native Edit view opens a photo from the library, edits with every basic slider and saves through `library_commit`, with undo, redo and history; it runs on `rawflow serve` with shared-memory frames; its acceptance tests and every gate (Rust and Swift, `docs/ENGINEERING.md` §1) pass; a release `Rawflow.app` runs; the owner has screenshots; the slider p95 has been measured on an idle Mac and recorded as measured. |
| **6 Sync** | Two-way sync, Drive + OneDrive Personal, modes, conflict handling, trash | Property tests for merge pass; kill/resume tests pass; two real machines edit the same photo offline and both edits survive after sync; nothing is deleted without confirmation in any test. |
| **7 Extras + packaging** | Guided mode, upscale (§3.6b), export options, N-tier items the appetite allows, `.dmg` signed with the owner's Apple Developer ID and notarised (app, bundled rclone, the bundled `rawflow` serve binary of `Rawflow.app` (S14) and every other binary inside it; hardened runtime) | On a Mac that has never run rawflow, the downloaded `.dmg` opens with no "unidentified developer" warning (`spctl --assess` and `stapler validate` pass), installs by double-click and completes the Phase 1 slice; owner sign-off. |

The core and CLI parts of Phases 5 and 6 (schema, share codes, merge rules, transport) depend only
on Phase 2 and may run beside 3–4 on disjoint files. Their screens (hover preview, share dialog,
sync status) need the app shell from Phase 3.

## 6. Agent workflow (token-efficient)

### 6.1 Roles

| Role | Who | Does |
|---|---|---|
| Orchestrator | this model, one **fresh, small session per phase** (load: this blueprint, `docs/v2/STATE.md`, the sheets in play) | plans clusters, writes briefs with machine checks, reads one verdict per job, decides. Makes every design decision; workers make none. **Writes S01 and S07 itself**, and the contract skeleton (types, version rule, order, error codes) inside the brief of every other sheet. |
| Worker | `delegate:worker` via `/delegate:delegate` | builds one cluster in place. **haiku** = fixed pattern (boilerplate, repeated op wiring, fixtures). **sonnet** = code with judgment (core, sync, UI). **opus** = expanding a decided contract skeleton into a full spec sheet (acceptance cases, failure modes, edge cases), preset recipes, UI copy and guided-mode text (owner allowed Opus, 2026-12-07; no need to ask again). |
| Reviewer | `rawflow-reviewer` (sonnet, read-only) | reads each code cluster and each spec sheet after the verdict; returns ranked findings |
| Owner | Pranav | approves wireframes, renders, presets, spec sheets; all outward-facing steps |

### 6.1a Lean run (owner, 2026-12-08; applies from Phase 3, and to the end of Phase 2)

Phases 0–2 used about 45 % of a weekly Max allowance. The owner asked for a cheaper run:

- **No planning layer.** Each phase session is its own planner. At its SAFE POINT it does what the planning
  session used to do: copy new "Decided by default" entries into `docs/v2/REVIEW-CHECKLIST.md` Part A in plain
  English (Situation / Chosen / Other options / checkbox), new owner tasks into Part C, fold settled spec wording
  into the sheets, raise `exited_phase`, update "Where things stand", run `/clock-out` (commit on `main`, only the
  run's files, never `.claude/launch.json`, no push), then propose the next phase as a session card for the owner
  to start. It sends no progress messages to other sessions.
- **Plan on Opus, build on Sonnet/Haiku (owner, 2026-12-08).** From Phase 3 on, each phase session runs on Opus:
  it writes its own `PLAN-phase<N>.md` and the briefs, and makes the hard design calls; the build clusters go to
  delegate workers on Sonnet (judgment) or Haiku (fixed patterns). Opus also for the Phase 6 sync review.
- **Review where it pays.** `rawflow-reviewer` (sonnet) runs on clusters that touch the core, files on disk,
  migrations, export, sync or anything destructive. UI and mechanical clusters whose checks pass skip it.
- **Fewer turns.** Read only the sheets in play, by section. One fix-up round, then the orchestrator fixes it
  itself. Long measurements run in the background while unrelated clusters work.
- **UI is built on Opus and seen in a real window (owner, 2026-12-11).** Views built by Sonnet workers to the
  wireframe passed every test and were still rejected on first sight (oversized text buttons, no icons, a small
  photo; A142). A UI cluster is not done until the release app is built (`CARGO_TARGET_DIR` on ExtSSD; the
  internal disk has < 6 GB free) and the owner has screenshots of each changed view. Passing tests say nothing about
  the look. New views follow the compact mockup `design/wireframes/v2-edit-compact.html` (lucide icons, 12 px density).
  Native macOS views (S14) keep the mockup as the layout and use SF Symbols in place of lucide; the owner's approval
  of the mockup covers the SwiftUI version, with glass on the chrome only, never on or around the photo (2026-12-12).
- **Phase-exit gates are not the deliverable.** The Phase 5 gate ran more than 10 hours (`parity.rs`, A141) while the
  owner had nothing to look at. Show a runnable app first, and run the long gate in the background afterwards.

### 6.2 Phase 0 clusters (spec sheets, in `docs/v2/specs/`)

Each sheet uses one template: Purpose · Behaviour · Data and API contract (types, ranges, defaults,
versions) · Failure modes (what the user sees, what state is left) · Acceptance cases with ids
(`S03-A7`) · Non-goals · Open questions with owner. Target ≤ 250 lines per sheet.

| Wave | Sheet | Tier | Depends on |
|---|---|---|---|
| 1 | S01 Edit model, storage and schema v2 (ops, versions, migrations, history, library database) | orchestrator | — |
| 1 | K1, K2 spikes in `spikes/` | sonnet | — |
| 2 | S02 Pipeline v2 (new ops as maths for CPU and shader, order, colour spaces, goldens, parity tolerance) | opus | S01, K1 |
| 2 | S04 Library and index (formats, folders, ratings, filters, thumbnails, DB migrations) | sonnet | S01 |
| 2 | S07 Sync (data model, merge rules, tombstones, auth, verification, failure modes) | orchestrator | S01 |
| 3 | S03 Preview engine (GPU path, CPU fallback, caches, latency budget, histogram) | opus | S02, K1, K2 |
| 3 | S05 Editing workflow (undo/redo, copy/paste picker, batch apply, snapshots) | sonnet | S01 |
| 3 | S06 Presets (schema v2, catalogue of 50+, share file/code/QR, lineage, validation) | sonnet | S01, S02 |
| 4 | S08 Export | sonnet | S02 |
| 4 | S09 App shell and IPC (Tauri commands, typed contracts, errors, state, UI stack) | opus | S03–S07 |
| 4 | S11 Test strategy (maps `docs/ENGINEERING.md` §4 to concrete suites and fixtures) | sonnet | all above |
| 5 | S10 Views (Library, Edit, Presets, Sync, Export, Settings: states and wireframe briefs; the default control set and adaptive-panel rules of §3.2a) | sonnet | S09 |
| 5 | S12 Guidance and extras (learning mode and its text file, explained auto, N-tier items) | sonnet | S10 |

A worker never chooses a type, a rule or a name: where its skeleton is silent it marks the gap
`OPEN` and the orchestrator decides. Per sheet: brief (the contract skeleton; lend this blueprint's relevant sections, `research/v2-features.md`, the code
files named) → worker drafts → `rawflow-reviewer` → one fix-up round → accepted under the sign-off rule (§7).
After the last wave, one consistency pass across all sheets (names, types, versions, error codes).
Wireframes for S10 are drawn by the orchestrator and approved by the owner; never delegated.

### 6.3 Build phases (1–7, and N1 between 5 and 6)

- One plan file per phase in `.claude/plans/` (clusters, tier, files owned, checks, dependencies).
- Cluster = tasks that share files or one pattern. At most 2–3 workers at once, on disjoint files.
  One owner cluster for `Cargo.toml`/`Cargo.lock`, `package.json`, and the index schema.
- Every brief lends `docs/ENGINEERING.md` and the one spec sheet it implements, names exact paths
  and line ranges, and lists the gates of `docs/ENGINEERING.md` §1 as `checks`. Tests and goldens
  the checks depend on go in `protect`.
- After the verdict: light audit; then `rawflow-reviewer` for sonnet-tier and core clusters (skip
  for haiku mechanical clusters whose checks pass). Fix-ups go to the same worker once, then
  escalate a tier, then the orchestrator does it.
- Visual output (renders, presets, layouts) goes to the owner. Workers and the reviewer never judge it.

### 6.4 Keeping tokens down

- Fresh session per phase; `/clear` between phases; `docs/v2/STATE.md` carries the handoff.
- The orchestrator reads verdicts and reviewer findings, not diffs, unless a flag is raised.
- Explore unfamiliar code with one `codegraph_explore` or an Explore subagent, not by reading files here.
- Haiku first where a pattern is fixed; escalate on evidence. Opus only for the tiers named above.
- Do not switch model mid-session (it drops the prompt cache). No polling loops.
- Multi-agent Workflow runs only for research and cross-sheet review, and stay under 10 agents.

## 7. Handoff notes for the build session

Sections 1–6 are decided. This section holds what they do not make obvious.

**Project rules** (from `CLAUDE.md`, `docs/ENGINEERING.md`, `docs/SPEC.md` §8): conventional
commits; SPDX header in every source file; `cargo fmt` and `clippy -D warnings` on both builds;
owner photos, `out/`, models never committed; no RapidRAW code; wireframe + owner OK before any
view (owner memory, 2026-11); publishing, pushing CI, OAuth clients and releases are owner-only;
workers commit nothing.

**Verified vs assumed** (2026-12-07)

| Item | Status | How verified / how to verify | Blocks |
|---|---|---|---|
| Core has rotate, straighten, crop; lacks flip, curve, sharpen, NR, history | Verified | grep of `look.rs`, `render.rs` | — |
| `EditDoc` is an ordered, versioned op list with strict parsing | Verified | `look.rs:68–86` | — |
| `wgpu` preview meets p95 ≤ 50 ms at view size on the owner's Mac | Verified on synthetic input 2026-12-07 | K1 (`docs/spikes.md`): GPU p95 6.66 ms (8.15 ms with readback); CPU p95 137.84 ms, so the CPU fallback needs a reduced-resolution drag mode. Stand-in steps, not the v2 pipeline; repeat on real photos (`RAWFLOW_SAMPLES`) and again in the Phase 1 slice | — |
| GPU and CPU results agree within 2/255 | Verified on synthetic input 2026-12-07 | K1: max difference 1/255 (5.8 % of values with `rgba16float` intermediates, 280 values with `rgba32float`); S02 sets the tolerance | — |
| `wgpu` licence fits GPL-3.0 | Verified 2026-12-07 | MIT OR Apache-2.0, read in the crate files (`docs/spikes.md` K1) | — |
| A `wgpu` surface can be shown inside or behind the Tauri 2 webview on macOS, or passing image buffers core → webview is fast enough | Partly verified 2026-12-07 | K2: buffer to webview works, p95 17 ms per frame. A surface on the window presents, but whether it is visible under the HTML needs the owner's eye (`surface-hold` command in `docs/spikes.md`); that route uses `macOSPrivateApi` | S03 chooses the route |
| A parametric preset with curve + HSL fits a scannable QR | Partly verified 2026-12-07 | Measured (zlib level 9, compact JSON): the 19 bundled presets are 388–743 bytes; a worst-case v2 preset (all sliders, 8 hues, four 16-point curves, detail, grading, two authors, lineage) was first estimated at 842 bytes; K3 (2026-12-08, `docs/spikes.md`) measured 1,290 deflate bytes / 1,724 characters without notes, at 4-decimal curves. All 19 real presets are ≤ 656 characters and decode from PNG, phone-screen and 1080 px JPEG images; the worst case fails once shrunk to 640 px. So capacity is not the limit but scan robustness is: S06 rounds curve values to 4 decimals. Phone-camera scan is an owner task. | Phase 5 |
| `rawler` decodes other makers' RAW acceptably | Assumed | test 3+ makers' sample files in Phase 2 | Phase 2 |
| Drive exposes MD5 on all files | Verified | rclone docs | — |
| `rclone check` verifies local ↔ OneDrive by QuickXorHash | Assumed | spike K4; fallback `check --download` | Phase 6 |
| `drive.file` avoids the 100-user cap and unverified screen | Assumed | spike K5: publish a throwaway project, sign in from an outside account | Phase 6 |
| Microsoft app works for personal accounts without publisher verification | Assumed | spike K5 | Phase 6 |
| rclone built-in Google client ID is retiring in 2026 | Verified | rclone.org/drive | — |
| rclone MIT, bundling is fine with notices | Verified | rclone.org/licence | — |
| Lensfun data licence fits bundling | Unknown | read its licence (N tier) | only if built |
| Tauri macOS WebView honours `prefers-contrast` | Assumed (carried from v1 handover); moot for macOS from 2026-12-12, where the shipped front end is native (S14) | check in the Phase 1 slice | Phase 3 |
| Native preview (SwiftUI over `rawflow serve`) meets p95 ≤ 50 ms slider → image | **Not verified** | K7 missed in every run (best p95 60.9 ms) and K7b missed by far, both on loaded machines (K7b load 37–90 on 8 cores; `docs/spikes.md` K7, K7b). Re-measure on an idle Mac through the real app (Phase N1 exit) | Phase N1 exit |
| Shared-memory frames cost less than the pipe | Assumed | K7b: reading a 5 MB frame off the pipe took p50 37–187 ms under load (`docs/spikes.md` K7b). The ring (S14 §2 frames) is measured in Phase N1 | Phase N1 exit |
| Notarisation accepts `Rawflow.app` with a bundled `rawflow serve` binary (and Liquid Glass on macOS 26) | Unknown | Phase N1 builds unsigned; a test submission in Phase 7 | Phase 7 |
| Appetite for v2 | **Missing** | Owner | N-tier scope |
| Carried from v1: public name, Google and Microsoft OAuth clients | Open | Owner | Phase 6–7 |
| Signing: the owner has an Apple Developer ID | Stated by the owner 2026-12-07 | Phase 7 signs and notarises; the owner runs the signing step (certificate and credentials stay with them) | — |
| Notarisation accepts an app that enables Tauri's `macOSPrivateApi` (only if S03 picks the direct-surface preview route) | Unknown | Apple's notarisation docs and a test submission before S03 commits to that route | S03 |

**Decisions log**

| Date | Decision | Why |
|---|---|---|
| 2026-12-07 | v2 is an editor-first desktop app; v1 workflow stays available | Owner: it is a photo editor; useful features go in |
| 2026-12-07 | v1 "never" rules are superseded where §2 lists them | Owner |
| 2026-12-07 | Layout follows Lightroom ("Illustrator" was a typo) | Owner |
| 2026-12-07 | Sharing = file + code + QR now; community gallery later, shown as "coming soon" | Owner |
| 2026-12-07 | Full two-way sync | Owner |
| 2026-12-07 | Sync uses rawflow's own merge rules; rclone is transport; no `bisync` | Research: bisync resurrects deletions and cannot merge per field |
| 2026-12-07 | Edit in place: photos stay in the user's folders; one library database in app data; no purgeable working copy | Owner; an editor should not copy the user's photos, and sync needs a stable notion of "offline" vs "deleted" |
| 2026-12-07 | GPU preview via `wgpu`; CPU pipeline stays the reference for export, CLI, goldens and CI; parity test between them | Owner; neighbourhood ops are slow on CPU, and a CPU reference keeps export deterministic and testable without a GPU |
| 2026-12-07 | Ease of use is a first-class requirement: essentials-first panel, adaptive panel with guard rails and reset, learning mode that can be turned off (§3.2a) | Owner: gentle learning curve, easy like Apple's apps but fully functional; not another darktable |
| 2026-12-07 | Edit and Library wireframes approved as the basis for those views (`design/wireframes/v2-edit-library.html`) | Owner: "looks good", with the ease-of-use direction applied |
| 2026-12-07 | S01 proposals accepted: presets keep `normalize` as look intent (only `subject_lift` forbidden); history entries are immutable but the redo tail and the oldest entries are dropped; a new photo starts on `true-natural@1.0.0` | Owner, on reading S01's open questions |
| 2026-12-07 | Releases are signed with the owner's Apple Developer ID and notarised, so users see no unidentified-developer warning. Distribution stays outside the Mac App Store (GPL-3.0) | Owner has a Developer ID; closes v1 open question 7 |
| 2026-12-07 | For the current build run only, no stopping for sign-off: sheets are accepted by reviewer + planning session; owner decisions take the proposed default and are logged for the owner to overturn | Owner: keep working, let the planning session or its advisor review |
| 2026-12-07 | S01 accepted by the planning session after its own read, with fixes listed in `docs/v2/STATE.md` | Sign-off rule |
| 2026-12-07 | The current run builds through Phase 7 without waiting for the owner and ends with `docs/v2/REVIEW-CHECKLIST.md`; the owner reviews the product against it and adds notes | Owner: continue until the finished product is ready to review, then give a quality checklist |
| 2026-12-07 | All work stays on `main`; no `v2` branch | Owner |
| 2026-12-07 | Test photos may be taken from the owner's SD card when it is attached: copy a small varied set off the card once (read-only; never write to or delete from the card) into a local folder outside git and point `RAWFLOW_SAMPLES` at it. Done 2026-12-07: `/Volumes/ExtSSD/rawflow/samples` (33 ARW spread across 752 on the card, including 6 consecutive frames, their 33 camera JPGs and 4 JPG-only files; 1.3 GB; sizes verified). Second set: `/Volumes/ExtSSD/rawflow/samples-sep` (the 124 ARW of the 12–13 Sep 2026 shoot that the owner's v1 reviews name, fetched from `hetzner-crypt:/Camera/2026-09-12 to 09-13/`, 2.9 GB, `rclone cryptcheck`: 124 matching, 0 differences) with the three `out/p4/*-result.json` review files beside them as labelled test data | Owner offered the card for testing; v1 rule that the card is never touched destructively still holds |
| 2026-12-07 | `/clock-out` (findings, learn log, commits on `main`) after each major step, run by the planning session when no worker is running | Owner |
| 2026-12-07 | More than 8 bit: float through the whole CPU pipeline, quantise once at the encoder; 16-bit TIFF and PNG export are must-have; 10-bit formats, P3 and HDR are later | Owner asked for more than 8 bit; the data is already 14-bit in and float inside, so only the last steps and the encoder change |
| 2026-12-07 | Upscale with local, downloaded-on-request models is a must-have, as an export-time step that writes a new file; a no-download Standard path always exists; each model has a best-for / avoid-for card | Owner asked for it, pointing at the Backlot tools as the pattern |
| 2026-12-07 | Performance: measure first; three quality tiers (exact / invisible ≤ 1 in 255 on by default / visible behind a setting); lookup tables go into the CPU export path as an invisible-tier change, bundled with the float-geometry re-bless (§3.6c) | Owner: an exceptional speed gain is worth a difference no eye can see; a sceptic's pass had rejected export LUTs under the stricter rule |
| 2026-12-07 | Phase 0 is spec sheets; core contracts are specified before any v2 code | Owner: no repeated rework of the core |
| 2026-12-07 | Quality = `docs/ENGINEERING.md` gates + read-only reviewer agent | "Bug-free" must be checks, not a sentence |
| 2026-12-07 | Build by delegated workers; Opus allowed for spec sheets, recipes and copy | Owner |
| 2026-12-07 | New presets are original, parametric and project-owned (CC0) | Only two redistributable LUT sources are verified |
| 2026-12-07 | "No rawflow account; offline works; cloud optional" is a stated guarantee | Resolves the conflict between "no account" and provider sign-in |
| 2026-12-08 | Lean run (§6.1a): no planning layer, Sonnet phase sessions, reviewer only on core and risky clusters | Owner: Phases 0–2 used too much of the Max allowance |
| 2026-12-08 | Owner: phase planning and briefs on Opus; building on Sonnet/Haiku workers (§6.1a; replaces "Sonnet phase sessions" above) | Owner: plans and briefs decide the quality of every cluster; the alternative was a Sonnet phase session that plans its own phase |
| 2026-12-12 | Native macOS front end: SwiftUI (`mac/`) over `rawflow serve`, the Rust core stays the only logic; Tauri kept buildable for Windows/Linux, not shipped. A Tauri-free `crates/api` holds one command table that both Tauri and serve use. New phase N1 (§5) runs before Phase 6 (sync). N1 is built on branch `feat/serve` in the worktree `../rawflow-serve`, an exception to the 2026-12-07 "all work stays on `main`" rule, merged to `main` with the owner's OK. The approved compact Edit mockup covers the SwiftUI version, with glass on the chrome only, never on or around the photo. S14 needs the owner's sign-off before any code (the 2026-12-07 no-sign-off rule has lapsed) | Owner, after K7/K7b (`docs/spikes.md`): the shape works, and frames must leave the pipe |
| 2026-12-25 | Backup signs in to Google Drive, OneDrive, Dropbox, Box and pCloud; iCloud Drive through its folder on the Mac; exports can go to a Google Photos album | Owner asked for the common providers. Only places that give a hash take backups, so Google Photos is for exports only. Two-way sync keeps its own scope |

**Sign-off rule (owner, 2026-12-07; for the build run started that day only, not a standing rule —
a later run asks the owner again): do not stop to ask for sign-off.** Spec sheets are accepted by
the planning session after `rawflow-reviewer` reports no blocker and the planning session has read
the sheet itself. Where a sheet or a phase needs an owner decision, the session applies the
proposed default, logs it in `docs/v2/STATE.md` under "Decided by default — owner may overturn",
and keeps working. Wireframes, renders and presets are still judged only by the owner, but they
are collected for review in batches and never block other work. The gates below that are
irreversible or outward-facing still need the owner in person.

**Run to a reviewable product (owner, 2026-12-07).** The current build run continues through
Phases 0–7 without waiting for the owner, one fresh session per phase, started by the planning
session when the previous phase's exit criterion is met. It ends when the app builds, runs and
passes every machine gate, and it then writes **`docs/v2/REVIEW-CHECKLIST.md`** for the owner:

- one section per workspace and feature area, each item a thing the owner can do and see in the
  app in under a minute (steps, expected result), with a tick box and a "notes" line;
- every exit criterion the run could not meet by itself, listed as owner tasks: the first-time-user
  test, the two-machine sync test, real-photo speed numbers, each wireframe, preset batch and
  new-op contact sheet, the `surface-hold` check;
- every "Decided by default" item from `docs/v2/STATE.md`, so the owner can overturn it;
- what was not built (tier N and L, anything cut) and every known defect, stated plainly;
- the owner-only steps left before release: Google and Microsoft OAuth apps, code-signing and
  notarising, public name, publishing.

Parts that need those owner-only steps (provider sign-in, signed `.dmg`) are built and tested as
far as they can be without them (sync against rclone `local` and a user-configured remote; an
unsigned local build) and marked as such in the checklist.

**Clock-out after each major step (owner, 2026-12-07).** When a phase, or a wave of spec sheets,
is finished and no worker is running, the planning session runs the `/clock-out` flow (capture
findings, learn log, then commits split by concern with conventional messages) on `main`. It is
never run while a delegate worker is mid-job, because the delegate verdict compares the tree with
its snapshot. Phase sessions and workers still commit nothing themselves. Nothing is pushed.

**No waiting on answers (owner, 2026-12-07; this run only).** Where a choice is the owner's, the
planning session takes its own recommendation and records it in `docs/v2/REVIEW-CHECKLIST.md`
Part A: the situation in one or two plain lines, what was chosen, the other options, a tick box
and a note line. The owner reads only that file, so every entry must be understandable without
this blueprint or the conversation. Phase sessions keep logging defaults in `docs/v2/STATE.md`;
the planning session copies them into the checklist.

**Planning-session handoff (state on 2026-12-07, for a compacted or new planning session).**
- The Phase 0 session is `local_4048ab56-8aca-44d0-937b-415dab40e9ea` ("rawflow v2 Phase 0: S01
  sheet + GPU/CPU spikes"). S01–S08 are accepted; S09 is in its last fix-up; S10–S12 and the
  cross-sheet consistency pass are still to come.
- When it reports **SAFE POINT** (nothing running): run `/clock-out` here (commits on `main`, no
  push), copy every "Decided by default" entry from `docs/v2/STATE.md` into
  `docs/v2/REVIEW-CHECKLIST.md` Part A in the same plain style, then send it the single word
  `resume`. It waits for that word.
- When Phase 0's exit criterion is met: read S02, S07 and S09 in full, clock-out, then start
  Phase 1 in a fresh session (brief from §5 and §6.3; `RAWFLOW_SAMPLES=/Volumes/ExtSSD/rawflow/samples`,
  labelled set `/Volumes/ExtSSD/rawflow/samples-sep`, `CARGO_TARGET_DIR` on `/Volumes/ExtSSD`).
  Repeat per phase to Phase 7, then complete Parts B–E of the checklist.
- Rules for this run only: do not wait for the owner; decide on recommendation and log it in the
  checklist; the owner reads only the checklist.
- The other session "SD backup" (`local_bffd8d46-fe54-4cea-aa10-7be78bc23ad4`) knows where the
  owner's photo backups are (`hetzner-crypt:/Camera/`).

**Human gates:** code-signing and notarising a release (owner's certificate; never done by an agent); each wireframe, preset batch and new-op contact sheet before it ships (batched, non-blocking); creating Google and Microsoft OAuth apps; any delete (confirmation on the device
that loses the file); publishing anything.

**Risks**

| Risk | Mitigation | Phase |
|---|---|---|
| Preview does not match export (two implementations) | CPU is the reference; one maths spec per op in S02; GPU-vs-CPU parity test per op and preset | 0 (S02), 2 |
| No GPU on CI or on a user's machine | parity test runs on the owner's Mac as a pre-release gate; CPU preview fallback in the app | 2–3 |
| Sync loses or resurrects data | own merge rules, tombstones need confirmation, loser kept in history, property + kill tests, two-machine exit test | 0 (S07), 6 |
| Schema churn breaks shared presets | version rule §3.3, fixture test per version | 0 (S01) |
| 50+ presets look samey or poor | batches of 10 on real photos, owner approves each | 5 |
| Scope outruns appetite | M/N/L tiers; N cut first; appetite from owner | all |
| Workers call broken visuals "verified" | visuals judged by owner only | all |
| Provider policy changes (Google charging for API, client ID rules) | own client IDs; a user-configured rclone remote (own client ID, or a non-Google backend) as the fallback | 6 |
| Spec sheets written before spikes need rework | K1/K2 run before S02/S03 are written; K3–K5 can reopen only S06 or S07 | 0–1 |

**Thin-slice acceptance (Phase 1):** open a folder → filmstrip → select → drag Exposure with a live
preview → export a JPEG, on the owner's Mac with real photos. The K1 latency number is recorded
and reported even if it misses the target.

**Open questions**

| # | Question | Owner | Resolution path |
|---|---|---|---|
| 1 | Appetite for v2 | Owner | state before Phase 1; decides N tier |
| 2 | Preset category split (58 across 11 categories) | Owner | confirm or edit in S06 |
| 3 | UI stack (React + TS + Vite + Tailwind v4 proposed) | Owner | confirm in S09. Reopened and answered for macOS on 2026-12-12: native SwiftUI over `rawflow serve` (S14); the React stack stays for the Tauri app |
| 4 | Should sync move originals both ways by default, or edits/presets only with originals on demand? | Owner | S07 proposes; default proposed: edits and presets always, originals opt-in per folder |
| 5 | Public name, OAuth apps (carried from v1). Signing is settled: Developer ID + notarisation. | Owner | before Phase 6–7 |

**Instruction to the builder.** Read this file, `docs/ENGINEERING.md` and `research/v2-features.md`.
Start Phase 0 with S01 (written by the orchestrator)
and the K1/K2 spikes; no other sheet starts until S01 is accepted (sign-off rule, §7). Write
`.claude/plans/v2-phase0.md` from §6.2 before dispatching. If a decided section looks wrong, say
so; do not work around it. Do not write v2 product code or scaffold `app/` in Phase 0; spike code lives only in `spikes/`.

**Readiness (2026-12-07): Ready with named assumptions** for Phase 0. The assumptions are the
Unknown and Assumed rows above, each tied to a spike in Phase 1 or a later phase's exit criterion.
Not ready for Phase 1 until question 1
(appetite) is answered and the sheets are signed.

## 8. Changelog

- 2026-12-07 — v2 blueprint created from the owner's brief and four decisions (layout, positioning,
  sharing, sync); research in `research/v2-features.md`; `CLAUDE.md`, `docs/ENGINEERING.md` and the
  `rawflow-reviewer` agent added.
- 2026-12-07 — Readiness pass: storage model stated (edit in place, one library database); orchestrator writes S01 and S07 and every contract skeleton; K1/K2 moved into Phase 0
  ahead of S02/S03; absence-is-never-a-delete rule; limits of user-configured rclone remotes.
- 2026-12-07 — Owner confirmed edit in place with one library database; question 6 closed.
- 2026-12-07 — Owner committed to GPU preview (`wgpu`) with the CPU pipeline as reference: §2, §3.6, K1/K2, S02/S03, risks, verified table and decisions log updated.
- 2026-12-07 — K3 size half measured: worst-case share code estimated at 842 bytes (corrected 2026-12-08 by K3 to 1,290 bytes; see the verified table); real-world scanning still untested.
- 2026-12-07 — Added §3.2a ease of use (essentials first, adaptive panel, learning mode); Phase 3 exit now includes a first-time-user test; wireframes approved as a basis.
- 2026-12-07 — §3.3 rules 4 and 5 reworded to match the owner's acceptance of S01 Q1, Q2 and Q4.
- 2026-12-07 — K1/K2 results folded into the verified table: GPU preview meets the target on synthetic input; S01 written and reviewed, awaiting the owner's signature (`docs/v2/STATE.md`).
- 2026-12-07 — Owner has an Apple Developer ID: Phase 7 ships a signed, notarised `.dmg`; v1 open question 7 closed.
- 2026-12-07 — Sign-off rule added (§7): no stopping for owner sign-off; S01 accepted by the planning session.
- 2026-12-07 — Sign-off rule scoped to the current build run only, per the owner.
- 2026-12-07 — Run extended to Phases 0–7 with a final owner review checklist (`docs/v2/REVIEW-CHECKLIST.md`).
- 2026-12-07 — Work stays on `main`; SD card allowed as a read-only source of test photos (no card was mounted when checked).
- 2026-12-07 — Test set copied from the Sony A6100 card to `/Volumes/ExtSSD/rawflow/samples`; the card was only read.
- 2026-12-07 — Labelled test set added: 124 reviewed September photos at `/Volumes/ExtSSD/rawflow/samples-sep`, hash-verified against the backup.
- 2026-12-07 — Clock-out flow after each major step added (§7).
- 2026-12-07 — §3.6a bit depth added: float to the encoder, 16-bit TIFF/PNG export in tier M.
- 2026-12-07 — Owner reads only `docs/v2/REVIEW-CHECKLIST.md`: decisions are taken on recommendation and logged there with options (Part A started).
- 2026-12-07 — §3.6b upscale with local models added (tier M, Phase 7, spike K6).
- 2026-12-07 — §3.6c performance plan added from the code audit and technique survey; nothing profiled yet.
- 2026-12-07 — §3.6c items 10 and 12 narrowed to match S02 and S03 (three conflicts resolved in the sheets' favour).
- 2026-12-12 — Native macOS front end recorded (owner): SwiftUI over `rawflow serve`, Tauri kept buildable for
  Windows/Linux; §2 invariants, supersedes row and non-goals, §4 rows for `crates/api`, `serve` and `mac/`, §5 Phase N1,
  §6.1a native wording, verified table, decisions log, open question 3. New sheet `docs/v2/specs/S14-native-shell.md`.
