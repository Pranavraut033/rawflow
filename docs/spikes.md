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

## v2 Phase 0 — K1: preview latency, CPU vs `wgpu` (2026-12-07)

Code: `spikes/src/bin/k1.rs`. Raw results: `spikes/out/k1.json` (not committed). Machine: Apple M1 Pro, Metal,
`wgpu` 31.0.1, 8 rayon threads, release build. **First table: synthetic input**, 1600×1067 linear RGB (gradients,
noise, hard edges). A real-photo run follows below.

Chain, identical maths in both implementations: exposure → bilateral noise reduction (5×5, sigma 1.5 px, range sigma
0.1 on luma) → unsharp mask (Gaussian sigma 1.0, 7 taps, amount 0.6) → 1024-entry tone-curve LUT → sRGB → 8 bit.
One slider step = a new exposure value and the full chain, no cached stage. 100 steps after 5 warm-ups. The GPU time
includes waiting until the GPU has finished the work (`on_submitted_work_done` + `poll(wait)`), not only the submit.

| ms per slider step | min | median | p95 | max |
|---|---|---|---|---|
| CPU (Rust + rayon, f32) | 74.79 | 103.72 | **137.84** | 204.91 |
| GPU render (`rgba16float` intermediates) | 2.76 | 4.35 | **6.66** | 7.67 |
| GPU render + readback to a `Vec<u8>` | 3.09 | 4.87 | **8.15** | 21.86 |
| GPU render (`rgba32float` intermediates) | 3.49 | 4.17 | 4.81 | 6.11 |

One-off GPU setup (adapter, device, pipelines, source upload): 134.7 ms.

**Target p95 ≤ 50 ms: the GPU path meets it (6.66 ms; 8.15 ms with readback). The CPU path misses it (137.84 ms).**

GPU vs CPU difference on the 8-bit output, R, G and B of every pixel, at exposure −1, 0 and +1 EV (15,364,800 values):

| Intermediate format | max | mean | values differing by 1 | by 2 or more |
|---|---|---|---|---|
| `rgba16float` | 1 | 0.0577 | 887,096 (5.8 %) | 0 |
| `rgba32float` | 1 | 0.0000182 | 280 | 0 |

**Repeated on a real photo** (`DSC02341.ARW`, Sony A6100, from `RAWFLOW_SAMPLES`, box-downscaled to 1600×1067; raw
results `spikes/out/k1-real.json`; the synthetic run is kept as `k1-synthetic.json`):

| ms per slider step, real photo | min | median | p95 | max |
|---|---|---|---|---|
| CPU (Rust + rayon, f32) | 68.71 | 93.05 | **141.79** | 347.85 |
| GPU render (`rgba16float`) | 2.55 | 3.63 | **5.20** | 6.26 |
| GPU render + readback | 3.08 | 4.63 | **6.00** | 7.64 |
| GPU render (`rgba32float`) | 3.32 | 4.69 | 6.66 | 77.75 |

GPU vs CPU on the real photo: `rgba16float` max 1, mean 0.0325, 500,023 values (3.3 %) differ by 1; `rgba32float`
max 1, 127 values differ by 1; none by 2 or more. GPU setup 118.8 ms. The 77.75 ms and 347.85 ms maxima are single
outliers (three sheet workers were running on the machine during this run); they are kept. Same conclusion: the
GPU path meets the target, the CPU path does not.

Limits of these numbers:
- Four stand-in steps, not the v2 pipeline; one real photo. The real preview has more steps (HSL, clarity, LUT,
  geometry) and S02's real kernels.
- The CPU chain computes both `exp()` terms per tap, as the shader does, with no precomputed weight table and no
  reduced-resolution drag mode. It is a floor for what a CPU fallback offers, not a tuned figure.
- The 21.86 ms readback maximum is one outlier in 100 steps; it is kept.

Licences read in the crate files under `~/.cargo/registry/src/`: `wgpu` 31.0.1 MIT OR Apache-2.0 (`LICENSE.MIT`,
`LICENSE.APACHE`); `rayon` 1.12.0, `pollster` 1.0.3, `serde_json` MIT OR Apache-2.0; `bytemuck` 1.25.2 Zlib OR
Apache-2.0 OR MIT. All fit GPL-3.0-or-later. This closes the "Assumed" row for `wgpu` in the blueprint §7 table.

`wgpu` 31 API facts that differ from older examples (for S03): `request_adapter`/`request_device` return `Result`;
`device.poll(PollType::wait_indefinitely())`; `get_current_texture()` returns an enum; presenting is
`queue.present(frame)`; on macOS `create_surface` must run on the main thread.

## v2 Phase 0 — K2: getting the preview on screen in Tauri 2 (2026-12-07)

Code: `spikes/k2/` (own crate; static HTML, no npm). Raw results: `spikes/out/k2.json`. Tauri 2.13.0, wry 0.58.2,
`wgpu` 31.0.1, same machine. Tauri and tauri-build: Apache-2.0 OR MIT (licence files read).

**(a) `wgpu` surface on the Tauri window, webview on top.** The surface was created from the window's handle without
error (`Bgra8UnormSrgb`, 3024×1768 physical; the requested 1700×1200 logical window was clamped to the screen).
100 frames presented, each a full-screen blit of a 1600×1067 texture, present mode Fifo:

| ms per frame | min | median | p95 | max |
|---|---|---|---|---|
| `get_current_texture` → present → GPU done | 2.52 | 8.33 | 8.86 | 17.10 |

The median equals one 120 Hz refresh interval, so this measures vsync pacing, not cost. The webview still answered an
IPC call after the 100 frames. Config used for a transparent webview: `app.macOSPrivateApi = true`, window
`transparent = true`, cargo feature `tauri/macos-private-api`, page CSS `background: transparent`.
**Not confirmed: whether the surface is actually visible under the HTML.** No agent judged that. The owner checks by eye:

```bash
cargo run --release --manifest-path spikes/k2/Cargo.toml -- surface-hold
```

A coloured pattern behind the text "K2 overlay" means yes. `macOSPrivateApi` enables a private macOS API. Whether that blocks Mac App Store distribution was not checked
at a primary source (Tauri's config docs carry an App Store warning only for a different option); S03 and S09 must
verify it before choosing this route.

**(b) 1600×1067 RGBA8 buffer (6.8 MB) from Rust to a webview `<canvas>`** with `putImageData`, 100 frames after 5 warm-ups:

| ms per frame | fetch: min / median / p95 / max | fetch + draw + next animation frame: min / median / p95 / max |
|---|---|---|
| raw IPC response (`tauri::ipc::Response` → `ArrayBuffer`) | 2 / 3 / 3 / 11 | 12 / 16 / 17 / 18 |
| custom URI protocol (`fetch().arrayBuffer()`) | 2 / 2 / 3 / 3 | 15 / 17 / 17 / 18 |

The webview's `performance.now()` is rounded to whole milliseconds, so these are ±1 ms. The total is dominated by
waiting for the next animation frame. Both transports work.

**Reading for S03 (to decide there, not here):** GPU render + readback (p95 8.15 ms) plus the buffer route (p95
17 ms including the frame wait) is about 25 ms per slider step, inside the 50 ms target, with no private API and
no reliance on a surface under the webview. Route (a) is faster on paper but its visibility is unconfirmed.

Re-run:

```bash
cargo run --release --manifest-path spikes/Cargo.toml --bin k1
```

```bash
cargo run --release --manifest-path spikes/k2/Cargo.toml -- buffer
```

With real photos: set `RAWFLOW_SAMPLES=<folder of ARW files>` before the K1 command.
