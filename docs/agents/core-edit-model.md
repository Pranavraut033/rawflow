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
- `CLAUDE.md`'s Architecture line still names `look.rs` for `EditDoc`; for v2 that is `edit.rs`.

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
- Edit documents are capped at `edit::MAX_BYTES` (64 KiB).
- Paste and reset move whole `edit::Group`s; every field is in exactly one group (S05 §3.2).
- `edit::curve_edit(doc, channel, op)` (`edit/curve.rs`) is every tone-curve point rule (move, insert, add, remove,
  reset) for one channel; its reply carries the doc, points, drawn `samples` (the renderer's own table) and `can_add`.
- `edit::rotate_by(doc, quarter_turns)` turns `geometry.rotate`; `edit::crop_nudge(rect, handle, dx, dy)` moves a crop
  handle and always returns a valid crop. Front ends send input, never do this arithmetic.
- `edit::explain_plan(doc, control, tab)` makes the two documents, captions and help text of a control's "?" from
  `app/src/text/en.json` (read by `text.rs`); `Engine::explain_pair_doc` renders them, one frame meaning "no change".
  `text.rs` embeds that file with `include_str!`, so `crates/core` builds only inside the full workspace (it is not
  packaged on its own); en.json stays the one copy the Tauri app, core and, through serve, the Swift app all read.
- `PanelControl.fields` lists the S01 paths a control owns: Reset clears each, and a use of any counts for the control
  (`library::panel::owner`). `basic.hsl` and `basic.split_tone` carry their child sliders in `ControlKind`.
- `edit.rs` denies `unwrap`, `expect` and indexing at the top of the file. Keep it that way.
- **Shared presets are data only.** `share.rs` `from_*` functions read; nothing is installed or executed.
- Bundle only presets and LUTs whose licence was read at the primary source. Each preset carries licence
  and attribution; `presets/trademark-words.txt` blocks brand names in preset names.

## Files

| Path | Purpose |
|---|---|
| `crates/core/src/edit.rs` | v2 `EditDoc`, `Op`, `Group`, validation, canonical JSON, `resolve`, `to_v1`, `EditError` |
| `crates/core/src/look.rs` | v1 editor model and preset JSON v1; `Params` (render input) |
| `crates/core/src/preset.rs` | Preset schema 2: `parse`, `validate`, `fingerprint`, `slug`, `PresetError` |
| `crates/core/src/presets.rs` | Preset library on disk and the validator behind `rawflow presets validate` |
| `crates/core/src/share.rs` | `.rawflowpreset` file, `RF1.…` text code, QR, credit view |
| `crates/core/src/workflow.rs` | Paste, batch paste, apply preset, auto on one or many photos (owned here) |
| `crates/core/src/migrate.rs` | v1 → library migration (owned by [core-library.md](core-library.md)) |
| `presets/*.json` | Bundled presets (data only) |
| `presets/luts/` | `.cube` LUTs used by presets |
| `presets/rules.json`, `presets/scenes.json`, `presets/scene-embeddings.json` | Auto-look data (see [core-auto.md](core-auto.md)) |
| `presets/trademark-words.txt` | Words not allowed in preset names |
| `docs/preset-schema.md` | Preset JSON schema 1 for authors |
| `docs/v2/preset-catalogue.md` | Catalogue of bundled looks |

`RAWFLOW_PRESETS_DIR` overrides the bundled presets folder (tests).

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
