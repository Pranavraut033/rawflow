# `rawflow` CLI

Every app operation is a CLI command. Logs and progress go to stderr.

## JSON output

`--json` prints **exactly one JSON object** on stdout:

```json
{"schema": 1, "command": "export", "ok": true, "...": "command fields"}
```

On failure the object holds `"ok": false` and `"error": "<message>"`. Commands that work on the library also give a stable
`code` and its data in `detail`, for example:

```json
{"schema": 1, "command": "edit set", "ok": false, "code": "E_DOC_RANGE", "error": "basic.contrast must be between -100 and 100.",
 "detail": {"path": "basic.contrast", "value": 500.0, "lo": -100.0, "hi": 100.0}}
```

A usage error (exit 2 from the argument parser) has `"command": null`. Without `--json`, a command prints the same fields as
indented JSON, or the error as one line on stderr.

Fields are only ever added within `schema: 1`; renaming or removing one bumps `schema`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | OK |
| 1 | Error. Also every bad value or unknown photo that the library reports with a `code`: `edit set` with an unknown key (`E_ARG`) or an out-of-range value (`E_DOC_RANGE`), an unknown photo (`E_ARG`, `E_PHOTO_UNKNOWN`), a bad export setting (`E_EXPORT_SETTING`) |
| 2 | Bad usage: unknown command or flag, missing argument. Also, without a `code`: an unknown shoot in `status`, `review`, `backup`, `cull suggest` and `free-card`; an unknown photo in `cull suggest`; an unknown preset in `presets show`; an unknown plan id or setting; `import` of something that is not a folder; an unreadable source or bad `--size` in `presets import-lut`; `card restore` that needs `--remote`; `models fetch` without consent |
| 3 | Partial failure: some items failed or conflicted, the rest were done (see `failed`, `conflicts` or `errors`; for `export`, `report.failed` and `report.stopped`) |
| 4 | Refused as unsafe: `free-card --apply` when it cannot verify or confirm; `config set free_card.allow_noninteractive true` without a person typing `allow` |

`free-card --apply` is the only command that deletes photos. It deletes card files whose backup it has verified by hash, plus unbacked rejects if the plan was made with `--rejects-without-backup`, and it asks a person first unless `free_card.allow_noninteractive` is on. `trips merge --apply` moves files and removes the emptied trip.

## Global options

- `--json`: machine output, as above.
- `--shoot NAME`: which shoot to use. The default is the shoot whose index changed last. For `import`, the default is `YYYY-MM-DD` taken from the oldest RAW's date, or the oldest other photo's on a card without RAWs.
- `--help` on any command lists its flags; `rawflow --version` prints the version.

## Naming a photo

`edit`, `render`, `export`, `look`, `cull set`, `photo` (except `exif` and `details`), `info` and `versions` take a `<photo>`, which is one of:

| Form | Example | Looked up in |
|---|---|---|
| Hash | 64 lower-case hex digits | the library |
| `<shoot>/<id>` | `2026-09-01/DSC01408` | that shoot |
| `<id>`, the file name without its extension | `DSC01408` | **only** the shoot given by `--shoot`, or else the shoot whose index changed last |
| Path | `./DSC01408.ARW`, `~/Pictures/a.png` | the added folders (`library add`), and files the library already knows |

A bare name is not searched for in other shoots: it fails with `E_ARG` ("no such photo in that shoot"). Once any shoot has been
imported, a bare file name is read as an `<id>` too, so write `./a.png`, not `a.png`.

`cull suggest` takes bare ids only.

## Where files live

| What | Default location | Override |
|---|---|---|
| Index (SQLite, one per shoot) | `~/Library/Application Support/rawflow/<shoot>.sqlite` | `RAWFLOW_DATA_DIR` |
| Working copy (photos + paired JPG) | `~/Library/Caches/rawflow/<shoot>/` (shoots imported before trips) | `RAWFLOW_CACHE_DIR` |
| Trip folders (photos + paired JPG) | `~/Pictures/rawflow/<trip>/` (the index's `meta dir`) | `trips import --root DIR`; `RAWFLOW_PHOTO_DIR` |
| Library (edits, ratings, flags, history) | `~/Library/Application Support/rawflow/library/library.db` | `RAWFLOW_DATA_DIR` |
| Copies of the library | `backups/` beside `library.db`: `library-<date>.db`, one a day | `RAWFLOW_DATA_DIR` |
| Exports | `--dest`; with `--shoot` and no folder, `~/Pictures/rawflow/Exports/<shoot>/` | `export --dest DIR`; `RAWFLOW_PHOTO_DIR` |

## Commands

### `rawflow import <folder>`

Walks the folder recursively (for example a card's `DCIM/`). For each photo (RAW, JPEG, PNG, TIFF) it:

1. copies the file to the cache while hashing it with BLAKE3;
2. re-reads the copy and checks the hash matches;
3. adds it to the index.

The source is only opened for reading.

- **Pairs:** a camera JPG with the same basename beside a RAW counts as part of the same photo and is copied alongside it. Any other JPG is a photo of its own.
- **Videos** (MP4/MTS/MOV) are counted and reported, not copied.
- **Idempotent:** a photo already in the index is skipped. If the cache copy was purged, the cache is refilled.
- **Names:** a photo's `<id>` is its file name without the extension. When another photo has that name (for example after a counter reset), it is `<name>-<8 hex>`, from the photo's content, so it never changes. Content is compared by hash whenever the source path differs from the indexed one, because RAW sizes often repeat.
- **Conflicts:** when other files hold both names in the folder, the photo goes into `conflicts` and is not imported; the exit code is then 3.
- **Left out:** `left_out` counts the files rawflow cannot import, by extension (`{"hif": 12}`). They stay on the card, and `free-card` never lists them. What the camera writes for itself (sidecars, video thumbnails, database files) is not counted.
- **Space:** when the photos do not fit on the disk, the import fails with both sizes and writes nothing.

JSON fields: `shoot`, `cache_dir`, `photos_found`, `imported`, `already_imported`, `jpeg_pairs`, `videos`, `video_bytes`, `bytes_copied`, `conflicts[]`, `cancelled`, `left_out`, `seconds`.

### `rawflow status`

Counts the photos in each state:

| State | Meaning |
|---|---|
| left | never exported |
| changed | exported, but the edit, preset or pipeline version changed since |
| exported | the export is up to date |

With `--json` it adds `photos[]` (`id`, `state`, `preset`, `reason`, `look_source`, `cull`, `suggestion`, `edit`, `export_path`).

**`status` reads the shoot's own index, not the library.** Edits, looks, flags and exports made with `edit`, `look`, `cull set` or
`export` are stored in the library, so they do not show here. Use `photo show`, `photo export-state` or `library query` for the
current state. The `suggestion` from `cull suggest` is stored in the index and is current.

### `rawflow edit set <photo> key=value…`

Changes one or more settings in one undo step. If any key or value is wrong, nothing changes.

```bash
rawflow edit set DSC01408 exposure_ev=0.3 contrast=10 hsl.orange.s=-20
```

| Key | Values |
|---|---|
| `exposure_ev` | −3..3 |
| `temp`, `tint`, `contrast`, `skew`, `highlights`, `shadows`, `whites`, `blacks`, `saturation`, `vibrance` | −100..100 |
| `hsl.<hue>.h`, `.s`, `.l` | −100..100; hue is `red orange yellow green aqua blue purple magenta` |
| `split_tone.shadow_hue`, `split_tone.midtone_hue`, `split_tone.highlight_hue` | 0..360 |
| `split_tone.shadow_sat`, `split_tone.midtone_sat`, `split_tone.highlight_sat`, `split_tone.balance` | −100..100 |
| `monochrome` | `true`, `false` |
| `basic.wb_preset` | `as_shot daylight cloudy shade tungsten fluorescent flash` |
| `basic.wb_pick` | `r,b` gains, each 0.25..4 |
| `curve.luma`, `curve.r`, `curve.g`, `curve.b` | `x,y;x,y;…`: 2 to 16 points in 0..1, first x 0, last x 1 (quote it: `;` ends a shell command) |
| `clarity`, `vignette` | −100..100 |
| `dehaze`, `fade`, `grain.amount`, `detail.sharpen.amount`, `detail.nr.luma`, `detail.nr.color` | −100..100; below 0 lowers what the preset adds |
| `detail.sharpen.radius` | 0.5..3 |
| `detail.sharpen.masking`, `detail.nr.detail` | 0..100 |
| `grain.size` | 0.5..4 |
| `optics.distortion` | `true`, `false` (lens distortion correction, on by default) |
| `optics.distortion_amount` | −100..100 (distortion by hand, on any lens and on top of the correction above; above 0 straightens lines that bulge outward) |
| `rotate` | 0, 90, 180 or 270 |
| `straighten` | −45..45 degrees |
| `crop` | `x,y,w,h` as fractions; `w` and `h` at least 0.05 |
| `geometry.flip_h`, `geometry.flip_v` | `true`, `false` |
| `geometry.vertical`, `geometry.horizontal` | −100..100 |
| `preset` | `id@version` (`look set` takes a plain id) |
| `strength` | 0..1.5 |
| `normalize.exposure_target_ev` | −2..2 |
| `auto_wb` | `off`, `assist`, `full` |
| `subject_lift` | EV −1..1.5 on people; `look auto` sets it, 0 turns it off |

`split_tone` is colour grading: a hue and a strength (`_sat`) for the shadows, the midtones and the highlights.

Every key also has a full path (`basic.contrast`, `detail.clarity`, `effects.fade`, `geometry.crop`, `normalize.auto_wb`), which is what
errors and the stored edit use. Keys shown above with a leading `basic.`, `curve.`, `detail.`,
`optics.`, `geometry.` or `normalize.` work only in that form. The full list is in `docs/v2/specs/S01-edit-model.md` §3.1–3.2.

A bad edit exits **1** with a `code`: `E_ARG` for an unknown key or a value that cannot be read, `E_DOC_RANGE` for a number out of
range, `E_DOC_INVALID` for a value that is not allowed (`rotate=45`). Exit 2 only means the command itself was malformed, for example no
`key=value` at all.

JSON fields: `hash`, `changed` (`false` when the edit was already the same), `edit` (the whole edit, for example
`{"v":2,"preset":"true-natural@1.0.0","ops":[{"basic":{"contrast":10.0}}]}`), `counts`.

### `rawflow edit reset | undo | redo | snapshot | history | restore`

| Command | What it does |
|---|---|
| `rawflow edit reset <photo>` | Clears the whole edit, preset and strength included |
| `rawflow edit undo <photo>` | Steps back one edit |
| `rawflow edit redo <photo>` | Steps forward one edit |
| `rawflow edit snapshot <photo> --label <text>` | Keeps the current edit in History under a name of 1 to 80 characters; undo and redo skip it |
| `rawflow edit history <photo>` | Prints `rows[]`, the list as the app shows it (`title`, `old`, `new`, `detail`, `name`, `is_current`, `is_later`, folded `steps`), and `history[]`, every entry, newest first; each entry has a `seq`, `origin`, `label`, `created_at`, `is_cursor` (where undo is now), `pinned` and its `document` |
| `rawflow edit go <photo> <seq>` | Moves to that History entry without adding a step; later entries stay until the next edit. A snapshot or kept step comes back as a copy |
| `rawflow edit name <photo> <seq> <name>` | Names a History entry (1 to 80 characters), which keeps it for good; `--clear` instead of a name takes the name away |
| `rawflow edit restore <photo> <seq>` | Makes that History entry the current edit, as a new step; an unknown `seq` is `E_HISTORY_UNKNOWN` |

`reset`, `undo`, `redo`, `go` and `restore` print `changed`. It is `false`, with exit 0, when there was nothing to do.

### `rawflow edit paste --from <photo> --groups <list> <photo>…`

Copies groups of settings from one photo onto others, all in one go:

```bash
rawflow edit paste --from DSC01408 --groups light,wb DSC01409 DSC01410
```

`--groups` is a comma list without spaces: `preset`, `light`, `wb`, `colour`, `detail`, `effects`, `geometry`, `optics`, `normalize`, `retouch`, `local`.
A group replaces the target's values, so settings the source leaves at default are cleared. An unknown group or photo changes nothing (`E_ARG`).

JSON fields: `changed[]` (`[hash, seq]`), `unchanged[]`, `skipped[]` (`[photo, code]`), `cancelled`. With several targets, a photo that cannot be edited is skipped and the exit code stays 0; a single
one that cannot be edited is an error.

### `rawflow edit auto <photo>… [--scope all] [--check]`

Corrects light, white balance and noise, measured on each photo. It writes ordinary values you can see and undo, and never changes the look. `--scope` takes `all`, `fine_tune`, `light`, `wb` or `detail`.
Doing it twice gives the same result as once.

```bash
rawflow edit auto DSC01408
rawflow edit auto-back DSC01408 wb     # only the white balance goes back, also to a value set by hand
rawflow edit auto --check DSC01408     # values set by hand that Auto (of this --scope) would replace
```

JSON fields for one photo: `hash`, `changed`, `edit`, `counts` and `parts[]` (`id`, `section`, `state`: `changed`, `nothing` or `unsure`, `words`). For several: as `edit paste`, all in one go.
`--check`: `photos` and `values[]` (`section`, `path`, `label`). With several photos it reads only their history, so a value Auto would leave alone can be in it. `auto-back`: `hash`, `changed`, `edit`.

### `rawflow edit quick <photo>… [--add] [--exposure-ev n] [--temp n] [--contrast n] [--straighten n]`

Sets the shown values, or with `--add` adds to what each photo has. Straighten is for one photo. JSON fields as `edit paste`.

### `rawflow edit prefer <photo> [--step 0] [--pick a|b]`

"Which do you prefer?": `pair` holds two versions (`a`, `b`, each `label` and `doc`) that differ in one way, or null after the last question. `--pick` keeps one as an edit; ask again with the pair's `step` + 1.

### `rawflow edit level <photo> --line x0,y0,x1,y1 [--line …]`

Straightens the photo by lines you give, in fractions of the photo as its edit shows it (0,0 is the top left corner). One line turns the photo until that line is level or upright, whichever is nearer.
Two to four lines also set vertical and horizontal, so leaning walls stand up. The crop stays. One undo.

```bash
rawflow edit level DSC01408 --line 0.1,0.52,0.9,0.5                              # a horizon
rawflow edit level DSC01408 --line 0.2,0.9,0.25,0.1 --line 0.8,0.9,0.74,0.1      # two walls
```

JSON fields: `hash`, `changed`, `edit`, `lines[]` (where they lie on the new photo), `residual_deg` (how far the worst line is still off) and `refused`: null, or a sentence saying why nothing was changed.

### `rawflow edit retouch <photo> add | remove <index> | clear | list`

Removes small spots (`heal`), copies one place over another (`clone`) and takes out red eyes (`red-eye`), at most 64 per photo:

```bash
rawflow edit retouch DSC01408 add --kind heal --x 0.4 --y 0.3 --r 0.01
rawflow edit retouch DSC01408 add --kind clone --x 0.4 --y 0.3 --r 0.02 --sx 0.5 --sy 0.3
rawflow edit retouch DSC01408 add --kind red-eye --x 0.52 --y 0.41 --r 0.004
```

`--x` and `--y` are fractions of the decoded frame (sensor orientation, before lens correction and crop). `--r` is the
radius as a fraction of its width, 0.001 to 0.25. `--feather` is the soft share of the radius, 0 to 1 (0.5). `heal` and `clone` copy from
`--sx --sy`; `heal` matches the colour and light around the spot, `clone` copies as it is. For either, leave both out and rawflow picks a place, which needs the original on disk
(`E_FILE_UNREADABLE` without it). `remove` takes the index shown by `list`, from 0.

### `rawflow edit local <photo> <command>`

Masks: changes to part of the photo, at most 8 per photo with 6 shapes each. Masks and shapes are named by their place in `list`, from 0.

```bash
rawflow edit local DSC01408 add linear
rawflow edit local DSC01408 set 0 exposure_ev=-0.7 highlights=-30 y1=0.4
rawflow edit local DSC01408 add radial --to 0 --subtract
rawflow edit local DSC01408 paint --mask 0 --erase --r 0.03 0.4,0.3 0.5,0.35
```

| Command | What it does |
|---|---|
| `list` | Prints `masks[]` and `room`: how many masks, brush strokes with lasso loops, and points still fit |
| `add people\|sky\|linear\|radial [--to <mask> [--subtract]]` | Adds a mask with no slider moved, or one more shape to a mask. `linear` covers the top of the photo as it is shown, `radial` its centre. `sky` is a gradient kept to the brightness of the sky. Needs the original on disk |
| `paint <x,y>… [--mask <mask>] [--erase] [--r 0.03] [--soft 0.5]` | One brush stroke through these places; a new mask without `--mask`. `--erase` takes away from what the mask covers |
| `lasso <x,y> <x,y> <x,y>… [--mask <mask>] [--subtract]` | What lies inside the line through these places, kept as given; the last joins the first. A new mask without `--mask`. `--subtract` cuts it out of what the mask covers |
| `unpaint <mask>` | Takes back the newest stroke |
| `set <mask> <key>=<value>… [--part 0]` | Sliders: `exposure_ev` (−3..3), `contrast`, `highlights`, `shadows`, `whites`, `blacks`, `temp`, `tint`, `saturation` (−100..100). The mask: `amount` (0..1), `invert`, `off`, `luma=a,b,c,d` (four rising brightness stops, 0..1), `colour=hue,width,soft` (degrees); `none` clears a range. The shape `--part`: `x0 y0 x1 y1`, or `x y rx ry angle feather` |
| `reset <mask>` | Every slider to 0; the area stays |
| `duplicate <mask>`, `remove <mask> [--part <n>]`, `clear` | Copy a mask, remove one or one of its shapes, remove all |

Places are fractions of the decoded frame (sensor orientation, before lens correction and crop); radii are fractions of its
width. A full photo is `E_MASK_LIMIT` and changes nothing.

JSON fields: `hash`, `changed`, `masks[]`, `mask` and `part` (what was touched, or null), `room`, `counts`.

### `rawflow render <photo> --out x.jpg [--size N] [--preset ID]`

Renders one photo with its current preset and edit, so you or an agent can inspect the result. `--size` sets the longest edge in pixels.
`--preset` tries another preset without saving anything.

### `rawflow export [photo…] [--dest DIR]`

```bash
rawflow export DSC01408 --dest ~/Desktop/out --long-edge 2048 --quality 85
rawflow --shoot 2026-09-01 export --plan
```

With no photo named it takes the photos of `--shoot`, or else of the shoot whose index changed last; if nothing was ever imported,
every photo in the added folders. Rejects are left out, unless you name them.

| Flag | Meaning |
|---|---|
| `--dest DIR` | Folder to write to; created if missing. Required (`E_EXPORT_DEST`) unless `--shoot` is given, which defaults to `~/Pictures/rawflow/Exports/<shoot>/` |
| `--preset NAME` | Start from an export preset (`export-presets list`) and the app's other choices, file name and folder: the same files as the app. The flags below still win |
| `--format` | `jpeg` (default), `tiff16` or `png16` |
| `--quality` | 1 to 100, JPEG only (90) |
| `--long-edge` | Longest edge in pixels, 256 to 20000 (default: full size; never enlarges) |
| `--name` | File name template without extension (default `{name}`): `{name}`, `{seq}` (`0001`…), `{date}` (`YYYY-MM-DD`), `{preset}`. Quote it |
| `--metadata` | `no-gps` (default: the location is left out), `all` or `none`; JPEG only, 16-bit files carry none |
| `--all` | Also take photos already exported to this folder. A file that is still there and would come out the same is not written again |
| `--every-version` | Also write each other version of a photo, as `<file> <version name>` |
| `--jobs` | Photos rendered at once, 1 to 8 (default: half the CPU cores, at most 4) |
| `--plan` | Print what would be written, and write nothing |
| `--out DIR`, `--size N`, `--only-left` | v1 names: `--out` is `--dest`, `--size` is `--long-edge`, `--only-left` is the default and does nothing |

- **What is exported:** by default only photos that are pending for this folder: never exported there, or the edit, format, size, quality or metadata changed since. A file you deleted by hand still counts as exported; `--all` writes it again.
- **Nothing is overwritten** except rawflow's own unchanged earlier export. If another file has the name, the new one gets `-2`, `-3` and so on. A photo whose target is an original is skipped (`E_EXPORT_WOULD_OVERWRITE`).
- **Interrupted exports resume:** each photo is recorded as it is finished, so running the same command again does only what is left.
- **Colour and metadata:** sRGB with an embedded profile. A JPEG carries the camera, lens, exposure and date fields read from the original (and the location with `--metadata all`), plus what `info set` stored. Orientation is 1, because rawflow rotates the pixels itself.
- Grain is seeded from the photo's hash, so a re-export is identical.
- **Memory:** measured in v1, 3 jobs peaked at about 2.2 GB of RAM in total.

JSON fields:

- a run: `dest`, `planned`, `skipped[]` (`[photo, code]`), `report` (`written[]` hashes, `failed[]` as `[hash, code]`, `stopped`, `cancelled`), `counts`, `seconds`. Exit 3 when `failed` is not empty or `stopped` is set. Skipped photos alone still exit 0, so check `skipped`.
- `--plan`: `dest`, `will_create`, `plan` (`settings`, `items[]` with `source_path`, `target_path` and `action`, `skipped[]`).

A bad flag value exits 1: `E_EXPORT_SETTING`, `E_EXPORT_NAME`, or `E_ARG` for something that is not a number.

### `rawflow export-presets list | use <name> | save <name> [--dest DIR] [flags] | remove <name>`

A name for one set of export choices: format, quality, size, location and folder. "Preset" alone means a look. **Full size**
(JPEG 90), **Messages** (2048 px, JPEG 80) and **Print** (JPEG 100) come with rawflow, cannot be removed, and leave location and
folder as you chose them. `use` makes a preset's choices the app's. `save` takes `--format`, `--quality`, `--long-edge` and
`--metadata` as `export` does; without `--dest` the preset has no folder. A name that is taken (compared without case) is
refused with `E_EXPORT_SETTING`: nothing is replaced. Presets stay on this computer.

Every form prints `presets[]` (`name`, `built_in`, `format`, `quality`, `resize`, `metadata`, `dest`), `current` (the preset the app's
choices are equal to), `changed_from` (the one used last, when they were changed since), `settings` and `recent_dests[]`.

### `rawflow export-sample <photo> [flags] [--for <photo>…]`

Renders one photo as `export` would with the same flags, without exporting it. `picture`: `path` of a JPEG to look at,
`width`, `height`, `bytes` (the true size of the file in the chosen format) and `estimated_bytes`, an estimate for all `files`: the
photos after `--for`, else those `export` would take. `problem` holds the code instead when the photo cannot be exported (exit 3).

### `rawflow look set <photo>… <preset> [--strength s]`

Sets the preset for one or more photos (the last argument is the preset id). `--strength` is 0 to 1.5; left out, it stays as it was. Photos already exported become "changed".

### `rawflow presets list | show <id> | validate <path…> | export <id> (--file <path> | --code | --qr <png>) | import <path-or-code> [--yes] | import-lut <src> <out.cube> [--size 33] [--title T]`

- `validate` reads schema 1 and schema 2 files. It exits 0 when every preset file is valid. Otherwise it exits 1 and lists the problems per file under `files`, each naming the field (for example `look.ops[0].basic.contrast`). The rules are in `docs/preset-schema.md`.
- `list` prints `presets`: an array of `{ id, name, version, category, builtin, has_lut }`, built-in presets first, then installed ones. `id` has no `@version`.
- `show <id>` prints the whole preset as `preset`. An unknown id exits 2.
- `export <id>` takes exactly one of `--file <path>`, `--code` or `--qr <png>`. `--code` prints the share code as `share_code`. `--file` and `--qr` never replace an existing file (`E_PRESET_IO`). An unknown id is `E_PRESET_UNKNOWN`.
- `import <arg>` reads a file when one exists at `<arg>` (a preset file or a QR image), else a share code that starts with `RF`, else it fails with `E_PRESET_IO` ("No such file."). It prints `credit` and `installed`. Without `--yes` it installs nothing and `installed` is `false`; with `--yes` it installs and `installed` is `{"Installed":{"id":…}}` or `{"AlreadyInstalled":{"id":…}}`.
- `list`, `export` and `import` failures print the core's `code`, `error` and `detail`, and exit 1.
- `import-lut` converts a HaldCLUT (`.png`/`.tif`) or a large `.cube` into a compact `.cube` (33³ by default; `--size` 2 to 65), for your own looks. `--title` sets the title inside the file.

### `rawflow look auto [photo…] [--no-clip] [--force]`

Chooses a preset, a strength and normalisation per photo (default: every photo of the shoot) from:
- EXIF: ISO, shutter, aperture, focal length, flash, hour
- the CLIP scene from the embedded preview

It then applies `presets/rules.json` and stores a **reason**, for example *"Muted Slide 70% — crowd (90%), people in shadow lifted ~+0.8 EV · 35 mm, ISO 100"*.
- Photos set with `look set` (manual) are skipped unless you pass `--force`.
- `--no-clip`, or a missing model, means rules only; the reason says so.
- It also stores the exposure target, `auto_wb` and `subject_lift` per photo (see `edit set`).
- Exit 3 if any photo failed (`failed[]`). `skipped_manual` counts the photos it left alone.

### `rawflow models status` and `rawflow models fetch clip|subject|animals [--yes]`

`status` lists each model and whether it is `present`. `fetch` downloads one after asking; scripts, and any run with `--json`, need `--yes` (exit 2 without it). In a terminal it counts the megabytes. Each file is checked against a pinned size and BLAKE3 hash; a download that breaks off leaves nothing, so run it again. The Mac app offers the same downloads under Settings › Extras.

| Name | Model | Size | Licence | Used for |
|---|---|---|---|---|
| `clip` | Xenova/clip-vit-base-patch32, quantized vision tower | 89 MB | MIT | scene detection |
| `subject` | U-2-Net human segmentation | 176 MB | Apache-2.0 | lifting dark people |
| `animals` | YOLOX-S int8 (opencv_zoo) | 9.1 MB | Apache-2.0 | animal sharpness in `cull suggest` |

Models are stored in `<data dir>/models/`. The face and eye models are compiled into the binary (0.2 MB + 4.9 MB). See
`crates/core/models/NOTICE.md`.

### `rawflow review --out page.html [--size 1024] [--jobs 3]`

Writes a local, offline page with every photo's current look, its reason and a ✓/✗ toggle. It shows a live "% accepted" counter, and "Copy result" copies the rejected ids. The images go to `page_files/`. `--size` is the longest edge of each image.

Like `status`, it reads the shoot's own index, so looks and edits made since with `look` or `edit` do not show.

### `rawflow cull set <photo>… keep|reject|clear`

Sets the keep/reject flag in the library (`keep` is the flag `pick`); only you set it. An unknown photo changes nothing. `export` leaves rejects
out unless you name them, and `backup` leaves them out unless you pass `--rejects`. `photo show` prints the flag.

### `rawflow cull suggest [id…] [--jobs 4]`

Stores a suggestion per RAW photo; `skipped` counts the others, which are not measured (`--jobs` is how many are measured at once); `status --json` shows it. It never changes a flag. Each suggestion has a `tag`, a `reason` and the faces it counted:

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

### `rawflow backup (--remote R | --local DIR) [--rejects] [--videos] [--edits] [--exports] [--no-raws] [--folder ID]`

- **Copies:** each photo and its camera JPG, from the cache.
- **Layout:** `<R>/<shoot>/`, with `rejects/` and `videos/` folders. Videos are read straight from the card.
- **Names:** a file in the backup with other content is never replaced, except a damaged copy of the same photo. A video whose name is taken goes beside it as `<name>-<8 hex>.<ext>`; a photo fails.
- **Hash check before upload:** every cache copy is re-hashed against the import BLAKE3 first.
- **Verification on a remote, per file:**
  - `rclone check` when the remote has a hash type in common with the files;
  - `rclone cryptcheck` when it has none, e.g. crypt;
  - a whole batch fails if rclone says any hash "could not be checked".
- **`--local`:** copies to `<DIR>/<shoot>/`, then re-hashes with BLAKE3.
- **`--edits`:** one JSON per photo with an edit, rating, flag or info, in `<dest>/<shoot>/edits/`.
- **`--exports`:** the exported files that are still there, in `<dest>/<shoot>/exports/`, or under `--exports-local DIR` /
  `--exports-remote R`. `--no-raws` leaves the RAWs out.
- **`--folder ID`:** a library folder instead of `--shoot`. One added without a card backs up its exports only
  (`--no-raws --exports`).
- A destination that is the photo folder itself fails: the original is not its own backup.
- Nothing in a backup is overwritten: a changed edit or export goes beside the older one.
- **The log:** `runs` in the output lists the ids this backup has in `rawflow backup runs`.
- **Re-runs:** do only what's left.
- **Exit codes:** 3 if any file failed.
- **rclone:** `rclone` on PATH, or `RAWFLOW_RCLONE`.

**Card layout:** each backup of the RAWs also stores what `card restore` needs, when the card root recorded at import is mounted. It reads the card read-only and writes `<dest>/<shoot>/layout/`:
- **`manifest.tsv`:** `size<TAB>path` for every file on the card, with paths relative to the card root. It's merged with an earlier manifest, so photos freed from the card stay listed.
- **`files/<path>`:** every card file that isn't backed up as a photo or video (XMP sidecars, `AVF_INFO/*`, `PRIVATE/M4ROOT/*.XML`, `PRIVATE/AVCHD/BDMV/*`), and photos and videos whose backup has another name, checked by hash like the photos.

If the card isn't mounted, or no file of the shoot is on it any more, `layout` in the output is `null` and the photo backup still runs.

### `rawflow backup runs`

Every past backup, newest first: `id`, `at`, `trip`, destinations, counts, `failed`, `damaged`, `verified_at` and `state`
(`verified`, `incomplete`, `damaged`, `unreachable`), and `connected`: whether its folders are there now (null for remotes).

### `rawflow backup check [run]`

Reads the files of one backup (default: all) again and compares hashes. A drive that is not connected is `unreachable`, not
an error. Files on a remote are compared with the local originals when those are unchanged, else downloaded to a temporary
folder. Exit 3 unless every checked backup is `verified`.

### `rawflow backup photos <run>`

`photos[]`: each photo of a backup (a video has its own row, with `photo` null), with `state` as the backup or the last `check` left
it: `matches`, `changed`, `missing`, or `unknown` for a damage found before rawflow noted the files. `files` counts its copies, `bad[]`
names those that do not match. Reads no copy.

### `rawflow backup restore <run> --to DIR` / `--apply <plan-id>`

The first form prints the plan (`id`, counts, `edits_kept`) and copies nothing. `--apply` copies RAWs, videos and edits to
`<DIR>/<trip>/` and exports to `<DIR>/Exports/<trip>/`, checks each by BLAKE3, adds the folder to the library, and puts a
backed-up edit only on a photo that has none. No file is overwritten and the backup is only read. Exit 3 if a file
failed; `edits_no_photo` counts edits whose photo is not there, such as rejects left out of the backup. The same `--apply` again does the rest. This restores to a folder; for a card use `rawflow card restore`.

### `rawflow cloud list`

`accounts`: every remote rclone knows (`name`, `label`, `provider`, `backup`: the destination a backup takes, null for
Google Photos and for remotes you set up yourself). `error`: why the accounts could not be read. `icloud`: rawflow's folder in this Mac's iCloud Drive, for `backup --local`; null when iCloud Drive is off.
macOS uploads that folder itself: rawflow checks the copy on the Mac, not the one in iCloud.

### `rawflow cloud connect google-drive|onedrive|dropbox|box|pcloud|google-photos [--client-id ID]`

Opens the sign-in page in the browser and waits up to 5 minutes. The account gets a new name (`rawflow-drive`,
`rawflow-drive-2`), never an existing one, and rclone keeps its token. Google Drive is asked only for the files rawflow makes
(`drive.file`). `--client-id` uses your own OAuth client, with its secret in `RAWFLOW_CLIENT_SECRET`. Google is retiring the
client rclone shares, so Google Drive and Google Photos need their own. The secret is on rclone's command line during the sign-in.

### `rawflow cloud album <account> <album> <file>…`

Adds JPEGs to a Google Photos album and makes the album when it is new. Other files count in `left_out`. A picture is named
`<name>-<8 hex>.jpg` after its content, so the same one is not sent twice and a changed one is added beside the old. Google lets
an app add only to albums it made. Exit 3 if a file failed. This is not a backup: Google Photos gives no hash to check.

### `rawflow card restore <shoot> <card> [--remote R]`

Puts a backed-up shoot back on a card (e.g. after formatting it to lend the camera) at the original paths, so the camera can play it again (SPEC §3c).
- **Where each file comes from:** `layout/files/`, the flat shoot folder, `rejects/` or `videos/`.
- **It only adds files.** It never deletes. A file already on the card with the right size counts as "already present"; one with a different size is a "conflict" and is left untouched (rclone `--ignore-existing`).
- **Size check:** afterwards every manifest entry is checked against the card.
  - The output lists `restored`, `already_present`, `conflicts`, `missing` (e.g. videos backed up without `--videos`) and `wrong_size`.
  - Exit code 3 if any of the last three is non-empty.
  - On success it prints the hint to run *Recover Image DB* on the camera.
- **`--remote`:** (a folder path works too) defaults to the destination recorded in the shoot's index. It's required when the index is gone or when there are several remotes.

The prototype was `scripts/restore-card.sh`.

### `rawflow free-card --plan [--rejects-without-backup]` / `--apply <plan-id>`

**`--plan`** lists the card files that have a verified copy and still match import. It prints the `plan_id` and writes `<data dir>/plans/<id>.json`.
- A RAW+JPG pair is listed both or neither.
- Rejects are listed only if they were backed up, unless you pass `--rejects-without-backup`.
- `freed` is true when nothing is listed because the card was freed already.

**`--apply`** works in this order:
1. Re-hashes every card file with BLAKE3.
2. Re-verifies every copy against the card file.
3. Refuses with exit 4 on any change; nothing is deleted.
4. Asks you to type `yes`. Without a terminal it exits 4, unless `free_card.allow_noninteractive` is on.
5. Deletes exactly the plan's files and logs them to `plans/<id>.result.json`. Exit 3 if a file could not be deleted (`errors`).

It warns once per remote when that remote would be the only copy. There is no force option.

### `rawflow config get|set free_card.allow_noninteractive true|false`

`get` prints `value`, `null` when it was never set. This is the only setting so far. Turning it on lets scripts apply a plan without a prompt, so it needs a person at a terminal to type `allow` (exit 4 otherwise). Turning it off always works.

## Trips (S13)

A trip is a shoot whose folder is `<root>/<trip>/`. See `docs/v2/specs/S13-trips.md`. Every command prints JSON.

### `rawflow trips status [trip | --folder ID]`

Where the trip stands: photo, edit and export counts, what is backed up, what is left on the card, and `next` (`cull`, `edit`,
`export`, `back_up`, `free_card`, `done`) with an optional `also`. `exports_dirs` lists where its exports are. Without a name or folder: `trips`, each with its `status`.

### `rawflow trips plan <card>`

Read-only: splits the card into trips (a gap of 3 or more days starts a new trip; a trip starting 0–2 days after an
existing trip's last day joins it). Only files not imported yet make trips. `already` counts files a shoot already
holds by file name and size (an estimate; `import` checks each by BLAKE3); those outside every listed trip are in the
top-level `already`. `left_out` counts the card's files that cannot be imported, by extension.

### `rawflow trips photos <card>`

Read-only: `photos[]` by day, each with `path`, `name`, `day`, `bytes` (with its camera JPEG) and `already` (as in `trips plan`).
Videos are not listed.

### `rawflow trips import <card> [--root DIR] --trip "<start>..<end>=<name>"…`

Copies each trip's files (capture day in `start..=end`, `YYYY-MM-DD`) into its shoot. Repeat `--trip`; a name used
twice is one trip, and an existing trip's name adds to it in its own folder. New trips go to `<root>/<name>/`
(default `~/Pictures/rawflow`; a relative `--root` is taken from the working directory; a root on the card is
refused). A file another shoot already holds with the same BLAKE3 is skipped. Names are one path component, with no
space at either end, and not `Exports`. Exit 3 when a file conflicts with a different file already in the folder. When
the photos of all trips do not fit, nothing is written. `left_out` as in `trips plan`.

### `rawflow trips rename <old> <new>`

Renames the folder, the index and the library folder; edits, ratings and flags (by hash) and backup rows stay.
`E_TRIP_EXISTS` when `new` is taken. Stopped part-way (a crash), the same command again finishes it; another new
name is refused until then.

### `rawflow trips merge <from> <into> [--apply]`

Without `--apply`, prints what would move; `E_TRIP_COLLISION` (with the names) when a photo id or a file name is in
both trips, or when one card path stands for two files, such as two cards' `C0001.MP4`. `--apply` moves every file and index row of `from` into `into`, then deletes `from`'s index and empty
folder. Nothing is ever overwritten; stopped part-way, `--apply` again finishes it.

## Photo and library (v2)

These work on the v2 library, not on a shoot's index. For `<photo>` see [Naming a photo](#naming-a-photo); `<path>` is a file on disk, and
`<folder>` is the number `library folders` prints.

| Command | What it does |
|---|---|
| `rawflow library add <dir>` | Add a folder of originals; prints its number as `folder` |
| `rawflow library remove <folder>` | Remove an added folder from the library; files and edits stay |
| `rawflow library folders` | The added folders |
| `rawflow library scan <folder> [--paired-jpegs]` | List a folder's files; `--paired-jpegs` also lists JPEGs paired with a RAW |
| `rawflow library hash [--max 1000]` | Hash the files a scan listed, at most `--max` in this run |
| `rawflow library query` | List photos; flags below |
| `rawflow library backups` | The copies of the library, newest first: `{folder, copies: [{id, kind, date, bytes, photos, edits, problem}]}` |
| `rawflow library restore <id> [--apply]` | Go back to a copy: prints the plan; `--apply` does it. See below |
| `rawflow photo show <photo>` | Edit, rating, flag, look and paths |
| `rawflow photo rate <photo> <0..5>` | Set the rating |
| `rawflow photo flag <photo> none\|pick\|reject` | Set the flag |
| `rawflow photo thumbnail <photo> [--edited]` | Print the thumbnail's path; `--edited` shows the edit |
| `rawflow photo export-state <photo>` | `left`, `changed` or `exported` |
| `rawflow photo exif <path>` | Metadata read from an original on disk |
| `rawflow photo details <path>` | The main facts, then every other EXIF field (serial numbers included) |
| `rawflow info get <photo>` | Title, caption, keywords, creator and copyright written about a photo; prints `{hash, info}` |
| `rawflow info set <photo> [--title t] [--caption t] [--keyword k]... [--creator t] [--copyright t]` | Change them; omitted fields are kept, `""` empties a field, the `--keyword`s given replace the old list; prints `{hash, info}` |
| `rawflow versions list <photo>` | The photo's versions (up to five edits of one photo, S05 item 18); every `versions` command prints `{hash, open, versions: [{slot, name}], changed}`, where `changed` means the photo's edit or its open version changed |
| `rawflow versions add <photo> [--name t]` | Copy the open edit into a new version and open it |
| `rawflow versions switch\|duplicate\|copy-from\|delete <photo> <slot>` | Open a version; copy it into a new one; put its edit into the open one; delete it (not undoable; the last one is refused) |
| `rawflow versions rename <photo> <slot> <name>` | 1 to 40 characters, unique for the photo |
| `rawflow export … --every-version` | Also write each other version of a photo, as `<file> <version name>.jpg` |

**Copies of the library.** The first command (or the app) that opens the library on a day copies it, when something changed since the
last copy. The 7 newest are kept, and one for each of the 6 months before. A copy that fails is a line on stderr; the command runs.
`library restore <id>` checks the copy and prints it as `copy`, with `photos_now` and `edits_now` of the library as it is. `--apply`
first copies the current library as `library-<date>-<time>-before-restore` (its id is `kept` in the answer; never removed by rawflow, and
restorable too), then replaces it. Edits, ratings, flags and folders go back to how they were; no photo file is touched. Quit the app
first: a library that is open elsewhere gives `E_LIBRARY_BUSY`. Both work when the library itself is damaged. The per-shoot
indexes are not copied.

`rawflow library query` flags:

| Flag | Values |
|---|---|
| `--folder` | a folder's number |
| `--sort`, `--desc` | `capture_time` (default), `name` or `rating`; `--desc` reverses it |
| `--min-rating` | 0 to 5 |
| `--flag` | comma list of `pick`, `reject`, `none` |
| `--edited`, `--offline` | `true` or `false` |
| `--export` | comma list of `left`, `changed`, `exported` |
| `--kind` | comma list of `raw`, `jpeg`, `png`, `tiff` |
| `--paired-jpegs` | also show JPEGs paired with a RAW |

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
