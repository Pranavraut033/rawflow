# Core: library, shoots, trips, cull

Where photos, edits and their state are stored. Specs: S01 §3.4–3.6, S04 (library), S05 (workflow),
S13 (trips) in `docs/v2/specs/`. File locations for users: the "Where files live" table in `docs/cli.md`.

## The trap: two stores

| | v1 per-shoot index | v2 library (used by the app) |
|---|---|---|
| Code | `index.rs` (`Index`), `shoot.rs` | `library.rs` (`Library`), `library/settings.rs` |
| File | `<data_dir>/<shoot>.sqlite`, one per shoot | `<data_dir>/library/library.db`, one for everything |
| Photo identity | BLAKE3 hash column | BLAKE3 hash is the primary key; `ItemKey::Pending(path)` until hashed |
| Used by | v1 CLI commands, card import, cull, backup, free card | Library, Edit, Presets, Export views; v2 CLI `library`/`photo`/`edit` |

- **A trip is a v1 shoot**: one `<trip>.sqlite` in `data_dir()` plus a folder `<root>/<trip>/` recorded as
  the index's `meta dir`. Shoots imported before trips live in `cache_dir()/<trip>`.
- `migrate.rs` brings v1 indexes into the library; it copies each into `library/tmp/` and reads the copy,
  never the original.
- Card commands still read v1 cull state, but where a library exists and knows the photo, the library's
  reject flag wins (`backup.rs` `is_reject`, S01-A37). Reading must not create a library.

## Invariants

- **BLAKE3 content hash is the photo's identity** (`shoot::hash_file`). Paths change; hashes don't.
  A pending item becomes `ItemKey::Hash` in place once hashed.
- **A path stands for a photo only while its size and mtime equal its `paths` row** (S04 item 10a): two cards mount at one path with the
  same file names. Use `PhotoState::original()`, never `paths.iter().find(|p| p.exists())`.
- **The index/library is the edit store.** The cache copy of the RAWs is disposable; never treat it as
  the only copy.
- v1 export state comes from two hashes per photo: `edit_hash` (now) vs `exported_hash` (at last export).
  Left = never exported, Changed = differ, Exported = equal.
- A batch edit is one transaction: `Library::commit_batch`.
- Library schema upgrades back up `library.db` to `library.db.bak-v<n>` first (newest two kept) and a
  failed step leaves the database as it was.
- `library/copies.rs` (S04 items 35-38) copies `library.db` to `library/backups/` once a day and restores a copy. Front ends call
  `copy_daily` after an open; `Library::open` never does. Every `Library` holds `library.lock` shared: open `library.db` only through
  `Library` or under that lock, or a restore can swap the file under your connection. Only names `parse` knows are ever removed.
- The library is the only thing copied: a new store for edits, ratings or history must go into `library.db`. `<trip>.sqlite` is not covered.
- A restore brings old rows back, `tombstones` included, and revisions go back: state on disk that follows a row (preset files today)
  needs a look in `copies::stage`.
- `local_settings` are never synced or sent; `ui_settings` are synced (S07) as `settings/ui.json`.
- **Cull only suggests.** `cull.rs` never changes the human flag (`cull set` does). Sharpness is judged
  within a burst, at the focus point and on faces from `faces.rs` ([core-auto.md](core-auto.md)).
- **A stored focus check is never replaced by a single-photo one** (`Library::measure_photo`): a cull's result has burst
  context that one frame lacks. Bump `library::checks::CHECK_VERSION` when `cull::Suggestion`, `cull::Tuning` or the
  detectors change; rows of another version read as unchecked.
- `notes.rs` is pure: notes come from the histogram, EXIF numbers and the stored check. `notes::worst` over stored checks
  (the Library tile mark) never measures. `FaceNote.soft` is relative to the sharpest face in the photo, so `notes.eyes_soft` needs two or more faces;
  a blurry solo portrait shows `subject_soft`.
- A new local setting must be added to `LOCAL_KEYS` **and** `check_local` in `library/settings.rs`; an unlisted key is
  rejected.
- `library/info.rs` holds what the person wrote (title, caption, keywords, creator, copyright; S04 items 31-33). `info_set`
  replaces the whole record and sets `exports.edit_hash` to NULL on the JPEG exports that carry metadata, because the edit hash
  does not cover it: without that a new caption would never reach an already exported file.
- `library/versions.rs` (S05 item 18): the open version's document is `state.doc_json`; its `versions` row holds only the name.
  Every unpinned `history` row carries the open `slot`, and `move_cursor` is the one place where undo/redo re-point `open`. New code
  that writes an edit needs nothing (`append_edit` keeps other versions' undone steps, `drop_undone`); new code that inserts unpinned `history` rows must set `slot`.
- Unpinned `history` rows are deleted only through `steps::drop_steps`, which pins a named one instead. What a step changed is
  worded by `edit/describe.rs`: the photo's own values say whether a control changed, `resolve` gives the number the slider shows.
- A column added to an existing table goes in `add_columns` (checked on every open), not only in `SCHEMA`: `CREATE TABLE IF NOT EXISTS`
  does not change an old library.
- `exports.slot` marks files of versions that were not open (NULL = the photo's own file); export state and an export's own target ignore them.
- `library/runs.rs` holds the run log and the edit JSON of a backup. `restore_edit` is one transaction and leaves a photo with an edit
  or versions alone. A new kind of per-photo data the person makes must be added to `EditBackup`, or backups lose it.
- `trips/flow.rs` decides a trip's `next` step (`next_step`, table in S13 §3.8). Front ends show it; never repeat the rule in one.
- `details.rs` shows serial numbers because it is local display only; export still strips them.
- Trip grouping (`trips::group`) is a pure function over `(file, day)` pairs; test it without disk.
- Tests redirect everything with `RAWFLOW_DATA_DIR`, `RAWFLOW_CACHE_DIR` and `RAWFLOW_PHOTO_DIR`; never
  let a test touch the real app data.
- Card import takes every format of `kind_of` (`shoot::list_card`) and pairs JPEGs with `camera_jpegs`, the rule `scan` uses. A photo's v1
  id is its file stem, or `<stem>-<8 hex>` when that is taken, so never rebuild a card file name from an id. The camera JPEG's copy is
  `Photo::jpg_path()`: its name is in `photos.jpg_name` (null in older indexes, where it is `<id>.JPG`).
- `shoot::check_space` asks `df` before an import writes anything.
- `cull::suggest` skips photos that are not RAW and counts them.
- `panel.rs` `in_panel` keeps the retouch and geometry controls out of the adaptive panel. `edit::panel()` still lists them for their tools.
  A section with no default front control (Detail, Effects, Optics) does not adapt: always everything, no pins, no promotion.
- **A new default does not reach existing libraries.** `ui_settings` stores the export settings whole when a library is
  created. `settings::ensure` must move the old value, and only where `rev = 0` (nobody ever saved a setting).
- **Batch commands refuse an empty list and more than `workflow::MAX_TARGETS` photos.** Work over a whole card or trip
  goes in chunks and skips the call when nothing is left (`crates/api/src/card.rs`).
- **"Imported before" is not "still here".** Check that the local copy exists before calling a photo imported (`trips::imported_except`).

## Files

| Path | Purpose |
|---|---|
| `crates/core/src/library.rs` | v2 `Library`: folders, scan, hashing, query, thumbnails, state, history, exports |
| `crates/core/src/library/settings.rs` | UI (synced) and local (never synced) settings |
| `crates/core/src/library/copies.rs` | Daily copies of `library.db`, the list, plan and restore |
| `crates/core/src/library/checks.rs` | Focus checks cached per photo hash (`photo_checks`) |
| `crates/core/src/library/info.rs` | Title, caption, keywords, creator, copyright per photo hash (`photo_info`) |
| `crates/core/src/library/steps.rs` | The History list as drawn (`history_rows`), `go_to_step`, named steps, `drop_steps` |
| `crates/core/src/library/hand.rs` | Which values a person set by hand, read from the history |
| `crates/core/src/library/versions.rs` | Up to five named edits per photo hash (`versions`) |
| `crates/core/src/library/runs.rs` | Backup run log (`backup_runs`), edits as backup JSON, per-photo facts for a trip's status |
| `crates/core/src/library/panel.rs` | Adaptive edit panel (S10 §2.4): what shows before "More", pins, promotion of often-used controls |
| `crates/core/src/notes.rs` | Photo notes: "too dark", "eyes out of focus" and the like |
| `crates/core/src/details.rs` | The Details tab's label/value rows for one original |
| `crates/core/src/index.rs` | v1 per-shoot SQLite index: photos, scenes, videos, backups, export state |
| `crates/core/src/shoot.rs` | `data_dir`, `cache_dir`, `index_path`, `open_shoot`, `hash_file`, v1 `import` |
| `crates/core/src/trips.rs` | S13: card split into trips (`plan`, `import`, `group`), rename, merge |
| `crates/core/src/trips/flow.rs` | S13 §3.8-3.9: `status`, `list_status`, `backup_trips` |
| `crates/core/src/cull.rs` | Cull suggestions: bursts, focus-point sharpness, blinks |
| `crates/core/src/migrate.rs` | v1 → library migration (owned here) |
| `crates/core/src/workflow.rs` | Batch edits; owned by [core-edit-model.md](core-edit-model.md) |

Default locations: index in `~/Library/Application Support/rawflow/`, cache in `~/Library/Caches/rawflow/`,
trips in `~/Pictures/rawflow/`. Check `shoot.rs` and `trips.rs` before stating a path.

## Tests

```bash
cargo test -p rawflow-core --test library
cargo test -p rawflow-core --test copies
cargo test -p rawflow-core --test trips
cargo test -p rawflow-core --test trip_flow
cargo test -p rawflow-core --test settings
cargo test -p rawflow-core --test photo_checks
cargo test -p rawflow-core --test details
cargo test -p rawflow-core --test photo_info
cargo test -p rawflow-core --test versions
cargo test -p rawflow-core --test migrate
cargo test -p rawflow-core --features failpoints --test fp_library -- --test-threads=1
```

`cull.rs` has an ignored real-ARW test driven by `RAWFLOW_SAMPLE=<file.ARW>` (see its doc comment).
