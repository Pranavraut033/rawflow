# `rawflow` CLI

Every app operation is a CLI command. Logs and progress go to stderr.

## JSON output

`--json` prints **exactly one JSON object** on stdout:

```json
{"schema": 1, "command": "export", "ok": true, "...": "command fields"}
```

On failure the object holds `"ok": false` and `"error": "<message>"`. Fields are only ever added within `schema: 1`; renaming or removing one bumps `schema`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | OK |
| 1 | Error, nothing or little done (I/O, decode, database) |
| 2 | Bad usage: unknown flag or key, out-of-range value, unknown photo or shoot |
| 3 | Partial failure: some items failed or conflicted, the rest were done (see `failed` / `conflicts`) |
| 4 | Refused as unsafe: `export` won't overwrite a file it didn't export itself (listed in `refused`); `free-card --apply` refuses when it cannot verify or confirm |

`free-card --apply` is the only command that deletes photos. It deletes card files whose backup it has verified by hash, plus unbacked rejects if the plan was made with `--rejects-without-backup`, and it asks a person first unless `free_card.allow_noninteractive` is on. `trips merge --apply` moves files and removes the emptied trip.

## Global options

- `--json`: machine output, as above.
- `--shoot NAME`: which shoot to use. The default is the most recently used shoot. For `import`, the default is `YYYY-MM-DD` taken from the oldest ARW's date.

## Where files live

| What | Default location | Override |
|---|---|---|
| Index (SQLite, one per shoot) | `~/Library/Application Support/rawflow/<shoot>.sqlite` | `RAWFLOW_DATA_DIR` |
| Working copy (ARW + paired JPG) | `~/Library/Caches/rawflow/<shoot>/` (shoots imported before trips) | `RAWFLOW_CACHE_DIR` |
| Trip folders (ARW + paired JPG) | `~/Pictures/rawflow/<trip>/` (the index's `meta dir`) | `trips import --root DIR`; `RAWFLOW_PHOTO_DIR` |
| Exported JPEGs | `~/Pictures/rawflow/Exports/<shoot>/` | `export --out DIR` |

## Commands

### `rawflow import <folder>`

Walks the folder recursively (for example a card's `DCIM/`). For each ARW it:

1. copies the file to the cache while hashing it with BLAKE3;
2. re-reads the copy and checks the hash matches;
3. adds it to the index.

The source is only opened for reading.

- **Pairs:** a camera JPG with the same basename counts as part of the same photo and is copied alongside it.
- **Videos** (MP4/MTS/MOV) are counted and reported, not copied.
- **Idempotent:** a photo already in the index with the same size is skipped. If the cache copy was purged, the photo is re-hashed and the cache refilled.
- **Conflicts:** a file with the same name but different content (for example after a Sony counter reset) goes into `conflicts` and is not imported; the exit code is then 3. Content is compared by hash whenever the source path differs from the indexed one, because ARW sizes often repeat.

JSON fields: `shoot`, `cache_dir`, `photos_found`, `imported`, `already_imported`, `jpeg_pairs`, `videos`, `video_bytes`, `bytes_copied`, `conflicts[]`, `seconds`.

### `rawflow status`

Counts the photos in each state:

| State | Meaning |
|---|---|
| left | never exported |
| changed | exported, but the edit, preset or pipeline version changed since |
| exported | the export is up to date |

With `--json` it adds `photos[]` (`id`, `state`, `preset`, `edit`, `export_path`).

### `rawflow edit set <id> key=value…` and `rawflow edit reset <id>`

`<id>` is the file's basename, for example `DSC01408`. P1 keys:

| Key | Range |
|---|---|
| `exposure_ev` | −3..3 |
| `contrast` | −100..100 |
| `saturation` | −100..100 |

An unknown key or out-of-range value exits with code 2 and changes nothing. Edits are stored as canonical JSON, so `0.3` and `0.30` are the same edit. `reset` clears all tweaks.

### `rawflow render <id> --out x.jpg [--size N]`

Renders one photo with the current preset and edit, so you or an agent can inspect the result. `--size` sets the longest edge in pixels.

### `rawflow export --only-left [--out DIR] [--size N] [--jobs 3]`

Exports every photo that is left or changed as `<id>.jpg`: sRGB, quality 90, full size by default.

- `--jobs` sets how many photos render at once. Measured: 3 jobs peak at about 2.2 GB of RAM in total (≈0.7 GB per photo).
- Each photo is recorded as exported the moment its JPEG is on disk. A JPEG is written as `.tmp` and then renamed, so an interrupted export resumes where it stopped.
- `--only-left` is accepted for forward compatibility. In P1 it is the only mode.

JSON fields: `shoot`, `out`, `jobs`, `pending`, `exported`, `failed[]` (`id`, `error`), `seconds`, `counts`.

## P2 additions

### `rawflow edit set <id> key=value…` (all sliders)

Any slider path from `docs/preset-schema.md` works, for example `exposure_ev=0.3`, `hsl.orange.s=-20`, `split_tone.shadow_hue=200`, `grain.amount=15` or `monochrome=true`. Geometry and strength have their own keys:

| Key | Values |
|---|---|
| `rotate` | 0, 90, 180 or 270 |
| `straighten` | −45..45 degrees |
| `crop` | `x,y,w,h` as fractions |
| `strength` | 0..1.5 |

An unknown key or out-of-range value exits 2. Edits are stored as a versioned op list: `{"v":1,"strength":…,"ops":[{"basic":{…}},{"geometry":{…}}]}`.

### `rawflow edit retouch <id> add | remove <index> | clear | list`

Removes small spots (`heal`) and red eyes (`red-eye`), at most 64 per photo:

```bash
rawflow edit retouch DSC01408 add --kind heal --x 0.4 --y 0.3 --r 0.01
rawflow edit retouch DSC01408 add --kind red-eye --x 0.52 --y 0.41 --r 0.004
```

`--x` and `--y` are fractions of the decoded frame (sensor orientation, before lens correction and crop). `--r` is the
radius as a fraction of its width, 0.001 to 0.25. `--feather` is the soft share of the radius, 0 to 1 (0.5). `heal` copies from
`--sx --sy`; leave both out and rawflow picks a place, which needs the original on disk
(`E_FILE_UNREADABLE` without it). `remove` takes the index shown by `list`, from 0.

### `rawflow look set <id>… <preset> [--strength s]`

Sets the preset for one or more photos (the last argument is the preset id). Photos already exported become "changed".

### `rawflow render <id> --out x.jpg [--size N] [--preset ID]`

`--preset` previews a different preset without saving anything. The app's hover preview uses this.

### `rawflow presets list | show <id> | validate <path…> | export <id> (--file <path> | --code | --qr <png>) | import <path-or-code> [--yes] | import-lut <src> <out.cube> [--size 33] [--title T]`

- `validate` reads schema 1 and schema 2 files. It exits 0 when every preset file is valid. Otherwise it exits 1 and lists the problems per file under `files`, each naming the field (for example `look.ops[0].basic.contrast`). The rules are in `docs/preset-schema.md`.
- `list` prints `presets`: an array of `{ id, name, version, category, builtin, has_lut }`, built-in presets first, then installed ones. `id` has no `@version`.
- `export <id>` takes exactly one of `--file <path>`, `--code` or `--qr <png>`. `--code` prints the share code as `share_code`. `--file` and `--qr` never replace an existing file (`E_PRESET_IO`). An unknown id is `E_PRESET_UNKNOWN`.
- `import <arg>` reads a file when one exists at `<arg>` (a preset file or a QR image), else a share code that starts with `RF`, else it fails with `E_PRESET_IO` ("No such file."). It prints `credit` and `installed`. Without `--yes` it installs nothing and `installed` is `false`; with `--yes` it installs and `installed` is `{"Installed":{"id":…}}` or `{"AlreadyInstalled":{"id":…}}`.
- Failures print the core's `code`, `error` and `detail`, and exit 1.
- `import-lut` converts a HaldCLUT (`.png`/`.tif`) or a large `.cube` into a compact `.cube` (33³ by default), for your own looks.

### Export changes

- Exports carry the camera JPG's EXIF (and GPS) when the photo has a RAW+JPG pair. Orientation is set to 1, because rawflow rotates the pixels itself. RAW-only photos get no EXIF yet.
- Grain is seeded from the photo's hash, so a re-export is identical.
- `PIPELINE_VERSION` is now 2, so P1 exports show as "changed".

## P3 additions

### `rawflow look auto [id…] [--no-clip] [--force]`

Chooses a preset, a strength and normalisation per photo from:
- EXIF: ISO, shutter, aperture, focal length, flash, hour
- the CLIP scene from the embedded preview

It then applies `presets/rules.json` and stores a **reason**, for example *"Muted Slide 70% — crowd (90%), people in shadow lifted ~+0.8 EV · 35 mm, ISO 100"*.
- Photos set with `look set` (manual) are skipped unless you pass `--force`.
- `--no-clip`, or a missing model, means rules only; the reason says so.
- Scene scores are cached in the index, so re-runs are fast.

### `rawflow models status` and `rawflow models fetch clip|subject [--yes]`

These download optional models after asking; `--yes` is for scripts. Each file is checked against a pinned size and BLAKE3 hash.

| Name | Model | Size | Licence | Used for |
|---|---|---|---|---|
| `clip` | Xenova/clip-vit-base-patch32, quantized vision tower | 89 MB | MIT | scene detection |
| `subject` | U-2-Net human segmentation | 176 MB | Apache-2.0 | lifting dark people |

Models are stored in `<data dir>/models/`.

### `rawflow review --out page.html [--size 1024] [--jobs 3]`

Writes a local, offline page with every photo's current look, its reason and a ✓/✗ toggle. It shows a live "% accepted" counter, and "Copy result" copies the rejected ids. The images go to `page_files/`.

### New edit keys

| Key | Values |
|---|---|
| `subject_lift` | EV 0–1.5 added to people. look auto sets it; 0 turns it off. |

`look auto` also stores the exposure target and `auto_wb` (`off`/`assist`/`full`) per photo.

## P4 additions

### `rawflow cull set <id>… keep|reject|clear`

Sets the keep/reject flag; only you set it. `export` skips rejects (it reports `skipped_rejects`), and `status --json` shows `cull` and `suggestion` per photo.

### `rawflow cull suggest [id…] [--jobs 4]`

Stores a suggestion per photo. It never changes a flag. Each suggestion has a `tag`, a `reason` and the faces it counted:

| Tag | Meaning |
|---|---|
| `best_of_burst` | Sharpest of a group of similar frames. |
| `softer` | At least 20% softer than the best frame of its group. |
| `blurry` | A single frame below an absolute floor. |
| `eyes_closed` | A main face has closed eyes. |
| `ok` | Nothing to flag. |

**Groups of similar frames:** consecutive frames at most 10 s apart whose 32×32 preview thumbnails correlate ≥ 0.7.

**Sharpness score:** on the strongest edges of a region, the peak fine gradient divided by the gradient after a 5×5 blur, measured on a half-size grey image made from the raw mosaic. The region is:
1. the eye band of the main faces;
2. otherwise the head of the largest animal;
3. otherwise the Sony focus point;
4. otherwise the whole image.

**Detectors:**
- Faces: YuNet, bundled.
- Eyes and blinks: MediaPipe Face Mesh, bundled, using the eye aspect ratio.
- Animals: YOLOX, only after `models fetch animals`.

The thresholds are in `cull::Tuning` and are listed in the JSON output.

### `rawflow review --cull --out page.html`

A review page of the camera previews at full preview size, with ✓ Keep / ✗ Reject toggles. It doesn't show the suggestions, so they don't sway you. Paste "Copy result" back to measure how well the suggestions match.

### `rawflow backup (--remote R | --local DIR) [--rejects] [--videos]`

- **Copies:** each photo's ARW and its camera JPG, from the cache.
- **Layout:** `<R>/<shoot>/`, with `rejects/` and `videos/` folders. Videos are read straight from the card.
- **Hash check before upload:** every cache copy is re-hashed against the import BLAKE3 first.
- **Verification on a remote, per file:**
  - `rclone check` when the remote has a hash type in common with the files;
  - `rclone cryptcheck` when it has none, e.g. crypt;
  - a whole batch fails if rclone says any hash "could not be checked".
- **`--local`:** copies, then re-hashes with BLAKE3.
- **Re-runs:** do only what's left.
- **Exit codes:** 3 if any file failed.
- **rclone:** `rclone` on PATH, or `RAWFLOW_RCLONE`.

**Card layout:** each `backup --remote` run also stores what `card restore` needs, when the card root recorded at import is mounted. It reads the card read-only and writes `<R>/<shoot>/layout/`:
- **`manifest.tsv`:** `size<TAB>path` for every file on the card, with paths relative to the card root. It's merged with an earlier manifest, so photos freed from the card stay listed.
- **`files/<path>`:** every card file that isn't backed up as a photo or video (XMP sidecars, `AVF_INFO/*`, `PRIVATE/M4ROOT/*.XML`, `PRIVATE/AVCHD/BDMV/*`, JPG-only shots), checked by hash like the photos.

If the card isn't mounted, `layout` in the output is `null` and the photo backup still runs.

### `rawflow card restore <shoot> <card> [--remote R]`

Puts a backed-up shoot back on a card (e.g. after formatting it to lend the camera) at the original paths, so the camera can play it again (SPEC §3c).
- **Where each file comes from:** `layout/files/`, the flat shoot folder, `rejects/` or `videos/`.
- **It only adds files.** It never deletes. A file already on the card with the right size counts as "already present"; one with a different size is a "conflict" and is left untouched (rclone `--ignore-existing`).
- **Size check:** afterwards every manifest entry is checked against the card.
  - The output lists `restored`, `already_present`, `conflicts`, `missing` (e.g. videos backed up without `--videos`) and `wrong_size`.
  - Exit code 3 if any of the last three is non-empty.
  - On success it prints the hint to run *Recover Image DB* on the camera.
- **`--remote`:** defaults to the remote recorded in the shoot's index. It's required when the index is gone or when there are several remotes.

The prototype was `scripts/restore-card.sh`.

### `rawflow free-card --plan [--rejects-without-backup]` / `--apply <plan-id>`

**`--plan`** lists the card files that have a verified copy and still match import. It writes `<data dir>/plans/<id>.json`.
- A RAW+JPG pair is listed both or neither.
- Rejects are listed only if they were backed up, unless you pass `--rejects-without-backup`.

**`--apply`** works in this order:
1. Re-hashes every card file with BLAKE3.
2. Re-verifies every copy against the card file.
3. Refuses with exit 4 on any change; nothing is deleted.
4. Asks you to type `yes`. Without a terminal it exits 4.
5. Deletes exactly the plan's files and logs them to `plans/<id>.result.json`.

It warns once per remote when that remote would be the only copy. There is no force option.

### `rawflow config get|set free_card.allow_noninteractive true|false`

The only setting so far. Turning it on lets scripts apply a plan without a prompt, so it needs a person at a terminal to type `allow`. Turning it off always works.

### `rawflow models fetch animals`

| Name | Model | Size | Licence | Used for |
|---|---|---|---|---|
| `animals` | YOLOX-S int8 (opencv_zoo) | 9.1 MB | Apache-2.0 | animal sharpness in `cull suggest` |

The face and eye models are compiled into the binary (0.2 MB + 4.9 MB). See `crates/core/models/NOTICE.md`.

## Trips (S13)

A trip is a shoot whose folder is `<root>/<trip>/`. See `docs/v2/specs/S13-trips.md`. Every command prints JSON.

### `rawflow trips plan <card>`

Read-only: splits the card into trips (a gap of 3 or more days starts a new trip; a trip starting 0–2 days after an
existing trip's last day joins it). Only files not imported yet make trips. `already` counts files a shoot already
holds by file name and size (an estimate; `import` checks each by BLAKE3); those outside every listed trip are in the
top-level `already`.

### `rawflow trips import <card> [--root DIR] --trip "<start>..<end>=<name>"…`

Copies each trip's files (capture day in `start..=end`, `YYYY-MM-DD`) into its shoot. Repeat `--trip`; a name used
twice is one trip, and an existing trip's name adds to it in its own folder. New trips go to `<root>/<name>/`
(default `~/Pictures/rawflow`; a relative `--root` is taken from the working directory; a root on the card is
refused). A file another shoot already holds with the same BLAKE3 is skipped. Names are one path component, with no
space at either end, and not `Exports`. Exit 3 when a file conflicts with a different file already in the folder.

### `rawflow trips rename <old> <new>`

Renames the folder, the index and the library folder; edits, ratings and flags (by hash) and backup rows stay.
`E_TRIP_EXISTS` when `new` is taken. Stopped part-way (a crash), the same command again finishes it; another new
name is refused until then.

### `rawflow trips merge <from> <into> [--apply]`

Without `--apply`, prints what would move; `E_TRIP_COLLISION` (with the names) when a photo id or a file name is in
both trips. `--apply` moves every file and index row of `from` into `into`, then deletes `from`'s index and empty
folder. Nothing is ever overwritten; stopped part-way, `--apply` again finishes it.

## Photo and library (v2)

These work on the v2 library, not on a shoot's index. `<photo>` is a hash, a path or `<shoot>/<id>`.

| Command | What it does |
|---|---|
| `rawflow library add <dir>` | Add a folder of originals |
| `rawflow library remove` | Remove an added folder from the library; files and edits stay |
| `rawflow library folders` | The added folders |
| `rawflow library scan <folder> [--paired-jpegs]` | List a folder's files |
| `rawflow library hash [--max 1000]` | Hash the files a scan listed |
| `rawflow library query` | List photos; `--folder`, `--sort`, `--desc`, `--min-rating`, `--flag`, `--edited`, `--export`, `--kind`, `--offline`, `--paired-jpegs` |
| `rawflow photo show <photo>` | Edit, rating, flag, look and paths |
| `rawflow photo rate <photo> <0..5>` | Set the rating |
| `rawflow photo flag <photo> none\|pick\|reject` | Set the flag |
| `rawflow photo thumbnail <photo> [--edited]` | Print the thumbnail's path |
| `rawflow photo export-state <photo>` | `left`, `changed` or `exported` |
| `rawflow photo exif <path>` | Metadata read from an original on disk |
| `rawflow photo details <path>` | The main facts, then every other EXIF field (serial numbers included) |
| `rawflow info get <photo>` | Title, caption, keywords, creator and copyright written about a photo; prints `{hash, info}` |
| `rawflow info set <photo> [--title t] [--caption t] [--keyword k]... [--creator t] [--copyright t]` | Change them; omitted fields are kept, `""` empties a field; prints `{hash, info}` |

## Serve (S14)

The engine for the native macOS app. See `docs/v2/specs/S14-native-shell.md` §2.2–2.9 and §3.

### `rawflow serve`

Speaks JSON lines on stdin and stdout until end of input; `--json` and `--shoot` are ignored. The first line out is
always the `serve_ready` event (protocol version, the frame ring's path and size). A request is
`{"v":1,"id":7,"cmd":"library_state","req":{…}}`, where `cmd` is any app command and `req` its request (`null` for
none). The reply is `{"id":7,"ok":…}` or `{"id":7,"err":{…}}`, in any order; events arrive as
`{"event":…,"payload":…}`. A line that cannot be read answers `E_IPC_ARG` with its `id` (`id` 0 when none can be
read, or the line is over 8 MiB). Preview frames go into a shared-memory ring at
`<cache_dir>/serve/<pid>-frames.bin`; their reply says which slot. Logs go to `<data_dir>/logs/rawflow.log`, never
to stdout.

Exit 0 after end of input; 1 when the ring cannot be created or filled (one stderr line) or when stdout breaks; 2 on
a usage error. Closing stdin cancels running jobs and exits within 11.5 s.

### `rawflow serve --schema <path>`

Only in a build with `--features schema`: writes the protocol's JSON Schema (draft-07) to `<path>` and exits 0, or 1
when the file cannot be written. Without the feature the flag is a usage error (exit 2). `mac/tools/gen.sh` runs it
to make the Swift types.
