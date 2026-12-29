# S01 — Edit model, storage and schema v2

> Status: draft for owner signature (2026-12-07); **accepted 2026-12-07** by the planning session under the sign-off rule (blueprint §7) after reviewer "no blocker"; Q1, Q2, Q4 accepted by the owner. Implements `docs/v2/BLUEPRINT.md` §3.3;
> grounded in `look.rs` and `index.rs` at `d178220`. Other sheets take names, types and error codes from here.

## 1. Purpose

Fix, once, what a photo's edit is, where it is stored, how old data is read and how history works, so later sheets
add to it without reworking it. Pixel maths is S02; folder scanning and filters are S04; merge rules are S07.

## 2. Behaviour

1. **Identity.** A photo is its original's BLAKE3 hash (64 lower-case hex). Paths are only locations. Two files with
   equal bytes are one photo and share one edit. (`S01-A1`)
2. **One document per photo.** The edit document (`EditDoc`, §3.1) holds everything that changes pixels. Rating and
   flag are per-photo state beside it (§3.4), so undo never touches them. Setting a rating or flag to its current
   value writes nothing. (`S01-A2`)
3. **The preset reference moves inside the document** (`preset`; a v1 index column). One value then serves history,
   undo of a preset change, copy/paste, the sidecar and the edit hash. `resolve(preset, edit)` keeps its two
   arguments; the caller looks the preset up.
4. **A photo with no stored document** renders as the implicit document `{"v":2,"preset":"true-natural@1.0.0"}` (v1
   `DEFAULT_PRESET`). (`S01-A3`)
5. **Ops are typed, at most one of each kind.** Pipeline order is fixed by the core (S02), never by list order. Two
   ops hold lists: `retouch` (owner, 2026-12-23), whose spots, `heal`, `red_eye` or `clone`, are applied in list order,
   and `local` (owner, 2026-12-25), whose masks add up (§3.2.1). The op names
   `heal` and `mask` stay reserved: a document containing them is invalid. (`S01-A4`, `S01-A5`, `S01-A40`, `S01-A42`)
6. **Neutral.** Every op field (§3.2) has a neutral value at which it changes no pixel; an absent field is at its
   default; default equals neutral except for `optics.distortion`. The document-level `strength` and
   `normalize.auto_wb` are not op fields and have their own defaults (§3.1). (`S01-A6`)
7. **Version rule.** `v` is the lowest schema version that can express the document. Any new field, op or enum value
   is a new version (parsing is strict). The reader looks at `v` before strict parsing: absent → v1 P1 flat object; a
   JSON integer 1 → migrate (§3.6); 2 or 3 → parse; above 3 → not parsed, kept byte for byte, read-only (`E_DOC_NEWER`);
   anything else (0, negative, fraction, string, null) → `E_DOC_INVALID`. Every older version has a migration and a
   fixture test. Presets and share codes follow the same rule (S06). (`S01-A7`–`S01-A10`)
   **Version 3** (2026-12-25) came with `basic.split_tone.midtone_hue` and `.midtone_sat`, `optics.distortion_amount`, the
   spot kind `clone` and the `local` op. A document is written with `v` 3 only while one of them is away from its default;
   otherwise it is written with `v` 2, byte for byte as before, so its edit hash stays. A reader takes either number for
   either content. (`S01-A41`)
   *Note (decided 2026-12-14, owner):* until the first release, fields may be added without a version bump. `detail.dehaze`,
   `detail.nr.detail` and the `retouch` op went into v2 that way. The rule
   above applies in full from the first release on.
   *Added with version 3 (2026-12-25, not an owner decision):* v2 is closed, and only v3 may still grow until that release.
8. **Preset = partial document.** A preset's look is an op list limited to `basic`, `curve`, `detail`, `effects`, plus
   its LUT. It never holds `geometry`, `optics`, `retouch`, `local`, `basic.wb_preset`, `basic.wb_pick`, `strength` or `subject_lift`. The preset-level
   `normalize` (`exposure_target_ev`, `auto_wb`) of v1 stays: it is the look's intent, not a measurement of one photo.
   (`S01-A11`; §7 Q1)
9. **Strength** combines preset and photo as in v1, `preset × strength + photo`, extended to the new ops (§3.3). The
   sum is not clamped here; S02 states each formula's domain. (`S01-A12`)
10. **History.** Each committed change appends the whole new document; a cursor marks the current entry. The first
    commit on a photo first appends the document it had before (`origin = initial`), so undo can reach the unedited
    state. Undo and redo move the cursor over unpinned entries. A commit made after undo removes the unpinned entries
    above the cursor, then appends. The document of an entry is never modified. Pinned entries are skipped by undo and redo, survive
    truncation and the bound, and return only through `restore`, which appends a copy. `go_to_step` moves the cursor to any
    unpinned entry, as that many undos or redos (S15 §3.7). A step can be given a name (`name_step`); a named entry that truncation, the
    bound or a deleted version would remove is pinned instead, so names never change what undo does. Bound: 200 unpinned entries per
    photo; beyond it the oldest unpinned entry that is not the cursor is removed. A commit equal to the current
    document writes nothing. `reset` commits the implicit document. (`S01-A13`–`S01-A18`)
11. **Storage.** Photos stay where the user keeps them. One library database in app data maps hash → known paths and
    holds state and history. `state()` checks the file system: a hash none of whose paths exists is **offline**
    (`paths.present` is only a cache of that check). An offline photo's state stays editable; nothing is removed
    because a file is absent. (`S01-A19`, `S01-A20`)
12. **Revisions.** Each field group (`edit`, `rating`, `flag`) has a counter that rises by 1 on every local change of
    that group (`snapshot` and no-op calls do not raise it). Sync alone may also set it, to an adopted remote winner's
    value, and records the last writer's device per group (S07 §2.5, §3.4). The library has one device id. (`S01-A21`)
13. **Migration from v1.** `migrate_v1` copies edits, flags and export state from every v1 per-shoot index into the
    library, row by row, reading a copy so the v1 files are never opened; re-running does only what is left (§3.6).
    From then on every CLI command that touches an edit, look, cull flag or export state (`edit *`, `look *`, `cull`,
    `export`, `status`) goes through `Library` (§3.5); a v1 shoot id resolves to a hash through `migrations`, with no
    v1 index opened; it stays the store for import, cull suggestions, backup, free-card and card restore only.
    **The cull flag has one source:** after migration the library's `flag` is the truth; backup and free-card read
    the reject flag through `Library` by hash, never from the v1 `cull` column (the code change is carried in S04).
    (`S01-A22`–`S01-A27`, `S01-A34`–`S01-A37`)

## 3. Data and API contract

### 3.1 `EditDoc` v2 and v3 (JSON, `deny_unknown_fields` at every level)

| Field | Type | Range | Default (absent) | No-effect value |
|---|---|---|---|---|
| `v` | integer | 2 or 3 (required; the lowest that fits, §2 item 7) | — | — |
| `preset` | string `id@version`; `id` = `[a-z0-9-]+`, `version` = `[0-9A-Za-z.+_-]+`; ≤ 80 bytes | — | no preset | absent |
| `strength` | f64 | 0..1.5 | 1.0 | 0 (no preset effect) |
| `normalize.exposure_target_ev` | f64 | −2..2 | 0 | 0 |
| `normalize.auto_wb` | `off` \| `assist` \| `full` | — | the preset's; `assist` with no preset | `off` |
| `normalize.subject_lift` | f64 | −1..1.5 | 0 | 0 |
| `ops` | list of single-key objects, ≤ 1 per kind (§3.2) | — | `[]` | `[]` |

Canonical JSON (`to_canonical_json`): ops in the order `basic, curve, detail, effects, optics, geometry, retouch, local`; an op with
every field at default is omitted; op fields at default, `strength` 1.0 and an empty `normalize` are omitted; an
explicit `auto_wb` is always kept (its default depends on the preset). Equal edits give equal bytes. At most 64 KiB
when the content needs `v` 2, 160 KiB when it needs `v` 3: every limit of §3.2.1 reached at once, with 64 spots, takes 123,254 bytes.
Numbers are finite. (`S01-A28`, `S01-A43`)

### 3.2 Ops (every field optional; absent = default)

| Op.field | Type | Range | Default | Neutral | Source |
|---|---|---|---|---|---|
| `basic.exposure_ev` | f64 | −3..3 | 0 | 0 | v1 |
| `basic.temp`, `.tint`, `.contrast`, `.skew`, `.highlights`, `.shadows`, `.whites`, `.blacks`, `.saturation`, `.vibrance` | f64 | −100..100 | 0 | 0 | v1 |
| `basic.hsl.<hue>.h`, `.s`, `.l`; hue ∈ red orange yellow green aqua blue purple magenta | f64 | −100..100 | 0 | 0 | v1 |
| `basic.split_tone.shadow_hue`, `.highlight_hue` | f64 | 0..360 | 0 | any while the resolved `_sat` (§3.3) is 0 | v1 |
| `basic.split_tone.shadow_sat`, `.highlight_sat` | f64 | 0..100; own −100..100 (note below) | 0 | 0 | v1 |
| `basic.split_tone.midtone_hue`; `.midtone_sat` | f64 | 0..360; 0..100, own −100..100 (note below) | 0 | any while the resolved `_sat` is 0; 0 | v3 (2026-12-25) |
| `basic.split_tone.balance` | f64 | −100..100 | 0 | 0 | v1 |
| `basic.monochrome` | bool | — | false | false | v1 |
| `basic.wb_preset` | `as_shot` \| `daylight` \| `cloudy` \| `shade` \| `tungsten` \| `fluorescent` \| `flash` | — | `as_shot` | `as_shot` | new |
| `basic.wb_pick` | `[r, b]` gains relative to green, set by the grey-point picker | each 0.25..4 | `[1,1]` | `[1,1]` | new |
| `curve.luma`, `.r`, `.g`, `.b` | list of `[x, y]`; 2–16 points; x increasing by at least 1/1024 per point; first x = 0, last x = 1 | x, y ∈ 0..1 | `[[0,0],[1,1]]` | `[[0,0],[1,1]]` | new |
| `detail.clarity`, `effects.vignette` | f64 | −100..100 | 0 | 0 | v1 `basic.clarity`, `.vignette` |
| `detail.sharpen.amount` | f64 | 0..100; own −100..100 (note below) | 0 | 0 | new |
| `detail.sharpen.radius`; `.masking` | f64 | 0.5..3.0; 0..100 | absent (S02: renders as 1.0; 0), so an explicit value is always kept | any while the resolved amount (§3.3) is 0 | new |
| `detail.nr.luma`, `.color`, `effects.fade`, `effects.grain.amount` | f64 | 0..100; own −100..100 (note below) | 0 | 0 | nr new; v1 `basic.fade`, `.grain` |
| `detail.dehaze` | f64 | 0..100; own −100..100 (note below) | 0 | 0 | new (2026-12-14) |
| `detail.nr.detail` | f64 | 0..100 | absent (S02: renders as 50), so an explicit value is always kept | any while both resolved `nr` amounts (§3.3) are 0 | new (2026-12-13, `PIPELINE_VERSION` 5) |
| `effects.grain.size` | f64 | 0.5..4.0 | absent (S02: renders as 1.0) | any while the resolved amount (§3.3) is 0 | v1 `basic.grain` |
| `optics.distortion` | bool | — | **true** | false | v1 (always on) |
| `optics.distortion_amount` | f64 | −100..100 | 0 | 0 | v3 (2026-12-25): set by hand, on any lens and file kind, over the camera's own correction (S02 §3.9); positive straightens lines that bulge outward |
| `geometry.rotate` | integer | 0, 90, 180, 270 | 0 | 0 | v1 |
| `geometry.flip_h`, `.flip_v` | bool | — | false | false | new |
| `geometry.straighten` | f64 | −45..45 | 0 | 0 | v1 |
| `geometry.crop` | `[x, y, w, h]`, fractions of the rotated, flipped image | each 0..1; w, h ≥ 0.05; x+w ≤ 1; y+h ≤ 1 | `[0,0,1,1]` | `[0,0,1,1]` | v1 |
| `retouch.spots` | list of at most 64 spots (below) | — | `[]` | `[]` | new (2026-12-23); kind `clone` v3 (2026-12-25) |
| `local.masks` | list of at most 8 masks (§3.2.1) | — | `[]` | `[]` | v3 (2026-12-25); S02 §3.3c |

A spot is `{ kind, x, y, r, feather, sx?, sy? }`. `kind` is `heal`, `red_eye` or `clone`. `x`, `y` is the centre, 0..1 of the
decoded frame's width and height (sensor orientation, before lens and geometry); `r` is the radius as a fraction of
the decoded **width**, 0.001..0.25; `feather` is the soft share of the radius, 0..1, default 0.5. `sx`, `sy` is the
centre `heal` and `clone` copy from: required for both, refused for `red_eye`. `clone` copies the source as it is, `heal` fits it to its new surroundings. Strength never scales a spot and v1 has none.

UI "Auto" white balance sets `normalize.auto_wb = full`; the grey-point picker writes `basic.wb_pick` (§7 Q3).
Aspect presets only write `crop`. New fields follow the version rule (§2 item 7).
*Note (decided 2026-12-14, owner):* for the nine 0..100 add-fields (`basic.split_tone.shadow_sat`, `.midtone_sat`, `.highlight_sat`,
`detail.sharpen.amount`, `detail.nr.luma`, `.color`, `detail.dehaze`, `effects.fade`, `effects.grain.amount`) a photo's
own value in an `EditDoc` may be −100..100, so a photo can lower its preset's value; a preset (`validate_preset_ops`)
and the panel's slider track stay 0..100, and `resolve` floors the total at 0 (§3.3); the top is not clamped, as in
v1. `sharpen.masking` and `nr.detail` replace the preset's value (§3.3) and stay 0..100. No existing look changes: own
was never below 0 before, and a total above 100 renders as before. The change only widens what is accepted: a document
with a negative own value is refused (`E_DOC_RANGE`) by builds before 2026-12-14; none of those was ever released, so no
synced device runs one and the doc version stays (bump it, so older builds say `E_DOC_NEWER`, if a release ever
predates this). (`S01-A39`)

#### 3.2.1 Local adjustments (`local`, v3)

Masks and brush are in v2 by the owner's decision of 2026-12-25. Export (S02 §3.3c) and the preview (S03 §2.27) draw them.

| Object | Fields (absent = default) |
|---|---|
| mask | `parts` 1–6 (required); `invert` false; `off` false (kept, without effect); `amount` 0..1, default 1; `range`; `adjust` |
| part | `op` `add` (default) or `subtract`, the first part is `add`; `invert` false; `shape` (required), one of the six below |
| `linear` | `x0`, `y0` full effect, `x1`, `y1` none; each −1..2; the two ends differ |
| `radial` | centre `x`, `y` −1..2; `rx`, `ry` 0.001..2; `angle` −180..180 degrees clockwise; `feather` 0..1 |
| `brush` | `strokes`, in order: `r` 0.001..0.25, `soft` 0..1, `erase` false, `pts` as `x, y, x, y …`, integers 0..4095 across the frame on each axis |
| `lasso` (2026-12-28, S15 §3.6) | `loops`, in order: `cut` false, `pts` as in `brush`, at least three places. A loop closes itself; what it goes round is inside, also where it crosses itself. Kept as drawn |
| `subject`, `sky` | `model`, the id of the model that finds it: 1–64 bytes of `a-z 0-9 - _ .` |
| `range` | `luma`: four rising stops 0..1 (nothing up to the first, full from the second to the third, nothing from the fourth); `colour`: `hue` 0..360, full within `width` and fading over `soft` more, both 0..180. With both, a pixel must be in both |
| `adjust` | `exposure_ev` −3..3; `contrast`, `highlights`, `shadows`, `whites`, `blacks`, `temp`, `tint`, `saturation` −100..100; default 0 |

- **Positions** are fractions of the decoded frame, as for a spot, so crop, turn and flip never move a mask. Radii are
  fractions of the decoded **width**.
- **Weight.** Start at 0. Each part with weight `s` (after its own `invert`) gives `max(w, s)` for `add` and `w × (1 − s)`
  for `subtract`. `s` of an `add` part is × `range` first, except for a brush or lasso that is not the mask's first part: what is
  painted onto another shape counts whatever its brightness or colour. Then the mask's `invert`, which so means everything
  but the area, and × `amount`. The effects of all masks add up, so their order changes no pixel. (Changed 2026-12-26,
  before any build that stores masks was used: `range` came after `invert`, so an inverted sky left dark ground unchanged.)
- **No stored picture.** A mask is stored as its shapes, never as pixels. A mask whose `model` is not installed, or is
  another one than the document names, is skipped whole: an empty mask that is then inverted would change the entire photo.
- **Numbers** are stored on a 1e-4 grid and checked as stored. A bad mask is `E_DOC_INVALID` with the path
  (`local.masks[1].parts[0].shape.linear.y0`), or `local.masks` for a count.
- **The lasso came to version 3 without a bump:** no version has been released, so version 3 may still grow (§2 item 7). Builds from before it refuse such a document whole. (`S15-E20`)
- **Limits per document:** 8 masks, 400 strokes and loops together, 8,000 points of both. No pointer strokes were recorded; the points were measured on
  outlines traced from the 37 sample photos and simplified to an eighth of the brush radius, a stroke being half the photo's
  width of outline. Points per stroke, median / 90 % / most:

  | Brush radius | Subject outline | Tone edges |
  |---|---|---|
  | 0.004 | 46 / 54 / 67 | 83 / 110 / 126 |
  | 0.01 | 24 / 32 / 36 | 33 / 47 / 57 |
  | 0.02 | 16 / 20 / 24 | 20 / 25 / 29 |
  | 0.04 | 11 / 12 / 13 | 10 / 14 / 16 |

- S02 §3.3c defines what each slider and the brightness scale of `luma` mean. (`S01-A42`–`S01-A44`)

### 3.3 Strength per field (`resolve`)

| Fields | Rule |
|---|---|
| every f64 not listed below; LUT strength; preset `exposure_target_ev` | `preset × strength + photo` (v1) |
| `split_tone.shadow_hue`, `.midtone_hue`, `.highlight_hue` | v1: the photo's hue when the photo's matching `_sat` ≠ 0, else the preset's; never scaled |
| `grain.size` (v1), `sharpen.radius`, `sharpen.masking`, `nr.detail` (new) | the photo's when present in the photo's document, else the preset's, else the default; never scaled |
| `monochrome` | v1: `max(photo, preset × clamp(strength, 0, 1))` |
| `curve.*` | preset curve blended to identity per point, `y' = x + clamp(strength, 0, 1) × (y − x)`; the photo's curve is then applied to its output |
| `geometry`, `optics`, `retouch`, `local`, `wb_preset`, `wb_pick`, `normalize.subject_lift` | the photo's; invalid in a preset |
| the nine 0..100 add-fields (§3.2 note) | the `preset × strength + photo` total is floored at 0 (not clamped at 100, as in v1) |

`resolve` returns no value for the fields marked "not drawn yet" in §3.2; the stage that draws one adds it.
S10 §2.2a shows these per field in the Fine-tune tab (core `edit::fine_tune`).

### 3.4 Library database (`<data_dir>/library/library.db`, SQLite, WAL, `synchronous=FULL`)

`<data_dir>` is `shoot::data_dir()` (honours `RAWFLOW_DATA_DIR`). `meta.schema_version` = 1 is the database schema,
separate from the document's `v`. S04 may add tables and columns, not change these.
Accepted (2026-12-23): `versions` did not raise it, as nothing has shipped. A build from before versions that undoes or redoes
across a version step leaves `versions.open` behind, so do not edit a versioned library with one.

| Table | Columns (type, default) |
|---|---|
| `meta` | `key` TEXT PK, `value` TEXT. Keys: `schema_version`, `device_id` (32 hex, random; replaced only by S07 §2.16) |
| `photos` | `hash` TEXT PK, `size` INTEGER, `added_at` TEXT (UTC ISO 8601) |
| `paths` | `path` TEXT PK (absolute), `hash` TEXT → photos, `present` INTEGER 0/1, `seen_at` TEXT |
| `state` | `hash` TEXT PK → photos, `doc_json` TEXT NULL (NULL = implicit document), `cursor` INTEGER NULL, `next_seq` INTEGER (1), `rating` INTEGER 0..5 (0), `flag` TEXT `''` \| `pick` \| `reject` (`''`), `look_source` TEXT `default` \| `auto` \| `manual` (`default`), `reason` TEXT NULL, `rev_edit`, `rev_rating`, `rev_flag` INTEGER ≥ 0 (0), `dev_edit`, `dev_rating`, `dev_flag` TEXT (last writer's device id; this device), `vv_edit`, `vv_rating`, `vv_flag` TEXT (JSON version vector, S07 §3.2; `{}`; a local change sets this device's entry to the new `rev`) |
| `history` | `hash` TEXT, `seq` INTEGER (taken from `next_seq`, never reused), `doc_json` TEXT, `origin` TEXT, `label` TEXT NULL, `device` TEXT, `rev` INTEGER NULL (the `edit` revision the document had; set for `sync` and `sync_loser`), `doc_hash` TEXT NULL (BLAKE3 of the document; set for `sync_loser`, unique with `hash`, `rev`, `device`), `pinned` INTEGER 0/1, `created_at` TEXT; PK (`hash`, `seq`); `slot` INTEGER NULL (the version open when the entry was written, S05 item 18; added to older libraries on open); `name` TEXT NULL (given by a person, S15 §3.7; added on open; a snapshot's name is its `label`). `label` also holds the reason of an `auto` entry and the photo a `paste` came from |
| `exports` | `hash` TEXT, `path` TEXT, `edit_hash` TEXT NULL (NULL = shown as changed), `exported_at` TEXT; PK (`hash`, `path`) (S08 extends) |
| `versions` | `hash` TEXT → photos, `slot` INTEGER (tab order), `name` TEXT, `doc_json` TEXT NULL (NULL in the open row: its document is `state.doc_json`; else NULL = implicit document), `open` INTEGER 0/1 (exactly one per photo with rows); PK (`hash`, `slot`). No rows = never versioned (S05 item 18). Local, not synced |
| `migrations` | `source` TEXT (v1 index file name), `row_id` TEXT (v1 `photos.id`), `hash` TEXT NULL, `status` `ok` \| `skipped`, `why` TEXT NULL; PK (`source`, `row_id`) |
| `migration_sources` | `source` TEXT PK, `size` INTEGER, `mtime_ns` INTEGER, `wal_size` INTEGER (0 = no `-wal`), `wal_mtime_ns` INTEGER: what the v1 index looked like at its last complete migration |

`origin`, unpinned: `initial`, `edit`, `preset`, `paste`, `auto`, `reset`, `restore`, `migrate`, `sync` (S07), `version` (S05 item 18). Pinned: `snapshot`,
`sync_loser`, `migrate_other`, `unreadable` (its `doc_json` holds text that did not parse). Retention of `sync_loser`
is S07's. `edit_hash` = BLAKE3 of canonical document ‖ 0 ‖ preset content fingerprint ‖ 0 ‖ `PIPELINE_VERSION` (v1
rule; the preset is read from the document; the fingerprint is the empty string when the document has no preset;
the hash is undefined only while a named preset is not installed). Every mutation is one transaction.
(`S01-A29`)

### 3.5 Core API (names are fixed; CLI and app only call these)

Later sheets may add functions to `Library` (for example a batch commit in one transaction, S05); they may not
rename or change the ones below.

| Function | Result |
|---|---|
| `EditDoc::parse(&str) -> Result<Loaded, EditError>` | `Loaded::Current(EditDoc)` (migrated if older) or `Loaded::Newer { v, raw }` |
| `EditDoc::set(&mut self, key, value) -> Result<(), EditError>` | key = `preset`, `strength`, `normalize.<f>` or `<op>.<path>`; curve value `x,y;x,y;…`; crop `x,y,w,h`. Every v1 bare key (`exposure_ev`, `rotate`, `clarity`, `grain.amount`, `auto_wb`, …) stays accepted and maps to its v2 path. Unknown key or unparsable value → `E_ARG` |
| `EditDoc::to_canonical_json(&self) -> String`, `validate(&self) -> Result<(), EditError>` | §3.1; `validate` applies every rule of §3.1–3.2 and runs on parse, `set`, preset load, IPC, share code |
| `Library::open(dir) -> Result<Library, EditError>`, `migrate_v1(dry_run) -> Result<MigrationReport, EditError>` | `open` creates the database if absent and does not migrate. `migrate_v1`: §3.6; the app at start and every CLI command call it before other work; `dry_run` writes no row |
| `Library::state(hash) -> Result<PhotoState, EditError>` | document (`Current`, `Newer` or unreadable), rating, flag, look source, reason, revisions, paths, `offline` |
| `Library::commit(hash, &EditDoc, origin, reason: Option<&str>) -> Result<bool, EditError>` | false = equal to current, nothing written. `origin = auto` with a `reason` sets `look_source = auto` and stores it, without one (S15 §3.4: values corrected, no look chosen) it leaves both; `preset` sets `manual` and stores `reason`; `reset` sets `default` and NULL; other origins leave both |
| `Library::undo(hash)`, `redo(hash)`, `reset(hash) -> Result<bool, EditError>` | false = nothing to undo or redo, or (`reset`) the current document already equals the implicit one; nothing written, no revision raised. `reset` commits the implicit document, `origin = reset`; on an unreadable document it first keeps the stored text as a pinned `unreadable` entry |
| `Library::restore(hash, seq)`, `snapshot(hash, label)`, `history(hash)` | `restore` appends a copy, `origin = restore`; unknown seq → `E_HISTORY_UNKNOWN`. An `unreadable` entry → `E_DOC_PARSE`; an entry equal to the current document writes nothing. `snapshot` appends the current document pinned; `label` 1–80 chars, else `E_ARG` |
| `Library::history_rows(hash)`, `go_to_step(hash, seq)`, `name_step(hash, seq, Option<&str>)`, `step_doc(hash, seq)` | S15 §3.7. The list ready to draw; the cursor moved to `seq`, or `restore` for a pinned one, false = already there; a name of 1–80 chars or none; one entry's document. Unknown seq → `E_HISTORY_UNKNOWN` |
| `Library::set_rating(hash, u8)`, `set_flag(hash, Flag)` | rating > 5 → `E_ARG`; `Flag` is an enum (the CLI maps an unknown word to `E_ARG`) |
| `Library::mark_exported(hash, path, edit_hash) -> Result<(), EditError>`, `export_counts() -> Result<Counts, EditError>` | upserts the `exports` row. `Counts { total, exported, left, changed }` as v1: `left` = no `exports` row with `state = done`; `exported` = a `done` row whose `edit_hash` equals the photo's current one; `changed` = `done` rows, none equal |

**CLI** (thin wrappers, JSON in the envelope of S08 §3.5, one core call each after the core resolver). `<photo>` is
resolved by `Library::resolve_photo(arg, shoot: Option<&str>) -> Result<Hash, EditError>`, in this order: exactly 64
lower-case hex → a hash (not in `photos` → `E_PHOTO_UNKNOWN`); `<shoot>/<id>` where `<shoot>` is a migrated v1 index,
or a bare v1 `<id>` in the shoot of the global `--shoot` option (default the most recent shoot, as v1) → through
`migrations` (no row → `E_ARG`); otherwise a file path, made absolute, → S04 `ensure_hashed` (a missing path or one
outside every added folder → `E_ARG`). S05 item 17's `<id>` is this `<photo>`. A numeric argument out of range,
including one too large for its type, gives `E_ARG` in the envelope, not a usage error. `photo show <photo>` → `state`; `photo rate <photo> <0-5>` → `set_rating`;
`photo flag <photo> none|pick|reject` → `set_flag` (`none` = `Flag::None`, stored `''`); `edit snapshot <photo> --label <text>` → `snapshot`; `edit reset
<photo>` → `reset`; `edit undo|redo|history|restore` as S05 item 17. (`S01-A38`)

### 3.6 Migration from v1

**Document** (also used by `parse`): no `v` → the object is a v1 `Basic` (P1 flat form; `{}` = empty). `v` = 1 →
`basic.clarity` → `detail.clarity`; `basic.fade`, `.vignette`, `.grain` → `effects`; everything else unchanged;
`v` = 2. The `develop` output (stages 2–4) of the migrated document equals v1's byte for byte; stage 5 changes once in v2 (S02 §2.4).

**Index.** A run first deletes everything in `<data_dir>/library/tmp/`. Then, for each `<data_dir>/*.sqlite` in
file-name order: stat the file and its `-wal`; if size and mtime of both equal its `migration_sources` row, skip it
without copying or opening anything. Otherwise copy the file and any `-wal`/`-shm` into `library/tmp/`, stat again,
and if anything changed during the copy discard the copy and leave the index for the next run. Else open the copy,
migrate every `photos` row that has no `migrations` row with `status = ok`, and write the `migration_sources` row
(the stat taken before the copy), all in one library transaction per index; then delete the copy. A `skipped`
row is retried when its index next changes. A new import changes the index's mtime, so its rows are picked up by the
next run.

| v1 `photos` column | v2 |
|---|---|
| `blake3` | `photos.hash`; not 64 hex → row `skipped` (`E_MIGRATE_ROW`), retried when the index next changes |
| `cache_path`, `src_path` | `paths` rows, `present` = the file exists now |
| `preset` + `edit_json` | `state.doc_json` (migrated, `preset` from the column) and one `history` entry `origin = migrate` as cursor. If `edit_json` does not parse or validate, or `preset` fails the `id@version` pattern (for example an id with `_`): `doc_json` NULL (implicit document), the v1 `preset` and `edit_json` text kept as a pinned `unreadable` entry, row `ok`, reported in `MigrationReport` |
| `cull` `keep` / `reject` / `''` or column absent | `flag` `pick` / `reject` / `''` |
| `look_source`, `reason` (absent in P1/P2-era indexes) | same columns; absent → `default`, NULL |
| `exported_hash`, `export_path` | one `exports` row; `edit_hash` = the v2 hash of the migrated document when `exported_hash` equals the v1 hash recomputed with today's preset fingerprint and `PIPELINE_VERSION` (the stored `edit_hash` may be old too) and the preset is installed, else NULL |
| `jpg_*`, `suggestion`; tables `backups`, `videos`, `scenes`, v1 `meta` | not migrated (§2.13) |

A migrated row gets `rev_edit` 1 and `vv_edit` `{<this device>: 1}` when its document is not the implicit one, and `rev_flag` 1 and `vv_flag` `{<this device>: 1}` when a flag is set; otherwise 0 and `{}`.
A hash already in the library with a different document (one photo in two shoots) keeps the first; the other becomes a
pinned `migrate_other` entry whose `label` is the shoot name (S05 §3.4 adds "From shoot").

**Settled in the Phase 2 build (2026-12-08; STATE 57).**
- §3.5 `commit`: with `origin` Auto or Preset and a document equal to the current one, `look_source` and `reason` are still written, with no history entry and no revision bump; `commit` returns `false`.
- §3.5 `restore` drops the redo tail beyond the restored point, like a commit.
- §3.5 CLI: `look auto` and `export` with no ids act on the `--shoot` (or newest migrated) shoot. `library remove` is not built yet (no core call; STATE known gaps).
- v1 migration holds `library/migrate.lock` for its whole run, so a second process waits instead of removing the first one's copies.

## 4. Failure modes

`EditError` is one enum; each variant has the stable code below and carries the named data.

| Code | When | The user sees | State left |
|---|---|---|---|
| `E_DOC_PARSE` | supplied text is not a JSON object; or a **stored** document is "unreadable": not a JSON object, or JSON that fails validation | "This photo's edit could not be read. It is shown unedited. Reset the photo to edit it again; the old edit is kept in its history." | stored bytes untouched; `commit`, `undo`, `redo`, export return this error until `reset` |
| `E_DOC_INVALID` (path, why) | unknown field, bad `v`, two ops of a kind, `heal`/`mask`, bad curve, bad retouch spot or more than 64, bad mask or too many (§3.2.1), over the size limit of §3.1, malformed `preset` reference | "Not a valid edit: `<path>`: `<why>`." | nothing written |
| `E_DOC_RANGE` (path, value, lo, hi) | number outside its range or not finite (retouch spots and masks: `E_DOC_INVALID`) | "`<field>` must be between `<lo>` and `<hi>`." | nothing written |
| `E_DOC_NEWER` (v) | `v` > 3 | badge "Edited in a newer rawflow. Update rawflow to edit or export this photo." Shown unedited; rating and flag work | `doc_json` kept byte for byte; `commit`, `undo`, `redo`, `reset`, `restore`, `snapshot`, export refused |
| `E_PRESET_MISSING` (ref) | `preset` is not installed | "Preset `<ref>` is not installed. Shown without it." Export of that photo is refused with the same text | document unchanged |
| `E_ARG` (name, why) | bad key, value, rating, flag word or label | "`<name>`: `<why>`." | nothing written |
| `E_HISTORY_UNKNOWN` (seq) | `restore` of a seq that does not exist | "That history entry no longer exists." | nothing written |
| `E_PHOTO_UNKNOWN` (hash) | hash not in `photos` | "No such photo." | none |
| `E_LIBRARY_NEWER` (version) | `meta.schema_version` above the app's | start screen: "This library was last used by a newer rawflow. Update rawflow to open it." | database not opened for writing |
| `E_LIBRARY_BUSY` | lock not obtained within 5 s | "Another rawflow is using the library. Try again." | nothing written |
| `E_LIBRARY_IO` (cause) | database unreadable or disk error | "The library could not be read: `<cause>`. Your photos are not affected." | no partial write |
| `E_MIGRATE_ROW` (source, id, why) | a v1 row or a whole v1 index cannot be read | after migration: "Imported edits from N shoots (M photos). K skipped — show details." | row `skipped`, others migrated; v1 files untouched; retried when the index next changes |

## 5. Acceptance cases

| Id | Case |
|---|---|
| S01-A1 | Two paths with equal bytes resolve to one `state` row; an edit through either shows on both. |
| S01-A2 | `undo` after `set_rating` leaves the rating; `rev_rating` rose by 1, `rev_edit` did not. `set_rating` to the current value and `set_rating(6)` (`E_ARG`) write nothing. |
| S01-A3 | A photo with `doc_json` NULL has the same `edit_hash` and render as the stored implicit document. |
| S01-A4 | A document with two `basic` ops, with `heal` or `mask`, over 64 KiB with no version 3 content, with preset `Bad Ref`, or with a curve of 1 point, 17 points, equal x, two x values 0.0005 apart, or first x ≠ 0, fails with `E_DOC_INVALID`. |
| S01-A5 | Ops given in any list order produce identical canonical JSON and identical render. |
| S01-A6 | Property, on a document with no preset: each §3.2 field set to its neutral value renders byte-identical (CPU) to the document without it, except that `optics.distortion` absent equals `true`. |
| S01-A7 | Fixtures `edit-p1-flat.json` (`{"exposure_ev":0.3}`) and `{}` parse to v2 documents. |
| S01-A8 | Fixture `edit-v1-full.json` (every v1 field set, over a preset with grain and split tone) parses; the BLAKE3 of the migrated document's `develop` output (stages 2–4, 8-bit) equals the hash recorded from the v1 build (S02 §3.12, `v1-hashes.json`); its geometry is checked by S02's re-blessed geometry goldens. |
| S01-A9 | `{"v":4,"ops":[{"future":{}}]}` gives `Loaded::Newer`; stored bytes are unchanged after open, `set_rating` and close; `commit` and `reset` return `E_DOC_NEWER`. |
| S01-A10 | A v2 document with an unknown field, and `v` of `0`, `-1`, `2.5`, `"2"` or `null`, each fail with `E_DOC_INVALID` naming the path. |
| S01-A11 | A preset whose look has `geometry`, `optics`, `retouch`, `local`, `wb_preset`, `wb_pick`, `strength` or `subject_lift` fails validation. |
| S01-A12 | Preset contrast 40, strength 0.5, photo contrast 10 → 30. Strength 0 with a preset curve resolves to the photo's curve only; strength 1.5 uses the preset curve at 1.0. Photo `grain.size` 2 with no amount over a preset with grain → size 2. Photo hue with `_sat` 0 → the preset's hue. |
| S01-A13 | One commit then `undo` gives the implicit document (the `initial` entry). Three commits, two undos, one redo: the current document is the second commit. |
| S01-A14 | Commit after undo removes the unpinned entries above the cursor; a pinned entry among them survives; the new entry's `seq` is higher than any removed one. |
| S01-A15 | Committing the current document returns false, appends nothing and leaves `rev_edit`. |
| S01-A16 | 205 commits leave 200 unpinned entries, the newest; pinned entries are not counted. |
| S01-A17 | `snapshot` then 300 commits: the snapshot remains; `restore(seq)` appends a copy and moves the cursor to it; `restore(9999)` returns `E_HISTORY_UNKNOWN`; a 0- or 81-char label returns `E_ARG`. |
| S01-A18 | `undo` at the first entry and `redo` at the last return false and write nothing. |
| S01-A19 | A file moved or renamed (same bytes, new path registered) shows its edits, rating and flag. |
| S01-A20 | With every path of a photo deleted from disk, `state` reports `offline = true` whatever `present` held; `set_rating` and `commit` succeed; no row is deleted. |
| S01-A21 | `commit`, `undo`, `redo`, `restore`, `reset` each raise `rev_edit` by 1 when they change the current document; `reset` on an unedited photo returns false and raises nothing; `snapshot` does not; `device_id` is the same after reopening. |
| S01-A22 | A v1 index holding P1 flat, `{}` and v1 documents migrates; each photo's `develop` output has the hash recorded from the v1 build (S02 §3.12). An index without `cull`, `reason` and `look_source` columns migrates with the defaults. A migrated edited and flagged photo has `rev_edit` = `rev_flag` = 1 and `vv_edit` = `vv_flag` = `{<device_id>: 1}`; an unedited, unflagged one has 0 and `{}`. |
| S01-A23 | `cull` `keep` → `pick`, `reject` → `reject`; `look_source`, `reason` carried; an up-to-date v1 export shows as exported, a changed one as changed, and so does one made by an older pipeline whose stored `edit_hash` is equally old. |
| S01-A24 | One hash in two shoots with different edits: the first is current, the second is a pinned `migrate_other` entry labelled with its shoot. |
| S01-A25 | The v1 index files (and any `-wal`/`-shm`) have the same BLAKE3 before and after migration; `library/tmp/` is empty afterwards. |
| S01-A26 | Kill during migration (after index 1 of 3): the next run migrates the other two and nothing twice; totals equal an uninterrupted run. A photo imported into a v1 index afterwards is migrated by the next run. |
| S01-A27 | A row with empty `blake3` is `skipped` (`E_MIGRATE_ROW`) and retried when its index next changes. A row whose `edit_json` is `{"exposure_ev":99}` migrates its flag and paths, gets the implicit document and a pinned `unreadable` entry; so does a row whose `preset` is `my_look@1`. `dry_run` writes no row. |
| S01-A28 | Property: `to_canonical_json(parse(to_canonical_json(d)))` equals `to_canonical_json(d)`; an explicit `sharpen.radius` of 1.0 survives; an explicit `auto_wb` survives; NaN, infinity and out-of-range values give `E_DOC_RANGE` for every field except those of a retouch spot (S01-A40) and a mask (S01-A42). |
| S01-A29 | A `commit` killed mid-transaction leaves the previous document, cursor and revision. |
| S01-A30 | A library with `schema_version` 2 returns `E_LIBRARY_NEWER`, file unchanged. A second process holding the write lock for 6 s gives `E_LIBRARY_BUSY`. A database file of random bytes gives `E_LIBRARY_IO`. |
| S01-A31 | A stored `doc_json` of `not json`, and one of `{"v":2,"bogus":1}`, each give `E_DOC_PARSE` on `commit` and `undo`; after `reset` the photo has the implicit document and a pinned `unreadable` entry holding the old text. |
| S01-A32 | A document whose preset is not installed: `state` succeeds, render and export return `E_PRESET_MISSING`, the document is unchanged. An unknown hash gives `E_PHOTO_UNKNOWN`. |
| S01-A33 | `set("exposure_ev","0.3")` equals `set("basic.exposure_ev","0.3")`; `set("clarity","10")` writes `detail.clarity`; `set("vibrancy","1")` and `set("basic.temp","warm")` return `E_ARG`. |
| S01-A34 | After migration, CLI `edit set`, `cull` and `look auto` on a v1 shoot id change the library only (`look auto` stores `look_source = auto` and its reason; `edit set` leaves `look_source`); every v1 index file is byte-identical afterwards. |
| S01-A35 | `mark_exported` with the current `edit_hash` moves a photo from `left` to `exported` in `export_counts`; a later `commit` moves it to `changed`; `undo` back to the exported document moves it to `exported` again. A document with no preset has a defined `edit_hash` (empty fingerprint). |
| S01-A36 | A second `migrate_v1` with unchanged v1 indexes copies and opens nothing (`library/tmp/` is never written). A file left in `library/tmp/` by a killed run is deleted at the start of the next. An index modified during its copy is not recorded and is migrated by the next run. |
| S01-A37 | After migration, a photo flagged `reject` in the library whose v1 `cull` is `''` is reported with `reject = true` by `backup::card_files` (which backup and free-card both read); one flagged `''` in the library with v1 `cull = reject` is not. |
| S01-A38 | `photo rate <hash> 4`, `photo flag <path> reject` (a `src_path` of a migrated photo) and `edit snapshot <shoot>/<id> --label x` print the envelope with the core result and leave the library as the core calls do; `--shoot <s> edit reset <id>` with a bare v1 id resets the same photo as `edit reset <s>/<id>`; `photo show <hash>` prints `state`; `photo rate <hash> 6` and `edit snapshot <hash> --label` with 81 characters give `E_ARG`; `photo show /no/such.ARW` gives `E_ARG`; an unknown hash gives `E_PHOTO_UNKNOWN`; nothing is written on an error. |
| S01-A39 | For the nine 0..100 add-fields an own value of −100 is accepted and −101 gives `E_DOC_RANGE`; a preset value of −1 gives `E_DOC_RANGE` from `validate_preset_ops`; the resolved total is floored at 0 (fade 40 with own −100 is 0) and not clamped at 100 (fade 90 + own 30 is 120; grain 80 + 50 and split saturation 90 + 40 are 130). |
| S01-A40 | A document with spots round-trips; an empty list leaves no op. Adding a spot with `x`, `y`, `r`, `feather`, `sx` or `sy` out of range or not finite, a `heal` or `clone` without its source, a `red_eye` with one, or a 65th spot gives `E_DOC_INVALID` and changes nothing; the path names the field (`retouch.spots[3].r`), or `retouch.spots` for the count. A spot that does not parse names `ops.retouch.spots`. |
| S01-A41 | Documents with no version 3 content keep the canonical bytes (BLAKE3 recorded from the build before version 3) and edit hash they had. Each new field, the `clone` kind and the `local` op, alone, writes `v` 3; taking it out again gives the same v2 bytes and hash. `v` 4 is `E_DOC_NEWER`. `distortion_amount` and the midtones are refused outside their ranges. |
| S01-A42 | A `local` op with every shape, both ranges and every slider round-trips; defaults are left out; an empty list leaves no op. Each broken rule of §3.2.1 gives `E_DOC_INVALID` with the path of the field, or `local.masks` for a count. |
| S01-A43 | A document at every limit of §3.2.1 at once, with 64 spots, is under 160 KiB, and one more point is refused by its count. A text over 64 KiB that says `v` 2, and one over 160 KiB that says `v` 3, is `E_DOC_INVALID`. |
| S01-A44 | `local` is the photo's own: a preset with it is refused, `before_doc` drops it, the default paste leaves it out, and picking the `local` group copies or clears it. `resolve` returns the masks as they are at any strength; the other version 3 fields do not change what it returns yet. |

## 6. Non-goals

- S02: formulas, kernels, colour spaces, pipeline order, Kelvin values of `wb_preset`. S04: folder scanning, when
  hashes are computed, thumbnails, sort and filter queries, labels. S07: merge rules, sidecar format, tombstones,
  `sync_loser` retention. S05: paste picker, drag grouping, snapshot UI, batch apply. S06: preset and share-code
  format. S08: export options. Not in v2: moving the v1 card tables into the library.

## 7. Open questions

| # | Question | Owner | Proposed in this sheet |
|---|---|---|---|
| Q1 | Blueprint §3.3 rule 4: a preset never contains per-photo normalisation, yet every v1 preset has `normalize`. | **Decided 2026-12-07, owner: accepted as proposed** | Keep preset `normalize` as look intent; forbid only `subject_lift` (§2.8) |
| Q2 | Blueprint §3.3 rule 5 calls history append-only. | **Decided 2026-12-07, owner: accepted as proposed** | Entries are immutable, but the redo tail is removed on a new commit and the bound removes the oldest (§2.10) |
| Q3 | Does `temp`/`tint` ±100 span what the grey-point picker needs? | **Decided 2026-12-07, orchestrator:** no. v1 `wb_gains` at ±100 gives a red/blue ratio of only 1.62×; tungsten under a daylight setting needs about 3× | The picker writes the new field `basic.wb_pick` (§3.2), multiplied with the `temp`/`tint` gains |
| Q4 | Default look of a newly opened photo. | **Decided 2026-12-07, owner: accepted as proposed** | `true-natural@1.0.0`, as v1 (§2.4) |
