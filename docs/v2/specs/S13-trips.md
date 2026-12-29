# S13 — Trips: trip-wise card import, rename and merge

> Status: accepted (owner, 2026-12-12; wireframe in the session that approved it, choices below). Builds on S09 §3.1
> (`card_*` commands), S10 §2.7.8 (Card) and v1's shoot model (one `<shoot>.sqlite` index per shoot in `data_dir()`).

## 1. Purpose

A card holds photos from several trips. Import splits it into trips before copying, the user names, skips or merges
them on the Import step, and later renames or merges trips from the Library rail. The trip rule is the owner's
backup script's (`~/.claude/commands/scripts/backup_sdcard.sh`), so the local trip folders match the backup layout
`<dest>/<trip>/<file>` (v1 backup already writes `<dest>/<shoot>/`).

## 2. Decisions (owner, 2026-12-12)

1. **A trip is a v1 shoot.** Shoot name = trip name = folder name. Nothing new is invented for trips: cull, backup
   and free card keep working per shoot.
2. **Where trips go:** a root folder the user chooses on the Import step, default `~/Pictures/rawflow`
   (`trips::default_root()`, overridable with `RAWFLOW_PHOTO_DIR` for tests). Trip `T` lives in `<root>/<T>/`. Not the
   app cache any more (BLUEPRINT §2 row "Working copy"). Shoots imported earlier into the cache stay where they are and
   keep working: a shoot's folder is read from its index (`meta dir`), falling back to `cache_dir()/<shoot>`.
3. **Exports move out of the trip folders:** `shoot::default_export_dir(s)` becomes `~/Pictures/rawflow/Exports/<s>`, so
   exported JPEGs are never inside a trip folder.
4. **After a multi-trip import, Cull, Back up and Free card act on every trip of that import at once.** Back up writes
   `<dest>/<trip>/…` per trip, as the script does.
5. **Place names are typed by the user.** No geocoding (GPS never leaves the machine).

## 3. Behaviour

### 3.1 The trip rule (pure, unit-tested)
1. Capture day of a file = the first 10 chars of EXIF `captured_at` (`exif::captured_at`, camera-local time, from the start of the file); a file without
   it (videos, unreadable) uses its mtime day (`civil_date`, UTC). `ponytail:` mtime is UTC, EXIF is local; a video
   shot after local midnight may land a day early. Upgrade: read the video's own creation time.
2. Files sorted by day. A gap of **3 or more days** from the current group's last day starts a new group.
3. A group whose first day is 0–2 days after an existing trip's last day **joins** that trip (the latest such trip
   when several qualify). An existing trip's last day = its index `meta last_day`, else the end date parsed from its
   name (`YYYY-MM-DD` or `YYYY-MM-DD to MM-DD`, the end month earlier than the start month meaning the next year),
   else it never takes joins.
4. A new group's proposed name: `YYYY-MM-DD` for one day, `YYYY-MM-DD to MM-DD` for several (same as the script).
5. Files already imported into **any** shoot are never copied again, whatever their trip. A card file with the same
   file name + same size as a `photos`/`videos` row of any index in `data_dir()` is only a candidate: `import` hashes
   it and skips it only when its BLAKE3 equals that row's `blake3` (a video row without a hash is compared with the
   file at its recorded card path while that is readable; when nothing can be compared the file is imported, never
   lost). `plan` must stay quick, so it hashes nothing: its `already` counts are the name + size estimate. Only the
   files not already imported are grouped by items 2–3 (so a part-imported card still joins the trip it continues);
   an already-imported file is counted in the `already` of the trip whose days hold it, else in the plan's
   top-level `already`. (Amended 2026-12-12, review of the first build.)

### 3.2 Plan, then import (two steps)
1. `trips::plan(src) -> TripPlan` is read-only: the groups with `start`, `end`, proposed `name`, `photos`, `videos`,
   `bytes`, `already`, and `joins: Option<String>` (the existing trip it joins). Nothing is written.
2. `trips::import(src, root, &[TripSel { name, start, end }], progress, cancel) -> TripsReport` copies each selected
   trip's files (those whose capture day is in `start..=end`) into its shoot: a `TripSel.name` equal to an existing
   shoot adds to it (in that shoot's folder, whatever `root` is); a new name creates `<root>/<name>/` and its index.
   The UI's "merge with next" is just a wider `start..end` under one name; a skipped trip is simply not sent. Names
   are checked like `check_shoot` (one path component, not empty, no leading dot); two selections with one name are
   one trip. Each shoot index gets `meta dir` and `meta last_day`. It is `shoot::import_with` with a destination dir
   and a file filter (refactor, not a copy of it); `import_with` keeps its behaviour for the old commands.
3. Cancel: what was copied stays (as `import_with`); the report says which trips are complete.
4. **Formats:** every photo S04 item 1 knows (RAW, JPEG, PNG, TIFF) and MP4, MTS, MOV videos. The copy keeps the card file's
   extension and its case. A JPEG with a RAW of the same stem beside it is that RAW's camera JPEG by the rule of S04 item 19
   (`library::camera_jpegs`, shared with `scan`), one per RAW; any other JPEG is a photo of its own.
5. **Ids:** a photo's id in its trip is its file stem. When another photo of the trip or another file in the folder has that name (any
   case), it is `<stem>-<first 8 hex of its BLAKE3>`, and its camera JPEG goes with it. The id depends only on the content, so a
   re-import gives the same ones; the same content under the same stem is already imported, whatever its folder. Nothing is overwritten:
   when both names are taken by other files, the photo is a `conflict` and is not imported.
6. **Another card at the same path:** backup rows are kept by card path. When a different file is imported at a path the index
   knows, the known photo's rows move to `<folder>/.rawflow-replaced-<BLAKE3>/<file>` first, so its backup never counts for the new
   file. The next import of its own card moves them back. Videos too: they have no copy in the trip, so a clip that a backup has hashed
   is hashed again on each import, and one that no backup read is told apart by its size only.
7. **Left out:** files of any other format are counted by lower-case extension in `left_out` (`TripPlan`, `TripsReport` and the
   `ImportReport` of a single import; per-trip reports leave it empty). Not counted: dot files and what the camera writes for itself
   (`card::is_housekeeping`, at any depth: the thumbnails in `M4ROOT/THMBNL`; XMP, THM, CTG, DAT, DSC, LRV files; and below `PRIVATE`,
   `AVF_INFO` or `MISC` the database files XML, BIN, IND, BNP, INP, INT, BDM, CPI, MPL, TDT, TID, MRK). Any other photo in those
   folders is imported like the rest. Free card lists only files the index knows, so nothing left out is ever offered for deletion.
8. **Space:** before anything is written, the bytes still to copy are compared with the free space (`df`) of each volume they go to. When
   that is too little, macOS is asked for the figure with the space it can purge, and the larger one counts. Too little is `E_V1` with
   both numbers. When `df` does not answer or gives a size of 0, the import goes on.
9. **Camera JPEG of a known photo:** when the index has none for it, one is recorded only from beside the RAW's own card file, never from
   another folder with the same RAW, because free card deletes the recorded file.

### 3.3 Rename a trip
`trips::rename(lib, old, new)`: refuse (`E_TRIP_EXISTS`) when `new` is taken (index or folder); move the folder
(`fs::rename`), rewrite the index's `photos.cache_path` prefix and `meta dir`, rename `<old>.sqlite` (with its `-wal`
and `-shm`, after a checkpoint), delete saved free-card plans of `old`; then in the library remove the old folder and
add + scan the new one (edits, ratings, flags are keyed by hash and survive; S04 `remove_folder` keeps them). If the
folder move fails nothing else changes; if a later step fails, the folder is moved back. Backup rows keep their
`remote_path` (the remote keeps the old folder name; verified rows stay valid, so free card still trusts them).

### 3.4 Merge a trip into another
`trips::merge(lib, from, into)`: two steps like every destructive command — `merge_plan` lists the files that move and
**refuses** with `E_TRIP_COLLISION` (listing names) when any `photos.id` or any file name exists in both, or when one card
path stands for two files (videos included: size and hash are compared); nothing is
ever overwritten. `merge_apply` moves every file of `from`'s folder into `into`'s (`fs::rename`; across volumes
copy, verify the BLAKE3 against the index, then delete the source), copies `from`'s index rows into `into`'s with
`cache_path` rewritten (every table that holds per-photo or per-card-file rows: photos, card files, backups, scenes,
videos — read the schema in `index.rs`, carry backup rows unchanged), sets `into`'s `last_day` to the later one,
deletes `from`'s index, its now-empty folder and its saved plans, then removes `from`'s library folder and rescans
`into`'s. A failure part-way leaves every file in exactly one of the two folders and both indexes readable; re-running
the apply finishes it, also when a backup of one of the two trips has hashed a video since.

### 3.5 Card steps over several trips
The `card_cull`, `card_backup_plan` / `_apply`, `card_free_plan` / `_apply` requests gain `shoots: Vec<String>`
(`#[serde(default)]`; empty = the old `shoot` field's meaning). The loop over shoots lives in core functions
(`trips::cull_all`, `trips::backup_plan_all` / `backup_all`, `trips::free_plan_all` / `free_apply_all`) that call the
existing per-shoot ones and concatenate or sum their reports. The cull measures RAW only: other photos are counted in `skipped`
and get no suggestion. Free card: one saved plan per shoot, returned as one
plan whose id lists them; apply runs each (precheck inside each, as today). Card layout backup (`backup_layout`) runs
once per card, not per trip, and counts as tracked the card files of **every** shoot whose `card_root` is that card
(today it counts only this shoot's, so other trips' RAWs would upload as "extras"). `card restore` finds a flat copy by the card
file's name, so two kinds of file go to `layout/files/` as well: a photo or video whose copy has another name (§3.2 item 5, §3.9), and
one of another trip that has the name of a copy in this trip.

### 3.6 Commands (S09)
| Kind | Command | Core |
| --- | --- | --- |
| Q | `card_trips_plan {src}` → `TripPlan` (+ `default_root`) | `trips::plan` |
| J | `card_import_trips {src, root, trips: [TripSel]}` → `TripsImportResult {report, trips: [{name, folder}]}` | `trips::import`, then `add_folder` + `scan` per trip folder (the enclosing folder on `E_FOLDER_NESTED`) |
| C | `library_trip_rename {from, to}` | `trips::rename` |
| Q | `library_trip_merge_plan {from, into}` | `trips::merge_plan` |
| J | `library_trip_merge_apply {from, into}` | `trips::merge_apply` |
| Q | `library_trips` → `[{name, dir, folder: Option<FolderId>, status}]` (which library folders are trips) | `trips::list_status` |

CLI: `rawflow trips plan <src>`, `rawflow trips import <src> --root <dir> --trip "<start>..<end>=<name>"…`,
`rawflow trips rename <old> <new>`, `rawflow trips merge <from> <into>` (plan; `--apply` to do it). All print JSON.

### 3.7 UI (S10)
1. **Card → Import:** after "Choose card folder…", the plan shows "This card holds N trips" and one row per trip:
   include checkbox, editable name, a tag ("adds to existing trip" / "new trip" / "already imported" when everything is
   already in), the photo count, and "Merge with next" (icon button, labelled). Under it: `Into: <root>` with
   "Change…" (folder picker) and the primary "Import N trips". Empty name or a name used twice → inline error, no import.
   The folder chosen is kept (local `import_root`) and offered for the next card while it is there. (`S13-A21`)
   **Without a copy (owner, 2026-12-27):** the checkbox "Copy the photos to a folder" (on for each start of the app) hides
   the trips when off; "Open from the card" adds the card's folder to the library and scans it. Edits stay in the library,
   keyed by content (S04 items 10 and 11), nothing is written to the card, and no trip is made, so Free card never offers
   those files.
2. **Card header:** "Shoot: X" becomes "Trips: X, Y" (or the one name); Cull, Back up and Free card send `shoots`.
3. **Library rail:** a folder that is a trip has a ⋯ button (and the context menu): "Rename…" (inline text field;
   Enter saves, Esc cancels) and "Merge into…" (a dialog with a trip select, the merge plan's count, the note "Edits,
   ratings and flags go with them. Nothing is overwritten.", Cancel / Merge; a collision shows the names and disables
   Merge).

### 3.8 Status: one flow from card to freed card (owner, 2026-12-23)
Import → Cull → Edit → Export → Back up → Free card. `trips::status(lib, trip, folder)` says where a trip stands and
its next step; `trips::list_status` does it for every trip. The front ends only show it, never work it out.

`TripStatus`: `photos`, `rejects`, then over the photos that are not rejects ("kept") `edited`, `exported`, `changed`
(edited after the export) and `never_exported`; `culled` (a photo has a flag, suggestions were made, or the trip has no RAW: the cull
measures only those); `backup` with
`files` and `saved` of RAWs (camera JPEGs included), videos, edits and exports, `raw_dests` (destinations holding every
kept RAW) and `last_run`; `exports_dirs`, the folders its exported
files are in now, latest export first; `card` with `present`, `on_card`, `freeable`, `freeable_bytes`, `freed`. A file is `saved` when
a backup holds a verified copy of it as it is now. "The export just finished" is not stored: the counts say it.

`next` and `also`, the first row that fits:

| # | State | `next` | `also` |
|---|---|---|---|
| 1 | no kept photo: videos not saved / files can be freed / else | `back_up` / `free_card` / `done` | — |
| 2 | every kept photo exported and unchanged, and RAWs or edits not saved, or exports not saved and no backup started since the newest export with the exports left out | `back_up` | — |
| 3 | RAWs saved, files can be freed from the card, and every kept photo exported or none started | `free_card` | — |
| 4 | every kept photo exported (card freed or not connected) | `done` | `open_exports` |
| 5 | some photo exported, or edited by the person | `export` | `back_up` |
| 6 | nothing culled, edited or exported | `cull` | `edit` |
| 7 | culled, nothing edited by the person yet | `edit` | `back_up` |

`back_up` as `also` shows only while a RAW or an export is not saved; `open_exports` only when exported files exist. An
auto look, one migrated from v1 too, counts in `edited` but not as "edited by the person". A failed, cancelled or damaged exports
backup is not "left out". After an export, `next: export` with `exported > 0` is
the "Continue editing" case: the counts tell the two apart.

**A folder added with "Add folder…"** has no card index: `trip` and `card` are null, it is never at `cull` or
`free_card` (rows 6 and 7 give `edit`), and only its exports can be backed up (`E_IPC_ARG` for the other parts). A
library folder that is a trip's folder is that trip. Files that wait to be hashed count in `photos` and `never_exported`
(not one that failed three times).

`freecard::apply` notes each deleted card file in the trip's index (`meta freed:<card path>`). `trips::freed` is true when
every file of the kept photos was deleted that way, so an empty free-card plan reads "done" and not "nothing can be
freed". Cards freed before this note existed read as not freed.

### 3.9 Backup of RAWs, edits and exports
`trips::backup_trips_plan` / `backup_trips` take `BackupRequest { shoots | folder, dest, exports_dest, parts, opts }`:
1. **raws**: `backup_all` as in §3.5. The card layout is written to folder destinations too, and
   only when a file of the trip is still on the mounted card with its import hash: another card can have the same path. In a folder
   a layout file that changed goes beside the first one, which `card restore` uses. An original is never its own backup: when the destination
   path is the source file, that file fails. A file with other content is never replaced, except the damaged copy of the same photo
   (§3.10): a video whose name is taken goes beside it as `<stem>-<8 hex>.<ext>`, a photo fails.
2. **edits**: one JSON per photo that has an edit, a rating, a flag or info, in `<dest>/<trip>/edits/<name>-<12 hex of
   its BLAKE3>.json`: `{ schema: 1, photo, name, rating, flag, info, doc, versions, named? }` (`named`: the named History steps, `[{ name, at, doc }]`, absent when there are none), documents as the library stores them.
3. **exports**: the exported files that are still there, in `<exports dest>/<trip>/exports/`. `exports_dest` None = `dest`.
   The local setting `backup_dest_exports` keeps the last choice for the front end to preselect.

Every copy is checked by hash (BLAKE3 to a folder, `rclone check` / `cryptcheck` to a remote). Nothing in a backup is
deleted, and no edit or export in it is overwritten: when a name holds other content, the file goes beside it as `<name>-<8 hex>.<ext>`. An
exports destination that fails does not undo the RAWs.

### 3.10 The run log
One row per trip and backup in `library.db` `backup_runs` (also after a cancel, unless nothing got there): time, trip, destinations, parts,
the verified files with their hashes, counts, bytes, `failed`, `damaged`, `verified_at`, `state`. `at` is the start. A file that failed
in this run is not listed even when an earlier run had verified it. `verified_at` is the oldest check among the files: a remote's
verified RAWs are skipped, not read again. `connected` (not stored) says whether the destination folders are there now; null for
remotes only. Rename and merge carry
the rows over. `backup::runs` lists them, newest first. `backup::check(runs)` reads every copy again:

| `state` | Meaning |
|---|---|
| `verified` | every file is there with its hash |
| `incomplete` | what is there is fine; some files never got there |
| `damaged` | `damaged` files are missing or changed; `verified_at` stays |
| `unreachable` | the drive or remote did not answer; `verified_at` stays. A `damaged` run stays `damaged` |

A damaged copy makes every other run that lists it `damaged` too.

A RAW found damaged goes back to unverified in the trip's index, so it cannot be freed on that copy's account and the
next backup copies it again (to a folder; on a remote rclone replaces a file whose size or time differs).

### 3.11 Restore to this computer (two steps)
`backup::restore_plan(run, target)` lists and saves the plan (`plans/<id>.restore.json`); it refuses a target inside the
backup and a backup folder that is not there. `restore_apply(plan_id)` copies RAWs to `<target>/<trip>/` (videos in
`videos/`, edits in `edits/`) and exports to `<target>/Exports/<trip>/`, checks each by BLAKE3 before it gets its name,
adds the folder to the library, then puts a backed-up edit (document, versions, named steps) on a photo that has no edit and no
versions. A rating, flag or info goes only where the photo has none. An edit whose photo is neither in the backup nor in the
library (a reject, by default) counts in `edits_no_photo` and is no failure. A plan or run log with a path that leaves its folder is refused. An existing file is never overwritten: the same content
counts as `already_there`, other content is a failure. The backup is only read. Failures are per file; applying the same
plan again does the rest and changes nothing that is done. The restored folder is an added folder, not a card trip.
Putting a backup back on a **card** stays `rawflow card restore`.

### 3.12 Commands
`library_trip_status`, `backup_runs`, `backup_check` (job), `backup_restore_plan`, `backup_restore_apply` (job); `library_trips`
carries `status`; `card_backup_*` gain `folder`, `parts`, `exports_dest`; `card_free_plan` gains `freed` (S09 §3.1). CLI: `rawflow trips
status [trip | --folder <id>]`, `rawflow backup … [--folder <id>]`, `rawflow backup runs | check [run] | restore <run> --to <dir> | restore --apply <id>` (`docs/cli.md`).

## 4. Errors
`E_TRIP_EXISTS` (rename or new trip onto a taken name), `E_TRIP_COLLISION` (merge with shared names; lists them),
`E_TRIP_UNKNOWN` (no such trip), `E_IPC_ARG` (bad name). Copy failures inside import are per file, as `import_with`.

## 5. Acceptance (S13-A…)
| Id | Case |
|---|---|
| S13-A1 | the trip rule: gap of 3 days splits, 2 does not; join within 0–2 days of an existing trip's last day; names. |
| S13-A2 | plan is read-only (no file, index or folder created); `already` counts files imported under any shoot. |
| S13-A3 | import of two selected trips writes two shoots in `<root>/<name>/`, skips the unselected one, joins an existing trip by name; re-import copies nothing. |
| S13-A4 | rename moves folder and index, keeps edits (by hash) and backup rows, refuses a taken name. |
| S13-A5 | merge plan refuses shared names and changes nothing; apply moves every file, keeps backup rows, deletes the source index; a failpoint part-way then a re-run finishes with no file lost. |
| S13-A6 | multi-shoot cull/backup/free over two trips equals the per-shoot results combined; layout backup counts both. |
| S13-A7 | UI: the trips screen, Import N trips, merge-with-next, rename and merge from the rail (component tests). |
| S13-A8 | every row of the §3.8 table; a trip followed from import to a freed card; an empty plan is `freed` only after a free, never for a pulled card; the runs follow a rename; a migrated auto look is not by hand. |
| S13-A9 | an added folder: edit and export steps, exports backup only; a trip's folder resolves to the trip; unhashed files keep it from `done`. |
| S13-A10 | a backup of all parts to folders: files, card manifest, run rows; changed edits and exports go beside the old ones; a third run copies nothing; one failing destination still logs the other and `next` stays `back_up`; another card at the same path, a changed card file and an unreadable manifest leave the layout as it was; a file is no backup of itself; a run logs only what it verified. |
| S13-A11 | check: a missing drive is `unreachable` and keeps `verified_at`; a changed copy is `damaged` in every run that lists it, stays so while the drive is away, and is no longer saved or freeable. |
| S13-A12 | restore into an empty library: same hashes, same edits, versions, rating and info; again = no change; stopped part-way (failpoint) then again finishes; the backup is unchanged. |
| S13-A13 | restore keeps an existing edit and an existing file; a damaged copy is not restored; bad targets and an edited plan file are refused. |
| S13-A14 | backup, check and restore through rclone; nothing on the remote is overwritten. |
| S13-A15 | a `library.db` from before `backup_runs` opens unchanged and logs a backup. |
| S13-A16 | the app commands give the core's results. |
| S13-A17 | mixed formats on one card: each photo imported with its own extension, pairs kept, `left_out` counted; a re-import copies nothing. |
| S13-A18 | one name in two folders, a lone JPEG beside a RAW's name, two cards at one path: ids do not change on a re-import, each photo has its own backup, and a changed card file is not freed. |
| S13-A19 | an import larger than the free space fails with both numbers and creates nothing. |
| S13-A20 | the date that sorts a card into trips is read from the start of the file and equals `exif::read`'s on the real samples. |
| S13-A21 | the plan offers the import folder chosen last time while it exists, else the default. |
