# S04 — Library: folders, scanning, identity, sort, filter, thumbnails

> Status: draft for owner signature (2026-12-07). Builds on S01 (`docs/v2/specs/S01-edit-model.md`): it adds tables, columns
> and `Library` functions to S01 §3.4–3.5 and changes none of them. Open items are in §7.

## 1. Purpose

Fix how photos get into the library and how the grid reads them: which files count, how a folder is scanned without
hashing, how a photo is identified before and after its hash is known, RAW + JPEG pairs, sort, filter, thumbnails, later
database migrations, and the one code change that makes the library the only source of the reject flag (S01 §2.13).
Pixel maths is S02; edit storage is S01; sync is S07; grid layout and keys are S10.

## 2. Behaviour

**Formats**
1. A file is listed by extension, case-insensitive: `raw` = `arw cr2 cr3 nef nrw raf rw2 orf dng pef srw`; `jpeg` = `jpg jpeg`;
   `png` = `png`; `tiff` = `tif tiff`. Anything else is not listed and gives no error. (`S04-A1`)
2. A file or folder whose name starts with `.` is skipped; a skipped folder is not entered. Symbolic links (files and
   folders) are not followed: skipped. (`S04-A2`)
3. A listed file that cannot be decoded stays in the grid as a "cannot open" tile (`E_FILE_UNREADABLE`); it never disappears.
   (`S04-A35`) HEIC is not supported (§6).

**Folders and scanning**
4. "Open folder" calls `add_folder`; the folder is scanned recursively. Photos stay where they are; nothing is moved, copied,
   renamed or written inside the folder. Folder paths are canonicalised (`fs::canonicalize`) when added; nesting is decided by
   comparing path components, not string prefixes. A folder inside an added folder is refused (`E_FOLDER_NESTED`). Adding a
   parent of added folders merges them in one transaction: their `folders` rows are removed and their `paths`,
   `pending_files` and `pairs` rows repointed to the parent. (`S04-A3`, `S04-A39`, `S04-A40`, `S04-A51`, `S04-A57`)
5. `scan` reads directory entries and `stat` only, never file content; it lists files and writes one `pending_files` row per
   file not already known. It never hashes. 1,000 RAW files on an external drive are listed with no file hashed.
   (`S04-A4`, `S04-A53`)
6. A file is known when its `path`, `size` and `mtime_ns` equal a `paths` row; it is not re-hashed, but `scan` writes its
   `folder_id`, `present = 1` and `seen_at`, so a re-added folder shows its photos and a returned file is present again.
   (`S04-A5`, `S04-A45`)
7. `scan` is idempotent and resumable: each `pending_files` insert is committed, so a kill keeps the rows already written and
   the next `scan` adds only the rest. (`S04-A6`) `scan` and `hash_pending` take a `cancel` flag; cancelled work returns
   `Ok` with what was done (already committed) and `ScanReport.cancelled` / `HashReport.cancelled` = true. (`S04-A7`)
8. The vanished pass is one transaction and runs only after a complete listing (not cancelled, no subfolder that failed to
   list). A known path no longer on disk counts as `vanished`: its `paths` row gets `present = 0`; nothing is deleted (S01
   §2.11). A pending file no longer on disk: its `pending_files` row is deleted and it counts as `vanished`.
   (`S04-A16`, `S04-A52`)
9. `remove_folder` is one transaction: it deletes that folder's `folders`, `pending_files` and `pairs` rows and sets
   `paths.folder_id` = NULL on its rows; files on disk and `photos`, `state`, `history` rows (the edits) stay. A photo none
   of whose paths belongs to a folder is not returned by `query`; adding the folder again and `scan` shows it with its
   edits. A kill leaves the old rows or the new state, never half (failpoints `remove_folder.mid` and `merge_folders.mid`;
   mechanism in S11). A scan whose folder is removed while it runs stops (as cancelled; `E_ARG` if nothing was written yet)
   and `query` never returns pending rows of a removed folder. (`S04-A18`, `S04-A51`) Exception: a hash with a `remote_photos` row (S07) and no path is returned by
   `query` with `folder = None` as an offline item named from that row.
10. A folder whose path does not exist now (unplugged drive) is shown offline with its last known contents; `scan` returns
    `E_FOLDER_MISSING`; nothing is deleted. When the path exists again, the next `scan` finds the files known.
    (`S04-A17`, `S04-A33`) Its unread photos stay listed too. (`S04-A83`)
10a. **A card swapped for another** (same mount path, same file names): a path stands for a photo only while its size and mtime
    equal the `paths` row; else the photo is offline there, `preview_open` refuses the path (`Library::is_replaced`), and a scan
    sorts it out. A photo with several paths uses one that holds it now. The Mac app scans a folder when it is chosen while
    photos in it are offline or unread. (`S04-A82`, `S04-A84`)

**Identity before the hash is known**
11. S01 keys everything by hash. Until a file is hashed it is a **pending photo**, keyed by its path. UI item key:
    `Hash(hex)` or `Pending(path)`. (`S04-A8`)
12. A pending photo is in the grid at once, with its name and its base thumbnail (item 25); it can be viewed. Its capture time
    is read when it is hashed. It has rating 0, no flag, is not edited, and its export state is `left`. (`S04-A8`, `S04-A23`)
13. A background hasher calls `hash_pending`: it works through `pending_files`, visible items first, one file at a time. For
    each file: `stat`, hash, `stat` again; if size or mtime differ, the hash is discarded and the pending row stays; else the
    FIRST `stat` is recorded. Then one transaction: re-check that the pending row and its folder still exist (else do
    nothing); insert-or-ignore into `photos` and `photo_meta`; upsert `paths` by `path` (set `hash`, `size`, `mtime_ns`,
    `folder_id`, `present = 1`, `seen_at`); delete the `pending_files` row. A v1-migrated path (NULL size and mtime)
    re-hashes once without conflict. A kill before commit leaves the pending row and no other row.
    (`S04-A9`, `S04-A10`, `S04-A43`, `S04-A44`)
13b. **Speed (blueprint §3.6c).** `scan` writes its rows in transactions of up to 500 files and `hash_pending` commits
    up to 50 hashed files per transaction (hashing happens outside the transaction; a kill loses at most the uncommitted
    batch, which the next call hashes again); every query uses prepared statements; the database keeps `synchronous=FULL`
    (S01). Thumbnails are decoded and encoded off the UI thread; the grid and filmstrip ask only for visible items plus
    the next and previous 20 in view order (prefetch), and the cache keys are item 25's: `edited` is the blueprint's
    content-plus-edit key (§3.6c item 4); `base` is keyed by path, size and mtime because it must exist before hashing, a
    deliberate departure (a moved file regenerates its `base`). Under the `failpoints` test feature `scan` commits per row
    (S11 `scan.after_row`); the production 500-row batches are tested by a cancel between batches (Phase 4 run). Target to record: a 1,000-photo folder scrolls with no dropped frames.
13a. A file that fails in `hash_pending` goes into `HashReport.failed`, is skipped for this call, and its row stays with
    `pending_files.fail_count` raised by 1; rows with `fail_count` ≥ 3 are tried last. A pending file that no longer exists
    has its row deleted there. (`S04-A47`)
14. Any action that writes state (edit, rating, flag, paste, export) on a pending photo first calls `ensure_hashed(path)` in the
    foreground. The UI shows a spinner on that tile if it takes over 200 ms. (`S04-A11`, `S04-A37`)
15. After each commit, `hash_pending` calls `on_hashed(path, hash)`. The UI replaces the key `Pending(path)` by `Hash(hash)`
    in its selection with the pure function `swap_key(selection: &[ItemKey], path, hash) -> Vec<ItemKey>`, so the
    selection and the open photo survive; if two pending paths give one hash, both keys become the same key and the selection
    holds one item. The grid re-queries when a `hash_pending` call ends, not per file. (`S04-A12`, `S04-A46`)
16. Two files with equal bytes are one photo with two `paths` rows (S01 §2.1); `query` returns one `Item`. (`S04-A13`)
17. A changed file (same path, different size or mtime) becomes pending again. After hashing, an equal hash keeps its edits; a
    different hash is a different photo: that `paths` row (`path` stays the primary key) is repointed to the new hash, and the
    old photo keeps its `state` and `history` rows with one path fewer (offline if none is left). (`S04-A14`, `S04-A15`)
18. A moved or renamed file is found by its hash after hashing and keeps edits, rating and flag (S01-A19). (`S04-A16`)

**RAW + JPEG pairs**
19. In one directory, a JPEG whose file stem equals a RAW file's stem (case-insensitive) is that RAW's camera JPEG. `pairs` is
    rebuilt per folder, in one transaction, only after a complete listing. When two RAW files share a stem, the JPEG pairs
    with the first in the item 1 extension order. With `show_paired_jpegs` false a paired JPEG gets no `pending_files` row
    and is not hashed. (`S04-A19`)
20. `show_paired_jpegs` is a UI setting (key `show_paired_jpegs` in the settings object S07 syncs). `scan` takes it only to
    decide whether paired JPEGs get `pending_files` rows; `query` hides a JPEG that has a `pairs` row unless
    `Query.show_paired_jpegs` is true, so the setting acts at once. Turning it on makes the app run a scan. An unpaired JPEG
    is always an ordinary photo. (`S04-A20`, `S04-A50`) The card import pairs by the rule of item 19 too
    (`library::camera_jpegs`), but keeps one JPEG per RAW in the v1 index, for backup and free-card; any other JPEG is a
    photo of its own there (S13 §3.2 item 4).

**Ratings, flags, sort, filter**
21. Rating and flag are set only through S01 `Library::set_rating` and `set_flag`. Colour labels are tier N, not specified.
    (`S04-A37`)
22. Sort key: capture time (EXIF `DateTimeOriginal`; a file without it uses file mtime), file name (natural order,
    case-insensitive: `img_2` before `IMG_10`), or rating. Ascending or descending. Default: capture time ascending. Ties are
    broken by path. A pending photo sorts by its file mtime until hashed, so a photo may move once when its capture time
    is read; this is accepted. (`S04-A21`, `S04-A54`)
23. Filter terms combine with AND; several values inside one term combine with OR. (`S04-A22`) A pending photo matches rating
    ≥ 0, `unflagged`, edited no, export state `left`. (`S04-A23`)

| Term | Values | Rule |
|---|---|---|
| rating | 0–5 | rating ≥ n |
| flag | `pick`, `reject`, `unflagged` | S01 `flag` (`''` = unflagged) |
| edited | yes / no | yes = S01 `doc_json` is not NULL and differs from the implicit document; a newer or unreadable document = yes (`S04-A24`, `S04-A49`) |
| export state | `left`, `changed`, `exported` | `Library::export_state(hash)`, S01 `export_counts` semantics; preset not installed or document newer or unreadable: `changed` if the photo has any `exports` row with `state = done`, else `left` (`S04-A25`, `S04-A48`, `S04-A49`) |
| kind | `raw`, `jpeg`, `png`, `tiff` | `photo_meta.kind`, or `pending_files.kind`; for a cloud-only photo (item 9 exception), from the extension of `remote_photos.name` (item 1's extension → kind table) |
| offline | yes / no | S01 `offline`; for a pending photo, its file is not on disk |

**Thumbnails**
24. A disposable cache in `<cache_dir>/thumbs/` (`RAWFLOW_CACHE_DIR` honoured; `shoot::cache_dir()`). Size 512 px on the long
    edge, JPEG quality 80. (`S04-A26`)
25. `base`: a RAW's embedded thumbnail when its long edge is at least 512 px, else its embedded preview; a decode for other
    kinds; unedited, downscaled to 512 px before it is turned upright; file key = BLAKE3 of `path ‖ size ‖ mtime_ns`, so
    it exists before hashing. `edited`: the CPU pipeline render of the current document; file key = `hash ‖ edit_hash`; made in
    the background after a commit. The grid shows `edited` when it exists, else `base`. `thumbnail(Pending, edited)` returns
    the `base` thumbnail. For a `Hash` key only a path whose size and mtime equal its `paths` row is read; `edited` falls
    back to `base` when the document is newer, unreadable, its preset missing, or the render fails (Phase 4 run). For a `Hash` key only a path whose size and mtime equal its `paths` row is read; `edited` falls
    back to `base` when the document is newer, unreadable, its preset missing, or the render fails (Phase 4 run). A RAW with no embedded preview gets its `base` from a half-size decode made in the background; a
    neutral placeholder tile shows until then. A thumbnail that is not cached is decoded or rendered under a background
    decode permit (`mem` gate, S08 item 18), and the cache is checked again once the permit is held.
    An `edited` one rendered without its Subject light, because the model that finds people is not installed, has a file key of
    its own, so it is made again once the model is there. One that would lack a mask for want of a model is not made: `base` shows
    until the model is there (S02 §3.3c, `S08-A61`). (`S04-A26`, `S04-A27`, `S04-A42`, `S04-A59`, `S04-A81`)
26. A missing or corrupt thumbnail is regenerated and is never an error to the user. (`S04-A28`)
27. Cache cap 2 GiB; least-recently-used files are removed first. Recency is the thumbnail file's mtime, touched on read at
    most once an hour; the cap is enforced after each batch of writes and at app start. (`S04-A29`)

**Database migrations and the reject flag**
28. `Library::open` creates the §3.1 tables when absent, with `meta.schema_version` = 1 (nothing has shipped). (`S04-A31`)
    Schema migrations run inside `Library::open` (S01's "does not migrate" refers to `migrate_v1`). From version N to N+1:
    one SQL script in one transaction. Before it runs, SQLite's online backup (`VACUUM INTO 'library.db.bak-vN'`, never a
    file copy) writes `library.db.bak-vN`; the two newest are kept. Each step is its own transaction with its own backup; steps that completed stay when a later
    one fails; a `schema_version` below 1 is `E_LIBRARY_IO` (Phase 4 run). A failed migration leaves the old file in place and
    returns `E_LIBRARY_IO`. (`S04-A30`, `S04-A55`)
29. Code change (`crates/core/src/backup.rs`): `card_files(ix: &Index)` (line 48) becomes `card_files(ix: &Index, lib: &Library)`;
    line 51 `let reject = p.cull == "reject";` becomes the library `flag == reject` for `p.blake3`; a hash the library does
    not hold gives `false`, except a v1 row whose `migrations.status` is `skipped`, which keeps its v1 `cull` for that row.
    A library read error aborts the command with that error; it is never read as "not rejected". The JPEG companion row
    (lines 68–79) uses the same value; video rows and `backup::Kind` are untouched. Call sites to change: `freecard.rs`
    (`derive`, used by `plan` and `apply`), `card.rs` near line 85, `backup.rs` near lines 271 and 366, and their CLI
    wrappers. S04's kind is a new enum `library::FileKind { Raw, Jpeg, Png, Tiff }`. (`S04-A32`, `S04-A56`)
30. Capture time and file metadata come from a new core function `exif::read(path) -> Result<Meta, EditError>` added in
    Phase 2 (export metadata and `{date}`, S08 §2.4; none exists today; its dependency is chosen then with its licence line,
    ENGINEERING §2.10). S04 calls it when a file is hashed, from Phase 4. `captured_at` is the camera's local time, no zone, ISO 8601 `YYYY-MM-DDTHH:MM:SS`. A file that can be hashed
    but not decoded (a 0-byte RAW is listed, hashes, fails to decode) gets a `photo_meta` row with `kind` from its extension,
    `width` = `height` = 0, `orientation` 1, the rest NULL, and the "cannot open" tile. (`S04-A35`)

**What the person writes about a photo** (`PhotoInfo`; 2026-12-21)
31. Five fields per photo, keyed by its hash: title, creator and copyright (0–200 characters each), caption (0–2000),
    keywords (an ordered list of 0–50, each 1–64). Text is trimmed; empty and repeated keywords are dropped. A control
    character (a line break too), a semicolon in a keyword (it separates them in the exported file) or a value over its
    limit is `E_ARG` with the field's name, and nothing is written. Empty text means "not given". (`S04-A60`)
32. `info_get` gives empty fields when nothing was written; `info_set` replaces the whole record, and an empty record
    deletes the row. An unknown hash is `E_PHOTO_UNKNOWN`. The original is never written. The row is kept as long as
    `photos`, `state` and `history` are: `remove_folder` keeps them all (item 9), and nothing deletes a photo's rows
    today. (`S04-A61`, `S04-A62`, `S04-A63`, `S04-A66`)
33. Export adds the record to S08 §2 item 4, for a JPEG whose metadata mode is `all` or `no_gps`: title → ImageDescription,
    caption → XPComment, keywords → XPKeywords (joined by `;`), creator → Artist, copyright → Copyright. Creator and
    copyright, when given, win over the original's own. Mode `none`, TIFF and PNG carry none of it. No XMP or IPTC is written.
    A real change of the record makes the photo's JPEG exports with metadata read as changed (`edit_hash` NULL), `writing`
    rows too, so the next export rewrites the same files; a change during a render does the same, also for an old row that
    is put back. S08 item 11's repair keeps a cleared hash cleared. (`S04-A64`, `S04-A67`)
34. `details` lists in `missing` the standard labels the file does not record, in panel order: Dimensions, Captured, Camera,
    Lens, Focal length, Aperture, Shutter, ISO, then for a RAW whose EXIF was read Exposure bias, Flash, Metering, Exposure
    program, White balance, then GPS. (`S04-A65`)

**Copies of the library** (`library/copies.rs`, owner 2026-12-26: `library.db` holds every edit, rating and history there is)
35. `copy_daily` writes `<library>/backups/library-YYYY-MM-DD.db` (local date) on its first call of a day: `VACUUM INTO` a temp
    name from a connection of its own, `integrity_check`, fsync, rename, fsync of the folder. Before it: nothing is written when the
    day has its copy, when neither `library.db` nor a non-empty WAL is newer than the newest copy (or the new copy has the same
    bytes; a copy with a time in the future, from when the clock was wrong, is not counted), or when the library
    knows no photo; then `shoot::check_space`. Every front end calls it after the library opened, never in its way: the app as a job once a day, the CLI before a library command. A failure is shown and stops nothing.
    (`S04-A68`, `S04-A69`, `S04-A75`)
36. Kept: the 7 newest daily copies, and the newest of each of the 6 months before this one. Only a file in `backups` whose whole
    name has that pattern is removed, and `<copy>.<8 hex>.tmp` files more than a day old. `copies` lists them newest first with
    date, size, photos and photos with an edit; one that cannot be read keeps its row, with the reason in `problem`.
    (`S04-A70`, `S04-A71`)
37. `copy_plan` checks a copy in full (it opens, `integrity_check`, a `schema_version` this rawflow knows) and writes nothing.
    `restore_copy` checks it again, then: takes `library.lock` for itself; checks the free space; makes `library.db.restore` from
    the copy; writes the library as it is now, WAL included, to `backups/library-YYYY-MM-DD-HHMMSS-before-restore.db` (listed and
    restorable like any copy, never removed by rawflow); renames `library.db.restore` over `library.db`. The rename is the only
    change, so a crash leaves the old library or the restored one. A current library too damaged to copy has its files kept as
    `…-damaged.db`; the WAL left by a missing one is moved there too, never read into the restored file. Every open `Library` holds `library.lock` shared; one still open after 5 s makes the restore `E_LIBRARY_BUSY`.
    A deleted preset that was installed again since stays installed. No photo is read or written.
    (`S04-A72`, `S04-A73`, `S04-A74`, `S04-A75`, `S04-A76`, `S04-A77`)
38. The app's restore job runs alone; it closes the library, restores and opens it again. The Mac app saves what waits first,
    asks in plain words, and afterwards starts every view anew: no photo open, folders read again, undo and clipboard empty.
    `plan` and `restore` need no library that opens. (`S04-A78`, `S04-A79`, `S04-A80`)
    The per-shoot indexes (`<trip>.sqlite`) are not copied: edits, ratings and history are in the library, and an old index would
    claim card and backup states that are no longer true.

**Targets** (recorded as measured in Phase 4, not asserted): a 300-photo folder lists all names within 1 s of `scan` starting;
1,000 files on an external drive are listed without any file hashed (`S04-A4` asserts only the no-hash part); scrolling frame time.

## 3. Data and API contract

### 3.1 Tables (same `library.db`; additive to S01 §3.4)

| Column | Type | Range | Default |
|---|---|---|---|
| `folders.id` | INTEGER PK | ≥ 1, assigned by SQLite | — |
| `folders.path` | TEXT UNIQUE | absolute path | required |
| `folders.added_at` | TEXT | UTC ISO 8601 | now |
| `pending_files.path` | TEXT PK | absolute path | — |
| `pending_files.folder_id` | INTEGER → `folders.id` | existing id | required |
| `pending_files.size` | INTEGER | ≥ 0 bytes | — |
| `pending_files.mtime_ns` | INTEGER | ns since Unix epoch | — |
| `pending_files.kind` | TEXT | `raw` \| `jpeg` \| `png` \| `tiff` | — |
| `pending_files.fail_count` | INTEGER | ≥ 0 (≥ 3 = tried last) | 0 |
| `pending_files.found_at` | TEXT | UTC ISO 8601 | now |
| `pairs.jpeg_path` | TEXT PK | absolute path of a `jpeg` file | — |
| `pairs.raw_path` | TEXT | absolute path of a `raw` file in the same directory | — |
| `pairs.folder_id` | INTEGER → `folders.id` | existing id; rows rebuilt per folder (item 19) | required |
| `photo_meta.hash` | TEXT PK → `photos` | 64 lower-case hex; row written in the hashing transaction | — |
| `photo_meta.kind` | TEXT | `raw` \| `jpeg` \| `png` \| `tiff` | — |
| `photo_meta.captured_at` | TEXT NULL | ISO 8601 | NULL |
| `photo_meta.width`, `.height` | INTEGER | ≥ 0 (0 = unknown) | 0 |
| `photo_meta.orientation` | INTEGER | EXIF 1–8 | 1 |
| `photo_meta.camera`, `.lens` | TEXT NULL | any | NULL |
| `photo_meta.iso` | INTEGER NULL | ≥ 1 | NULL |
| `photo_meta.shutter_s`, `.aperture`, `.focal_mm` | REAL NULL | > 0 | NULL |
| `photo_info.hash` | TEXT PK → `photos` | 64 lower-case hex; no row = nothing written (item 32) | — |
| `photo_info.title`, `.creator`, `.copyright` | TEXT | 0–200 characters, no control characters | required |
| `photo_info.caption` | TEXT | 0–2000 characters, no control characters | required |
| `photo_info.keywords` | TEXT | JSON list of 0–50 strings of 1–64 characters, no `;` | required |
| `paths.size` (added) | INTEGER NULL | ≥ 0 bytes | NULL until a scan sees the file |
| `paths.mtime_ns` (added) | INTEGER NULL | ns since Unix epoch | NULL until a scan sees the file |
| `paths.folder_id` (added) | INTEGER NULL → `folders.id` | existing id | NULL until a scan sees the file |
| UI setting `show_paired_jpegs` (not a column) | bool | `true` \| `false` | `false` |

### 3.2 API (on `Library`; names fixed; added to S01 §3.5, none of S01's changed)

| Function | Result |
|---|---|
| `add_folder(path) -> Result<FolderId, EditError>` | inserts a `folders` row and returns its id; a path already added returns its id; a path that does not exist → `E_FOLDER_MISSING`; inside an added folder → `E_FOLDER_NESTED`; nothing written on error |
| `remove_folder(FolderId) -> Result<(), EditError>` | item 9; unknown id → `E_ARG` |
| `scan(FolderId, show_paired_jpegs: bool, progress, cancel) -> Result<ScanReport, EditError>` | `ScanReport { listed, new_pending, known, pending, vanished, unreadable, cancelled }`: integers ≥ 0, `cancelled` bool (false); `known` = files matched in `paths`; `pending` = all `pending_files` rows of the folder after the scan; `unreadable` = entries whose `stat` failed; idempotent, resumable, cancellable |
| `hash_pending(max_files, visible: &[PathBuf], on_hashed: &dyn Fn(&Path, &Hash), progress, cancel: &AtomicBool) -> Result<HashReport, EditError>` | hashes at most `max_files` (≥ 1) pending files, one at a time, the `visible` paths first (items 13, 13a); `on_hashed` is called after each commit; `HashReport { hashed: u64, failed: Vec<(PathBuf, code)>, cancelled: bool }` |
| `ensure_hashed(path) -> Result<Hash, EditError>` | the hash of that file, hashing it now if pending; no read when already hashed and unchanged |
| `query(&Query) -> Result<Vec<Item>, EditError>` | `Query { folder, sort, descending, show_paired_jpegs, filter }`; one `Item` per photo or pending path |
| `thumbnail(key, kind) -> Result<PathBuf, EditError>` | path of a thumbnail file; `kind` = `base` \| `edited`; regenerates a missing or corrupt one |
| `folders() -> Result<Vec<Folder>, EditError>` | every added folder, in path order: `Folder { id: FolderId, path: PathBuf, offline: bool, photos: u64, pending: u64 }`; `offline` = the path does not exist now; added for S09 (`library_folders`) |
| `export_state(hash) -> Result<ExportState, EditError>` | `ExportState { Left, Changed, Exported }`, same meaning as S01 `export_counts`; unknown hash → `E_PHOTO_UNKNOWN` |
| `copy_daily() -> Result<Option<LibraryCopy>, EditError>` | item 35; `None` when no copy was needed |
| `copies(dir) -> Result<Vec<LibraryCopy>, EditError>`; `copy_plan(dir, id) -> Result<CopyPlan, EditError>`; `restore_copy(dir, id) -> Result<CopyRestored, EditError>` | items 36–37, free functions on the library's folder; `LibraryCopy { id, kind: daily \| before_restore, date, bytes, photos, edits, problem }`, `CopyPlan { copy, photos_now, edits_now }`, `CopyRestored { copy, kept, damaged }` |
| `info_get(hash) -> Result<PhotoInfo, EditError>`; `info_set(hash, &PhotoInfo) -> Result<(), EditError>` | items 31–32; `PhotoInfo { title, caption, keywords: Vec<String>, creator, copyright }`, every field required in JSON |

Types: `Hash` = 64 lower-case hex string; `FolderId` = i64; `Flag` = `None | Pick | Reject` (S01 `flag` column `''`, `pick`,
`reject`); `Meta` = the fields of `photo_meta` plus `make`, `model`, `offset_time_original`, `artist`, `copyright` (Option<String>)
and `gps` (Option of the raw GPS IFD entries), which are not stored in `photo_meta` and are used by S08 §2 item 4; `ItemKey` = `Hash(hex)` \| `Pending(path)`.

`progress: &dyn Fn(Progress)`, `Progress { done: u64, total: u64, current: Option<PathBuf> }`; `cancel: &AtomicBool`.
`Query`: `folder: Option<FolderId>` (None = all folders); `sort` = `capture_time` (default) \| `name` \| `rating`; `descending`
bool (false); `show_paired_jpegs` bool (false); `filter: Filter { min_rating: u8 (0), flags: Option<Vec<Flag>>, edited: Option<bool>, export:
Option<Vec<ExportState>>, kinds: Option<Vec<FileKind>>, offline: Option<bool> }`, the item 23 terms; None = no restriction.
`Item.path` = the first present path inside the queried folder, else the first present path in path order, else the first
known path. `Item { key, path, name, kind, captured_at, rating, flag, edited, export_state, offline }`:

| Field | Type | Range | Pending photo |
|---|---|---|---|
| `key` | `Hash(hex)` \| `Pending(path)` | 64 hex, or a path | `Pending(path)` |
| `path` | string NULL | absolute; NULL for a cloud-only photo (S07 `remote_photos`, no path) | its path |
| `name` | string | file name | the path's file name; for a cloud-only photo `remote_photos.name` |
| `kind` | `raw` \| `jpeg` \| `png` \| `tiff` | — | from the extension |
| `captured_at` | string NULL | ISO 8601 | NULL (read at hashing) |
| `rating` | integer | 0–5 | 0 |
| `flag` | `''` \| `pick` \| `reject` | — | `''` |
| `edited` | bool | — | false |
| `export_state` | `left` \| `changed` \| `exported` | — | `left` |
| `offline` | bool | — | true when the file is not on disk |

**CLI** (thin wrappers, JSON in the envelope of S08 §3.5, one core call each; `<photo>` as S01 §3.5): `library add
<dir>` → `add_folder`; `library remove <folder-id>` → `remove_folder`; `library folders` → `folders`; `library scan
<folder-id> [--paired-jpegs]` → `scan` (absent flag: the stored `show_paired_jpegs` setting); `library hash [--max n]`
→ `hash_pending` (no `visible` paths; the CLI's `--max` default is 1000); `library query [--folder id] [--sort
capture_time|name|rating] [--desc] [--min-rating n] [--flag pick,reject,none] [--edited true|false] [--export
left,changed,exported] [--kind raw,jpeg,png,tiff] [--offline true|false] [--paired-jpegs]` → `query` (`--paired-jpegs`
sets `Query.show_paired_jpegs`; `--flag none` = `Flag::None`); `photo export-state <photo>` →
`export_state`; `photo thumbnail <photo> [--edited]` → `thumbnail` (prints the path); `photo exif <path>` →
`exif::read`. (`S04-A58`) `info get <photo>` → `info_get`; `info set <photo> [--title t] [--caption t] [--keyword k]…
[--creator t] [--copyright t]` → `info_get`, the named fields replaced, `info_set`; both print the stored record. (`S04-A66`) `library backups` → `copies`
(with the folder); `library restore <id>` → `copy_plan`, and with `--apply` `restore_copy`. (`S04-A78`)

## 4. Failure modes

New `EditError` variants; S01 §4 codes (`E_LIBRARY_IO`, `E_ARG`, `E_PHOTO_UNKNOWN`) are reused.

| Code | When | The user sees | State left |
|---|---|---|---|
| `E_FOLDER_MISSING` (path) | `add_folder` or `scan` on a path that does not exist now | "Folder `<path>` was not found. It is shown offline with what was last known; plug it in and open it again." | folder shown offline; no row deleted; `add_folder` writes nothing |
| `E_FOLDER_DENIED` (path) | no permission to read the folder, for example the macOS privacy prompt was declined | "rawflow may not read this folder. Allow it in System Settings → Privacy & Security → Files and Folders." | rows already written stay; nothing deleted |
| `E_FOLDER_NESTED` (path, parent) | `add_folder` of a folder inside an added folder | "This folder is already in the library, inside `<parent name>`." | nothing written |
| `E_FILE_UNREADABLE` (path, cause) | a listed file cannot be read or decoded (hashing, `thumbnail`), or `exif::read` on a path that is missing or cannot be read | tile "cannot open" with "`<name>` could not be opened: `<cause>`." | `pending_files` or `paths` row stays; the tile stays in the grid; no thumbnail written |
| `E_FORMAT_UNSUPPORTED` (path) | `ensure_hashed`, `thumbnail` or `exif::read` on a path whose extension is not in item 1 | "`<name>` is not a supported photo format." | nothing written |
| `E_ARG` (name, why) | filter rating above 5; `remove_folder` with an unknown id; `hash_pending` with `max_files` 0; `ensure_hashed` on a missing path or one outside every added folder; `info_set` with a field outside item 31 | "`<name>`: `<why>`." | nothing written |
| `E_PHOTO_UNKNOWN` (hash) | `thumbnail` with a `Hash` key not in `photos` | "No such photo." | none |
| `E_LIBRARY_IO` (cause) | a database migration (item 28) fails, or the database cannot be read | "The library could not be read: `<cause>`. Your photos are not affected." | old database file in place, no partial write |
| `E_LIBRARY_COPY` (why) | the daily copy fails (no space, disk error), or a copy is damaged, no rawflow library or a newer rawflow's (items 35–37) | "The library could not be copied: `<cause>`" or "This copy cannot be restored: `<why>`." | library as it was; no half file under a copy's name |
| `E_LIBRARY_BUSY` | a restore while something else has the library open for 5 s (item 37) | S01 §4's text | library as it was |

## 5. Acceptance cases

| Id | Case |
|---|---|
| S04-A1 | A folder with `a.ARW`, `b.Jpeg`, `c.png`, `d.TIFF`, `e.heic`, `f.mp4`, `g.txt`: `scan` gives `listed` = 4 and no error for the other three. |
| S04-A2 | A folder with `.DS_Store`, `._IMG_1.ARW`, `.hidden/IMG_2.ARW`, a symlink `ln.ARW` and a symlink folder `lnk/` and `IMG_3.ARW`: only `IMG_3.ARW` is listed. |
| S04-A3 | A folder 3 levels deep with 5 RAW files: all 5 are listed; afterwards every file has the same BLAKE3 and mtime and no file was created in the folder. |
| S04-A4 | `scan` of 1,000 RAW files: `pending_files` has 1,000 rows, `photos` and `paths` have 0, and `scan` returns before any file is hashed. |
| S04-A5 | Hash 3 of 5 files, then `scan` again: `known` = 3, `new_pending` = 0 for them, and the 3 files are not read for hashing. |
| S04-A6 | Kill `scan` of 1,000 files after 400 rows are committed; run `scan` again: `pending_files` has 1,000 distinct rows, and a third `scan` gives `new_pending` = 0. |
| S04-A7 | Set `cancel` during `scan` after 100 rows: it returns `Ok` with `cancelled` = true and those 100 rows stay; a new `scan` completes with 1,000 rows and none twice; `hash_pending` cancelled likewise returns `Ok` with the count moved. |
| S04-A8 | A pending file appears in `query` at once as `Pending(path)` with rating 0, flag `''`, edited false, export state `left`, its kind and, for a RAW, a `base` thumbnail before hashing. |
| S04-A9 | `hash_pending(2, …)` with 5 pending files returns `hashed` = 2; exactly 2 rows moved into `photos`, `paths` and `photo_meta`; `on_hashed` was called twice, each after its commit. |
| S04-A10 | Kill after the hash is computed and before the row move: the file has its `pending_files` row and no `photos` row; the next `hash_pending` moves it and no row exists twice. |
| S04-A11 | `ensure_hashed` on a pending path returns its hash and moves the rows; on a hashed, unchanged path it returns the same hash and does not read the file. |
| S04-A12, S04-A46 | Pure function: `swap_key([Pending(p)], p, h)` = `[Hash(h)]`; `swap_key([Pending(p), Pending(q)], p, h)` keeps `Pending(q)`; with `p` and `q` both hashing to `h`, `[Pending(p), Pending(q)]` becomes `[Hash(h)]` after both swaps. |
| S04-A13, S04-A14 | Two paths with equal bytes: after hashing both, `photos` has 1 row, `paths` 2 rows, `query` 1 `Item`; a rating set through one shows through the other. Touch a hashed file (mtime changes, bytes equal): `scan` makes it pending; after hashing, the hash is equal, edit and rating are kept, `paths.mtime_ns` is the new value. |
| S04-A15 | Overwrite a hashed, edited file with different bytes: after `scan` and hashing it is a new photo with the implicit document; the `paths` row of that path points to the new hash; the old hash keeps its `state` and `history` rows and is offline when no other path exists. |
| S04-A16 | Edit, rate 4 and pick a file, move it to a sibling folder, then `scan`: `vanished` = 1, `new_pending` = 1, the old `paths` row has `present = 0`; after hashing the `Item` has the edit, rating 4 and flag `pick`. |
| S04-A17 | Remove the folder's path from disk: `query` still returns its photos with `offline` true; `scan` returns `E_FOLDER_MISSING`; no row is deleted; `set_rating` works; after the path is back, `scan` gives `known` equal to the file count and `offline` false. |
| S04-A18 | `remove_folder` leaves the files, `photos`, `state` and `history` rows unchanged, deletes the `folders`, `pending_files` and `pairs` rows and sets `paths.folder_id` NULL; `query(None)` no longer returns those photos; `add_folder` and `scan` again return them with their edits. |
| S04-A19 | `DSC1.ARW` with `dsc1.jpg` (setting off): `query` lists 1 `Item` (`raw`); `pairs` holds (`dsc1.jpg`, `DSC1.ARW`); the JPEG has no `pending_files`, `paths` or `photos` row. |
| S04-A20 | `scan(…, true)` and `Query.show_paired_jpegs` true: `query` lists 2 `Item`s (`raw`, `jpeg`); `solo.jpg` with no RAW is listed with both false; deleting the RAW and `scan` removes its `pairs` row; with `a.cr2`, `a.dng` and `a.jpg`, `pairs` holds (`a.jpg`, `a.cr2`). |
| S04-A21 | Default sort of 3 files with `DateTimeOriginal` 10:00, 09:00 and none (file mtime 11:00) is 09:00, 10:00, 11:00; `name` orders `img_2`, `IMG_10`; `rating` descending orders 5, 3, 0; two equal keys are ordered by path. |
| S04-A22, S04-A23 | 6 photos: rating ≥ 3 AND flag `pick` AND kind `raw` returns exactly the photos meeting all three; flag `pick` OR `reject` returns both sets; an empty filter returns all 6. A pending photo is returned by rating ≥ 0, `unflagged`, edited no, export state `left`, and not by rating ≥ 1, `pick`, edited yes, `exported`. |
| S04-A24, S04-A25 | A photo whose `doc_json` is NULL, and one whose stored document equals the implicit one, are edited no; after `set("exposure_ev","0.3")` it is edited yes. `export_state`: no `exports` row → `Left`; a row with the current `edit_hash` → `Exported`; after a `commit`, `Changed`. |
| S04-A26 | `thumbnail(key, base)` returns a JPEG whose long edge is 512 px, in `<cache_dir>/thumbs/`, named by BLAKE3 of `path ‖ size ‖ mtime_ns`; a file with a new mtime gets a new thumbnail file. |
| S04-A27 | After a `commit`, an `edited` thumbnail named by `hash ‖ edit_hash` appears in the background; the grid uses it; `undo` to the earlier document uses that document's existing thumbnail. |
| S04-A28, S04-A29 | Delete a thumbnail file, and in another run overwrite one with random bytes: `thumbnail` returns a valid JPEG path both times and no error. With `thumbs/` holding 2 GiB + 1 byte in files of known last use, the next thumbnail write leaves the total at or below 2 GiB and removes the least recently used first. |
| S04-A30, S04-A31 | Migration N → N+1 leaves `library.db.bak-vN`; after three migrations only the two newest `.bak-v*` remain; a failing script leaves the old `library.db` byte-identical and returns `E_LIBRARY_IO`. `Library::open` on a new directory creates every §3.1 table with `schema_version` = 1; S01 tables are unchanged. |
| S04-A32 | After migration, a photo flagged `reject` in the library whose v1 `cull` is `''` is reported with `reject = true` by `backup::card_files`; one flagged `''` in the library with v1 `cull` = `reject` is not. (Same as S01-A37.) |
| S04-A33, S04-A34 | `add_folder("/no/such/dir")` returns `E_FOLDER_MISSING` and writes no `folders` row; `add_folder` of an added path twice returns the same id. `scan` of a folder without read permission returns `E_FOLDER_DENIED`; rows from an earlier scan stay. |
| S04-A35 | A 0-byte `bad.ARW` is listed, hashes (`hash_pending` gives `hashed` = 1) and shows as a "cannot open" tile in `query`; `thumbnail` returns `E_FILE_UNREADABLE`; the row stays. A non-empty `junk.ARW` of random bytes, once hashed, has a `photo_meta` row `raw`, 0, 0, orientation 1, other columns NULL. |
| S04-A37 | A rating set on a pending file runs `ensure_hashed` first, then `set_rating(hash, 4)`; `query` shows rating 4 under `Hash(hash)`; rating and flag go only through S01. |
| S04-A36, S04-A38 | `ensure_hashed("x.heic")` and `thumbnail(Pending("x.heic"), base)` return `E_FORMAT_UNSUPPORTED`, nothing written. A filter with `min_rating` 6 returns `E_ARG`; `thumbnail(Hash(unknown), base)` returns `E_PHOTO_UNKNOWN`. |
| S04-A39, S04-A40 | With `/p` added, `add_folder("/p/sub")` returns `E_FOLDER_NESTED` and writes nothing. With `/p/a` and `/p/b` added and scanned, `add_folder("/p")` leaves one `folders` row; the `paths` and `pending_files` rows of both carry its id; a kill mid-way leaves the old rows. |
| S04-A42 | `thumbnail(Pending(p), edited)` returns the `base` path; a RAW with no embedded preview gets a placeholder tile first and its half-size-decode `base` after the background job; `Item.path` of a photo with paths in two folders is the first present one inside the queried folder. |
| S04-A43 | `a.ARW` rewritten (new bytes, new mtime) between the first and second `stat` of `hash_pending` (failpoint): `hashed` = 0, its `pending_files` row stays, no `photos` row; the next call hashes the new bytes and records that call's first `stat`. |
| S04-A44 | The pending row's folder is removed while its file is hashed: the transaction writes nothing. A `paths` row from v1 migration with NULL size and mtime: `hash_pending` of that path leaves one `paths` row, now with size and mtime, and no conflict. |
| S04-A45 | Hash 3 files, `remove_folder`, `add_folder`, `scan`: `known` = 3, no file is read, `paths.folder_id` is set, `present = 1`, `seen_at` is newer, `query` returns the 3. A file deleted (`present = 0` after `scan`) and restored gives `present = 1` after the next `scan`. |
| S04-A47 | Pending `bad.ARW` (read permission removed) ahead of `g1.ARW` and `g2.ARW`: `hash_pending(3, …)` gives `hashed` = 2, `failed` = [`bad.ARW`, `E_FILE_UNREADABLE`], its `fail_count` = 1; at `fail_count` 3 it is tried after newly pending files; a pending file deleted from disk has its row deleted. |
| S04-A48 | A document with preset `gone@1.0.0` (not installed): `export_state` is `Changed` with one `exports` row and `Left` with none; the `export` filter matches the same way. |
| S04-A49 | Stored `{"v":4,"ops":[{"future":{}}]}` and stored `not json`: `edited` filter yes returns both; `export_state` is `Changed` with an `exports` row, `Left` without. |
| S04-A50 | `scan(…, true)` then `Query.show_paired_jpegs` true lists the JPEG; with it false the JPEG is hidden again and its `pending_files` or `paths` rows and its `pairs` row are kept. |
| S04-A51 | Kill at failpoint `remove_folder.mid`, and at `merge_folders.mid` (`add_folder("/p")` over `/p/a`, `/p/b`): every row equals its state before the call; re-running completes. |
| S04-A52 | A pending file deleted from disk: `scan` deletes its row, `vanished` = 1, `pending` equals the remaining rows. A cancelled `scan`, or one with an unreadable subfolder `sub/`, leaves every `paths.present` and every `pending_files` row as it was. |
| S04-A53 | (Phase 4 run: the removed-entry clause is tested with entries that cannot be stat'ed.) 5 RAW files with mode 000: `scan` lists 5, `unreadable` = 0 (no content read); one entry removed between listing and `stat` gives `unreadable` = 1. |
| S04-A54 | A pending photo (mtime 12:00; `DateTimeOriginal` 09:00 once read) among photos at 10:00 and 11:00 sorts last under capture-time sort; after `hash_pending` ends and the grid re-queries it sorts first, with no re-query in between. |
| S04-A55 | The `library.db.bak-vN` made by `VACUUM INTO` opens as SQLite with the same rows while a second connection holds a read; opening a version N database with `Library::open` migrates it. |
| S04-A56 | With `library.db` unreadable, `card_files` returns that error and the `backup` command stops before any upload; a photo with `migrations.status = skipped` and v1 `cull` = `reject` has `reject = true`. |
| S04-A57 | With `/p` added: `add_folder("/pp")` succeeds; `add_folder("/p/")` returns the id of `/p`; `add_folder("/p/sub")` returns `E_FOLDER_NESTED`; a symlink to `/p` canonicalises to `/p`. |
| S04-A58 | `library add <dir>`, `library scan <id>`, `library hash --max 2` and `library query --min-rating 3` each print the envelope with the values the core call returns on an identical fresh copy of the library, and leave the library as that call does; `library scan <id> --paired-jpegs` then `library query --paired-jpegs --kind jpeg` lists the paired JPEG; `library query --min-rating 6` and `library hash --max 0` give `E_ARG`; `library add /no/such/dir` gives `E_FOLDER_MISSING` and writes nothing; `photo exif /no/such.ARW` gives `E_FILE_UNREADABLE`; `photo exif` on a minimal TIFF built in the test with `DateTimeOriginal` set prints that capture time. |
| S04-A59 | 16 threads asking for the `base` thumbnails of 8 photos at once over a gate of 3 decode permits (2 background): every thumbnail is made, one per photo, and at most 2 permits are held at once. |
| S04-A60 | Property: any typed record either checks to one inside every limit of item 31 that checks to itself, or is `E_ARG`; each limit is accepted exactly and refused one over; `[" b ", "", "a", "b"]` becomes `["b", "a"]`. |
| S04-A61 | `info_get` of an untouched photo is empty; `info_set` replaces the whole record; a refused record changes nothing; an empty record deletes the row; an unknown hash gives `E_PHOTO_UNKNOWN`; the original's bytes are unchanged. |
| S04-A62 | A `library.db` written before `photo_info` existed (`fixtures/library-before-photo-info.sql`) opens with its rating and history, and takes a record that is there after reopening. |
| S04-A63 | `remove_folder` keeps the record. |
| S04-A64 | Export of a photo with a record, then reading the file back: every field is there, creator and copyright instead of the original's. Setting the same record leaves nothing to export; a real change makes the photo `Changed` and the next export rewrites the same file. `none` and `Png16` exports hold none of it and stay current. |
| S04-A65 | `details` of a PNG without EXIF: `missing` = Captured, Camera, Lens, Focal length, Aperture, Shutter, ISO, GPS. |
| S04-A66 | `info set <path> --title T --keyword a --keyword b`, then `info set <hash> --title "" --creator Me`: `info get` prints the core's record (title empty, both keywords, creator `Me`); a 201-character title gives `E_ARG`. |
| S04-A67 | A `writing` row over a whole file, then `info_set`, then the next exports: the same file holds the new text. `info_set` during a render whose old file is kept: the old file's restored row has no edit hash if it is a JPEG with metadata (also when the new output has none), and keeps its hash if not. |
| S04-A68 | The first `copy_daily` of a day writes one file that opens with a rating still in the WAL; a second call that day writes nothing; the next day after a change writes another. |
| S04-A69 | No copy when nothing changed since the newest one, when a rewrite left the same bytes, or when the library knows no photo. |
| S04-A70 | Copies made every day of a year leave the 7 newest and one for each of the 6 months before; other files in `backups` stay, whatever their names; an old temp file goes, a fresh one stays. |
| S04-A71 | `copies` is newest first with date, size, photos and edits; a damaged copy keeps its row with a `problem`; no other name is a copy. |
| S04-A72 | `copy_plan` and `restore_copy` refuse a damaged copy, one of a newer schema (`E_LIBRARY_COPY`) and an unknown id or one with a path in it (`E_ARG`); `library.db` and `backups` stay as they were. |
| S04-A73 | Restore, then restore the copy kept by it: edits, ratings and history are back each time, those that were only in the WAL included; the originals' bytes are unchanged. |
| S04-A74 | A restore while another `Library` is open is `E_LIBRARY_BUSY` and changes nothing; so is one while a plain SQLite connection (a rawflow from before `library.lock`) is open. |
| S04-A75 | Killed before the rename, the daily copy leaves no file under a copy's name; a restore killed or failing before the swap leaves the old library, one killed after it the restored one. |
| S04-A76 | A `library.db` that cannot be read is replaced by the copy, and its files are kept as `…-damaged.db`; a WAL left beside a missing `library.db` is kept there and changes nothing in the restored one. |
| S04-A77 | A preset deleted before the copy was made and installed again since is still there after the restore and an open. |
| S04-A78 | `library backups` lists the copy an earlier command made; `library restore <id>` prints the plan and changes nothing; `--apply` restores it; `library restore nope` is `E_ARG`. |
| S04-A79 | Through the commands: `library_copy_daily` once a day; plan; a restore is `E_JOB_BUSY` while a job runs; after it `library_state` gives the old rating and `library_changed` was sent. |
| S04-A80 | Mac app: a restore saves the waiting edit first, then no photo is open and folder, selection, undo, clipboard and toasts of the old library are gone; a refused one changes nothing; a failed daily copy shows its reason and the library opens. |
| S04-A81 | A photo with Subject light: its `edited` thumbnail made without the people model is another file than the one made after the model came; when the model is removed again the one made with it still shows. |
| S04-A82 | Another file at a hashed photo's path, before a scan: the photo is offline with its rating and has no original; after a scan it is a new photo without that rating; the first file back brings its photo back. |
| S04-A83 | A folder gone before its photos were hashed keeps them pending and offline, and they hash when it is back; a file gone from a folder that is there is dropped; `M4ROOT/THMBNL` is not listed. |
| S04-A84 | A photo on a card and in a copy: with the card gone, the card's folder shows it from the copy, online. |

## 6. Non-goals

- Albums, collections, searching or filtering by keyword, face search, timelines, colour labels (tier N), HEIC.
- Moving or renaming files; deleting files (deletion is only the v1 free-card flow).
- The grid's layout and keyboard map (S10); merge rules (S07); pixel maths of `edited` thumbnails (S02).

## 7. Open questions

None.
