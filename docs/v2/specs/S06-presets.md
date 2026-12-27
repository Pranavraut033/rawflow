# S06 — Presets: schema 2, storage, sharing, credit, catalogue

> Status: draft for review; the orchestrator's decisions of round 2 are written into the body. Takes types, error style and the
> strength rule from S01 (`docs/v2/specs/S01-edit-model.md`; fixed, not restated here). Grounded in `docs/preset-schema.md` (v1)
> and `crates/core/src/look.rs` lines 351–436. Pixel maths is S02; applying a preset and the group ids are S05; sync tombstones
> are S07; export options are S08.

## 1. Purpose

Fix what a preset is, where it lives, how a user saves one from a photo, how presets are shared by file, text code and QR, how
credit travels with them, and what ships built in. Sharing is the product's main selling point, so a shared preset must be
safe to open (data, never code), must show who made it before anything is installed, and must survive a round trip unchanged.

## 2. Behaviour

1. **Schema 2.** A preset is one strict JSON object (`deny_unknown_fields` at every level) with the fields of §3.1. Every field
   has a type, range and default; a value outside its range is refused where the data enters (parse, install, import, share
   code). No string in a preset may hold a control character (U+0000–U+001F, U+007F) or a bidirectional override or isolate
   (U+202A–U+202E, U+2066–U+2069); string lengths are in §3.1 and §3.3. (`S06-A1`, `S06-A2`, `S06-A66`, `S06-A76`)
2. **The look is a partial S01 document.** `look.ops` holds only `basic`, `curve`, `detail`, `effects`, with S01 §3.2's field
   tables and S01 §2.8's exclusions: no `geometry`, `optics`, `retouch`, `local`, `heal`, `mask`, `basic.wb_preset`, `basic.wb_pick`, document
   `strength` or `normalize.subject_lift`. At most one op of each kind. (`S06-A3`, `S06-A4`)
3. **Version rule** is S01 §2.7 applied to `schema`: 1 → read by migration (§3.2); 2 or 3 → parse; above 3 →
   `E_PRESET_NEWER`, never partly read; absent or anything else → `E_PRESET_INVALID` (path `schema`). Schema 3 (2026-12-25) is
   schema 2 with `basic.split_tone.midtone_hue` and `.midtone_sat`; a preset is written with 3 only while one of them is
   not 0, else with 2 and the bytes and fingerprint it had. (`S06-A5`–`S06-A7`, `S06-A82`)
4. **Where presets live.** Built-in: the repository's `presets/` folder, shipped read-only. User: `<data_dir>/presets/<id>.json`
   and LUTs in `<data_dir>/presets/luts/`. One installed version per id. A photo's `preset` reference is resolved by id; the
   version in it is informational (v1 rule). Built-in ids are reserved. A file in `<data_dir>/presets/` that carries a built-in
   id is not loaded (`E_PRESET_RESERVED_ID`) and is listed under "Presets with problems". A file with a newer `schema` is listed
   greyed as "Needs a newer rawflow", cannot be applied and is never modified. (`S06-A8`, `S06-A9`, `S06-A13`, `S06-A59`)
    The preset cache's key holds the built-in and user folders with their modification times, so a change on disk is read on the next lookup.
5. **Install.** `parse` keeps `verified` as written only for files in the built-in folder; for user presets, imports, codes and
   files it is forced to false. `preset::same(a, a_lut, b, b_lut) -> bool` is true when the canonical JSON is equal after
   setting `verified` to false, removing `verified_by` and writing `lut.file` as `<id>.cube` on both sides, and the LUT bytes
   are equal; "identical content" means `same`. `install` writes a preset (and its LUT) into the user folder and never fails on an
   id. Identical content, including a built-in with an identical copy → `AlreadyInstalled`. A different preset under an installed or built-in id → installed under a fresh
   id `slug(name)` + `-` + 6 random lower-case hex (drawn again if already installed), `name` kept, and `derived_from` =
   the original's entry (id, version, name, author names), then the imported preset's own entries, cut to 8; an entry equal to
   one already in a lineage list (same id and version; for empty ids, same name) is dropped. A LUT is stored as
   `<data_dir>/presets/luts/<id>.cube` and `lut.file` is rewritten to `luts/<id>.cube`. A preset with a `lut` and no LUT bytes,
   or LUT bytes and no `lut`, is `E_PRESET_INVALID`. Each file is written whole or not at all and the JSON last, so a killed
   install leaves no half preset (ENGINEERING §2.9). The JSON is written to `<id>.json.tmp` and renamed with an exclusive
   create, so of two concurrent installs of one id the second sees the first and returns `AlreadyInstalled` or takes a fresh
   id. `slug` is in §3.4. (`S06-A10`–`S06-A14`, `S06-A53`, `S06-A55`, `S06-A56`, `S06-A60`, `S06-A69`, `S06-A78`, `S06-A81`)
    Install writes the `.cube` and the JSON under unique temporary names and publishes each with an exclusive link; a `.cube` already there with other bytes counts as a taken id.
6. **Content fingerprint** = BLAKE3 of the canonical JSON (§3.1) of `{normalize, look, lut: {input_space, strength}}` of the
   schema-2 form (no `lut.file`), then one 0 byte, then the LUT bytes (nothing when there is no LUT). A schema-1 file and its
   schema-2 rewrite have the same fingerprint, so photos do not show "changed". (`S06-A54`)
    The fingerprint is the first 16 hex characters of that BLAKE3 (the index stores 16, S01 §3.4).
7. **Save as preset** (`preset::from_edit`) flattens the active photo into a new preset: amount fields `preset × strength + photo`
   (S01 §3.3) for the chosen groups, each result clamped to its S01 range; shape fields by S01 §3.3's selectors; when the blended
   preset curve and the photo's curve are both not identity, the new curve is their composition sampled at 16 points `x = i/15`; every stored curve coordinate is rounded to 4 decimals (K3: unrounded f64 curve values push the worst-case code past what survives a 640 px social image);
   a LUT of the source preset is copied with strength `lut.strength × photo strength`, clamped to 1.5. Groups offered (S05):
   `light` (`basic.exposure_ev`, `contrast`, `skew`, `highlights`, `shadows`, `whites`, `blacks`, all of `curve`), `colour`
   (`basic.saturation`, `vibrance`, `hsl`, `split_tone`, `monochrome`), `detail`, `effects`, and `preset` (include the look of the
   photo's current preset). `wb`, `geometry`, `optics`, `normalize` are never saved from the photo; when `preset` is chosen the
   source preset's `normalize` is copied, else `normalize` is at its defaults. A new preset has `version` "1.0.0",
   `attribution.authors` = `[{ name: author_name }]` (UI setting, default "Me"), `license` `CC0-1.0`, `verified` false, other
   attribution fields absent, `category` `utility`; `derived_from` = the source preset (when `preset` was chosen) followed by its
   own `derived_from`, cut to 8. (`S06-A15`–`S06-A19`, `S06-A51`)
8. **Edit and delete a user preset.** `preset::update` rewrites the file and raises the patch number of `version`; photos using
   it show as "changed" through the fingerprint (S01 §3.4 `edit_hash`). Deleting asks first, naming the photos that use it
   (`Library::preset_usage`: photos whose current document references the id; history is not counted): "Used by N photos. They
   will be shown without it." Order: the local tombstone row (S07 §3.4 `tombstones`), then the JSON file, then its LUT if no other installed preset
   references it. A start that finds a `deleted` tombstone written by this device whose `(rev, device)` equals this device's
   `preset_revs` pair or wins over it (S07 §3.5 `register_wins`; an equal pair is this device's own delete), with the
   file still present, finishes the removal. Built-in presets cannot be edited or deleted (`E_PRESET_BUILTIN`); they can be hidden (UI setting `hidden_presets`,
   list of ids). (`S06-A20`–`S06-A23`, `S06-A57`, `S06-A58`)
9. **Browse.** Favourites = UI setting `favourite_presets` (list of ids). Search is a case-insensitive substring match over name,
   tags and category name. Hover preview renders the active photo with the preset applied to an in-memory document and commits
   nothing. Applying a preset is S05. Where the core picks what a list shows (`presets::shelf_query`, the Mac app's Look tab), the
   neutral look (`presets::DEFAULT_PRESET`, True Natural) comes first among the presets shown; the rest keep their order, and so do
   the shelves. (`S06-A24`–`S06-A26`, `S06-A83`)
10. **Share as file.** `.rawflowpreset`. A file is a zip when it starts with the bytes `PK\x03\x04`, otherwise JSON. No LUT: the
    file is the UTF-8 JSON preset object (≤ 64 KiB, else `E_SHARE_TOO_LARGE`). With a LUT: a zip holding exactly two entries,
    `preset.json` and the `.cube` named by `lut.file`, which inside the zip is the plain name `<id>.cube` (a plain LUT name
    matches `[a-z0-9-]+\.cube`). The zip is ≤ 8 MiB as stored; `preset.json` ≤ 64 KiB and the `.cube` ≤ 5 MiB inflated, and
    inflating stops at each limit; `LUT_3D_SIZE` ≤ 65. Refused with `E_SHARE_ARCHIVE`: a duplicate entry name, an encrypted
    entry, zip64, a compression method other than stored or deflate, a local header that disagrees with the central directory
    (name, sizes, method), a third entry, a name with `/`, `\` or `..`. Sharing writes the plain form: `to_code` and `to_file`
    write `verified: false`, no `verified_by` and `lut.file` = `<id>.cube`; `from_file` returns that form. (`S06-A27`–`S06-A30`, `S06-A61`, `S06-A67`, `S06-A70`)
11. **Share as code.** Parametric presets only: a preset with a LUT, including the 5 built-in LUT presets, is shared as a file only.
    Code = `RF1.` for schema 2, `RF2.` for schema 3 (case-sensitive) + base64url without padding of (raw DEFLATE of the canonical minified JSON of the preset, then
    the 4-byte big-endian CRC-32 of that JSON; CRC-32 is the IEEE 802.3 one, as in zlib and PNG). Code ≤ 16,384 characters;
    inflating stops at 65,536 bytes. Decoding is strict and a code is never executed; in order: (a) raw input over 32,768
    characters → `E_SHARE_TOO_LARGE`; (b) ASCII space, tab, CR and LF are removed; (c) over 16,384 characters →
    `E_SHARE_TOO_LARGE`; (d) prefix `RF[1-9][0-9]{0,3}\.`: number 1 or 2 → decode, above 2 → `E_SHARE_NEWER`, anything else (`RF0.`,
    `RF01.`, `RF.`, five digits, other text) → `E_SHARE_CORRUPT`; (e) base64url with `=` padding, a length of 1 modulo 4 or
    non-zero unused trailing bits → `E_SHARE_CORRUPT`; (f) the body is one raw DEFLATE stream that ends exactly 4 bytes before the
    end; a body under 5 bytes or bytes between the stream's end and the CRC → `E_SHARE_CORRUPT`; (g) the JSON must have `schema` 2
    or above and no `lut`, else `E_SHARE_CORRUPT`; then ordinary validation, where a schema above 3 is `E_PRESET_NEWER`. `to_code` writes the lowest schema that fits, 2 or 3.
    A build from before schema 3 calls an `RF1.` with anything but schema 2 damaged and an `RF2.` newer, hence the second number; reading does not check that number and schema agree. (`S06-A31`–`S06-A40`, `S06-A71`–`S06-A75`)
12. **Share as QR.** The code string in a QR code, byte mode, error correction M, so at most 2,331 characters. The PNG is exactly
    `px` wide: module size = floor(px / (modules + 8)), centred on white. Import from QR: the user drops or pastes an image;
    the format is decided by magic bytes and only PNG and JPEG are accepted; the header is read first and an image over
    16,000,000 pixels or a file over 20 MiB is refused before decoding; at most 8 codes are tried, in the order the decoder
    returns them, and the first that decodes to a string starting `RF` is used; everything refused → `E_QR_NOT_FOUND`. The text takes the code path. Camera scanning is not offered. The licence of each crate (`qrcode`, `rqrr`,
    `miniz_oxide`) is read at the source when it is added (ENGINEERING §2.10). (`S06-A41`, `S06-A42`, `S06-A62`, `S06-A68`)
    Reading a QR image has a 5 s deadline: the image handed to the decoder checks the clock and stops the search itself (a hostile image tiled with finder patterns otherwise takes minutes); a timeout or a decoder panic is `E_QR_NOT_FOUND`. Up to 8 codes are read; the first that starts `RF` is used, else the first text read is treated as a code, so A68's nine-code image whose first eight hold text gives `E_SHARE_CORRUPT`.
13. **Import shows credit first.** Before anything is installed: name, description, authors, licence and source links as plain
    text (a link is clickable only when its value parses as a URL whose scheme is exactly `http` or `https`, ASCII
    case-insensitive, with no leading whitespace; opening one asks first), "Verified by rawflow" (built-in only) or "Not verified", and
    the lineage ("Based on X by A, based on Y by B"). The user chooses "Add preset" or "Cancel". Imported names are shown as
    untrusted text and not checked against the trademark list (that gate is for built-in presets). (`S06-A43`–`S06-A45`, `S06-A63`, `S06-A77`)
14. **Community tab.** A static "Community — coming soon" panel. It makes no network request. (`S06-A46`)
15. **Built-in catalogue.** 58 presets in the 11 categories of `docs/v2/preset-catalogue.md`. Each needs: `presets validate` pass,
    the trademark-word pass (`presets/trademark-words.txt`), a golden image, and the owner's approval on a contact sheet of real
    photos, in batches of about 10. New presets are original, parametric (no LUT) and `CC0-1.0`. "Red Filter Sky" is built from
    `monochrome` plus HSL lightness values, which act as the channel mix. In Phase 5 the existing built-in files are rewritten to
    schema 2 with a `category` (same ids, patch version bump). Built-ins keep the v1 rule: `verified: true` and a licence from
    `CC0-1.0`, `CC-BY-4.0`, `CC-BY-SA-4.0`, `MIT`. (`S06-A47`, `S06-A48`)
16. **CLI.** `presets validate <dir>` (schema 1 and 2), `presets list`, `presets export <id> --file <path> | --code | --qr <png>`,
    `presets import <arg>`: prints the credit view as JSON and installs only with `--yes`; without it nothing is installed and
    the exit code is 0. The argument is a path when a file exists there; otherwise a code when it starts with `RF`; otherwise
    `E_PRESET_IO` ("No such file."); an unreadable file is `E_PRESET_IO`. `presets export` of an unknown id → `E_PRESET_UNKNOWN`.
    `presets list` prints a JSON array of `{ id, name, version, category, builtin, has_lut }` (`preset::list` without `state`).
    The CLI calls the core functions of §3.5 and holds no rule. (`S06-A49`, `S06-A50`, `S06-A64`, `S06-A65`, `S06-A80`)
    `presets list` prints `{ "presets": [ … ] }` (the CLI's JSON output is always an object); rows have exactly `id` (bare), `name`, `version`, `category`, `builtin`, `has_lut`. `presets import` prints `{ credit, installed }`.
17. **Sync loser presets** (S07 §2.6): id = the first 55 bytes of the original id + `-` + 8 hex; name = the original name cut so
    the whole stays within 60 characters, followed by ` (from <device name cut to 20 characters>)`. It passes `validate`. Shared
    case with S07. (`S06-A79`)
    `preset::loser_identity(&Preset, device_name)` gives the pair; its 8 hex are the BLAKE3 of the loser's canonical JSON.

## 3. Data and API contract

### 3.1 Preset schema 2 and 3

| Field | Type | Range | Default (absent) |
|---|---|---|---|
| `schema` | integer | 2 or 3, the lowest that fits (1 is read by migration) | required |
| `id` | string `[a-z0-9-]+` | 1–64 bytes | required |
| `name` | string | 1–60 characters, no control characters | required |
| `version` | string `MAJOR.MINOR.PATCH`, digits only | ≤ 14 bytes (so `id@version` ≤ 79 bytes) | required |
| `description` | string | ≤ 280 characters | absent |
| `tags` | list of strings | ≤ 8 entries, each ≤ 24 characters | `[]` |
| `category` | `film-colour` `black-and-white` `portrait` `landscape` `cinematic` `vintage` `travel-street` `food-lifestyle` `night` `warm-cool` `utility` | one of the 11 | `utility` |
| `normalize.exposure_target_ev` | f64 | −2..2 | 0 |
| `normalize.auto_wb` | `off` \| `assist` \| `full` | — | `assist` |
| `look.ops` | list of single-key objects: `basic`, `curve`, `detail`, `effects`; ≤ 1 per kind | S01 §3.2 per field, S01 §2.8 exclusions | `[]` |
| `lut.file` | string | plain name `[a-z0-9-]+\.cube` or `luts/<id>.cube` | `lut` absent; if `lut` is present `file`, `input_space`, `strength` are required |
| `lut.input_space` | string | `srgb_display` (only value) | — |
| `lut.strength` | f64 | 0..1.5 | — |
| `attribution` | object (§3.3) | — | required |

The file is at most 64 KiB. Category names shown and searched are those of the catalogue file's "Category" column. **Canonical
minified JSON**: keys in the order of this table, defaults omitted, no whitespace, numbers as `serde_json` prints an f64,
`look.ops` canonical per S01 §3.1.

### 3.2 Migration from schema 1

| Schema 1 | Schema 2 |
|---|---|
| `adjust.clarity` | `look.ops` `detail.clarity` |
| `adjust.fade`, `.vignette`, `.grain` | `look.ops` `effects.fade`, `.vignette`, `.grain` (S01 §3.6 split) |
| every other `adjust` field | `look.ops` `basic` (same name and range) |
| `normalize`, `lut`, `tags`, `description` | unchanged |
| no `category` | `utility` |
| `attribution.derived_from` entry | `{ id: "", version: "", name: <its name>, authors: [] }`; its `license`, `source_url`, `changes` are appended as one line each to `attribution.notes` |

The CPU render of the migrated preset equals the schema-1 render byte for byte.

### 3.3 Attribution

As v1 (`docs/preset-schema.md` "Attribution", `look.rs` 393–428) except `derived_from` and `license`.

| Field | Type | Range | Default |
|---|---|---|---|
| `authors` | list of `{ name, role, links }` | ≤ 8 entries; `name` required, 1–80 characters; `role` ≤ 40; `links` ≤ 8 entries, key ≤ 24, value ≤ 300 (null allowed as v1) | required |
| `license` | string | built-in: one of the 4 licences of behaviour 15; user and imported: free text ≤ 64 characters | absent |
| `notes` | string | ≤ 1,000 characters | absent |
| `copyright`, `trademark_note`, `verified_by`, `source_commit`, `retrieved` | string | ≤ 200 characters | absent |
| `source_url`, `license_url` | string | ≤ 300 characters | absent |
| `verified` | bool | built-in must be true; forced to false by `parse` for every other source (behaviour 5) | false |
| `derived_from` | list of `{ id, version, name, authors }` | ≤ 8 entries, nearest parent first; `id` and `version` as §3.1 or `""` (origin unknown) in any entry; `name` ≤ 60 characters; `authors` ≤ 8 strings of ≤ 80 | `[]` |

`attribution.notes` may hold U+000A (line feed), the only control character allowed anywhere; the §3.2 migration turns other control characters in the folded lines into a space. `name` must hold a non-whitespace character; each tag and each link key is 1–24 characters.

### 3.4 Storage and settings

| Item | Where | Rule |
|---|---|---|
| Built-in presets | `presets/` in the repository, inside the app | read-only; ids reserved |
| User presets | `<data_dir>/presets/<id>.json` | `data_dir` as S01 §3.4; id as §3.1 (`[a-z0-9-]+`, 1–64 bytes, not a built-in id); `from_edit` and clash renaming in `install` create `slug(name)` + `-` + 6 hex, sync losers `<55 bytes>-<8 hex>` (S07 §2.6) |
| `slug(name)` | function | lower-case; ASCII letters and digits kept; every other run of characters becomes one `-`; leading and trailing `-` removed; cut to 50 bytes; empty result → `preset` |
| User LUTs | `<data_dir>/presets/luts/<id>.cube` | `.cube` ≤ 5 MiB, `LUT_3D_SIZE` ≤ 65 |
| `author_name` | UI setting, string | default "Me" |
| `favourite_presets`, `hidden_presets` | UI settings, list of preset ids | default `[]` |

### 3.5 Core API (names are fixed; CLI and app only call these)

| Function | Result |
|---|---|
| `preset::parse(&str) -> Result<Preset, PresetError>` | reads schema 1 to 3; the result has the lowest schema that fits, 2 or 3 |
| `preset::validate(&Preset) -> Result<(), PresetError>` | every rule of §3.1 and §3.3, and S01 §3.2 for `look.ops` |
| `preset::from_edit(source_preset: Option<&Preset>, doc: &EditDoc, name, groups) -> Preset` | pure; behaviour 7; the result passes `validate` |
| `preset::install(Preset, lut: Option<Vec<u8>>) -> Result<InstallOutcome, PresetError>` | `Installed { id }` or `AlreadyInstalled { id }` |
| `preset::update(id, Preset) -> Result<(), PresetError>` | rewrites a user preset, bumps the patch version itself; a built-in id gives `E_PRESET_BUILTIN`; `p.id` ≠ `id` gives `E_PRESET_INVALID` |
| `preset::list() -> Vec<PresetEntry>` | `PresetEntry { id, name, version, category, builtin: bool, has_lut: bool, state: Ok \| NeedsNewer \| Problem(code) }`; v1 presets have category `""`; a file that fails or repeats an id is a `Problem` row whose `id` is its file name; `schema` > 3 gives `NeedsNewer` |
| `preset::same(a, a_lut, b, b_lut) -> bool`, `preset::fingerprint(&Preset, lut: Option<&[u8]>) -> String`, `preset::slug(&str) -> String` | behaviours 5 and 6, §3.4 |
| `share::credit(&Preset) -> Credit` | `Credit { name, description: Option<String>, authors: Vec<CreditAuthor { name, role: Option<String>, links: Vec<CreditLink { label, url, clickable: bool }> }>, license: Option<String>, verified: "Verified by rawflow" \| "Not verified", lineage: Vec<String> }`; the CLI prints it as JSON, the app renders it, neither adds a rule |
| `share::open_link(credit: &Credit, author: usize, link: usize, open: impl FnOnce(&str)) -> Result<(), PresetError>` | out of range or `clickable` false → `E_ARG`; otherwise passes the URL `credit.authors[author].links[link]` to `open` |
| `preset::delete(id) -> Result<(), PresetError>` | behaviour 8; a built-in id gives `E_PRESET_BUILTIN`, an unknown id `E_PRESET_UNKNOWN` |
| `Library::preset_usage(id) -> Result<u64, EditError>` | photos whose current document references the id |
| `share::to_file(&Preset, lut: Option<&[u8]>) -> Result<Vec<u8>, PresetError>` | behaviour 10 |
| `share::from_file(&[u8]) -> Result<Imported, PresetError>` | `Imported { preset: Preset, lut: Option<Vec<u8>> }` in the plain form; installs nothing |
| `share::to_code(&Preset) -> Result<String, PresetError>`, `share::from_code(&str) -> Result<Preset, PresetError>` | behaviour 11; `from_code` installs nothing |
| `share::to_qr_png(&str, px: u32) -> Result<Vec<u8>, PresetError>` | `px` 256..=2048, default 768; outside → `E_PRESET_INVALID` (path `px`) |
| `share::from_qr_image(&[u8]) -> Result<Preset, PresetError>` | PNG or JPEG; installs nothing |
| `share::import_path(path) -> Result<Imported, PresetError>`, `share::export_path(id, path, kind: ExportKind, overwrite: bool) -> Result<(), PresetError>` | path-level forms for the app and CLI (the UI has no file access, S09): `import_path` reads a file of at most 20 MiB and treats it as a QR image when it starts with the PNG or JPEG magic bytes, else as a preset file; `ExportKind { File, QrPng { px } }`; unreadable or unwritable path → `E_PRESET_IO`. `export_path` never overwrites: an existing target → `E_PRESET_IO` with `why: "exists"`; with `overwrite: true` it replaces the file only when the target is not a known original (S01 `paths`) and not inside `<data_dir>` (else `E_PRESET_IO`, `why: "protected"`). They add no rule to `from_file`, `from_qr_image`, `to_file`, `to_qr_png` |

`export_path`: the protected check applies to a new target too (its nearest existing folder canonicalised); without `overwrite` the file is published with an exclusive link. `import_path` refuses anything but a regular file.

## 4. Failure modes

Every error leaves nothing installed and nothing changed (no file half written, no setting or photo touched). `PresetError` is one enum: the codes below plus `Library(EditError)`, which keeps the inner code: `E_ARG` (used by `share::open_link` for an out-of-range index or a link with `clickable` false), and `E_LIBRARY_IO` / `E_LIBRARY_BUSY` when `install`, `update` or `delete` cannot write the `preset_revs` or `tombstones` row (S07 §3.4); nothing is installed or changed.

| Code | When | The user sees |
|---|---|---|
| `E_PRESET_INVALID` (path, why) | JSON error, unknown field, field out of range, absent or bad `schema`, excluded op or field of §2.2, a control or bidirectional character in a string, a string over its length, `update` with another id, `px` out of range, LUT missing, unparseable or too big | "Not a valid preset: `<path>`: `<why>`." |
| `E_PRESET_NEWER` (schema) | `schema` above 3 | "This preset was made by a newer rawflow. Update rawflow to use it." |
| `E_PRESET_RESERVED_ID` | a file in `<data_dir>/presets/` carries a built-in id (not loaded; listed under "Presets with problems") | "The id `<id>` belongs to a built-in preset, so this file was not loaded." |
| `E_PRESET_BUILTIN` | edit or delete of a built-in | "Built-in presets cannot be changed or deleted. You can hide this one." |
| `E_PRESET_UNKNOWN` (id) | delete or update of an id that is not installed | "No such preset." |
| `E_PRESET_IO` (cause, why) | disk error while reading or writing preset files; unreadable file; CLI import argument that is neither a file nor a code ("No such file."); `why` is `exists` (`export_path` target exists, no overwrite), `protected` (overwrite refused: known original or inside `<data_dir>`), or absent (any other I/O error) | "The preset could not be saved or read: `<cause>`. Nothing was changed."; for `why` `exists`: "A file with this name already exists." (the UI asks to replace); for `why` `protected`: "This file cannot be replaced." |
| `E_SHARE_CORRUPT` | wrong prefix grammar, bad base64 (padding, length, trailing bits), bad DEFLATE, bytes after the stream, CRC mismatch, decoded `schema` below 2 or a `lut`, QR text that is not a code | "This code is damaged or is not a rawflow preset code. Copy it again in full." |
| `E_SHARE_NEWER` | prefix `RF` + a number above 1 | "This code was made by a newer rawflow. Update rawflow to import it." |
| `E_SHARE_TOO_LARGE` | raw code input over 32,768 characters; code over 16,384 characters after whitespace removal (encode or decode); inflating passes 65,536 bytes; plain JSON file over 64 KiB | "This preset or code is too large to share or import." |
| `E_SHARE_QR_TOO_LONG` | string over 2,331 characters given to `to_qr_png` | "This preset is too detailed for a QR code. Share the code or the file." |
| `E_SHARE_LUT` | `to_code` of a preset with a LUT | "Share this preset as a file." |
| `E_SHARE_ARCHIVE` | zip breaking a limit or rule of behaviour 10 (size, duplicate, encrypted, zip64, method, header mismatch, extra entry, bad name) | "This file is not a valid preset file. It was not opened." |
| `E_QR_NOT_FOUND` | no QR code in the image; not PNG or JPEG; over 16,000,000 pixels or 20 MiB | "No QR code was found in this image." |

`E_PRESET_INVALID` paths: a duplicate op is `look.ops[i]` (the second one); a field inside an op is `look.ops[i].<kind>.<field>`; an author field `attribution.authors[i].<field>`.

## 5. Acceptance cases

| Id | Case |
|---|---|
| S06-A1 | A schema-2 preset with `id` of 64 bytes, `name` of 60 characters, `description` of 280, 8 tags of 24 characters and 8 `derived_from` entries parses; each of those one over its limit gives `E_PRESET_INVALID` naming `id`, `name`, `description`, `tags`, `tags[0]`, `attribution.derived_from`. |
| S06-A2 | Each gives `E_PRESET_INVALID`: `normalize.exposure_target_ev` 2.5; `lut.strength` 1.6; `normalize.auto_wb` `"max"`; `category` `"films"`; `lut.input_space` `"linear"`; `version` `"1.0"`; `name` holding U+0007; unknown top-level field `"extra":1`; `id` `"My_Look"`. |
| S06-A3 | A `look.ops` entry `{"geometry":{"rotate":90}}`, `{"optics":{"distortion":false}}`, `{"retouch":{"spots":[]}}`, `{"local":{"masks":[]}}`, `{"heal":{}}` or `{"mask":{}}` gives `E_PRESET_INVALID` at `look.ops[0]`. **S06-A4:** Each gives `E_PRESET_INVALID` naming the path: `basic.wb_preset` `"daylight"`; `basic.wb_pick` `[1,1]`; top-level `"strength":1`; `normalize.subject_lift` 0.5; two `basic` ops; a `curve.luma` of 1 point; `basic.exposure_ev` 3.5. |
| S06-A5 | A schema-1 fixture with every v1 `adjust` field set and a LUT parses to schema 2 (`clarity` in `detail`, `fade`, `vignette`, `grain` in `effects`, the rest in `basic`) and its CPU render equals the v1 render byte for byte; so does each of the 19 existing built-in presets against its v1 golden. |
| S06-A6 | `{"schema":4,"future":1}` gives `E_PRESET_NEWER` (4) and no preset is returned. **S06-A7:** `schema` of `0`, `-1`, `2.5`, `"2"`, `null`, and a file with no `schema`, each give `E_PRESET_INVALID` naming `schema`. |
| S06-A8 | A built-in and a user preset are both listed; `preset::delete("true-natural")` gives `E_PRESET_BUILTIN` and the file's BLAKE3 is the same afterwards. **S06-A9:** A photo with `preset` `"true-natural@0.9.0"` renders with the installed `true-natural` and gives no `E_PRESET_MISSING`. |
| S06-A10 | `install` of a valid preset whose id is not installed returns `Installed { id }` with the same id; `<data_dir>/presets/<id>.json` exists and `parse` of it equals the preset. **S06-A11:** `install` of the same preset again returns `AlreadyInstalled { id }`; the file is byte-identical and its modification time is unchanged. |
| S06-A12 | `install` of an installed id with `basic.contrast` 25 instead of 20 returns `Installed { id' }` with `id'` ≠ `id` matching `^[a-z0-9-]+-[0-9a-f]{6}$` and ≤ 64 bytes, `name` equal, and `derived_from[0]` = the original's `id`, `version`, `name` and author names; the original file is unchanged. |
| S06-A13 | A file `<data_dir>/presets/true-natural.json` is not loaded, appears under "Presets with problems" with `E_PRESET_RESERVED_ID`, and the built-in `true-natural` is unchanged. |
| S06-A14 | `install` with a `lut` and `None` bytes, or with bytes and no `lut`, gives `E_PRESET_INVALID`. With a LUT, a kill after the `.cube` is written and before the JSON leaves the preset unlisted, and installing again succeeds. |
| S06-A15 | `from_edit` with a source preset (`contrast` 40, `exposure_target_ev` 0.5), photo `strength` 0.5, photo `contrast` 10 and all four groups plus `preset` saves `basic.contrast` 30 and `normalize.exposure_target_ev` 0.5; without the `preset` group `normalize` is at its defaults. The result passes `validate`. |
| S06-A16 | A document with `geometry` (`rotate` 90), `basic.wb_pick` `[2,1]`, `optics.distortion` false and `normalize.subject_lift` 0.5: the saved preset holds none of them and passes `validate`. |
| S06-A17 | Source `curve.luma` `[[0,0],[0.5,0.7],[1,1]]` at strength 1.0 and photo `curve.luma` `[[0,0],[0.5,0.4],[1,1]]`: the saved `curve.luma` has 16 points with `x = i/15`, each `y` the photo curve evaluated on the preset curve's output as S02 defines. With an identity photo curve the saved curve is the blended preset curve. |
| S06-A18 | Source with 8 `derived_from` entries, `preset` group chosen: the result has 8 entries, the first is the source (id, version, name, author names), the last is the source's 7th entry. |
| S06-A19 | With defaults: `version` "1.0.0", `authors` `[{ name: "Me" }]`, `license` `CC0-1.0`, `verified` false, `category` `utility`; a source LUT of strength 0.8 at photo strength 0.5 is copied with strength 0.4. |
| S06-A20 | `preset::update` of a user preset at version `1.2.3` leaves `1.2.4` in the same file `<id>.json`; the id is unchanged; on a built-in id it gives `E_PRESET_BUILTIN`; on an uninstalled id `E_PRESET_UNKNOWN`. **S06-A21:** A photo exported with user preset P, then P updated so `basic.contrast` changes: `export_counts` (S01 §3.5) moves it from `exported` to `changed`. |
| S06-A22 | Delete with 3 photos using the preset shows "Used by 3 photos. They will be shown without it."; Cancel leaves the file; confirm removes the file and the 3 photos give `E_PRESET_MISSING` on render while `state` still succeeds. |
| S06-A23 | `hidden_presets` = `["true-natural"]` removes it from the browse list; its file, and photos using it, are unchanged. **S06-A24:** `favourite_presets` = `["a","b"]` makes the Favourites view list exactly the installed presets `a` and `b`. |
| S06-A25 | Search `neg` matches "Cool Negative" by name; a preset tagged `cinematic` matches `CINEMA`; `film` matches all 10 "Film colour" built-ins by category name; `zzz` matches none. **S06-A26:** Hover preview on a preset leaves `history(hash)` and `rev_edit` unchanged and writes no file. |
| S06-A27 | For a preset with no LUT, `to_file(&p, None)` returns UTF-8 JSON, and `same(from_file(to_file(p)), p)` holds for generated presets (property test). |
| S06-A28 | For a preset with a LUT, `to_file(&p, Some(bytes))` returns a zip with exactly `preset.json` and `<id>.cube`; `from_file` returns a preset that is `same` as the original and the same LUT bytes. |
| S06-A29 | `from_file` of a zip with a third entry `readme.txt`, or with an entry `../x.cube`, or with `lut.file` `"../x.cube"`, or with no `.cube` entry gives `E_SHARE_ARCHIVE`. |
| S06-A30 | `from_file` of a zip of 8 MiB + 1 byte, or holding a `.cube` of 5 MiB + 1 byte, gives `E_SHARE_ARCHIVE`; a `.cube` with `LUT_3D_SIZE` 66 gives `E_PRESET_INVALID`. |
| S06-A31 | `to_code` of a parametric preset of schema 2 returns a string starting `RF1.` followed only by `A–Z a–z 0–9 - _`; base64url-decoding the rest, the last 4 bytes are the big-endian IEEE CRC-32 of the inflated rest, which is the canonical minified JSON (§3.1) and parses to the preset. |
| S06-A32 | `same(from_code(to_code(p)), p)` holds for generated parametric presets (property test). |
| S06-A33 | A valid code with its 20th character after `RF1.` changed (`A`↔`B`) gives `E_SHARE_CORRUPT`. |
| S06-A34 | `XF1.` + a valid body, `rf1.` + a valid body, a valid body with no prefix, and the empty string each give `E_SHARE_CORRUPT`. **S06-A35:** `RF3.` + a valid body and `RF99.` + a valid body each give `E_SHARE_NEWER`; a preset with `split_tone.midtone_sat` becomes an `RF2.` code that reads back equal. |
| S06-A36 | `RF1.!!!!` and `RF1.________` (6 bytes of `0xFF`, an invalid DEFLATE block) each give `E_SHARE_CORRUPT`. |
| S06-A37 | A valid code whose 4 CRC bytes have the last bit flipped gives `E_SHARE_CORRUPT`. **S06-A38:** A code of 1,000,000 zero bytes deflated (about 1 KB) gives `E_SHARE_TOO_LARGE`, without holding more than 65,536 bytes inflated. |
| S06-A39 | A valid code cut into lines of 40 characters, with spaces, tabs, `\r\n` and leading and trailing whitespace inserted, decodes to the same preset as the plain code; a code whose JSON has `basic.contrast` 150 gives `E_PRESET_INVALID`. |
| S06-A40 | `to_code` of a preset with a LUT (each of the 5 built-in LUT presets) gives `E_SHARE_LUT`, text "Share this preset as a file."; `from_code` of a string of 16,385 characters gives `E_SHARE_TOO_LARGE` without decoding. |
| S06-A41 | `to_qr_png` of a 2,331-character string returns a PNG that `from_qr_image` decodes to the same string; a 2,332-character string gives `E_SHARE_QR_TOO_LONG` and the dialog says "This preset is too detailed for a QR code. Share the code or the file." |
| S06-A42 | `from_qr_image` of a PNG and of a JPEG holding the QR of a valid code returns the same preset; an image with no QR gives `E_QR_NOT_FOUND`; a QR holding `hello` gives `E_SHARE_CORRUPT`. **S06-A43:** `from_file`, `from_code` and `from_qr_image` leave `<data_dir>/presets/` unchanged; Cancel installs nothing; "Add preset" calls `install` once. |
| S06-A44 | The credit view of a preset with `derived_from` [Y by B, X by A] shows name, description, authors, licence, links and "Based on Y by B, based on X by A"; a link `javascript:alert(1)` or `file:///etc/passwd` is plain text; `https://example.org` is clickable and clicking asks before opening. |
| S06-A45 | Importing a preset whose `name` contains the first word of `presets/trademark-words.txt` installs it; `presets validate` of a built-in with that word fails. |
| S06-A46 | Opening the Community tab shows "Community — coming soon" and a recording network proxy sees 0 requests. |
| S06-A47 | `presets/` holds 58 presets: Film colour 10, Black & white 8, Portrait 6, Landscape 6, Cinematic 5, Vintage 5, Travel / street 5, Food / lifestyle 3, Night 3, Warm / cool 3, Utility 4; each passes `presets validate` and the trademark check and has a golden image; "Red Filter Sky" holds `monochrome` and `hsl` and no other kind of op. **S06-A48:** Each of the 39 new presets has no `lut`, licence `CC0-1.0`, and `to_code` succeeds for it. |
| S06-A49 | `presets validate` on a directory holding a schema-2 preset with `basic.contrast` 101 exits non-zero and names the file and `look.ops[0].basic.contrast`; on a directory with schema-1 and schema-2 files and on `presets` it exits 0. |
| S06-A50 | `presets export <id> --code` prints a code that `presets import --yes` reads to a preset equal to the installed one; `--file` and `--qr` write files that `presets import --yes` and `from_qr_image` read back. |
| S06-A51 | `from_edit` with source `contrast` 80, photo `strength` 1.5, photo `contrast` 20 (sum 140) saves `basic.contrast` 100; a source LUT of strength 1.5 at photo strength 1.5 is saved with strength 1.5. |
| S06-A52 | A schema-1 preset with `derived_from` `[{ name: "N", license: "L", source_url: "U", changes: "C" }]` migrates to `{ id: "", version: "", name: "N", authors: [] }` and `attribution.notes` gains 3 lines holding `L`, `U` and `C`; a preset's own `id` of `""` gives `E_PRESET_INVALID`. |
| S06-A53 | `slug`: "Warm Dusk" → `warm-dusk`; "  Été --- 100%  " → `t-100`; "日本" → `preset`; an 80-letter name → 50 bytes. A fresh id is `slug` + `-` + 6 hex; with the first draw already installed, a second draw is used. |
| S06-A54 | A schema-1 file and its schema-2 rewrite have the same fingerprint; changing `basic.contrast` by 1 or one LUT byte changes it; renaming `lut.file` from `luts/a.cube` to `luts/b.cube` does not. |
| S06-A55 | Importing the built-in `true-natural` with identical content returns `AlreadyInstalled { id: "true-natural" }`; with `basic.contrast` changed it returns `Installed` under a fresh id and never `E_PRESET_RESERVED_ID`. |
| S06-A56 | After a different-content import of preset P (own `derived_from` [X, Y]) over installed P0, the new `derived_from` is [P0's entry, X, Y]; with P holding 8 entries the result is cut to 8. |
| S06-A57 | `preset_usage` counts 3 for 3 photos whose current document references the id and does not count a photo that only has it in history. |
| S06-A58 | Delete order is tombstone, JSON, LUT; the LUT stays while another installed preset references it. Killed after the tombstone, the next start removes the file. |
| S06-A59 | A file with `"schema":4` in `<data_dir>/presets/` is listed greyed "Needs a newer rawflow", cannot be applied, and its bytes are unchanged afterwards. |
| S06-A60 | Installing a preset with a LUT as `<id>` stores `luts/<id>.cube`, and the stored preset has `lut.file` `luts/<id>.cube` whatever the incoming name was. |
| S06-A61 | `from_file` of a file starting `PK\x03\x04` is read as a zip, any other file as JSON; a zip whose `.cube` is small compressed but 5 MiB + 1 byte inflated gives `E_SHARE_ARCHIVE`; a JSON file of 64 KiB + 1 byte gives `E_SHARE_TOO_LARGE`. |
| S06-A62 | `to_qr_png(s, 768)` returns a PNG 768 px wide; 256 and 2048 work; 255 and 2049 give `E_PRESET_INVALID` (path `px`). `from_qr_image` of a file over 20 MiB gives `E_QR_NOT_FOUND`; an image with two QR codes, the first holding `hello`, returns the preset of the second. |
| S06-A63 | An imported preset with `license` of 65 characters gives `E_PRESET_INVALID`; one with `"license":"My own terms"` and `verified` true installs and the credit view shows "Not verified". |
| S06-A64 | `presets import <file>` without `--yes` prints the credit view as JSON, exits 0 and installs nothing; with `--yes` it installs. **S06-A65:** `presets list` prints a JSON array of objects with exactly `id`, `name`, `version`, `category`, `builtin`, `has_lut`. |
| S06-A66 | `version` `"9999.9999.999"` (13 bytes) and `"1.0.0"` parse; `"99999.99999.999"` (15 bytes) and `"1.0.0-beta"` give `E_PRESET_INVALID`. |
| S06-A67 | Each `from_file` gives `E_SHARE_ARCHIVE`: a zip holding `preset.json` twice; an entry with the encryption flag; a zip64 end record; compression method 12; a local header whose size or name differs from the central directory; an entry named `a\x.cube`; a stored zip of 8 MiB + 1 byte; a `preset.json` that inflates to 64 KiB + 1 byte (inflating stops there). |
| S06-A68 | `from_qr_image` gives `E_QR_NOT_FOUND` for a GIF or BMP, for a PNG of 4,001 × 4,001 px (16,008,001 pixels, refused before decoding), and for an image with 9 codes where only the 9th holds a valid code; with a valid code 8th it returns that preset. |
| S06-A69 | A user-folder file with `"verified":true` parses with `verified` false, the same file in the built-in folder keeps true; `same(a, a_lut, b, b_lut)` is true when a and b differ only in `verified`, `verified_by` and `lut.file` (`luts/x.cube` against `<id>.cube`), false when one LUT byte differs. |
| S06-A70 | `to_code` and `to_file` of a preset with `verified` true, `verified_by` "V" and `lut.file` `luts/x.cube`: what `from_code` and `from_file` return has `verified` false, no `verified_by`, and `lut.file` `<id>.cube` (files only). |
| S06-A71 | Each gives `E_SHARE_CORRUPT`: a valid code with `=` appended; a valid body plus one extra `A` so its length is 1 modulo 4; a valid code whose body length is 2 modulo 4 with its last character replaced so the unused bits are non-zero. **S06-A72:** `RF1.` + base64url of 4 bytes (under 5) and a valid code with one byte inserted between the DEFLATE stream and the CRC each give `E_SHARE_CORRUPT`. |
| S06-A73 | A raw input of 32,769 characters gives `E_SHARE_TOO_LARGE` even if it holds a bad prefix; 16,385 characters after whitespace removal give `E_SHARE_TOO_LARGE`; a valid code with 20,000 spaces and newlines inserted (raw ≤ 32,768) decodes. |
| S06-A74 | `RF0.`, `RF01.`, `RF.`, `RF12345.`, `RF1` (no dot) and `Rx1.` each give `E_SHARE_CORRUPT`; `RF1000.` + a valid body gives `E_SHARE_NEWER`. **S06-A75:** A code whose JSON is a valid schema-1 preset, and one whose schema-2 JSON holds a `lut`, each give `E_SHARE_CORRUPT`. |
| S06-A76 | Each gives `E_PRESET_INVALID`: `attribution.notes` holding U+0007; `name` holding U+202E; `notes` of 1,001 characters (1,000 parses); 9 authors; an author `name` of 81 characters; 9 `links` entries; a link value of 301 characters; `source_url` of 301; `derived_from[0].name` of 61. |
| S06-A77 | Credit `clickable` is true for `HTTPS://example.org` and false for ` https://example.org` (leading space), `ftp://x`, `javascript:alert(1)` and `https:`. |
| S06-A78 | Lineage lists drop a repeat: entries `{a, 1.0.0}` twice give one; two entries with `id` `""` and `name` "N" give one; `{a, 1.0.0}` and `{a, 1.0.1}` stay two. |
| S06-A79 | A sync-loser preset from original id of 64 `a` and a 60-character name, device name of 30 characters: id = 55 `a` + `-` + 8 hex (64 bytes); name ends ` (from <first 20 characters of the device name>)`, is at most 60 characters in all, and the preset passes `validate`. |
| S06-A80 | `preset::list` gives `state` `Ok`, `NeedsNewer` (a `schema` 4 file) and `Problem(E_PRESET_RESERVED_ID)`; `credit` of a built-in says "Verified by rawflow", of any other "Not verified"; `presets import` takes a path, then an `RF…` code, and `presets import nothing` gives `E_PRESET_IO` "No such file."; `presets export nope --code` gives `E_PRESET_UNKNOWN`; `update("a", p)` with `p.id` "b" gives `E_PRESET_INVALID`. |
| S06-A81 | Two threads installing the same id with different content: one returns `Installed { id }`, the other `AlreadyInstalled` or `Installed` under a fresh id; no `<id>.json.tmp` is left. |
| S06-A82 | A preset with `split_tone.midtone_sat` 20 is written with `schema` 3 and comes back whole from a share code; without it the same preset is written with `schema` 2 and has the bytes it had. `midtone_sat` −1 is refused. |
| S06-A83 | `presets::shelf_query`: True Natural is the first of `shown` on every shelf and search that has it, the others keep the list's order, the shelf names keep theirs, and a hidden True Natural is not shown. |

## 6. Non-goals

The hosted community gallery; recipe-card image (tier N); camera QR scanning; preset folders or packs; selling presets;
importing other apps' formats (`.xmp`, `.dtstyle`, `.costyle`); LUT editing. Also not here: S02 formulas and curve
evaluation, S05 apply, S07 tombstones, S08 export.

## 7. Open questions

| # | Question, owner, default applied |
|---|---|
| Q1 | OPEN: Does the saved preset, rendered at strength 1 with no photo ops in the saved groups, differ from the original by at most 2/255 per channel on the golden chart? Unverified, in particular for the curve composition. Owner: orchestrator, Phase 5. Default applied: the bound stands as written. |
| Q17 | OPEN: Do real presets fit 2,331 characters (spike K3)? Unmeasured. Owner: orchestrator, Phase 1. Default applied: a QR is offered only up to 2,331 characters; longer presets use the code or the file. |
| Q20 | OPEN: Is the catalogue (`docs/v2/preset-catalogue.md`) approved as proposed (its split, names, and 58 presets)? Not yet reviewed. Owner: the owner. Default applied: A47 holds the counts as proposed. |
