# `rawflow` CLI (P1)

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
| 4 | Refused as unsafe: `export` won't overwrite a file it didn't export itself (listed in `refused`); later also `free-card --apply` |

P1 has **no destructive command**. Nothing deletes from the card, the cache or the index.

## Global options

- `--json`: machine output, as above.
- `--shoot NAME`: which shoot to use. The default is the most recently used shoot. For `import`, the default is `YYYY-MM-DD` taken from the oldest ARW's date.

## Where files live

| What | Default location | Override |
|---|---|---|
| Index (SQLite, one per shoot) | `~/Library/Application Support/rawflow/<shoot>.sqlite` | `RAWFLOW_DATA_DIR` |
| Working copy (ARW + paired JPG) | `~/Library/Caches/rawflow/<shoot>/` | `RAWFLOW_CACHE_DIR` |
| Exported JPEGs | `~/Pictures/rawflow/<shoot>/` | `export --out DIR` |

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

### `rawflow look set <id>… <preset> [--strength s]`

Sets the preset for one or more photos (the last argument is the preset id). Photos already exported become "changed".

### `rawflow render <id> --out x.jpg [--size N] [--preset ID]`

`--preset` previews a different preset without saving anything. The app's hover preview uses this.

### `rawflow presets list | show <id> | validate <path…> | import-lut <src> <out.cube> [--size 33] [--title T]`

- `validate` exits 0 when every preset file is valid. Otherwise it exits 1 and lists the problems per file under `files`. The rules are in `docs/preset-schema.md`.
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

## Not done yet

`cull`, `look auto`, `backup` and `free-card` come in later phases.
