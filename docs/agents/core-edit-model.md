# Core: edit model, presets, sharing

What a photo's edit is and how presets combine with it. Specs: S01 (edit model), S05 (workflow),
S06 (presets) in `docs/v2/specs/`. Preset schema 2 is defined in `docs/v2/specs/S06-presets.md`;
`docs/preset-schema.md` documents schema 1 (bundled presets are almost all schema 2 now).

## The trap: two generations of the edit model

| | v1 | v2 (current, used by the app) |
|---|---|---|
| Edit document | `look::EditDoc`, `look::Op` | `edit::EditDoc`, `edit::Op` |
| Preset | `look.rs` preset JSON v1 | `preset::Preset` (schema 2; schema 1 parsed by migration) |
| Flatten to render params | `look::resolve(preset, edit) -> Params` | `edit::resolve(preset, doc) -> Params` |

- `look::Params` is the render input for both; `edit::to_v1` bridges a v2 document to the unchanged v1
  pipeline. The golden tests already import `edit::{resolve, EditDoc}`.
- New edit work goes in `edit.rs`. Touch `look.rs` only when the render input (`Params`) itself changes.

## Invariants

- **RAW files are never modified.** An edit is a document stored in the index or library.
- **Serde uses `deny_unknown_fields`** (in `look.rs`, `edit.rs`, `preset.rs`, `auto.rs`). Adding a field
  is a schema change: bump the version, handle old documents, and update the owning spec (S01 for
  edits, S06 for presets). An unknown field is an error, never ignored.
- An edit is an ordered, versioned op list plus a strength, so new op kinds can be appended without a
  migration. Photo tweaks add on top of `preset × strength`.
- The preset reference (`id@version`): in v2 it is the `preset` field of `edit::EditDoc`; in v1 it is
  stored beside the document in the per-shoot index. A photo with no stored v2 document uses
  `edit::IMPLICIT_PRESET` (`true-natural@1.0.0`).
- `edit::before_doc` keeps only geometry and optics ops so "before" and "after" line up.
- `Op::Retouch` is a list of spots in fractions of the **decoded** frame (sensor orientation, before lens and geometry), so
  crop and rotate never move them. Photo-only: presets refuse it, strength skips it, `to_v1` and `before_doc` drop it, paste
  leaves it out unless picked. Write with `EditDoc::add_spot` and `remove_spot`; map clicks with `Engine::retouch_point`.
- `Op::Local` (`edit/local.rs`, S01 §3.2.1) is up to 8 masks, each a stack of shapes with its own sliders, photo-only like
  `retouch`. Change it only through `edit::local_edit(doc, LocalOp)` (`edit/masks.rs`, S05 item 19), which holds the brush,
  undo and limit rules; `Engine::local_new`, `local_points` and `local_marks` (`preview/masks.rs`) go between the shown
  and the decoded frame. The `lasso` shape keeps the drawn loops and nothing else; pulling them in to an edge was tried and did not
  pass (`docs/spikes.md`, "Smart lasso"; `spikes/lasso`). Drawing a new
  field of version 3 did not raise `PIPELINE_VERSION`: no build in use could store these fields before (2026-12-26).
- `split_tone` is "Colour grading" in the apps. `SPLIT_FIELDS` is both the panel order and the order of `Params::split`.
- **Version:** `EditDoc::min_version` picks `v`: 3 only while something that came with version 3 is away from its default, else
  2, with the bytes and hash v2 always gave. Add every new field, op or enum value there; `preset::schema_of` does the same for presets.
- Edit documents are capped at `edit::MAX_BYTES` (64 KiB), or `MAX_BYTES_V3` (160 KiB) when the content needs `v` 3.
- Paste and reset move whole `edit::Group`s; every field is in exactly one group (S05 §3.2).
- `edit::curve_edit(doc, channel, op)` (`edit/curve.rs`) is every tone-curve point rule (move, insert, add, remove,
  reset) for one channel; its reply carries the doc, points, drawn `samples` (the renderer's own table) and `can_add`.
- `edit::rotate_by(doc, quarter_turns)` and `edit::flip_by(doc, horizontal)` carry the stored crop along, so it keeps its
  place on the picture. Rotate comes before the flips, so under one flip the stored turn runs the other way; a flip
  negates `straighten`. `edit::crop_nudge(rect, handle, dx, dy)` moves a crop handle and always returns a valid crop.
  Front ends send input, never do this arithmetic.
- `edit::crop_nudge_snap` is `crop_nudge` plus a snap to a menu ratio within 2 % (never for Move); it and
  `crop_ratio_of(rect, aspect)` name the ratio a frame has. Front ends show that name, never their own guess.
- Crop ratio rules (S10 §2.7.3, all in `edit.rs`): `crop_nudge` handles are Move, 4 edges, 4 corners (a corner is its x
  edge and y edge computed separately). `crop_nudge_lock(rect, handle, dx, dy, frac)` keeps crop-fraction ratio
  `frac` = w/h: far edge(s) fixed, other axis of an edge handle centred, both sides derived from `frac` (no drift), a rect
  more than 2e-3 off is `crop_fit` first. `crop_fit` = largest rect at `frac` centred in the rect (grows to 0.05 if
  needed). `crop_swap` turns "a:b" into "b:a", free inverts, original and 1:1 stay; the result is the largest rect at the
  new ratio centred on the old centre. `frac` is outside 0.05..20 → `E_DOC_RANGE`. `CROP_RATIOS` (free, original, 1:1,
  4:5, 5:4, 3:4, 4:3, 2:3, 3:2, 9:16, 16:9, 5:7, 7:5) is closed under a:b → b:a; `crop_ratios(aspect)` gives each
  entry's fraction (a/b)/aspect (original 1.0, free none) and drops those outside 0.05..20. Use `.max().min()`, never
  `f64::clamp`, in this arithmetic.
- `edit::explain_plan(doc, control, tab)` makes the two documents, captions and help text of a control's "?" from
  `app/src/text/en.json` (read by `text.rs`); `Engine::explain_pair_doc` renders them, one frame meaning "no change".
  `text.rs` embeds that file with `include_str!`, so `crates/core` builds only inside the full workspace (it is not
  packaged on its own); en.json stays the one copy the Tauri app, core and, through serve, the Swift app all read.
- `edit::fine_tune(doc)` (`edit/fine.rs`, S10 §2.2a) gives each panel field's `base` (preset alone), `own`, `shown` (= what
  `resolve` uses), `unset`, `offset`, `live` and `seed`, plus the blended preset curve, LUT strength, `target_ev` and
  `auto_wb`. It reads everything from `resolve_ops` (never restate S01 §3.3 there) and never fails on a missing preset
  (`preset_missing`). `explain_plan` labels single `add` and `replace` controls with its `shown`.
- A photo's own value of the nine 0..100 add-fields (`ADD_0_100` in `edit.rs`: split sats, sharpen amount, nr luma and
  colour, dehaze, fade, grain amount) is −100..100 (`own_range`, used by `EditDoc::validate`); presets
  (`validate_preset_ops`) and the panel track keep `range` (0..100); `resolve_ops` floors those totals at 0 (the top is not clamped, as in v1, so no look changes).
- `PanelControl.fields` lists the S01 paths a control owns: Reset clears each, and a use of any counts for the control
  (`library::panel::owner`). `basic.hsl` and `basic.split_tone` carry their child sliders in `ControlKind`.
- A panel section's id is a `Group` name. Its header resets through `reset_section`, which keeps `wb` on Colour;
  `reset_group(Colour)` takes `wb` too. Subject light is a Light control (Light's reset clears it) but is pasted with
  `normalize`. `edited_sections` (in `FineTune.edited`) says which sections have the photo's own values.
- `edit.rs` denies `unwrap`, `expect` and indexing at the top of the file. Keep it that way.
- **Shared presets are data only.** `share.rs` `from_*` functions read; nothing is installed or executed.
- Bundle only presets and LUTs whose licence was read at the primary source. Each preset carries licence
  and attribution; `presets/trademark-words.txt` blocks brand names in preset names.

## Files

| Path | Purpose |
|---|---|
| `crates/core/src/edit.rs` | v2 `EditDoc`, `Op`, `Group`, validation, canonical JSON, `resolve`, `to_v1`, `EditError` |
| `crates/core/src/edit/curve.rs` | `curve_edit`: every tone-curve point rule |
| `crates/core/src/edit/local.rs` | The `local` op: mask types, limits, `rounded`, `check` |
| `crates/core/src/edit/masks.rs` | `local_edit`: every change of the mask list, shapes and strokes |
| `crates/core/src/edit/fine.rs` | `fine_tune`, `fine_tune_ops`, `FineTune`, `FineField`, `Blend`, `blend_of`, `PHOTO_ONLY` |
| `crates/core/src/edit/quick.rs` | Quick sliders of Library and "Which do you prefer?" (S15) |
| `crates/core/src/retouch.rs` | Retouch pixels: heal, clone, red-eye, `suggest_source` |
| `crates/core/src/text.rs` | Guidance text read from `app/src/text/en.json` |
| `crates/core/src/look.rs` | v1 editor model and preset JSON v1; `Params` (render input) |
| `crates/core/src/preset.rs` | Preset schema 2: `parse`, `validate`, `fingerprint`, `slug`, `PresetError` |
| `crates/core/src/presets.rs` | Preset library on disk and the validator behind `rawflow presets validate` |
| `crates/core/src/share.rs` | `.rawflowpreset` file, `RF1.…` / `RF2.…` (schema 3) text code, QR, credit view |
| `crates/core/src/workflow.rs` | Paste, batch paste, apply preset, auto on one or many photos (owned here) |
| `crates/core/src/migrate.rs` | v1 → library migration (owned by [core-library.md](core-library.md)) |
| `presets/*.json` | Bundled presets (data only) |
| `presets/luts/` | `.cube` LUTs used by presets |
| `presets/rules.json`, `presets/scenes.json`, `presets/scene-embeddings.json` | Auto-look data (see [core-auto.md](core-auto.md)) |
| `presets/trademark-words.txt` | Words not allowed in preset names |
| `docs/preset-schema.md` | Preset JSON schema 1 for authors |
| `docs/v2/preset-catalogue.md` | Catalogue of bundled looks |

`presets::presets_dir()` looks in order: `RAWFLOW_PRESETS_DIR`, `presets/` beside the binary (release
archives), `../Resources/presets` (inside `Rawflow.app`, copied by `mac/scripts/bundle.sh`), then the source
tree the binary was built from. Without the middle two, a downloaded build finds no presets.

## Commands and tests

```bash
cargo run -q -p rawflow-cli -- presets validate presets   # CI gate: bad presets fail the build
cargo test -p rawflow-core --test edit_model
cargo test -p rawflow-core --test presets
cargo test -p rawflow-core --test share
cargo test -p rawflow-core --test migrate
cargo test -p rawflow-core --test workflow
```

`crates/core/tests/bad-presets/` holds presets that must fail validation; `crates/core/tests/fixtures/`
holds sample edit and preset documents. Any change to a preset's look shows up in the goldens
([core-pipeline.md](core-pipeline.md)).
Adding a bundled preset also changes the catalogue counts in `crates/core/tests/presets.rs` (grep
`assert_eq!(n,` and `problems.len()`) and needs a `RAWFLOW_BLESS=1` golden run for the new preset.
