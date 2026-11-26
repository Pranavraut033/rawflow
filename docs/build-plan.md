# Build plan: P0 (spikes) → P1 (CLI thin slice)

Status: **proposal, waiting for the owner's OK**. Scope is §5 P0 + P1 of `docs/SPEC.md` only.
Nothing here re-opens a decision in the §8 log.

## 0. Repo setup (first commit after approval)

- Cargo workspace: `crates/core` (lib `rawflow_core`), `crates/cli` (bin `rawflow`).
- `spikes/` = separate throwaway crate, **not a workspace member**, so the LibRaw crate, `ort`
  and anything rejected never become a core dependency.
- `LICENSE` (GPL-3.0 full text), SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` in
  sources, `rustfmt` defaults, `cargo clippy -- -D warnings` clean. (CI workflow file written but
  not pushed; pushing/publishing stays owner-only.)
- `.gitignore`: `target/`, `samples/`, `*.ARW`, `*.arw`, `out/`, `*.onnx`. **Owner photos and
  outputs are never committed.** Real-file tests are gated on `RAWFLOW_SAMPLES=<dir>`.

## 1. P0 spikes (`spikes/`, results → `docs/spikes.md`, measured numbers only)

Input: 5 varied A6100 ARWs (ideally: high ISO, blown highlights/sky, portrait orientation,
tungsten/indoor, a normal daylight shot) + the ~300-file shoot for the batch measurements.
All timings on this Mac (M1 Pro, 16 GB), release build, wall clock, median of 3 runs.

| # | Spike | Measures / answers |
|---|---|---|
| S1 | `rawler` 0.8 decode | **Three-way question:** (a) mosaic + metadata only, (b) built-in develop that stays linear, (c) built-in develop with gamma/sRGB baked in. Read what the pinned version's develop path actually outputs (code + pixel stats). Also: WB coefficients, colour matrix (cam→XYZ) present for ILCE-6100, black/white levels, crop area, orientation, highlight handling (what happens at clip), half-size/downscaled path if any, full decode ms, peak RSS. |
| S2 | Embedded JPEG | Extract largest preview from ARW (rawler; fallback: parse TIFF IFDs myself); record its resolution and extraction ms. Answers "enough for 100% focus check?" (expect ~1616×1080 → probably not; then half-size decode is the zoom path). |
| S3 | Mini develop | If S1 = (a): bilinear/simple demosaic → WB → matrix → sRGB, write JPEG; compare visually to the camera JPEG/preview for colour sanity. If (b): same but using rawler's linear output. If (c): note it is unusable for our linear pipeline and fall to (a) on rawler's raw data. |
| S4 | LibRaw fallback | One crate: **`rsraw` 0.1.1** (more complete than `libraw-rs` 0.0.4). Check it exposes `user_mul`, `half_size`, `highlight`, `no_auto_bright`, `gamm`, `output_color`; decode the same 5 files, same timings. Bundled C++ build vs system LibRaw: record which. |
| S5 | CLIP | `open_clip_inference` 0.5 (ONNX Runtime via `ort`). Pick a ViT-B-32 checkpoint whose **model card says MIT** (read the card, record URL + licence text). Zero-shot over a ~10-label scene set (sunset, snow, night city, portrait, landscape, indoor, beach, forest, street, food) on the 300 embedded previews: load time, per-image ms, total, model file size, ORT dylib size, labels spot-checked on ~20. |
| S6 | rclone `cryptcheck` | `hetzner-crypt:` → `hetzner_backup:encrypted` is **SFTP**. `cryptcheck` needs a hash on the underlying remote; SFTP gives MD5/SHA1 only if the server runs `md5sum`/`sha1sum` over SSH. Check with `rclone hashsum`/`cryptcheck` on a few files, then time it on ~300 already-backed-up files. **Read-only: no upload, no delete, no `sync`.** Needs from owner: a local folder + the matching `hetzner-crypt:` path that already holds the same files. |

**Decoder decision rule:** `rawler` wins unless it fails to decode any A6100 file, its colour is
visibly wrong after S3, or it is >2× slower than LibRaw at full decode. Recorded in `docs/spikes.md`.

**P0 exit check (§5):** `docs/spikes.md` with measured numbers; decoder chosen; CLIP model +
licence chosen.

## 2. P1 thin slice (`crates/core` + `crates/cli`)

### Core modules (one file each, no extra layers)

- `decode.rs` — chosen decoder → linear camera RGB f32 + metadata (WB, matrix, orientation, EXIF
  basics). If S1 = mosaic: plus a simple demosaic (bilinear or darktable-derived PPG, notices kept
  if ported). Half-size path for speed where available.
- `pipeline.rs` — minimal chain per §3a: as-shot WB → cam→linear sRGB/Rec.709 matrix →
  percentile exposure gain (median → 0.18, clamp ±2 EV, cap p99.5 ≤ 1.0) → `exposure_ev` from
  preset + edit → sigmoid tone curve (contrast, skew) → saturation → sRGB encode → orientation →
  JPEG q90 with EXIF copied. **Skipped in P1** (P2 scope): grey-edge WB nudge, HSL, split tone,
  LUT, grain, vignette, crop.
- `preset.rs` — one bundled preset `presets/true-natural.json` (schema 1 subset: `normalize`,
  `adjust.exposure_ev/contrast/skew/saturation`); serde, `deny_unknown_fields`.
- `index.rs` — SQLite (rusqlite, bundled) at `~/Library/Application Support/rawflow/<shoot>.sqlite`.
  Table `photos(id, basename, src_path, cache_path, size, blake3, has_jpg_pair, preset, edit_json,
  edit_hash, exported_hash, exported_at, export_path)` + `meta(schema_version, shoot, created)`.
- `import.rs` — walk folder; ARW = photo; same-basename JPG = pair (recorded, not a photo);
  videos (MP4/MTS/XML sidecars) counted + size reported only. Copy ARW (+pair JPG) to
  `~/Library/Caches/rawflow/<shoot>/`, BLAKE3 while copying, verify copy hash. Idempotent:
  same name+size+hash already indexed → skip. **Never writes to the source** (opened read-only).
- `export.rs` — rayon over photos; output `~/Pictures/rawflow/<shoot>/<basename>.jpg` (or `--out`).

### State logic (the one thing that must be exact)

- `edit_hash = blake3(preset id + preset version + canonical edit_json + PIPELINE_VERSION)`.
- **Left** = `exported_hash IS NULL`. **Changed** = `exported_hash IS NOT NULL AND
  exported_hash != edit_hash`. **Exported** = equal.
- `export --only-left` exports Left + Changed (spec: "changed are included"), sets
  `exported_hash = edit_hash` only after the JPEG is fully written (write to `.tmp`, rename).
- Unit test (no ARW needed, in-memory SQLite): import fake rows → all Left → mark exported →
  0 to export → `edit set` one → status 1 changed → only that one selected.

### CLI (`crates/cli`, clap)

| Command | P1 behaviour |
|---|---|
| `rawflow import <folder> [--shoot NAME]` | default shoot name `YYYY-MM-DD` from first photo's EXIF date; prints counts (photos, pairs, videos+GB, skipped) |
| `rawflow status [--shoot NAME]` | counts: total / exported / left / changed (+ per-photo list with `--json`) |
| `rawflow edit set <id> key=value…` | P1 keys: `exposure_ev`, `contrast`, `saturation`; `<id>` = basename (e.g. `DSC01234`) |
| `rawflow edit reset <id>` | clears tweaks |
| `rawflow export --only-left [--out DIR] [--size N]` | prints count, seconds, failures |
| `rawflow render <id> --out x.jpg [--size 1600]` | single preview (cheap to add, lets agents inspect) |

Auto-normalize + the one preset are applied implicitly (no `look` command in P1; that's P3).
- `--json` on every command: `{"schema":1,"command":"…","ok":true,…}` on stdout; logs on stderr.
- Exit codes documented in `docs/cli.md`: 0 ok, 1 error, 2 bad usage, 3 partial failure, 4 refused-unsafe.
- No destructive command exists in P1 (nothing deletes from card, cache or index).

### Tests

- Unit: state logic above; sigmoid/sRGB encode maths (known values); import pairing/video counting on a temp dir of fake files; JSON output shape snapshot.
- Real-file (gated `RAWFLOW_SAMPLES`): decode the 5 samples, assert dimensions + non-black output.
- `scripts/p1-exit-check.sh` (release build), logs every `--json` result + `time`:
  1. `rawflow import $SHOOT --shoot p1-check` → N photos
  2. `rawflow export --only-left` → exported N, seconds recorded
  3. `rawflow export --only-left` → exported 0
  4. `rawflow edit set <first-id> exposure_ev=0.3` → `rawflow status` shows changed = 1
  5. `rawflow export --only-left` → exported 1
  Output saved to `docs/p1-exit-check.md` (numbers as measured).

## 3. Order of work

1. Owner OK + samples (see asks) → repo setup commit.
2. S1–S3 (decoder) → S4 (LibRaw) → decoder decision commit to `docs/spikes.md`.
3. S5 (CLIP), S6 (cryptcheck) → `docs/spikes.md` complete → **P0 done**.
4. core: index + state logic + test → import → decode/pipeline → export → CLI → `docs/cli.md`.
5. Run the exit-check script on the 300-ARW shoot → **P1 done** → report.

Commits: conventional (`feat(core): …`, `docs(spikes): …`), each ending with the Co-Authored-By
line; on `main` (no branch switching in this shared folder); never pushed.

## 4. Disk budget (49 GB free now)

Cache ~7–8 GB (300 × ~24 MB ARW) + exports ~2–3 GB + `target/` ~3–5 GB (ort + LibRaw builds) +
CLIP model ~0.6 GB + ORT ~30 MB ≈ **15–17 GB**. OK, but clearing the `p1-check` cache after
the run is advised (owner decides; nothing is deleted automatically).

## 5. Downloads this plan needs (approval asked together with the plan)

- crates.io: `rawler` 0.8, `rsraw` 0.1.1 (builds bundled LibRaw C++; spikes only), `open_clip_inference` 0.5 + `ort` 2.0-rc (downloads ONNX Runtime binary ~30 MB from its release CDN at build time), `rusqlite` (bundled SQLite), `blake3`, `rayon`, `clap`, `serde`/`serde_json`, `image`/`jpeg-encoder`, `kamadak-exif`.
- CLIP ONNX weights for one ViT-B-32 checkpoint from Hugging Face (~350–600 MB); exact repo + licence named in `docs/spikes.md` before download.

## 6. Things in the spec that look off (flagging, not changing)

1. `research/editing-presets.md` header still says the app is **MIT** and decodes with **LibRaw**; the spec decided GPL-3.0 and `rawler`-first. Doc-only fix; harmless, but worth correcting.
2. §5 P1 scope row omits `edit set`, but the P1 exit criterion uses it. Plan includes a minimal `edit set` (3 keys).
3. P0's "300 previews" / "`cryptcheck` on 300 files" presumes the owner supplies a 300-file shoot that is **also already on `hetzner-crypt:`**. If it isn't, I'll time cryptcheck on whatever count exists and record the count (I won't upload test files without a yes).
4. `hetzner-crypt:` sits on SFTP: hash support depends on the Storage Box allowing `md5sum`/`sha1sum` over SSH. If not, §3c means free-card would refuse for that remote; P0 will tell.
