# P0 spikes: results (measured 2026-11-26)

- **Machine:** Apple M1 Pro, 16 GB RAM, macOS (Darwin 25.5).
- **Build:** release builds. Core uses Rust 1.90. `spikes/` is pinned to 1.95 because `ort` needs ≥1.92.
- **Samples:** 259 ARWs (+259 camera JPGs) from the owner's 12–13 Sep 2026 shoot, copied read-only from the card into `samples/` (gitignored).
- **The 5 decoder test files** were picked from EXIF to vary the conditions:

  | File | Shot |
  |---|---|
  | DSC01664 | ISO 2000, 1/30 s, portrait orientation, overcast sky |
  | DSC01408 | 1/4000 s, bright sky |
  | DSC01415 | portrait orientation, ISO 100 |
  | DSC01465 | 210 mm |
  | DSC01544 | normal daylight |

- **Timings** are wall clock, median of 3 runs per file. The numbers are noisy (±50% between runs), because the machine was also running other work.

## Decision

- **Decoder: `rawler` 0.8.0.** It decoded all 5 files and is faster than LibRaw at full size (median ≈1.1 s vs ≈1.9 s per photo). Its colour matches the camera JPEG in hue. It is pure Rust, so there is no C++ toolchain. LibRaw via `rsraw` stays as the fallback.
- **CLIP model:** `laion/CLIP-ViT-B-32-laion2B-s34B-b79K`. Its model-card licence is **MIT** (Hugging Face tag `license:mit`, checked 2026-11-26). I converted it locally to ONNX with the crate's `pull_onnx.py`.
  - The ready-made ONNX models from the crate author (`RuteNL/MobileCLIP2-*`) are **`apple-amlr`**, Apple's research-only licence. That rules them out under §5a #6.

## S1: what `rawler` returns

- `raw_image()` returns the **Bayer mosaic**: `cpp=1`, 6048×4024. Alongside it come metadata:
  - as-shot WB, e.g. `[2.70, 1.0, 1.84]`
  - black level 512 and white level 15360 (14-bit)
  - crop 6000×4000 at (12,12)
  - colour matrices
- `RawDevelop` has a built-in pipeline whose steps can be chosen: PPG demosaic, WB, camera→XYZ(D65)→sRGB primaries, crop, then sRGB gamma. **Leaving out the `SRgb` step gives linear f32 RGB** (6000×4000; values reach 1.86 after WB, so they are unclipped above 1.0). P1 therefore needs **no own demosaic or colour matrix**.
- **Orientation:** `rawimage.orientation` reports `Normal` even for the two portrait shots, although macOS (`mdls`) reads them as rotated. LibRaw rotates them correctly (4024×6024). **P1 must read EXIF orientation itself and rotate.**
- **Highlights:** rawler has no highlight *reconstruction*. After WB and matrix it applies a soft clip that keeps colour (`clip_euclidean_norm_avg`), so blown areas keep the WB tint of the unclipped channels and come out pinkish. P1 adds a fade-to-neutral near clip (`desaturate_highlights`). That fixed the overcast sky on DSC01664 and kept a sunlit kite (DSC01437) saturated. Proper reconstruction is still a P2 item. Pixels with any channel ≥ 0.999 after WB and matrix:

  | File | Clipped pixels |
  |---|---|
  | DSC01664 (overcast sky) | 34.7% |
  | DSC01408 | 0.44% |
  | DSC01415 | 0.27% |
  | DSC01465, DSC01544 | 0% |

  LibRaw with `highlight=2` (blend) reported 0% on all five, but it scales its output differently, so the two counts are not directly comparable.
- **Half-size path:** rawler has a superpixel demosaic in its source, but `RawDevelop` gives no switch for it. If needed, P1 can do its own 2×2 binning of the mosaic. LibRaw `half_size`: 3012×2012 in a median of ≈350 ms.

## S2: embedded JPEG

- Every file has an embedded preview of **1616×1080** (about 390–680 KB). LibRaw also lists a 160×120 thumbnail.
- Extraction takes 17–108 ms with rawler (it decodes the JPEG) and 0–4 ms with LibRaw (raw bytes only).
- 1616×1080 is about 27% of the sensor width, which is **too small for a 100% focus check**. The cull grid and CLIP use the preview; zooming to 100% needs a half-size or full decode (§6 risk confirmed).

## S1/S3: decode timings and colour (ms, median of 3)

| File | rawler decode | rawler linear develop | rawler total | LibRaw full (AHD, 16-bit) | LibRaw half_size | JPEG encode (`image` crate, 24 MP) |
|---|---|---|---|---|---|---|
| DSC01408 | 192 | 1591 | ~1783 | 2682 | 292 | 1224 |
| DSC01415 | 121 | 1128 | ~1249 | 1869 | 353 | 1417 |
| DSC01465 | 80 | 651 | ~731 | 1717 | 540 | 768 |
| DSC01544 | 55 | 1035 | ~1090 | 1745 | 280 | 861 |
| DSC01664 | 116 | 800 | ~916 | 2318 | 459 | 2992 |

- **Peak memory:** the spike peaked at about 1.4 GB per process, but that included its own extra buffers. The real P1 pipeline (`/usr/bin/time -l`) peaked at **2.2 GB for `export --jobs 3`**, about 0.7 GB per photo in flight. Export defaults to 3 jobs.
- **JPEG encoding:** the `image` crate takes 0.8–3 s for a full-size JPEG. That is as slow as the decode, so P1 should try a faster encoder (`jpeg-encoder` or `turbojpeg`).
- **Colour:** I compared rawler's develop (linear, then sRGB gamma, no tone curve) with the camera JPEG for DSC01664 and DSC01415. Hues, skin and sky match. The rawler version is flatter and darker, as expected without a tone curve. P1's exposure normalisation and sigmoid curve cover this.
- **Projection for P1:** 259 photos × (≈1.1 s develop + ≈1 s JPEG) ≈ 9 min on one core, so with 3 workers I estimated **≈3–4 min**. **Measured: 390 s (6.5 min)** with `jobs=3` and the `jpeg-encoder` crate (`docs/p1-exit-check.md`). Encoding and the per-pixel passes cost more than the projection assumed.

## S4: LibRaw fallback (`rsraw` 0.1.1)

- It builds LibRaw from C++ through `cc`, with no system library needed.
- Its safe wrappers only cover `half_size`, `use_camera_wb` and `use_camera_matrix`. Every other `libraw_data_t.params` field is reachable through `AsMut`: `gamm`, `no_auto_bright`, `highlight`, `output_color`, `user_qual` and `user_mul` all worked in the spike. That answers the open question in §8.
- It is slower than rawler at full size, but it rotates portrait shots, has highlight modes, and its half-size path is fast.

## S5: CLIP via ONNX Runtime (`open_clip_inference` 0.5 / `ort` 2.0-rc.15)

The run covered **259** embedded previews with a 10-label zero-shot set (sunset, snow, night city, portrait of people, landscape, indoor room, beach, forest, street, food). It used CPU only, with no CoreML.

| Measure | Value |
|---|---|
| Model files (fp32) | visual 351 MB + text 254 MB + tokenizer 2 MB = **≈607 MB** |
| ONNX Runtime | linked statically into the binary (the spike binary is 43 MB including rawler); no separate dylib |
| Model load, cold | 16.3 s |
| Text embedding, 10 prompts, first call | 6.5 s |
| Preview extraction, all 259 | 10.5 s |
| Image embedding | p50 **147 ms**, p95 262 ms, total 44 s |
| End to end for the shoot | **≈77 s** |

- **Quality spot check:** the shoot is a kite festival. The top-1 counts were landscape 77, portrait 71, street 60, indoor 16, snow 12, beach 10.
  - The **"snow" tags are false positives**: kites against a blue sky.
  - The "beach" tags are wrong too: a crowd on a field.
  - Forcing a single top-1 answer from a closed list produces confident nonsense. **P3 needs a score threshold plus an "other" or "none" outcome**, and the labels should be tuned on real shoots.
- **Next for P3:** try int8 quantisation or fp16 to shrink the 607 MB, try a CoreML execution provider for speed, and check MIT-licensed alternatives.

## S6: `rclone cryptcheck` on `hetzner-crypt:`

- `hetzner-crypt:` is crypt over `hetzner_backup:encrypted`, which is **SFTP**. `rclone backend features` reports hashes **md5 and sha1**, so the Storage Box runs the hash commands and **cryptcheck works**.
- Run: `rclone cryptcheck samples/shoot-2026-09-12 hetzner-crypt:DSLR --one-way --checkers 8 --include "*.ARW"`. This is read-only: no upload and no delete.
- Result: **259 matching files, 0 differences, in 51 s** (≈0.2 s per file).
- So under the free-card rule (§3c), this remote can be hash-verified. 51 s per shoot is fine to run in the background.

## Things the spec should know

1. **The P1 pipeline must handle EXIF orientation**, because rawler doesn't.
2. Export parallelism needs a memory cap.
3. The cull view can't use the embedded preview for 100% zoom.
4. The fast pre-converted CLIP models are not MIT-licensed. The MIT model is about 607 MB, so the opt-in download (§5a #6) matters.
5. **The auto-exposure cap** (p99.5 of unclipped pixels ≤ 1.0, from the research doc) means a frame with bright sky can only be darkened, never lifted: DSC01664 got +0.04 EV. That follows the rule as written. P3 should decide whether to relax it, for example by letting the sigmoid handle the overshoot.
6. **Import:** ARW file sizes repeat often (69 of 259 sizes occur more than once), so the "name + size" quick check from §5a #2 is not enough by itself. Import hashes whenever the source path differs from the indexed one.

## S7: AF focus location in A6100 maker notes (added for SPEC §3e)

Checked with exiftool 2026-11-26 on all 259 ARWs. **Yes:** the Sony maker note tag `FocusLocation` (0x2027) is present in every file. It holds `width height x y` in sensor pixels, e.g. `6000 4000 3000 2000`.

- Related tags are also present: `AFAreaMode`, `FocusMode`, `AFTracking` and `FocalPlaneAFPointsUsed`.
- Across this shoot:

  | AF area mode | Files | Off-centre focus locations |
  |---|---|---|
  | Multi | 109 | 68 |
  | Face Tracking / Tracking | 121 | all |
  | Flexible Spot | 3 | all |
  | Manual focus | 8 | none (always reports centre) |

- **Caveat:** when the location equals the frame centre in Manual or Multi mode, it means "no specific point", not "focused on the centre". §3e must ignore it in that case.
- `AFTracking` says when face tracking was active: 88 files with "Face tracking" and 33 with "Lock On AF".
- rawler 0.8 does not expose Sony maker-note AF tags. P4 must read tag 0x2027 itself; using exiftool would add a Perl dependency.

## Re-running

```bash
cargo run --release --manifest-path spikes/Cargo.toml --bin rawflow-spikes -- samples/p0-5 out/p0-rawler
cargo run --release --manifest-path spikes/Cargo.toml --bin libraw -- samples/p0-5
cargo run --release --manifest-path spikes/Cargo.toml --bin clip -- samples/shoot-2026-09-12 laion/CLIP-ViT-B-32-laion2B-s34B-b79K
```

The CLIP model must first be converted with `uv run pull_onnx.py --id laion/CLIP-ViT-B-32-laion2B-s34B-b79K` from the `open_clip_inference` crate. That writes it to `~/.cache/open_clip_rs/`.
