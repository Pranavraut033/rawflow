# S08 — Export to JPEG, 16-bit TIFF and 16-bit PNG

> Status: draft for owner signature (2026-12-07); amended for 16-bit output (blueprint §3.6a). Implements the decided
> export contract. Names and codes of S01 (edit model, `exports` table, `mark_exported`, `export_counts`) and S04 §3
> (`ItemKey`, `Hash`, `ExportState`, `ensure_hashed`, `Progress`) are used as they are. Pixels are S02: export calls
> the CPU `render::decode` and `render::frame` (a float `Frame32`), then `render::quantize8` or `render::quantize16`,
> the only places where pixels become integers; never the GPU preview.

## 1. Purpose

Write edited photos as JPEG, 16-bit TIFF or 16-bit PNG files in a folder the user picks, in two steps (plan, then run), so that the user sees
what will happen first, no file of the user is ever destroyed, and a killed or cancelled export can be repeated.
Pixel maths is S02; the edit and `exports` table are S01; item selection and `ExportState` are S04.

## 2. Behaviour

1. **Settings.** `ExportSettings` (§3.1) is stored as the UI setting `export_settings`. Each field has a range checked
   when a plan is made; a value outside its range gives `E_EXPORT_SETTING` and nothing starts. `dest` is asked the
   first time and remembered in the local setting `export_dest` (S09), never synced. (`S08-A1`–`S08-A4`)
2. **Output.** `format` (§3.1) picks the file. `Jpeg` (default): `quantize8`, then the JPEG encoder at `quality`;
   8-bit sRGB. `Tiff16` and `Png16`: `quantize16`, then the `image` crate's TIFF or PNG encoder with colour type
   `Rgb16` (sRGB-encoded, no compression option, `quality` ignored); no new crate, the core's `image` dependency gains
   the `png` and `tiff` features. Pixels are rotated upright; a JPEG's EXIF orientation is 1 (or absent when `metadata`
   is `None`). Pixels come from the CPU pipeline at full resolution; the same input, edit, settings and version give
   the same bytes on every run, any `jobs`, with or without a GPU. The JPEG and the 16-bit file of one photo come from
   the same float frame. (`S08-A16`, `S08-A29`, `S08-A30`, `S08-A46`–`S08-A49`)
   **Colour profile.** Every exported file, in all three formats, carries an embedded sRGB ICC profile (the `image`
   crate's `set_icc_profile`, present for JPEG, PNG and TIFF in 0.25.10: `codecs/jpeg/encoder.rs` 752, `png.rs` 780,
   `tiff.rs` 612). One profile file is bundled in the core; its licence is read at the source before it is added
   (ENGINEERING §2.10). It is written whatever `metadata` says (it is not personal data). The profile does not
   change pixels: an export differs from the same export without it only by this segment. (Pixels themselves change
   once, with PIPELINE_VERSION 4, S02 §2.4.) (`S08-A53`)
3. **Resize.** `Original` keeps the size after geometry (rotate, flip, straighten, crop). `LongEdge(n)` scales so the
   long edge is `n` px and the short edge is `round(short × n / long)`, at least 1, with the `Triangle` filter in linear light (S02 §3.9).
   **A photo this step made smaller is then sharpened a little**, with S02 §3.8 at amount 30, radius 0.6, no masking. There
   is no setting. Filter and sharpening together never make a detail stronger than it was. (`S08-A59`)
   A photo whose long edge is `n` or less is not changed: never upscale. (`S08-A5`, `S08-A6`)
   **Enlarge hook (S12).** After resize and before quantise, an optional `enlarge` step (§3.1) hands the float frame
   to `upscale::enlarge(&Frame32, &EnlargeSpec) -> Result<Frame32, UpscaleError>` (S12 owns its rules, models and
   errors). With `enlarge = None` (default) nothing changes. An export the enlarge step changes always gets a new file
   name (the name template plus `-up<factor>` or `-up<long edge>`), so it never replaces a normal export; an enlarge that is a no-op for a photo counts as `enlarge = None` (S12 §2.3 item 4); `enlarge` is part of the
   "already done" test and the `exports` row (`enlarge` TEXT NULL, the model name and model hash S12 records). (`S08-A54`)
4. **Metadata (JPEG only).** v2 writes EXIF only into JPEG. A 16-bit file carries no EXIF block, so no GPS can leak;
   `metadata` is ignored for it and the UI greys it with "Metadata is written to JPEG only." (`S08-A50`). For JPEG:
   written from fields read from the original (RAW or JPEG) by `exif::read` (S04), not copied as a block;
   no thumbnail (IFD1) is written. This replaces v1's copy from the paired camera JPG. `All` writes Make, Model,
   LensModel, ExposureTime, FNumber, ISOSpeedRatings, FocalLength, DateTimeOriginal, OffsetTimeOriginal, the GPS IFD,
   Artist, Copyright, Orientation = 1, ColorSpace = sRGB. `NoGps` writes the same without the GPS IFD. `None` writes
   only Orientation = 1 and ColorSpace = sRGB. A field the original lacks is left out. (`S08-A13`–`S08-A15`)
   The title, caption, keywords, creator and copyright written about the photo are added as S04 item 33 says.
5. **Name.** The target file name is the `name` template with its tokens filled (§3.1) plus the extension. A bad token
   or a result that is not one valid file name, or is over 200 bytes before the extension, makes the plan fail with
   `E_EXPORT_NAME`; nothing starts. The extension is `.jpg`, `.tif` or `.png` by `format`; the 200-byte limit is
   before the extension. (`S08-A7`, `S08-A8`)
6. **Targets never destroy anything.** "Is the path of an original" compares canonical paths (the canonicalised folder
   plus the file name), case-insensitively, against every S01 `paths` row canonicalised the same way. It is checked in
   `plan` and again in `run` immediately before the rename; a match refuses that photo (`E_EXPORT_WOULD_OVERWRITE`).
   Any other existing file keeps its bytes and the new name gets `-2`, `-3`, … before the extension. These rules
   apply per final file name, whatever the format. Names are
   compared lower-cased, on every file system. Two photos of one plan with the same name get suffixes in plan order.
   (`S08-A9`–`S08-A12`, `S08-A33`, `S08-A43`)
7. **Plan.** `export::plan` writes nothing. It resolves each key (a `Pending(path)` key through `ensure_hashed`),
   exports a hash that appears twice once (the first key is kept), uses the first present path as `source_path` (S04
   `Item.path` rule), applies `scope`, computes every target path, and returns `items` and `skipped`. A photo that
   cannot be exported is in `skipped` with its code and never stops the others. `action` is `Overwrite` when a `done`
   row of this photo exists for the target path and the file exists, else `Write`. `All` = every selected photo.
   (`S08-A17`–`S08-A19`, `S08-A21`)
8. **Pending is per destination.** A photo is pending for `dest` when no `done` row under `dest` has the photo's
   current edit hash together with this plan's `format`, `quality`, size, `metadata`, `enlarge` and `format_v`. A photo that already
   has a `done` row under `dest` of this `format` and the same `enlarge` value (NULL for a normal export, or an enlarge that is a no-op) (the one with the latest `exported_at`) is exported again to that same path, whatever the
   name template now yields, so `{seq}` or `{preset}` changing never leaves a stale twin; new names come only from
   exporting to another folder. The library's export filter (S01 `export_counts`, S04 `export_state`) stays global and
   counts only rows with `state = done`: a photo counts as exported when any destination has an up-to-date `done` row. (`S08-A17`, `S08-A40`, `S08-A41`)
9. **Run, per photo, in this order.** Load the document once, compute its edit hash from that value, compare with the
   item's `edit_hash` (`E_EXPORT_PLAN` on a difference, behaviour 14), render from the same value → write
   `<target>.<run id>.rawflow-tmp` (run id = 8 hex, made by `run`) → fsync → `Library::record_export` with
   `state = writing`, `file_hash`, `bytes`, `tmp` → re-check the target (behaviour 10) → rename → `record_export` again
   with `state = done`, `tmp = NULL`. The temp name replaces v1's `.jpg.tmp`. The recorded edit hash is the one
   rendered. (`S08-A22`, `S08-A35`, `S08-A45`)
10. **Nothing is trusted from a row alone.** Immediately before the rename `run` looks at the target again, using the
    `done` row as read at the start of the photo. Absent → write. Present and its BLAKE3 equals that row's `file_hash`
    → replace (it is rawflow's own, unchanged file). Present and anything else (a foreign file, or rawflow's file
    changed by the user since) → the file is kept and this photo goes to the next free suffixed name, with a new
    `writing` row for that path and the old `writing` row deleted. (`S08-A9`, `S08-A38`, `S08-A39`)
11. **Repair.** At its start `run` repairs rows left in `writing` under `dest`: if the target exists and its BLAKE3
    equals `file_hash`, the row becomes `done`; otherwise the row is deleted (`Library::delete_export(hash, path)`, new)
    and its `tmp` file, if present, is removed. `run` never deletes a file by pattern; it removes only `tmp` files
    named in `writing` rows. A kill leaves only such `tmp` files and never a half-written target. (`S08-A22`, `S08-A23`,
    `S08-A37`, `S08-A42`)
12. **Repeat.** `run` skips an item when the `exports` row for (hash, target path) is `done` with the item's
    `edit_hash` and the `format`, `quality`, `width`, `height`, `metadata`, `enlarge` and `format_v` this plan would produce, and the file
    exists with the recorded `bytes`. So the same plan again writes nothing, a new `Pending` plan does only what is
    left, and a new `All` plan with another quality or `metadata` exports again. (`S08-A23`, `S08-A24`, `S08-A36`)
13. **One run per destination.** `run` takes an OS file lock on `<dest>/.rawflow-export.lock`; a second run to the same
    `dest` returns `E_EXPORT_BUSY` and writes nothing. (`S08-A42`)
14. **Stale plan.** A photo whose edit hash, as computed in behaviour 9, is not the item's `edit_hash` is not exported
    in this run; it is put in `failed` with `E_EXPORT_PLAN`. The edit hash is S01's (it includes the preset fingerprint
    and `PIPELINE_VERSION`), so a preset edited after the plan gives `E_EXPORT_PLAN` too. The next `Pending` plan
    includes the photo. `run` never re-plans by itself. (`S08-A28`, `S08-A45`)
15. **One failure does not stop the rest.** A photo that fails in `run` is in `failed` with its code; the others
    continue. A `record_export` failure after the file is written puts the photo in `failed` with the library code;
    behaviour 11 repairs the row. (`S08-A20`, `S08-A44`)
16. **Progress and cancel.** `progress` is called after each photo with `done`, `total`, `current`. Cancel stops
    starting photos; the ones in flight finish; no `tmp` file remains. (`S08-A25`, `S08-A26`)
17. **Disk full.** The run stops with `stopped = E_EXPORT_DISK_FULL`, the photo in flight leaves no file, the files
    already written stay and are recorded. (`S08-A27`)
18. **Memory.** `jobs` photos are rendered at once. One full-resolution render of a 24-megapixel RAW holds about 1 GB
    (three f32 channels plus working copies), so `jobs` is capped at 8 and defaults to `min(4, max(1, cores / 2))`:
    half the cores keep the machine usable, 4 bounds memory near 4 GB. A 16-bit export also holds a `u16` RGB buffer
    (6 bytes per pixel) beside the float frame; the default and the cap are unchanged. Each photo's render and encode
    also hold a background decode permit (`mem` gate, `clamp(RAM / 4 GiB, 1, 8)` permits, shared with library
    thumbnails, `render::render` and cull's RAW reads), so at most that many full-resolution renders exist at once
    whatever `jobs` is; `jobs` still sets the worker count. (`S08-A4`, `S08-A55`)
19. **Record.** Each written file stores its row fields (§3.4) through `Library::record_export`. "Changed" depends only
    on the edit hash, never on them. (`S08-A31`)
20. **CLI.** `rawflow export` maps its flags to `ExportSettings` and prints the plan (`--plan`) or the report as JSON.
    (`S08-A32`)
21. **Every version** (`every_version`, off by default). For a photo with versions (S05 item 18), one more file per version
    that is not open. The open version keeps the photo's own file name (items 5 to 8); each other one is
    `<that file's stem> <version name>` plus the extension, with `/ \ : * ? " < > |` in the name written as `-`. The extra
    files take no `{seq}`, never replace a foreign file (item 6), and are pending by the same rule as item 8, each against its
    own file. A photo whose open version is skipped exports none of its versions.
    Their rows carry the version's `slot`; a version's file is current only by its own row, and a file that stays is never
    given to another version (names such as "A/B" and "A-B" give the same file name; `S08-A58`). These rows **never count for the photo's export state**: "exported" and "changed" are about the open
    version's own file, so after a switch the photo reads as changed until it is exported again. Whether an extra file is
    out of date is not shown anywhere; the next run with the option on rewrites it. Renaming, deleting or opening a version leaves its
    old ` <name>` file on disk. `written` and `failed` hold the photo's hash once per file. (`S08-A56`–`S08-A58`)
22. **Subject light without its model.** The render leaves the light out when the model that finds people is not installed.
    Such a file is not made: the photo (or that version of it) goes to the plan's `skipped`, or to the report's `failed` when
    the model went after the plan, with `E_MODEL_MISSING`, and stays pending. While a run with such a photo goes on the
    model cannot be removed (S09 item 11). A file made with the light stays current when the model is removed later: its edit
    did not change. `plan` and `run` check it themselves, for each version by its own edit, and items 5 and 21 hold: the photo
    takes no `{seq}`, and one whose open version is skipped exports none of its versions. In a build without the `clip` feature the model is never there. (`S08-A60`)
23. **A mask without its model** (S02 §3.3c) is item 22 again: `E_MODEL_MISSING`, nothing written, pending, and exported once
    the model is there. Also when the document names another model than this build has, for every sky mask (no build has a model
    for it yet), and when the model's file is there but gives no answer, which only the render finds out. A mask that is off or changes nothing asks for no
    model. "No person found" is an answer: that photo is exported, without the mask. (`S08-A61`)

**Speed (blueprint §3.6c).** Within one photo, resize and quantise run in parallel over rows, and stage 5 (S02) is
parallel over rows, so the serial tail after the render uses all cores; `jobs` photos run at once on top. Changes
of S02's *exact* and *invisible* tiers apply to export by default (S02 §2, "Speed"); a *visible*-tier change applies
only behind the "Faster processing" setting, off by default. A faster JPEG encoder for Apple Silicon is not adopted:
§7 question.

## 3. Data and API contract

### 3.1 `ExportSettings`

| Field | Type | Range | Default |
|---|---|---|---|
| `dest` | path | an existing, writable folder | none: asked the first time, then remembered |
| `format` | `Jpeg` \| `Tiff16` \| `Png16` | — | `Jpeg` |
| `quality` | u8 | 1..=100; ignored for `Tiff16`, `Png16` | 90 |
| `resize` | `Original` \| `LongEdge(u32)` | 256..=20000 px; never upscales | `Original` |
| `enlarge` | `None` \| `Factor(2 \| 4)` \| `LongEdge(u32)`, with a `method` (S12: `standard` or a model role) | S12's output-size cap; applied after `resize` | `None` |
| `name` | template string | tokens below; other `{…}` → `E_EXPORT_NAME`; result one valid file name | `{name}` |
| `metadata` | `All` \| `NoGps` \| `None` | — | `NoGps` (owner, 2026-12-28; was `All`) |
| `scope` | `Pending` \| `All` | — | `Pending` |
| `jobs` | u8 | 1..=8 | `min(4, max(1, cores / 2))` |
| `every_version` | bool | — | false |

| Token | Value |
|---|---|
| `{name}` | the original file's stem |
| `{seq}` | 1-based position among the items that will be written, in plan order; at least 4 digits (zero-padded), grows past 9999 |
| `{date}` | capture date `YYYY-MM-DD`; the file's mtime date (local time zone) when the capture date is unknown |
| `{preset}` | the preset id of the document (without `@version`), or `none` |

### 3.2 Core API (`export` module; CLI and app only call these)

| Function / type | Contract |
|---|---|
| `export::plan(keys: &[ItemKey], &ExportSettings) -> Result<ExportPlan, ExportError>` | writes nothing; errors: `E_EXPORT_DEST`, `E_EXPORT_NAME`, `E_EXPORT_SETTING`, `Library(EditError)` |
| `ExportPlan { settings: ExportSettings, items: Vec<PlanItem>, skipped: Vec<(ItemKey, String)> }` | `PlanItem { hash: Hash, source_path: PathBuf, target_path: PathBuf, action: Write \| Overwrite, edit_hash: String }`; `edit_hash` is the hash the plan saw |
| `export::run(&ExportPlan, progress: &dyn Fn(Progress), cancel: &AtomicBool) -> Result<ExportReport, ExportError>` | `Progress { done: u64, total: u64, current: Option<PathBuf> }` (S04 §3.2); `total` = `items.len()` |
| `ExportReport { written: Vec<Hash>, failed: Vec<(Hash, String)>, cancelled: bool, stopped: Option<String> }` | `cancelled` false unless the flag stopped the run; `stopped` = the code that ended the run early (None) |
| `ExportError` | the codes of §3.3 plus `Library(EditError)`, which keeps the inner code: `plan` and `run` fail as a whole with `E_LIBRARY_IO` or `E_LIBRARY_BUSY` |
| `Library::record_export(hash, path, edit_hash, ExportMeta) -> Result<(), EditError>` | new (S01 allows additions); does what `mark_exported` does and fills the §3.4 columns; `ExportMeta { format, width: u32, height: u32, quality: u8, bytes: u64, metadata, enlarge: Option<String>, format_v: u32, file_hash: String, state, tmp: Option<String> }`; S01's `mark_exported` stays and leaves them NULL |
| `Library::delete_export(hash, path) -> Result<(), EditError>` | new; deletes that one `exports` row |

Codes in `skipped`, `failed` and `stopped` are strings, whichever enum they come from (`EditError`, `RenderError`,
`ExportError`, and from Phase 7 S12's `UpscaleError`). The user sees one line after a run: "Exported N photos. K skipped — show details." (N =
`written.len()`, K = `skipped` plus `failed`) and the list with each reason.

### 3.3 Codes

`ExportError` codes: `E_EXPORT_DEST`, `E_EXPORT_DISK_FULL`, `E_EXPORT_WOULD_OVERWRITE`, `E_EXPORT_OFFLINE`,
`E_EXPORT_NAME`, `E_EXPORT_PLAN`, `E_EXPORT_SETTING` (name, why), `E_EXPORT_BUSY`. Per-photo codes taken from S01 and
S04: `E_DOC_NEWER`, `E_DOC_PARSE` (a stored document that fails validation is S01's "unreadable"), `E_PRESET_MISSING`,
`E_FILE_UNREADABLE`, `E_PHOTO_UNKNOWN`, `E_FORMAT_UNSUPPORTED`; and from S02 (`RenderError`): `E_DECODE_UNSUPPORTED`,
`E_DECODE_CORRUPT`, `E_LUT_MISSING`, `E_RENDER_IO`, `E_RENDER_ENCODE`. From S12 (`UpscaleError`, when `enlarge` is
set): `E_UPSCALE_TOO_LARGE` and `E_ARG` from `output_size` (`LongEdge` over 4× that photo's long edge) (plan, in
`skipped`), `E_UPSCALE_MEMORY`, `E_UPSCALE_NO_MODEL` and `E_UPSCALE_HASH` (run, in `failed`); S12
§4 gives their meaning. `E_MODEL_MISSING` is items 22's and 23's (plan: `skipped`; run: `failed`). §4 gives each one's meaning.

### 3.4 `exports` table (S01 §3.4), additive

| Column | Type | Range | Default |
|---|---|---|---|
| `format` | TEXT NULL | `jpeg` \| `tiff16` \| `png16` | NULL (read as `jpeg`) |
| `width`, `height` | INTEGER NULL | ≥ 1 px, the written size | NULL (rows made before S08) |
| `quality` | INTEGER NULL | 1..=100 | NULL |
| `bytes` | INTEGER NULL | ≥ 1, the written file size | NULL |
| `metadata` | TEXT NULL | `all` \| `no_gps` \| `none` | NULL |
| `enlarge` | TEXT NULL | NULL (no enlarge) \| `standard` \| `<role>;<model name>;<model sha256>` (S12 §3); compared as a string by items 8 and 12 | NULL |
| `format_v` | INTEGER NULL | 1 = this sheet's output rules | NULL |
| `file_hash` | TEXT NULL | 64 lower-case hex, BLAKE3 of the written file (JPEG, TIFF or PNG) | NULL |
| `state` | TEXT | `writing` \| `done` | `done` |
| `tmp` | TEXT NULL | path of the temp file while `writing` | NULL |
| `slot` | INTEGER | NULL = the photo's own file; else the version, not open then, that was rendered (item 21) | NULL |

A row without `file_hash` (made by `mark_exported`) never matches a file, so its file counts as foreign. A photo
exported as JPEG and then as TIFF to one folder has two rows (different paths) and two files.

### 3.5 CLI

`rawflow export [ids…] --dest <dir> [--format jpeg|tiff16|png16] [--quality n] [--long-edge px] [--name tpl] [--metadata all|no-gps|none] [--all] [--every-version]
[--jobs n] [--plan]`. `--all` = `scope All`; `--long-edge px` = `LongEdge(px)`; absent flags take the stored setting,
then the default (`--format` default `jpeg`; an unknown value → `E_EXPORT_SETTING`). `--plan` prints the plan as JSON and writes nothing; otherwise the report is printed. Output uses
the existing envelope `{"schema":1,"command":"export","ok":…}` with the plan or report inside it. No `--dest` and no remembered `dest` → `E_EXPORT_DEST`. The v1 flags keep
working: `--out <dir>` is `--dest <dir>`, and a v1 shoot invocation with neither `--out` nor `--dest` (and none
remembered) uses the default `~/Pictures/rawflow/Exports/<shoot>` (S13 §2 item 3; v1 used `~/Pictures/rawflow/<shoot>`) instead of `E_EXPORT_DEST`.

**Settled in the Phase 2 build (2026-12-08; STATE 51–55, 58).**
- §2.8, §2.12: for 16-bit TIFF/PNG, `quality` and `metadata` are recorded but do not make a row pending or a repeat.
- §2.12 size match: at `Original` size a RAW row matches within 2 % (at least 64 px) of `photo_meta`; when the settings resize, the long edge must match exactly.
- §2.15: a record failure after the file is placed puts the photo in `failed` and stops the run; `run` returns `Ok(report)` with `stopped`, and photos already written stay in `written`.
- §3.1: the `{date}` mtime fallback is the UTC date.
- §3.5 CLI: with no ids, `export` takes the photos of the `--shoot` (or newest migrated) shoot minus rejects, or every library-folder photo minus rejects when nothing is migrated. A missing `--dest`/`--out` is created by a run; `--plan` reports it as `will_create`. `--dest` and `--out` with different values give `E_ARG`. A numeric flag too large for its type gives `E_ARG`; an in-type value out of range gives `E_EXPORT_SETTING`.
- `plan` compares an existing target by size and mtime; `run` checks its BLAKE3 before trusting it. The lock file stays after a run and is reused.

## 4. Failure modes

| Code | When | The user sees | State left |
|---|---|---|---|
| `E_EXPORT_SETTING` (name, why) | a setting outside its range, or an unknown `format` | "`<name>`: `<why>`." | nothing starts; nothing written |
| `E_EXPORT_DEST` | `dest` missing or not writable, at plan or at the start of `run`; CLI with no `--dest` and none remembered | "Choose another folder; rawflow cannot write to `<dest>`." | nothing written; no `exports` row |
| `E_EXPORT_BUSY` | another `run` holds the lock of `<dest>` | "An export to this folder is already running." | nothing written |
| `E_EXPORT_DISK_FULL` | a write fails with no space | "The disk is full. N photos were exported; the rest are waiting." | run stops, `stopped` is set; written files stay with their rows; no `tmp` file; the rest stay pending |
| `E_EXPORT_WOULD_OVERWRITE` | target is the canonical path of a known original (per photo, in `skipped`; in `failed` when found in `run`) | "`<name>` would replace an original. Choose another folder or name." | original untouched; other photos go on |
| `E_EXPORT_OFFLINE` | no present path for the photo (per photo) | "The original is not on disk. Reconnect it and export again." | nothing written for that photo |
| `E_EXPORT_NAME` | unknown token, empty result, `/`, `\`, NUL, `.` or `..` in the result, or over 200 bytes before the extension | "The file name pattern is not valid: `<why>`." | nothing starts; nothing written |
| `E_EXPORT_PLAN` | the edit hash at render time differs from the item's `edit_hash` (per photo, in `failed`) | "`<name>` was edited after the plan. It is not exported yet; export again." | no file written for it; row unchanged; included by the next plan |
| `E_LIBRARY_IO`, `E_LIBRARY_BUSY` (via `Library(EditError)`) | the library fails in `plan` or `run` | S01's text | `plan`: nothing written; `run`: stops, written files stay, `writing` rows are repaired by the next run |
| `E_PHOTO_UNKNOWN` | a `Hash` key the library does not hold (per key, in `skipped`) | S01's text | nothing written |
| `E_FORMAT_UNSUPPORTED` | the original's extension is not in S04 item 1 (per photo) | S04's text | nothing written for it |
| `E_DOC_NEWER` | document `v` above 2 (per photo) | S01's text | nothing written |
| `E_DOC_PARSE` | stored document unreadable (per photo) | S01's text | nothing written |
| `E_PRESET_MISSING` | the document's preset is not installed (per photo) | S01's text | nothing written; document unchanged |
| `E_MODEL_MISSING` | the document has Subject light or a mask whose model is not here (per photo) | "its Subject light or mask needs the "Finding people" download; get it in Settings, or reset it in Edit" (Mac app); the CLI prints the code | nothing written; the photo stays pending |
| `E_FILE_UNREADABLE` | a `Pending` key's file cannot be read or hashed at plan (per key, in `skipped`) | S04's text | nothing written for it; others go on |
| `E_DECODE_UNSUPPORTED`, `E_DECODE_CORRUPT`, `E_LUT_MISSING`, `E_RENDER_IO`, `E_RENDER_ENCODE` (S02) | the render in `run` fails (per photo, in `failed`) | S02's text | nothing written for it; others go on |

## 5. Acceptance cases

Fixtures: three RAW photos A, B, C (6000×4000, 24 MP) with camera model `ILCE-7M4` and GPS tags in the EXIF of the
RAW itself, all `Left`, in a read-write folder `/p`; `dest` is an empty folder `/d`. The format is `Jpeg` (extension `.jpg`) unless a case says otherwise.

| Id | Case |
|---|---|
| S08-A1 | `ExportSettings::default()` has quality 90, `Original`, name `{name}`, `NoGps` metadata, `Pending` scope, no `dest`; `jobs` is 1 with 1 core, 1 with 2, 4 with 8, 4 with 64. |
| S08-A2 | `quality` 1 and 100 plan fine and the files decode; 0 and 101 fail the plan with `E_EXPORT_SETTING` and write nothing. The quality-1 file is smaller than the quality-100 file of the same photo. |
| S08-A3 | `LongEdge(256)` and `LongEdge(20000)` plan fine; `LongEdge(255)` and `LongEdge(20001)` fail the plan with `E_EXPORT_SETTING` and write nothing. |
| S08-A4 | `jobs` 1 and 8 plan fine; 0 and 9 fail with `E_EXPORT_SETTING`. With `jobs` 2 never more than 2 renders are in flight (counted in a test hook). |
| S08-A5 | A (6000×4000) with `LongEdge(3000)` writes 3000×2000. A with crop `[0,0,0.5,1]` and `LongEdge(2000)` writes 1500×2000. `Original` with that crop writes 3000×4000. |
| S08-A6 | A 1000×800 photo with `LongEdge(4000)` writes 1000×800. A with `LongEdge(6000)` writes 6000×4000, equal to `Original`. |
| S08-A7 | `DSC01234.ARW`, captured 2026-03-05, preset `true-natural@1.0.0`, third item to be written, template `{name}_{seq}_{date}_{preset}` → `DSC01234_0003_2026-03-05_true-natural.jpg`. With no capture date and a file mtime on 2025-12-31 (UTC) `{date}` is `2025-12-31`; the mtime fallback uses the UTC date (STATE 51); with no preset `{preset}` is `none`. |
| S08-A8 | Templates `{foo}`, `{name}/x`, `{name}\x`, `..`, the empty string and a template giving a 201-byte name each fail `plan` with `E_EXPORT_NAME`; `/d` stays empty and no `exports` row exists. |
| S08-A9 | `/d/DSC01.jpg` exists and rawflow did not write it: A's target is `/d/DSC01-2.jpg`, action `Write`, and the foreign file keeps its bytes. If `DSC01-2.jpg` also exists, the target is `DSC01-3.jpg`. |
| S08-A10 | A known original `/p/IMG.jpg` and `dest` `/p` with template `{name}`: that photo is in `skipped` with `E_EXPORT_WOULD_OVERWRITE`, the original's bytes are unchanged, and B and C are still planned. |
| S08-A11 | Export A, edit A, make a `Pending` plan: A's target is the same path, no suffix, action `Overwrite`; after `run` the file holds the new render and the row has the new `edit_hash`. |
| S08-A12 | Photos `/p/1/IMG.ARW` and `/p/2/IMG.ARW` exported together give `IMG.jpg` and `IMG-2.jpg` in plan order. |
| S08-A13 | `NoGps` on a RAW-only photo whose EXIF has GPS: the output has no GPS IFD, `Model` is `ILCE-7M4`, and no IFD1 thumbnail exists. |
| S08-A14 | `None`: the output has only Orientation 1 and ColorSpace sRGB (no `Model`, `LensModel`, `DateTimeOriginal`, serial or GPS) and still decodes. |
| S08-A15 | `All` on a RAW-only photo: the output has `Model`, `DateTimeOriginal` and the GPS IFD of the original; a field the original lacks (`Artist`) is absent. |
| S08-A16 | A RAW with source orientation 6 (portrait) writes pixels upright with width and height swapped, and orientation 1 (or no tag when `None`). |
| S08-A17 | Export A, B, C; edit B; a `Pending` plan has 1 item (B, `Overwrite`) and `skipped` is empty. |
| S08-A18 | After A17, a plan with scope `All` has 3 items, all `Overwrite`. |
| S08-A19 | A offline, B newer document (`v` 3), C unreadable document, D preset not installed, E ok: the plan has 1 item (E) and `skipped` holds `E_EXPORT_OFFLINE`, `E_DOC_NEWER`, `E_DOC_PARSE`, `E_PRESET_MISSING`; after `run` the line is "Exported 1 photos. 4 skipped — show details." |
| S08-A20 | A `Pending(path)` key of a file that cannot be hashed goes to `skipped` with `E_FILE_UNREADABLE`. B's file is cut to 100 bytes after the plan: `run` puts B in `failed` with `E_FILE_UNREADABLE` (a changed file is not that photo any more, S04 item 10a), writes A and C, and leaves no `tmp` file. |
| S08-A21 | `dest` that does not exist, and `dest` read-only: `plan` returns `E_EXPORT_DEST`. `dest` removed after the plan: `run` returns `E_EXPORT_DEST` and writes nothing. |
| S08-A22 | A `writing` row whose `tmp` is `/d/x.jpg.1a2b3c4d.rawflow-tmp` (file present) and no target: when `run` starts the row and the tmp file are gone. For each photo the target appears by rename only (a hook that kills after the tmp write leaves the old target intact). |
| S08-A23 | 10 photos, `jobs` 2, killed after 3 are written: at most 2 `tmp` files remain and no target is partial; a new `Pending` plan has 7 items (killed after the third rename but before its record: 8 items, the third file's `writing` row is repaired); after its `run` the 3 first files are byte-identical to before, no `tmp` file remains and `export_counts.left` is 0. |
| S08-A24 | `run` of a plan, then `run` of the same plan again with nothing changed: the second report has no `written` and no target file is modified. A new `All` plan with `quality` 80 then exports all three again. A target deleted after the first run is written again to the same path; a target changed by the user is kept and the new render goes to `-2` (§2.10). |
| S08-A25 | 10 photos, `jobs` 1, cancel set inside `progress` after the first photo: `written` has 1 hash, `cancelled` true, the 9 others stay `Left`, no `tmp` file remains. |
| S08-A26 | `progress` is called after each photo, `done` rises 1 each call to `total` = 3, `current` is the photo's file name. |
| S08-A27 | `dest` on a volume with room for 1 file out of 3: `run` ends with `stopped` = `E_EXPORT_DISK_FULL` and `written` of length 1; 1 file and 1 `exports` row exist; no `tmp` file; the other 2 are still pending. |
| S08-A28 | Plan for A, B, C, then `commit` an edit to A, then `run`: A is in `failed` with `E_EXPORT_PLAN`, B and C are written, A's file is untouched, and the next `Pending` plan includes A. The same happens when A's preset file is edited after the plan. |
| S08-A29 | The same photo exported with a GPU adapter and with none (GPU disabled in a test hook) gives byte-identical files. |
| S08-A30 | The same 3 photos exported with `jobs` 1 and with `jobs` 8 give byte-identical files. |
| S08-A31 | After `run`, each `exports` row is `done` with `width` and `height` equal to the decoded file's size, `quality` and `metadata` equal to the settings, `format_v` 1, `file_hash` equal to the BLAKE3 of the file, `bytes` equal to its size, `tmp` NULL; `export_state` of the photo is `Exported`. A later export with another `quality` and unchanged edit leaves the state `Exported`. |
| S08-A32 | `rawflow export --dest /d --plan` prints plan JSON and `/d` stays empty; `--all --quality 80 --long-edge 2000 --name "{seq}-{name}" --metadata no-gps --jobs 2` gives the same settings as the struct; a v1 invocation still works. Every JSON output has `"schema": 1` and `"command": "export"`; with no `--dest` and none remembered the call returns `E_EXPORT_DEST`, except a v1 shoot invocation with neither `--out` nor `--dest`, which exports to `~/Pictures/rawflow/Exports/<shoot>`; `--out /d` acts as `--dest /d`. |
| S08-A33 | `/d/dsc01.JPG` exists (foreign): A named `DSC01` gets `DSC01-2.jpg`. A and B named `IMG` and `img` (different case) in one plan get `IMG.jpg` and `img-2.jpg`. |
| S08-A34 | Keys A, B, A: the plan has 2 items, A first. Keys A, B, C with B offline: A gets `{seq}` 0001 and C gets 0002. The 10000th item gets `10000`. |
| S08-A35 | The tmp file of a run is named `<target>.<8 hex>.rawflow-tmp` (not `.jpg.tmp`), the 8 hex differ between two runs; the encoder gets the setting's `quality` (90 by default). |
| S08-A36 | Export A, B, C with `All`, then export again with scope `All` and `metadata = None`: all 3 files are rewritten and hold no GPS and no `Model`; rows have `metadata` `none`. |
| S08-A37 | Kill (failpoint) between the rename and the final `done` update of A: the next `run` of a `Pending` plan writes no `A-2.jpg`, the row of A is `done` (file BLAKE3 equals `file_hash`) and A is not listed again. Killed after the `writing` row and before the rename: `export_state` of A is `Left` (or `Changed`), not `Exported`. |
| S08-A38 | Export A; the user edits `/d/A.jpg` in another program; A is edited in rawflow and exported again: `/d/A.jpg` keeps the user's bytes and the new render is `/d/A-2.jpg` with its own `done` row. |
| S08-A39 | Plan for A with `/d/A.jpg` absent (action `Write`); a foreign `/d/A.jpg` is created before `run`: it keeps its bytes and A is written as `/d/A-2.jpg`. |
| S08-A40 | Export A, B, C to `/d1`; a `Pending` plan to `/d2` has 3 items. Edit B: a `Pending` plan to `/d1` has 1 item; `export_counts.exported` is 2 while `/d2` is still out of date and `changed` 1. |
| S08-A41 | Template `{seq}-{name}`, A, B, C exported to `/d` as `0001-A.jpg`, `0002-B.jpg`, `0003-C.jpg`; edit B and export `Pending`: the plan has 1 item whose target is `/d/0002-B.jpg` (not `0001-B.jpg`), and no other file appears. |
| S08-A42 | A second `run` started while one holds `/d`: it returns `E_EXPORT_BUSY` and writes nothing. A user file `/d/notes.rawflow-tmp` is untouched by a run, as is a `*.rawflow-tmp` file no `writing` row names. |
| S08-A43 | `dest` given as a symlink to the folder `/p` of originals, template `{name}`, original `/p/IMG.JPG`: the target `IMG.jpg` is refused with `E_EXPORT_WOULD_OVERWRITE`. The same for an original `img.jpg` and a target `IMG.jpg`. An original added to `paths` at the target between `plan` and `run` is refused in `run` (A in `failed`). |
| S08-A44 | A library failing with `E_LIBRARY_IO` during `plan` returns `Err(Library(E_LIBRARY_IO))`, nothing written. A `Hash` key not in the library goes to `skipped` with `E_PHOTO_UNKNOWN`; a file whose extension is not in S04 item 1 goes to `skipped` with `E_FORMAT_UNSUPPORTED`; a truncated RAW goes to `failed` with `E_DECODE_CORRUPT`. `record_export` failing for A after its file is written puts A in `failed` with the library code; the next `run` repairs the row. |
| S08-A46 | A 4096-pixel-wide horizontal float ramp 0..1 exported as `Tiff16` and as `Png16`: each file reads back as 16-bit RGB with 4096 distinct levels per channel (more than 256), and the values equal `quantize16` of the frame exactly. |
| S08-A47 | One photo exported as `Jpeg` and as `Tiff16` comes from the same float frame: decoding the 16-bit file and re-quantising each value with `⌊q16/65535·255 + 0.5⌋` equals `quantize8` of the frame for at least 99.9 % of values and never differs by more than 1. |
| S08-A48 | `Tiff16` exports of one photo with `quality` 1 and with `quality` 100 are byte-identical; so are the `Png16` ones. |
| S08-A49 | Exporting A as `Jpeg` then as `Tiff16` to `/d` gives `A.jpg` and `A.tif`, two `exports` rows, and `Png16` gives `A.png`; a `Pending` plan with `Tiff16` after only the JPEG export has 1 item. A default export is still an 8-bit JPEG whose bytes equal those made before this amendment. |
| S08-A50 | `Tiff16` and `Png16` exports of a photo with GPS and `metadata` `All` hold no EXIF block and no GPS data. |
| S08-A51 | `--format webp` and `--format tiff8` return `E_EXPORT_SETTING`; `--format tiff16` gives `.tif` files; with no `--format` the files are `.jpg`. |
| S08-A52 | An existing foreign `/d/A.tif`: a `Tiff16` export of A gets `/d/A-2.tif` and the foreign file keeps its bytes; an original `/p/A.png` with `dest` `/p` and `Png16` is refused with `E_EXPORT_WOULD_OVERWRITE`. |
| S08-A45 | Failpoint `export.after_hash` (defined in S11) commits an edit to A between the hashing and the render: A is rendered from the document that was hashed and the row records that document's hash (not the new one), so A shows `Changed` afterwards and the next `Pending` plan includes it. |
| S08-A53 | A `Jpeg`, a `Tiff16` and a `Png16` export each read back with an ICC profile whose bytes equal the bundled sRGB profile, with `metadata` `All` and with `None`; the decoded JPEG pixels equal those of the same export made without the profile. |
| S08-A54 | With `enlarge = None` the export bytes are unchanged by the hook. With `enlarge = Factor(2), method = standard`, a 1000×800 export becomes a separate file `A-up2.jpg` of 2000×1600 beside `A.jpg`, and its `exports` row records `enlarge` = `standard`. |
| S08-A55 | `jobs` 8 over a gate of 2 decode permits (1 background): every photo's render takes a permit and at most 2 renders hold one at once. |
| S08-A56 | Three versions, the third open, name `a`: `every_version` writes `a.jpg`, `a Version 1.jpg`, `a B&W- 1-2.jpg` (from "B&W: 1/2"); a second run writes nothing; after a switch the state is `changed` and `a.jpg` is still the open version's target; a changed version is written over its own file; with `{seq}` the next photo is 0002. |
| S08-A57 | A plan with versions, then a switch: both items fail with `E_EXPORT_PLAN`, nothing is written. |
| S08-A58 | Versions "A/B" and "A-B" export to `a A-B.jpg` and `a A-B-2.jpg`; after an edit of the second only `a A-B-2.jpg` is written. "B-2" exported, then an equal version "B" added: `a B.jpg` is written. |
| S08-A59 | A 16-bit PNG at `Original`, and at `LongEdge` = its own size, holds `quantize16` of the frame; at `LongEdge(256)` neighbouring pixels differ more than in the frame after `resize` alone and the mean is the same. Waves of 8 to 2.3 output pixels come out closer to their own strength than without the sharpening, and never above it. |
| S08-A60 | A photo with Subject light and a plain one, no people model: the plan has the plain one, and the other in `skipped` with `E_MODEL_MISSING`; a run of a plan made before the model went writes the plain one and puts the other in `failed` with the same code, no file and no row. With the model there it is planned and exported. The model removed again: a `Pending` plan is empty. |
| S08-A61 | An inverted people mask, a sky mask and a people mask that is off. With a file of the model's size that gives no answer: the first is planned and fails in the run, the second is skipped, the third is written. Without the file: both skipped, and a run of the earlier plan fails the first. Always `E_MODEL_MISSING`, no file, state `left`, and the `edited` thumbnail is `base`. With the real model the first is exported (skip `model`). |

## 6. Non-goals

8-bit TIFF, 8-bit PNG and WebP output (tier N); watermark; a setting for output sharpening (item 3 has a fixed one); before/after image; colour spaces other
than sRGB; uploading or sharing; exporting to the original's folder by default; the GPU path for export.

## 7. Open questions

| # | Question | Owner |
|---|---|---|
| Q1 | Which sRGB ICC profile file is bundled (a compact, freely licensed one; candidate: a CC0 compact sRGB v4 profile) — its licence must be read at the source first. If none qualifies, the profile is built by our own code from the sRGB primaries and curve. | orchestrator, Phase 2 |
| Q2 | A faster JPEG encoder (the current one runs scalar on Apple Silicon): adopted only if its licence is read at the source, encode time alone is measured first (S11's per-stage timers), and decoded output differs by at most 1/255 (S02's invisible tier). | orchestrator, Phase 2 |
