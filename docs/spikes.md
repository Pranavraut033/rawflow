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

### Phase 1: the real preview engine, beside K1 (2026-12-08)

Engine only (`rawflow_core::preview::Engine`, the full v1 chain through `to_v1`, S03 drag mode off), release build,
Apple M1 Pro (Metal), `DSC02341.ARW`, view Fit 1600×1067, 50 Exposure steps, no app window. `Frame.ms` is the
engine's time from entering `render` to the RGBA bytes being ready. Two runs are kept as measured; the second is
after the review fixes (texture caching, per-session embedded preview).

| run | backend | Frame.ms p50 | p95 | open → embedded preview | open → first real frame |
|---|---|---|---|---|---|
| 1 | GPU | 8.61 | 10.94 | 208.2 ms | 536.0 ms |
| 1 | CPU | 37.55 | 58.49 | 20.5 ms | 446.4 ms |
| 2 | GPU | 9.32 | 10.48 | 528.1 ms | 558.4 ms |
| 2 | CPU | 29.12 | 45.50 | 368.3 ms | 394.3 ms |

- Slider step target p95 ≤ 50 ms (goal ≤ 16 ms): GPU meets both; CPU meets the target in run 2 (45.50) but not in
  run 1 (58.49), and misses the goal.
- S11 row 3, open → first image ≤ 110 ms: **missed** for the embedded preview (368–528 ms in run 2), because the
  session id, and with it the embedded preview, arrives only after the full RAW decode (STATE.md entry 34). The app
  shows the base thumbnail at once on a hashed photo (S03-A26), which is not timed here.
- **In-app slider → screen latency is not measured yet.** The app has a readout (help line, with `?perf` in the URL
  or in a dev build: "Slider → screen p50 / p95"); it needs the real window, so it is an owner task (STATE.md).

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

## v2 Phase 1 — v1 cull/auto-look baseline (2026-12-08)

Frozen v1 binary `/Volumes/ExtSSD/rawflow/v1-bin/rawflow` (not rebuilt), the 124 ARW of `/Volumes/ExtSSD/rawflow/samples-sep`
(S11 §7 item 3). Source folder before and after: 124 ARW, 127 files, 3,028,044 KB, same sizes and mtimes (read-only held).

Commands (all from the repo root; `D` = `RAWFLOW_DATA_DIR=/Volumes/ExtSSD/rawflow/spikes/baseline/data RAWFLOW_CACHE_DIR=/Volumes/ExtSSD/rawflow/spikes/baseline/cache`):

```bash
ln -s "$HOME/Library/Application Support/rawflow/models" /Volumes/ExtSSD/rawflow/spikes/baseline/data/models   # CLIP visible to the redirected data dir
D /Volumes/ExtSSD/rawflow/v1-bin/rawflow --shoot baseline import /Volumes/ExtSSD/rawflow/samples-sep
D /Volumes/ExtSSD/rawflow/v1-bin/rawflow --json --shoot baseline cull suggest
D /Volumes/ExtSSD/rawflow/v1-bin/rawflow --shoot baseline look auto
python3 spikes/baseline_compare.py        # the gate: prints the counts, exit 1 if either is below baseline - 1, exit 2 if an owner file changed
```

The script has the baseline (cull 48, look 107) hard-coded, reads the v1 looks from `spikes/baseline/v1-looks.json` (ids and preset ids only; created only when absent and the binary is the frozen v1 one), and verifies the owner files by SHA-256 (exit 2 on mismatch):
`cull-review-result.json` `9763d8e03d5e5342a3929271493f08492554dc9d511d34ca83a9a95f0579175b`, `tweak-review-result.json` `a2268cf4a89b337401b67c5684e792965f5317aeb6ac5f83ff0dceae8e9e7fca`, `tweak2-review-result.json` `ff6bf96ca5708435f5a00977160dda8c3df94c7414282f0ac1c841bcee7bf28a`. Re-run with the v1 binary after the change: PASS (48 / 107).

| Step | Wall time | Notes |
|---|---|---|
| import | 90.99 s | 124 imported, 3,100,537,856 bytes copied into the cache; max RSS 14.5 MB |
| `cull suggest` | 24.9 s | 124 measured; tags: ok 90, best_of_burst 10, blurry 16, eyes_closed 4, softer 4; max RSS 1.69 GB |
| `look auto` | 30.1 s | **ran with CLIP** (`scene_detection: true`); looks: vivid-landscape 51, muted-slide 35, warm-negative-400 24, true-natural 14 |

**Metric.** Owner files hold no preset names. Format: `cull-review-result.json` has `rejected` (list of ids; 94 of the shoot's 259), `reasons`;
`tweak-review-result.json` and `tweak2-review-result.json` have only `total`, `accepted` and `reasons` (id → reason tags).
- *Cull:* owner reject = id in `cull-review-result.json` `rejected`; every other photo = owner pick. v1 suggests reject = `suggestion.tag` in {`blurry`, `eyes_closed`, `softer`}. A photo agrees when both say reject or both say not.
- *Look-stability proxy (not the owner's look choice):* **the owner's actual look choice is not measurable from these files** (no preset names, no per-photo ✓/✗). The proxy: flagged = id has an entry in `tweak2-review-result.json` `reasons` (latest round); the v1 look per photo (`preset` id@version) is stored in `spikes/baseline/v1-looks.json`. A photo agrees when (flagged) == (its look differs from the stored v1 look). By construction the v1 build agrees on exactly the photos not flagged in tweak2 (124 − 17 = 107); a later build loses a point for changing a look the owner did not flag and gains one for changing a flagged look. It measures stability of looks the owner did not complain about, nothing more.
- Gate: later runs fail when either agreement count drops by more than 1 below the numbers below.

**Result (v1):** photos compared **124**; **cull agreement 48** (both reject 21, v1-only 3, owner-only 73; owner rejects 94, v1 suggests 24); **look-stability proxy 107** (17 flagged in tweak2, 45 in round 1, none outside the folder).
Caveats: the review files' `total`/`accepted`/`reasons` do not reconcile (tweak2: 123 − 108 = 15 but 17 ids have reasons; round 1: 201 − 163 = 38 but 45), so "flagged" = has reasons; tweak2 total is 123, not 124. Cull agreement is low because v1 `cull suggest` only suggests blur, bursts and closed eyes while the owner rejected on exposure, colour and framing too.

## v2 Phase 1 — K3 remaining: share-code size and QR scan (2026-12-08)

Code: `spikes/src/bin/k3.rs`; run: `cargo run --release --manifest-path spikes/Cargo.toml --bin k3 -- presets /Volumes/ExtSSD/rawflow/spikes/k3`. Images and `*.code.txt` are in `/Volumes/ExtSSD/rawflow/spikes/k3/` (not in the repo).

**(a) Payload.** Each of the 19 `presets/*.json` is migrated to schema 2 by S06 §3.2 (`adjust` → `look.ops` `basic`/`detail`/`effects`, `grain` → `effects.grain.amount`, `derived_from` → `{id:"",version:"",name,authors:[]}` with its licence, source and changes lines appended to `attribution.notes`, no `category`, so default `utility`), canonical minified (S06 §3.1 order, defaults omitted, every number printed as an f64), then `RF1.` + base64url(raw deflate level 9 + CRC-32 big endian). Each code was decoded back and compared. Three forms: *verbose* (as stored), *S06 as written* (`verified` false, no `verified_by`; notes and `trademark_note` kept), *dropped* (also no `notes`, `trademark_note`). Key order inside `derived_from` entries follows the master list (id, name, version), not S06's (id, version, name): same length, deflate size may differ by a few bytes. LUT presets are file-only in S06; measured anyway.

| Preset | File B | Verbose code chars | S06: JSON B / deflate+CRC B / code chars | Dropped: JSON B / deflate+CRC B / code chars | ≤ 2,331 |
|---|---|---|---|---|---|
| clean-bright | 919 | 636 | 712 / 452 / 607 | 452 / 288 / 388 | yes |
| cool-negative | 912 | 571 | 632 / 402 / 540 | 461 / 292 / 394 | yes |
| faded-retro | 916 | 595 | 666 / 418 / 562 | 495 / 311 / 419 | yes |
| film-grain-mono (LUT) | 1685 | 968 | 1141 / 638 / 855 | 847 / 497 / 667 | yes |
| film-soft-negative (LUT) | 1684 | 952 | 1140 / 627 / 840 | 846 / 484 / 650 | yes |
| film-vivid-slide (LUT) | 1680 | 952 | 1131 / 626 / 839 | 837 / 483 / 648 | yes |
| golden-hour-boost | 899 | 563 | 614 / 395 / 531 | 443 / 287 / 387 | yes |
| mono-classic | 851 | 555 | 616 / 394 / 530 | 445 / 284 / 383 | yes |
| mono-hicon-street | 878 | 592 | 653 / 421 / 566 | 482 / 311 / 419 | yes |
| moody-dark | 978 | 612 | 684 / 433 / 582 | 513 / 321 / 432 | yes |
| muted-slide | 1011 | 636 | 712 / 450 / 604 | 454 / 287 / 387 | yes |
| neon-coast | 1085 | 635 | 738 / 452 / 607 | 567 / 339 / 456 | yes |
| night-city | 915 | 591 | 659 / 415 / 558 | 488 / 304 / 410 | yes |
| street-mono-landscape (LUT) | 1406 | 740 | 951 / 496 / 666 | 829 / 441 / 592 | yes |
| street-mono-standard (LUT) | 1401 | 740 | 946 / 495 / 664 | 824 / 439 / 590 | yes |
| teal-amber | 1098 | 626 | 737 / 443 / 595 | 566 / 334 / 450 | yes |
| true-natural | 768 | 510 | 539 / 354 / 476 | 368 / 244 / 330 | yes |
| vivid-landscape | 935 | 568 | 636 / 401 / 539 | 465 / 291 / 392 | yes |
| warm-negative-400 | 1112 | 683 | 789 / 489 / 656 | 550 / 337 / 454 | yes |
| synthetic LEAN-v2, curves 2 decimals | – | 1650 | 2630 / 1191 / 1592 | 2245 / 970 / 1298 | yes |
| synthetic LEAN-v2, curves 3 decimals | – | 1715 | 2729 / 1239 / 1656 | 2344 / 1020 / 1364 | yes |
| synthetic WORST-v2, curves 4 decimals | – | 2055 | 3475 / 1493 / 1995 | 3090 / 1290 / 1724 | yes |
| synthetic WORST-v2, full-precision f64 | – | 2720 | 4695 / 1990 / 2658 | 4310 / 1780 / 2378 | **NO** (both forms) |

All 19 real presets are within the limit (longest real shareable: warm-negative-400, 656 characters S06 form). The worst-case v2 preset (all `basic` sliders, 8 hues × h/s/l, split tone, monochrome, four 16-point curves, detail, effects, 8 tags, 280-character description, two authors with four links each, two parents with authors, 300-character notes) is **my construction** and larger than the blueprint's 842-byte figure: 1,290 deflate bytes / 1,724 characters without notes. Curves at 4 decimals; the full-precision f64 variant (curve values like 0.06666666666666667) is an upper-bound stress, not what a UI writes, and exceeds 2,331 (2,378). The "LEAN" rows keep the same numbers with short strings; (no `links`, no description or tags, no lineage authors) even with 2-decimal curves they are 970 bytes, so I could not reproduce the blueprint's 842 without removing numeric content. Reading: precision of curve values is the main risk; S06 should round curve points to ≤ 4 (better 3) decimals before sharing.

**(b) QR images** (byte mode, EC level M, smallest version; PNG 1080 px square, module = floor(1080/(modules+8)); phone = that PNG centred in a 1170×2532 white canvas; social = JPEG quality 70 at 1080 px, and Lanczos3-resized to 640 px then JPEG 70). `rqrr` decode, machine check only; PNG/phone are decoded from the in-memory raster that was written, JPEGs from the decoded file bytes.

| Code (chars, QR version) | qr.png | phone.png | social 1080 | social 640 |
|---|---|---|---|---|
| `c850`: film-grain-mono S06 form, 855 chars (LUT preset, size test only), v23 | decodes | decodes | decodes | decodes |
| `longest`: warm-negative-400 S06 form, 656 chars, v20 | decodes | decodes | decodes | decodes |
| `lean`: LEAN-v2 curves 2 dec, dropped, 1,298 chars (970 B), v30 | decodes | decodes | decodes | **no grid found** |
| `worst`: WORST-v2 4 dec, dropped, 1,724 chars (1,290 B), v35 | decodes | decodes | decodes | **grid found, no decode** |

"About 850 bytes" was read as a code of about 850 characters (`c850`); the blueprint's 842-byte deflate size is not reachable by my payloads (see above), so `lean` (970 B deflate) is the nearest deflate-size test. A 640 px-wide share of a 137+ module code fails on a machine decoder (3.5–4 px per module after resize). No phone camera was used.

**Licences** (read with `curl` at each repository, 2026-12-08): `qrcode` 0.15.0 `MIT OR Apache-2.0` (Cargo.toml; `LICENSE-MIT.txt` "Copyright (c) 2016 kennytm", MIT text); `rqrr` 0.11.0 `(MIT OR Apache-2.0) AND ISC` (Cargo.toml; `LICENSE-MIT` "Copyright 2019 Moritz Wanzenböck", `LICENSE-ISC` quirc, Daniel Beer, ISC text); `flate2` 1.1.11 `MIT OR Apache-2.0` (Cargo.toml; LICENSE-MIT "Copyright (c) 2014-2026 Alex Crichton"); `base64` 0.23.1 `MIT OR Apache-2.0` (Cargo.toml; LICENSE-MIT "Copyright (c) 2025 Alice Maz, Marshall Pierce"); `crc32fast` 1.5.6 `MIT OR Apache-2.0` (Cargo.toml; LICENSE-MIT "Copyright (c) 2018 Sam Rijs, Alex Crichton and contributors"). URLs: `https://raw.githubusercontent.com/{kennytm/qrcode-rust/master/Cargo.toml, WanzenBug/rqrr/master/{Cargo.toml,LICENSE-MIT,LICENSE-ISC}, rust-lang/flate2-rs/main/Cargo.toml, marshallpierce/rust-base64/master/Cargo.toml, srijs/rust-crc32fast/master/Cargo.toml}`. All MIT, Apache-2.0 or ISC: compatible with GPL-3.0. Not read: rqrr's new transitive crates `g2p`, `g2gen`, `g2poly`, `lru`.

**(c) Owner task: phone scan.** Files are in `/Volumes/ExtSSD/rawflow/spikes/k3/`. On the Mac open `lean-phone.png`, `worst-phone.png`, `c850-phone.png`, `longest-phone.png` full screen (Preview), one at a time (send to the phone with AirDrop and open in Photos full screen for a second pass). Scan with the iPhone Camera app and, if you have one, a second scanner app. For each of the four: write down whether it scanned, how many seconds, the device and app, and whether the text it shows starts `RF1.`. Then repeat with `*-social1080.jpg` and `*-social640.jpg` (these stand for a screenshot sent through a chat app) and write down which fail. Pass: `longest` and `c850` scan from the phone screen image; `worst` and `lean` scan or you accept limiting codes. A failure reopens only S06 (round curve points, or QR only for short codes and a file for the rest).

## v2 Phase 1 — K6: upscale models (2026-12-08)

Code: `spikes/src/bin/k6.rs` (build with feature `coreml` on for the CoreML rows; the CPU rows were built without it), `spikes/k6/prep.py`. Photo: camera JPEG `DSC02341.JPG` (6000×4000 = 24.0 MP) from `/Volumes/ExtSSD/rawflow/samples`, linked read-only into `/Volumes/ExtSSD/rawflow/spikes/k6/`. `ort` =2.0.0-rc.15, M1 Pro, `/usr/bin/time -l`. Pipeline: tiles with overlap, linear feathered blend over the overlap, written band by band (no 384 MP buffer; the peak includes a float band of 0.2 GB at 128 px tiles). Wall time covers the tile loop; model load is listed separately.

**Official ONNX:** none. Real-ESRGAN (xinntao) publishes `.pth` and ncnn files only; SwinIR and Swin2SR publish `.pth`. `torch` is not installed here (`import torch` fails), so no local conversion; nothing large was installed (a conversion would need torch + the repos, several GB; not attempted).

| Role | Model file | Size | SHA-256 | Source URL |
|---|---|---|---|---|
| Fast | `real_esrgan_general_x4v3.onnx` + `.data` (zip `real_esrgan_general_x4v3-onnx-float.zip`, 4,541,756 B) | 165,681 + 4,836,096 B | onnx `604aa55f73e84ffc2e423289c5e3973478476a67c8bf0b6ac85d8ed1958dd35e`, data `512d0ec9940c2e9d85d27f2952f12a0b77b7841dc22df4ce9f3ea458bc98f37f`, zip `b9201fd659b77335fcd746bde63d30a989c86a6f479744127a7678df806682c5` | `https://qaihub-public-assets.s3.us-west-2.amazonaws.com/qai-hub-models/models/real_esrgan_general_x4v3/releases/v0.68.0/real_esrgan_general_x4v3-onnx-float.zip` (listed in `https://huggingface.co/qualcomm/Real-ESRGAN-General-x4v3/raw/main/release_assets.json`) |
| Detailed | `real_esrgan_x4plus.onnx` + `.data` (zip 62,176,233 B) | 3,318,007 + 66,737,664 B | onnx `880d0e5c6c805f4ea9b46603aa765c54b510990cb5377597fd0be414ed5fc16b`, data `28fada125730d3c87d504d48dd8332837f65811ec431a570ea4919ba3eee3287`, zip `c3fa2805b924272fc881de98cfbbeb343e9d1192fa93f2b1dfe8753b9ab65018` | `https://qaihub-public-assets.s3.us-west-2.amazonaws.com/qai-hub-models/models/real_esrgan_x4plus/releases/v0.68.0/real_esrgan_x4plus-onnx-float.zip` |
| Faithful | `swin2sr-realworld-x4-64-bsrgan-psnr.onnx` (Xenova conversion of `caidas/swin2SR-realworld-sr-x4-64-bsrgan-psnr`) | 52,772,645 B | `f496dc73dcc01d778b1a12eb4c4038d6b27cd1c0b5bcd4258455ed6d7816c835` | `https://huggingface.co/Xenova/swin2SR-realworld-sr-x4-64-bsrgan-psnr/resolve/main/onnx/model.onnx` |

**Licences (read at source).**
- Fast and Detailed weights/code: Real-ESRGAN `https://raw.githubusercontent.com/xinntao/Real-ESRGAN/master/LICENSE` is "BSD 3-Clause License, Copyright (c) 2021, Xintao Wang" (redistribution of binary form must reproduce the notice; no endorsement). The third-party ONNX conversions are Qualcomm's: their Hugging Face cards (`https://huggingface.co/qualcomm/Real-ESRGAN-General-x4v3/raw/main/README.md`, same for `Real-ESRGAN-x4plus`) carry `license: bsd-3-clause`, and their `LICENSE` file reads: "The license of the original trained model can be found at https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE." So both licences allow offering a download link; compatible with GPL-3.0. Round 2: Real-ESRGAN's README (`https://raw.githubusercontent.com/xinntao/Real-ESRGAN/master/README.md`) makes **no statement about the weights' or training data's terms** (only "trained with pure synthetic data" and the repo licence badge), and the Qualcomm zips contain no licence file (entries: `metadata.json`, `.onnx`, `.data`). So the weights/training-data terms are **not established**; BSD-3-Clause is the repo and card licence only.
- Runtime: `ort` `v2.0.0-rc.15` `LICENSE-MIT` (`https://raw.githubusercontent.com/pykeio/ort/v2.0.0-rc.15/LICENSE-MIT`): "MIT License, Copyright (c) 2023-2026 pyke.io, Copyright (c) 2020 Nicolas Bigaouette" (only the MIT file was read; the crate is declared dual-licensed, not re-checked). ONNX Runtime (`https://raw.githubusercontent.com/microsoft/onnxruntime/main/LICENSE`): "MIT License, Copyright (c) Microsoft Corporation". The prebuilt ONNX Runtime binary that `ort` downloads was not inspected; its third-party notices were not read. MIT is compatible with GPL-3.0.
- Faithful: Swin2SR code `https://raw.githubusercontent.com/mv-lab/swin2sr/main/LICENSE` is Apache-2.0 (the same text was returned for SwinIR, JingyunLiang/SwinIR, "Copyright [2021] [SwinIR Authors]"); the weights' card `https://huggingface.co/caidas/swin2SR-realworld-sr-x4-64-bsrgan-psnr/raw/main/README.md` says `license: apache-2.0`. **The Xenova ONNX repo's own card has no licence field** (only `base_model`), so by the rule in the brief it does not yet count as an allowed third-party conversion; Apache-2.0 would let us convert ourselves (needs torch).

**Measurements** (24 MP, 4×, overlap = 16 px at 128 px tiles; **the Qualcomm ONNX files have a fixed 128×128 input (output 512×512), so S12's 256 px tiles are not possible with them**; 1,944 tiles per photo):

| Model, EP | Run | Time at 24 MP | Max RSS / peak footprint | Per tile (model) | Load |
|---|---|---|---|---|---|
| general-x4v3, CPU only (`--no-default-features`) | full, round 2 | **25.2 s** (28.4 s process: user 7.58 s, sys 1.51 s) | 462 MB / 439 MB | mean 10.7 ms | ~1 s |
| general-x4v3, CoreML (default features) | full, round 2 | **24.4 s** (27.5 s process: user 7.54 s, sys 1.38 s) | 457 MB / 434 MB | mean 10.6 ms | ~1 s |
| x4plus, CPU only (`--no-default-features`) | full, round 2 | **118.2 s** (123.8 s process: user 4.46 s, sys 1.07 s) | 662 MB / 739 MB | mean 58.7 ms | 4.7 s |
| x4plus, CoreML (default features) | full, round 2 | **118.6 s** (123.7 s process: user 4.42 s, sys 1.07 s) | 724 MB / 701 MB | mean 58.8 ms | ~4 s |
| *round 1, same models* | CPU full: 31.5 s / 119.6 s; CoreML 36-tile samples: ≈ 26 s / ≈ 118 s extrapolated | RSS 415 MB, 579 MB (full); **sample runs 457 MB, 725 MB: sample, not comparable** | | | |
| Swin2SR (Xenova), CPU | **crashed** | not measured | 4.9–5.8 GB max RSS, ~24–26 GB peak footprint before the process was killed (`signal: Invalid argument`) | – | 15–34 s |

Round-2 commands (repo root; background; exact):
`CARGO_TARGET_DIR=/Volumes/ExtSSD/rawflow/target/spikes cargo build --release --manifest-path spikes/Cargo.toml --bin k6 --no-default-features` then `/usr/bin/time -l /Volumes/ExtSSD/rawflow/target/spikes/release/k6 <onnx> cpu 128 16 /Volumes/ExtSSD/rawflow/spikes/k6/DSC02341.JPG /Volumes/ExtSSD/rawflow/spikes/k6/r2-<model>-cpu full`; and `... cargo build --release --manifest-path spikes/Cargo.toml --bin k6` (default = `coreml` on) then the same run with `coreml` in place of `cpu` and prefix `r2-<model>-coreml`. `<onnx>` is the `.onnx` path of each zip under `/Volumes/ExtSSD/rawflow/models/`. The CPU-only binary cannot register CoreML (it panics if asked), so those rows are the CPU provider alone.
CoreML timings equal CPU-only timings within noise, and instructions retired match (97.2 G vs 96.5 G for general-x4v3), so the CoreML provider evidently did not take the graph (no ORT log checked). The re-measure confirms the odd CPU profile on the CPU-only build too: user time is 7.6 s of 28 s wall (4.5 s of 124 s for x4plus), and cycles elapsed / wall ≈ 1 GHz, i.e. the cores are mostly idle while the model runs. I do not know where the work runs (a matrix unit used by the CPU provider's kernels is a guess, not verified); the wall times are real measurements, but "CPU-bound" should not be assumed. Round 1 and round 2 CPU-only builds differ by about 20 % for general-x4v3 (31.5 s vs 25.2 s): run-to-run noise on this machine. Swin2SR: ONNX has dynamic H/W (`pixel_values` [-1,-1,-1,-1]); at 256 px tiles (3×3 sample) and at 128 px tiles (2×2 sample) the first run exhausted memory and was killed, two attempts, so no time or memory figure; likely the exported graph materialises huge attention buffers; needs a fixed-shape smaller-tile export or a different export, not tried. Peak for a real 384 MP RGB8 output file buffer would add 1.15 GB.

Output crops for the owner (1024×1024 output px, centre of the processed region, JPEG 92; no visual judgement made): `/Volumes/ExtSSD/rawflow/spikes/k6/x4v3-cpu-crop.jpg`, `x4plus-cpu-crop.jpg` (full runs), `x4v3-coreml-crop.jpg`, `x4plus-coreml-crop.jpg` (sample regions), plus `test-x4v3-crop.jpg`, `test-x4plus-crop.jpg` (early tests). None for Swin2SR.

**Role table**

| Role | Model | Status |
|---|---|---|
| Standard | Lanczos + sharpen | no model |
| Fast | Real-ESRGAN general-x4v3 (Qualcomm ONNX) | **licence pending: weights/training-data terms not read** (repo and card say BSD-3-Clause); runs, 128 px tiles |
| Detailed | Real-ESRGAN x4plus (Qualcomm ONNX) | **licence pending: weights/training-data terms not read**; runs, 128 px tiles |
| Faithful | Swin2SR real-world x4 | **none yet**: ONNX exists (Xenova, licence not stated) but did not run in 24 GB; SwinIR has `.pth` only |

S12 must change "256 px tiles" to the model's fixed tile (128 px) for the Real-ESRGAN pair.

## v2 Phase 1 — K4: OneDrive hash check (owner task)

Cannot run here: no OneDrive remote exists and none may be created by the agent.

**Must prove:** `rclone check` verifies local ↔ OneDrive by QuickXorHash (blueprint §7 "`rclone check` verifies local ↔ OneDrive by QuickXorHash"; fallback `check --download`).
**Steps (owner):** 1. `rclone config`: new remote named `rawflow-k4-onedrive`, type `onedrive`, personal account; do not touch any existing remote. 2. `rclone backend features rawflow-k4-onedrive:` and write down whether `QuickXorHash` is in `Hashes`. 3. Make a test folder with exactly these 5 files: an empty file (0 bytes), 1 byte, 1 KB, 1 MB and 50 MB (random content), and run `rclone copy <folder> rawflow-k4-onedrive:rawflow-k4-test`. 4. `rclone check <folder> rawflow-k4-onedrive:rawflow-k4-test --one-way -v`. rclone's source (`fs/operations/check.go`) ends a check with the lines `0 differences found` and `5 matching files`, and adds `5 hashes could not be checked` **only when no common hash was usable (size-only comparison)**. A real hash check has no "hashes could not be checked" line. Copy the last lines of the log into the result. 5. Change one byte in a local copy of one file (keep its size), run `rclone check` again: it must print `1 differences found` and `<hash name> differ` for that file (not `sizes differ`). 6. `rclone check ... --download` on the unchanged folder: pass = `0 differences found`, `5 matching files`, no error lines; on the changed copy pass = `contents differ` for that file and `1 differences found`. 7. `rclone purge rawflow-k4-onedrive:rawflow-k4-test` and `rclone config delete rawflow-k4-onedrive`.
**Pass:** step 2 lists QuickXorHash, step 4 reports `0 differences found` and `5 matching files` with no `hashes could not be checked` line, step 5 reports 1 difference, step 6 passes as stated. **Fail:** hash not listed or checks compare size only: only `--download` works. That reopens S07 only (verification cost for OneDrive, free-card rule).

## v2 Phase 1 — K5: sign-in with own client IDs (owner task)

Cannot run here: OAuth client apps are the owner's to create.

**Must prove:** (1) the Google scope `drive.file` avoids the 100-user cap and the unverified-app screen; (2) a Microsoft app works for personal accounts without publisher verification (blueprint §7 rows "`drive.file` avoids the 100-user cap and unverified screen" and "Microsoft app works for personal accounts without publisher verification").
**Steps (owner):** Google: 1. new Cloud project `rawflow-k5`; OAuth consent screen, External, add only the scope `https://www.googleapis.com/auth/drive.file`; publish to "In production" (not Testing). 2. OAuth client type Desktop. 3. `rclone config` new remote `rawflow-k5-gdrive` with that client id and secret, scope `drive.file`. 4. From a Google account that is not yours (a friend's, or a second account not listed as a test user) run `rclone lsd rawflow-k5-gdrive:` and upload one file. Write down whether an "unverified app" screen appears, the screen text, and whether sign-in completes. 5. Check the consent screen page for any user cap message. **Weak evidence:** one outside account cannot prove the absence of a 100-user cap (the cap only shows after 100 grants); this step shows only that the unverified screen is absent for one user, and Google's published policy for `drive.file` has to be read for the cap. 6. Teardown: delete the Google Cloud project `rawflow-k5` (this removes the consent screen and client), then `rclone config delete rawflow-k5-gdrive`. Microsoft: 1. Entra "App registrations", new app, supported accounts "Personal Microsoft accounts only" (or "any directory and personal"), redirect `http://localhost:53682/`, no publisher verification. 2. `rclone config` new remote `rawflow-k5-onedrive` with its client id. 3. Sign in with a personal Microsoft account that did not create the app; `rclone lsd rawflow-k5-onedrive:`. Write down any "unverified publisher" notice and whether it completes. 4. Teardown: delete the app registration in Entra, remove the app's access at https://account.live.com/consent/Manage, then `rclone config delete rawflow-k5-onedrive`.
**Pass:** Google sign-in for an outside account completes with no unverified-app block and no cap message; Microsoft sign-in completes (a notice is acceptable, a block is not). **Fail:** a block or cap appears. That reopens S07 only (sign-in route: bring-your-own client id).

## v2 Phase 2 — task one: per-stage timers and `export --jobs` sweep (2026-12-08)

Rule 0 of Phase 2: measure before changing anything. Machine: M1 Pro, 8 cores (6 performance + 2 efficiency), 16 GB.
Input: a temp copy of `/Volumes/ExtSSD/rawflow/samples-sep` (124 ARW, 3.1 GB) at `/Volumes/ExtSSD/rawflow/p2-sweep/src`,
imported once (82.05 s), every run restored from the same index snapshot. `rawflow export --out <dir> --jobs N`, full
size, JPEG q90. Binaries: `base` = release build of the tree before any Phase 2 change; `timers` = the same plus the
`RAWFLOW_TIMINGS` stage timers (`render::timing`). One run per row.

**Background load, not controlled:** during every run other processes on this Mac (a Backlot `esbuild` and three
playwright drivers, running for days) used about 3.6 cores together (`ps`, 170 % + 80 % + 69 % + 40 %). They were not
stopped (not ours). Treat differences under about 25 % between single runs as noise.

| Run | Binary | jobs | Timers | Wall (s) |
|---|---|---|---|---|
| base3 | base | 3 | off | 143.15 |
| off3 | timers | 3 | off | 180.85 |
| t1 | timers | 1 | on | 235.13 |
| t2 | timers | 2 | on | 179.27 |
| t3 | timers | 3 | on | 140.07 |
| t4 | timers | 4 | on | 133.29 |
| t5 | timers | 5 | on | 145.83 |
| t6 | timers | 6 | on | 164.44 |
| t7 | timers | 7 | on | 155.81 |
| t8 | timers | 8 | on | 190.90 |

Mean ms per photo and stage (124 photos each; with `jobs` > 1 photos overlap, so a stage's time includes waiting for
cores shared with the other photos in flight, and the sum exceeds wall / 124):

| jobs | decode | scene_linear | tone | display | geometry | resize | quantize | encode | sum |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 497 | 136 | 378 | 28 | 493 | 0 | 110 | 244 | 1886 |
| 2 | 797 | 178 | 470 | 65 | 792 | 0 | 156 | 403 | 2861 |
| 3 | 1188 | 249 | 468 | 66 | 800 | 0 | 139 | 447 | 3358 |
| 4 | 1444 | 435 | 588 | 195 | 922 | 0 | 164 | 516 | 4263 |
| 5 | 2297 | 549 | 796 | 221 | 1206 | 0 | 191 | 572 | 5831 |
| 6 | 3111 | 794 | 886 | 350 | 1627 | 0 | 320 | 774 | 7862 |
| 7 | 3765 | 877 | 1133 | 393 | 1433 | 0 | 270 | 833 | 8704 |
| 8 | 5294 | 1075 | 1455 | 700 | 2213 | 0 | 409 | 1013 | 12159 |

Stage boundaries (S11 §3.1): `decode` = rawler decode + demosaic; `scene_linear` = resolve, WB assist, auto EV, subject
mask and the scene-linear pass; `tone` = sigmoid + sRGB encode pass (timed runs split the fused stage 2/3 loop into two
passes; same bytes); `display` = LUT, grain, vignette; `geometry` = v1 8-bit lens + orientation + `apply_geometry`;
`resize` = 0 because full-size export does not resize; `quantize` = `quantize8`; `encode` = JPEG encode + EXIF +
write + rename.

**Bytes:** every JPEG of `off3`, `t1`, `t3` and `t8` is byte-identical to `base3` (SHA-256 of the sorted per-file
SHA-256 list). The timers change no output.

**Reading:** at `jobs` 1 a photo takes 1.9 s of which decode is 26 %, the v1 8-bit stage 5 (`geometry`) 26 %, tone 20 %
and encode 13 %; stage 5 is single-threaded today, which is why §3.6c item 5 (parallel float stage 5) is the largest
single target after decode. What the wall times support, given the noise above: `jobs` 1 and 2 are clearly slower
(235 s, 179 s); `jobs` 3, 4 and 5 are flat within noise (140, 133, 146 s); 6–8 are slower again (156–191 s), as
photos in flight only add contention and memory traffic once the per-photo passes already use the cores. That is
consistent with S08's default `min(4, cores/2)` = 4 on this Mac but does not single out 4. Owner task: re-run
`sweep.sh` on an idle machine.

**Noise check (re-run of the jobs-3 pair, same load):** base 149.58 s, timers off 156.68 s (first pair: 143.15 s and
180.85 s). The 26 % gap of the first pair did not repeat (4.7 % the second time); with the timers on, `t3` took
140.07 s. The timers' cost when off is one cached env check per photo and per region; no slowdown is claimed or ruled
out below the noise of this machine.

**§3.6c item 6 before-number (`look auto`, baseline binary, 124 photos, index restored from the snapshot):** 20.73 s
with CLIP scene tags, 13.96 s with `--no-clip` (rules only). One run each. Outputs kept beside the baseline binary
(`/Volumes/ExtSSD/rawflow/p2-baseline/lookauto-{clip,noclip}.json`) for the after-compare.

**§3.6c item 7 (LTO):** `CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1` and `…LTO=thin` both fail
to link `rawflow-cli`: undefined `___isPlatformVersionAtLeast`, referenced from `libort_sys` (`CoreMLVersion`,
`Execution::LoadModel`). No timing exists. Dropped (STATE entry 48).

### v2 Phase 2 — S02-A52: float stage 5 vs v1 8-bit stage 5 (measured 2026-12-08)

Old-vs-new absolute difference on the re-blessed goldens, 0–255 scale, per channel R, G, B:

| Golden | max | mean |
|---|---|---|
| `slider-straighten` (5° straighten, RAW chart) | 1, 1, 1 | 0.0498, 0.0450, 0.0481 |
| `nonraw_straighten` (non-RAW input) | 8, 5, 9 | 0.1992, 0.1796, 0.2389 |

No golden covers lens distortion, so no lens golden was re-blessed. Identity, rotate 90 and crop stay byte-equal to
`v1-hashes.json` on the float path (`s02_a2_v1_hashes_exact`).

Tables vs exact formulas (the `PIPELINE_VERSION` 4 default): largest difference on the golden `develop` frames is
0.005/255 (2.1e-5 float), at `sharpen_masking`; on the sample ARWs ≤ 0.004/255.

### v2 Phase 2 — §3.6c after-numbers (measured 2026-12-08)

Same input and method as "task one" above (124 ARW of the sweep copy, every run from the same index snapshot,
`export --out <dir> --jobs N`, full size, JPEG q90, one run per row). Binary: release build of the Phase 2 tree
(`PIPELINE_VERSION` 4, tables on). **Load was worse than for the before-numbers:** load average 14–26 during the
runs; other processes (esbuild, playwright drivers, an Android emulator, not ours) used about 7 cores. The
after-numbers are therefore, if anything, pessimistic; the noise note above (about 25 % between single runs) holds.

| Run | jobs | Timers | Wall (s) | Before (s) |
|---|---|---|---|---|
| p2t1 | 1 | on | 136.83 | 235.13 (t1) |
| p2t1b | 1 | on | 143.40 | |
| p2t3 | 3 | on | 105.76 | 140.07 (t3) |
| p2t3b | 3 | on | 109.34 | |
| p2off3 | 3 | off | 120.85 | 143.15 / 149.58 (base3, base3b) |

(p2t1/p2t3 were run before the timers were wired into the v2 export path and printed nothing; p2t1b/p2t3b are the
same runs with the timers printing. "encode" in v2 is quantise + JPEG encode + EXIF; v1's held write and rename.)

Mean ms per photo and stage:

| Build, jobs | decode | scene_linear | tone | display | geometry | resize | quantize + encode | sum |
|---|---|---|---|---|---|---|---|---|
| v1 tree, 1 | 497 | 136 | 378 | 28 | 493 | 0 | 354 | 1886 |
| Phase 2, 1 | 433 | 128 | 152 | 27 | 121 | 0 | 241 | 1102 |
| v1 tree, 3 | 1188 | 249 | 468 | 66 | 800 | 0 | 586 | 3358 |
| Phase 2, 3 | 1126 | 343 | 273 | 127 | 238 | 0 | 449 | 2556 |

**Bytes:** p2t1, p2t3, p2off3, p2t1b and p2t3b are byte-identical to each other (SHA-256 of the sorted per-file list,
`cc76123a…`): 1 job vs 3 and timers on vs off change nothing. They differ from v1 (`180506fa…`), as the one
`PIPELINE_VERSION` 3→4 bump allows (S02-A52 above).

**Per item (§3.6c, kept or dropped by these numbers):**
- **Item 5 + 10** (parallel, single float resample for lens, straighten and crop): geometry 493 → 121 ms per photo at
  1 job (4.1×). Kept (target ≥ 5 % of export wall time; the stage alone is 20 % of the old per-photo time).
- **Item 9** (lookup tables for the sRGB encode and the tone curve): tone 378 → 152 ms at 1 job (2.5×; the blueprint
  estimate was 3–5× on the main pass). Largest difference against the exact formulas 0.005/255 (above). Kept, on by
  default (invisible tier).
- **Item 8** (skip work that cannot change a pixel): not built. After items 5, 9 and 10 the stages it would touch
  (scene_linear 128 ms, tone 152 ms) are 25 % of a photo; decode (39 %, `rawler`) and encode (22 %, item 11 dropped)
  are the large ones and item 8 does not reach them. Dropped for Phase 2 by the timers (STATE entry 60).
- **Item 6** (`look auto`): presets and LUTs load once per run (`auto::Catalog`); preview decode is not lazy and the
  writes are not one transaction. 22.00 s with CLIP (before 20.73 s, no gain: v2 has no CLIP score cache, entry 56),
  10.69 s with `--no-clip` (before 13.96 s, 1.31×). **Target ≥ 3× not met** (STATE entry 61).
- **Item 7** (LTO): dropped, link failure (entry 48). **Item 11** (faster JPEG encoder): not adopted (entry 42).

**Overall:** export at 1 job 235 → 137–143 s (−40 %); at 3 jobs 140 → 106–109 s with timers, 143–150 → 121 s without
(−17 to −23 %). Owner task 13 (re-run on an idle Mac) still applies.

## v2 Phase 4 — library listing target (2026-12-09)

S04 target "a 300-photo folder lists all names within 1 s of `scan` starting": 300 files of 20 KB random bytes named
`*.ARW` in a folder on `/Volumes/ExtSSD`, release CLI, `rawflow library scan 1` on a fresh library, three runs:
0.02 s, 0.01 s, 0.01 s wall (listed 300, none hashed). Fake files on an SSD, not a real card or external HDD. Scrolling
frame time (S10-A41, 1,000 photos) is not measured: owner task 19.

## v2 — K7: native SwiftUI front end over a serve process (2026-12-12)

Question: can a native Mac app (SwiftUI) with the Rust core as a separate process show live slider previews within
the S03 target (p95 ≤ 50 ms per slider step at a 1600 px view)? Throwaway code: `spikes/src/bin/k7_serve.rs`
(wraps `preview::Engine`; JSON lines in, header line + raw RGBA out over stdout) and `spikes/k7-mac/` (SwiftPM
SwiftUI app: one RAW, one Exposure slider, one request in flight, newest value waits).
Run: `cd spikes && cargo build --release --bin k7_serve`, then `cd k7-mac && swift build -c release &&
./bench.sh <raw> 3 > k7-bench.log`; `swift run` for the interactive window.

Apple M1 Pro (Metal, GPU backend), `DSC02341.ARW` (portrait, so 711×1067 inside the 1600×1067 view), on AC power.
Sweep: 120 slider events a second for 3 s through the same path as a drag; stats over the last ≤ 100 frames.
"slider→image" is slider event → CGImage handed to SwiftUI (same definition as the Tauri app's `latency` readout,
minus the final display refresh); "round trip" is request written → frame read; "engine" is `Frame.ms`.

**Measured on a loaded Mac:** load average 20–27 on 8 cores throughout, other projects' Python / Playwright / adb
jobs using about 4–5 cores, thermal state "fair" (1). Every number below is tainted by that; full machine state per
run is in `spikes/k7-mac/k7-bench.log` (not committed).

| run | drag | n | slider→image p50 | p95 | round trip p50 | p95 | engine p50 | p95 |
|---|---|---|---|---|---|---|---|---|
| 1 | on | 93 | 54.8 | 185.2 | 29.7 | 113.3 | 14.2 | 109.1 |
| 1 | off | 100 | 38.1 | 64.7 | 21.0 | 40.3 | 12.8 | 31.1 |
| 2 | on | 100 | 27.1 | 60.9 | 16.3 | 30.3 | 11.0 | 17.4 |
| 2 | off | 100 | 21.0 | 70.2 | 14.2 | 40.3 | 10.1 | 17.7 |
| 3 | on | 35 | 140.6 | 306.7 | 67.5 | 173.0 | 32.8 | 149.9 |
| 3 | off | 47 | 107.1 | 239.8 | 50.8 | 126.0 | 17.9 | 29.9 |

Plain pipe check without a window (Python client, 50 steps, same load): round trip p50 29.72 / p95 39.80 ms,
engine p50 13.33 / p95 19.46 ms.

- **Target p95 ≤ 50 ms: missed in every run** (best 60.9 ms). Not a verdict: the engine alone swings from p95 17 ms
  to 150 ms between runs on this machine, against 10.5 ms (GPU) in the Phase 1 idle measurement above.
- Process + pipe + Swift cost (round trip − engine) is about 4–18 ms at p50 for a 3 MB frame.
- slider→image is about twice the round trip because a new value waits for the frame already in flight.
- **Owner task:** re-run `./bench.sh` on an idle Mac, and drag the slider in `swift run` next to the Tauri app.
  Smooth enough / Mac feel: owner's verdict, not recorded yet.

**Plan for the real serve build (owner decision, 2026-12-12).** Goal: a native SwiftUI app on macOS without
making a later Windows/Linux UI harder. Every front end stays a thin renderer over one Rust contract:
1. **One protocol for every UI.** `k7_serve` becomes a real, documented and versioned `rawflow serve` command in
   `crates/cli` (JSON lines + raw frames over stdin/stdout, the same on macOS, Windows and Linux). Any front end
   launches the same binary; the Tauri app may move onto it later, so there is one path into the core.
   Frames travel over shared memory with only a small header on the pipe (K7b: pipe reads cost up to 187 ms p50).
2. **Generated types.** Core types export a JSON Schema (`schemars`, beside the existing `ts_rs`), and Swift and
   any later UI generate their types from it: no hand-written copies that drift.
3. **Core describes the edit panel.** A `panel` message returns sections, sliders, labels, ranges and help text
   (ranges already live in core `range_for`); front ends render what they get, so a new slider is a core change only.
4. **No logic in the front end.** Anything beyond layout, drawing and input is a core function first (CLAUDE.md
   architecture rule).

Built in its own `feat/serve` worktree after the K7b result and after the UI/UX session has committed its work.
The blueprint/S09 change that records the native macOS front end is part of that step.

## v2 — K7b: the Edit view layout in SwiftUI over two serve processes (2026-12-12)

Throwaway target `K7B` in `spikes/k7-mac` (tools 6.0, macOS 15+, Liquid Glass via `.glassEffect()` on macOS 26 with
a material fallback). It copies the structure of the current Tauri Edit view: header, tool rail, canvas with
before/after and floating action bar, a 288 pt right panel (Look + Fine-tune with histogram and 52 sliders in six
groups, History), filmstrip and footer. Left out: crop, paste picker, explain popovers, dialogs, preset
authoring, export, persisted edits. Preset cards have no engine thumbnails. Two `k7_serve` processes: preview
(`set` renders with all slider values, histogram on settle) and library (`k7_serve lib`: scan + query in place, no
hashing, then one `{"thumb":key}` request per visible tile; Swift reads the thumbnail file itself). Index and cache
under `/Volumes/ExtSSD/rawflow/tmp/k7b`; samples read only. Bench: `spikes/k7-mac/bench-k7b.sh`.

Note: `/Volumes/ExtSSD/rawflow/samples` holds 70 files (33 ARW + 37 JPG, so 37 filmstrip items), not 259. For the
long-strip test, 259 items were made as APFS clones (`cp -c`) in `tmp/k7b/strip259`; the strip showed 296.

**Measured on an overloaded Mac:** load average 37–90 on 8 cores during the runs (268 just after) from other
projects' jobs and another session's memory tests; thermal state "fair". Viewport 2184×1374 px, frames 916×1374
(≈ 5 MB), Apple M1 Pro GPU, 120 Hz display. Every number is tainted. The full bench did not finish (`k7b-bench.log`
is partial); the first set of runs below came from the integration step, before the review fixes.

| run | scroll | n | slider→image p50/p95 | round trip p50/p95 | engine p50/p95 | body read p50/p95 | hitches / frames |
|---|---|---|---|---|---|---|---|
| 1 | on | 30 | 295.0/466.8 | 154.1/275.1 | 41.7/104.0 | 98.8/219.4 | 111/480 |
| 1 | off | 23 | 342.5/823.2 | 175.7/447.1 | 42.9/153.4 | 122.6/328.9 | 130/458 |
| 2 | on | 15 | 490.5/1362.2 | 267.1/712.4 | 74.7/135.3 | 186.6/591.7 | 62/534 |
| 2 | off | 20 | 507.3/806.7 | 260.0/432.1 | 105.9/291.3 | 125.4/218.8 | 90/526 |
| 3 | on | 2 | 7583.0/17074.3 | 7583.0/13792.4 | 7541.0/13716.9 | 36.7/73.0 | 86/514 |
| 3 | off | 24 | 343.1/671.5 | 176.6/464.5 | 76.5/302.7 | 77.9/208.4 | 144/447 |

All ms. Run 3 scroll-on stalled (engine 7.5–13.7 s, a 6 s main-thread gap; the 5 s sweep took 23 s), cause not
investigated; possibly App Nap, since the sweep took no activity assertion. In-sweep CPU: K7B 69–80 %, preview
serve 3–7 %, library serve 0 %. RSS: K7B 120–160 MB, preview serve 230–590 MB, library serve 7–10 MB.
`set_ms` (22 keys through `EditDoc::set`) p50 0.02–0.05 ms. Settle histogram 7–224 ms.

After review fixes (one hand-run sweep, 259-clone strip, cold thumbnail cache, continuous fling-speed scroll of
5616 pt/s, load 38–63): slider→image p50 448.4 / p95 813.3, round trip 220.9 / 525.9, engine 86.1 / 342.6 ms;
234 hitches in 381 display frames; library pipe answered 18 thumbnails (p50 327 ms) and skipped 266 scrolled-away
tiles, with no effect on the preview pipe's queue. Launch → first frame 15.4 s (open 11.7 s) under that load.

- **Target p95 ≤ 50 ms missed by far.** Not a verdict on native UI: the engine alone is 4–10× slower than its idle
  10.5 ms, and nothing here was measured on an idle machine.
- **Pipe transfer is the cost that grows with load:** reading a 5 MB frame off the pipe took p50 37–187 ms, often
  more than the render. The real `rawflow serve` should hand frames over shared memory (an mmapped file or
  IOSurface) and send only a small header over the pipe.
- Head-of-line blocking is solved by design: thumbnails on their own process and pipe never delayed a preview.
  They still compete for CPU and SSD.
- Known gaps: the sweep sets values in code, not through the native Slider's drag gesture; "slider→image" stops
  when the image is handed to SwiftUI, before it is drawn (only the hitch count includes drawing).
- **Owner tasks:** run `cd spikes/k7-mac && ./bench-k7b.sh > k7b-bench.log 2>&1` on an idle Mac, then drag the
  sliders in `swift run K7B` beside the Tauri app. Look and feel: owner's verdict, not recorded yet.

## v2 — memory bounds (2026-12-12)

**Status: baseline incomplete.** Every number below is as measured. None of it is a clean baseline. The external
SSD that holds the inputs, the binaries and the scratch dirs (`/Volumes/ExtSSD`) dropped out several times during the
runs. The Mac also rebooted once in the middle. Re-run on a stable disk and a quieter Mac before any cluster is
compared against these numbers.

Machine: M1 Pro, 8 cores (6 performance + 2 efficiency), 16 GB. Binaries: a release build of `perf/memory` at
18fa988 (the CLI, plus the `samples` test binary with the two workloads below). Both were kept in
`/Volumes/ExtSSD/rawflow/tmp/memory/base-bin/`; their sha matches a fresh build of the tree.

**Method.** Each run went through `tmp/memory/bench.sh`. It wraps `/usr/bin/time -l` (wall, max RSS, peak memory
footprint) and samples every ~1 s: load, system user/sys/idle CPU, the run's process-tree CPU and RSS, free and
compressed memory, and swap. It also takes top-CPU and top-RSS snapshots before and after. Inputs:
- A temp copy of `samples-sep` (124 ARW) in `tmp/memory/src`, imported into its own data and cache dirs.
- Every CLI run restores one of two index snapshots: A (after import) or B (A plus `look auto`).
- Commands: `rawflow --shoot mem import <src>`; `look auto`; `export --dest <dir> --format jpeg --quality 90
  --jobs 4|8` (full size); `cull suggest`; `review --out <dir>/review.html`.
- `samples --ignored --exact mem_thumbs_burst` and `mem_preview_burst`.

The plan was 3 interleaved repetitions per scenario (`tmp/memory/baseline2.sh`), reported as median and spread. That
did not happen.

**App-window scenarios** (`footprint -p` every 0.5 s while holding → through 20 photos, scrolling an edited library and
exporting 50 photos in the app) cannot be driven headless. They are owner / next-step tasks. Two `#[ignore]` workloads
in `crates/core/tests/samples.rs` stand in for the first two:
- `mem_thumbs_burst`: 16 threads ask `Library::thumbnail` for `Edited` thumbnails of every item in `RAWFLOW_SAMPLES`,
  each with an edit committed, so every call runs the full render. It uses its own data and cache dirs.
- `mem_preview_burst`: 8 threads open 20 sample ARWs on one preview `Engine`, draw a fit frame (2560×1600) for each
  and close the session they replace.

### Attempt 1 (2026-12-12 18:07–19:13): one repetition, heavy outside load, cut by a reboot

Load was extreme throughout: mean load 51–385, mean system idle 0–1 %, free memory under 75 MB. The snapshots of this
attempt sat on the SSD, so the outside processes and swap per run were not kept with this doc. Single runs:

| Scenario | rc | Wall (s) | Max RSS (MB) | Peak footprint (MB) | Mean load | Mean idle % | Min free MB | Swap used |
|---|---|---|---|---|---|---|---|---|
| look auto (snapshot A) | 0 | 70.37 | 1117 | 1107 | 50.94 | 0 | 21 | not kept |
| export --jobs 4 (run 1) | 0 | 946.14 | 3730 | 7979 | 63.42 | 0 | 42 | not kept |
| export --jobs 8 | 0 | 1205.53 | 4497 | 8980 | 123.81 | 0 | 14 | not kept |
| cull suggest | 0 | 26.88 | 1803 | 1669 | 385.07 | 0 | 63 | not kept |
| review | 0 | 274.83 | 2836 | 2913 | 178.18 | 0 | 55 | not kept |
| mem_thumbs_burst (37 of 37 thumbnails) | 0 | 100.31 | 5562 | 9309 | 81.91 | 1 | 32 | not kept |
| mem_preview_burst (20 of 20 frames, 20 decodes, GPU) | 0 | 15.91 | 5414 | 6177 | 107.48 | 0 | 70 | not kept |
| look auto (rep 2) | 1 | 6.04 | 594 | 529 | 94.75 | 0 | 4494 | not kept |
| export --jobs 4 (run 2) | 0 | 440.46 | 5490 | 7982 | 62.83 | 0 | 15 | not kept |
| export --jobs 8 (run 2) | — | did not finish: the Mac rebooted | | | | | | |

Both export runs wrote 124 JPEGs, and `review` wrote 248 images. The failed `look auto` reported "loading subject
model: Error compiling model … I/O error". After the reboot the same step passed standalone (below), so this was
probably the SSD and not rawflow.

### Attempt 2 (2026-12-12 23:34–2026-12-13 00:25): stopped, the SSD dropped out

| Scenario | rc | Wall (s) | Max RSS (MB) | Peak footprint (MB) | Mean load | Mean idle % | Min free MB | Swap used (MB) |
|---|---|---|---|---|---|---|---|---|
| look auto, standalone probe | 0 | 42.40 | 1086 | 1030 | 5.91 | 59 | 56 | 2725 max |
| import of 124 ARW (rep 1) | 0 | 67.56 | 14 | 5 | 4.51 | 75 | 55 | ~2700 |
| look auto (rep 1) | 0 | 45.23 | 1105 | 1031 | 5.03 | 56 | 55 | ~2700 |
| export --jobs 4 (rep 1) | killed | > 2460 | — | — | 6–19 | 13–67 | 14–1456 | 2685–3930 |

The export reached 26 of 124 JPEGs in its first ~17 minutes, then made no progress for over 20 minutes. Measured state
while stalled:
- `top`: 4692 MB footprint, 4687 MB of it compressed; the process-tree RSS was 8 MB.
- The four render threads had ~25 min of system time each against under 1 min of user time.
- Swap grew from 2.7 GB to 3.9 GB, and the swap file grew from 4 to 5 GB.

At the same time:
- The SSD volume was remounted twice: at 23:27, and again at 00:25, when it came back as a new disk (`disk6s1` →
  `disk7s1`) and then vanished.
- Unrelated processes crashed with `SIGBUS` / `KERN_MEMORY_ERROR`: `rustc`, `ld`, `git`, `python3.12` and `k7_serve`,
  from 23:46 onward (`~/Library/Logs/DiagnosticReports`). That is the signature of page-ins failing from a backing
  store that went away.

The stall therefore mixes rawflow's memory use, at ~4.7 GB for 4 jobs (consistent with attempt 1's 8.0 GB peak
footprint), with I/O to the failing disk. It is not a clean measurement of either. The run was stopped. The aborted
first attempt and the second attempt's files were in `tmp/memory/runs/` on that SSD.

Heavy outside processes seen in attempt 2's snapshots (not ours, not stopped):
- A `voice_pool_omni.py` Python job: 1.4–4.4 GB footprint.
- `ffmpeg`: 1.1 GB.
- Another session's `rustc` builds.
- Chrome, Claude and several `node` processes: 0.25–0.7 GB each.
- Spotlight: 0.46 GB.

**What the numbers do support, single runs under the load above:**
- Peak footprint, the number that counts under this much swap, is about 1 GB for `look auto` and 1.7 GB for `cull
  suggest`.
- It is about 2.9 GB for `review` and about 8.0 GB for `export --jobs 4`, against 9.0 GB for `--jobs 8`.
- It is 9.3 GB for 16 threads of edited thumbnails and 6.2 GB for opening 20 photos in a row on one preview engine.
- Max RSS is well below the footprint for the exports (3.7–5.5 GB against 8.0–9.0 GB) because most of their pages sat
  in the compressor or in swap.
- Wall times are not usable: the two `--jobs 4` runs took 946 s and 440 s.

**Owner / next step:** repeat `baseline2.sh` (3 reps, interleaved) on a stable disk and a quieter Mac, then run the
three in-app `footprint -p` scenarios.

## v2 — noise reduction: today's `detail.nr` against a wavelet prototype (2026-12-13)

**Probe:** `spikes/src/bin/nr_probe.rs` (throwaway). It decodes each RAW, takes the centre 640×640 crop, renders it with
`develop_region` (neutral edit, auto EV of the full image) and measures the result on the display-encoded frame. It also
times the filter alone on the full decoded image, three runs each. Apple M1 Pro, 16 GB. Load was not controlled:
another session was building in the main checkout.

```bash
cd spikes && CARGO_TARGET_DIR=/Volumes/ExtSSD/rawflow/target/denoise cargo build --release --no-default-features --bin nr_probe
# BIASFIX=1 for the bias-corrected inverse, NOTIME=1 to skip the timings
nr_probe <out dir> 6400:DSC02773.ARW 6400:DSC02504.ARW 5000:DSC02450.ARW 3200:DSC02477.ARW 2000:DSC01664.ARW
```

Photos: Sony a6100, from `samples/` (DSC02773, 02504, 02450, 02477) and `samples-sep/` (DSC01664). These are the only
frames at ISO 2000 or above in the sample sets, and nothing is above ISO 6400. The full output tables and the
side-by-side crops are in `/Volumes/ExtSSD/rawflow/tmp/nr-probe/` (not committed: owner photos).

**Columns.**
- σY and σC: Immerkær noise estimate of display luma, and of Cb + Cr. This sees only the finest scale.
- σY÷4 and σC÷4: the same estimate after a 4×4 box average. This is coarse "blotch" noise.
- edge/flat: RMS of what the filter removed from luma on the 10% strongest-gradient pixels, divided by the same on
  the flattest half. Above 1 means it took edges or texture too.
- dark shift: mean change per channel ×1000 (display 0..1) on the darkest 10% of the frame, ranked by 9×9-blurred luma.

**Wavelet prototype.** This is rawflow's own code from textbook maths: an à-trous B3-spline wavelet with five levels
(Starck & Murtagh) and soft thresholds.
- It runs on √RGB turned into opponent Y/C1/C2. The noise σ of each plane comes from the MAD of the finest band.
- Luma is shrunk on levels 1–3 by `k·[1, 0.8, 0.5]`; chroma on all five levels by 3.
- "Bias-fixed" adds each √-channel's noise variance back after squaring. That is the unbiased inverse:
  E[s²] = E[s]² + σ². In this first run the add-back was the channel's whole noise variance. It is superseded by the
  second run below.

| photo | ISO | variant | σY | σC | σY÷4 | σC÷4 | edge/flat | dark shift R, G, B | ms (3 runs, full image) |
|---|---|---|---|---|---|---|---|---|---|
| DSC02773 | 6400 | none | 0.0254 | 0.0542 | 0.0199 | 0.0541 | — | — | |
| | | bilateral 50/100 | 0.0131 | 0.0038 | 0.0148 | 0.0147 | 1.28 | +8.9, +2.6, +15.7 | |
| | | bilateral 100/100 | 0.0009 | 0.0009 | 0.0101 | 0.0142 | 1.20 | +10.2, +4.5, +17.0 | 1458 / 1306 / 1393 |
| | | wavelet 1.5/3, bias-fixed | 0.0105 | 0.0058 | 0.0080 | 0.0126 | 1.21 | +2.1, −4.9, +3.9 | |
| | | wavelet 2/3, bias-fixed | 0.0067 | 0.0056 | 0.0065 | 0.0126 | 1.22 | +2.3, −4.6, +4.1 | 1527 / 1112 / 1099 ¹ |
| DSC02504 | 6400 | none | 0.0224 | 0.0472 | 0.0183 | 0.0481 | — | — | |
| | | bilateral 50/100 | 0.0118 | 0.0035 | 0.0143 | 0.0135 | 1.33 | +6.8, +1.7, +8.9 | |
| | | bilateral 100/100 | 0.0010 | 0.0012 | 0.0102 | 0.0132 | 1.27 | +8.1, +3.6, +10.0 | 1412 / 1444 / 1729 |
| | | wavelet 1.5/3, bias-fixed | 0.0090 | 0.0052 | 0.0085 | 0.0116 | 1.29 | −5.6, −4.5, −0.3 | |
| | | wavelet 2/3, bias-fixed | 0.0058 | 0.0050 | 0.0071 | 0.0116 | 1.27 | −5.8, −4.6, −0.5 | 1278 / 1233 / 1263 ¹ |
| DSC02450 | 5000 | none | 0.0233 | 0.0484 | 0.0204 | 0.0493 | — | — | |
| | | bilateral 50/100 | 0.0123 | 0.0022 | 0.0169 | 0.0137 | 1.47 | +7.0, +0.2, +14.1 | |
| | | bilateral 100/100 | 0.0012 | 0.0012 | 0.0123 | 0.0135 | 1.20 | +8.2, +1.8, +15.4 | 1512 / 1479 / 1550 |
| | | wavelet 1.5/3, bias-fixed | 0.0106 | 0.0055 | 0.0111 | 0.0123 | 1.23 | +7.4, −0.6, −2.1 | |
| | | wavelet 2/3, bias-fixed | 0.0069 | 0.0054 | 0.0094 | 0.0124 | 1.23 | +8.3, +0.3, −1.4 | 1371 / 1657 / 1384 ¹ |
| DSC02477 | 3200 | none | 0.0142 | 0.0239 | 0.0102 | 0.0264 | — | — | |
| | | bilateral 50/100 | 0.0072 | 0.0018 | 0.0071 | 0.0073 | 1.52 | +8.7, +5.0, +6.0 | |
| | | bilateral 100/100 | 0.0005 | 0.0005 | 0.0051 | 0.0073 | 1.68 | +9.1, +6.5, +7.4 | 1970 / 1880 / 1677 |
| | | wavelet 1.5/3, bias-fixed | 0.0051 | 0.0032 | 0.0042 | 0.0070 | 1.72 | +0.4, −0.6, −3.4 | |
| | | wavelet 2/3, bias-fixed | 0.0035 | 0.0032 | 0.0036 | 0.0070 | 1.72 | +0.6, −0.5, −3.5 | 1652 / 1352 / 1291 ¹ |
| DSC01664 | 2000 | none | 0.0164 | 0.0237 | 0.0109 | 0.0256 | — | — | |
| | | bilateral 50/100 | 0.0084 | 0.0006 | 0.0085 | 0.0070 | 1.20 | +4.6, −2.5, −1.7 | |
| | | bilateral 100/100 | 0.0004 | 0.0003 | 0.0059 | 0.0069 | 1.08 | +5.2, −2.0, −1.3 | 3286 / 1901 / 1963 |
| | | wavelet 1.5/3, bias-fixed | 0.0061 | 0.0029 | 0.0054 | 0.0062 | 1.08 | −1.6, −3.9, −3.5 | |
| | | wavelet 2/3, bias-fixed | 0.0041 | 0.0029 | 0.0044 | 0.0062 | 1.09 | −1.3, −3.5, −3.1 | 1324 / 1246 / 1205 ¹ |

¹ Timed without the bias fix. The fix adds three more MAD estimates, which were not timed.

**What the numbers say (a hypothesis for the owner's eyes, not a verdict on looks):**
- Today's bilateral filter has 5×5 and 7×7 windows. At 100 it wipes out the finest-scale luma noise (σY ≈ 0.001, the
  waxy look) but leaves half of the coarse luma noise (σY÷4 0.0101 against 0.0199 at ISO 6400). The slider cannot go
  further.
- At about the same edge cost, both halves on, wavelet 1.5/3 keeps some fine grain (σY 0.0105 on DSC02773). Against
  bilateral 100/100 it leaves 8–21% less coarse luma noise across the five photos, and 24–36% less at 2/3. The second
  run shows that most of this comes from the chroma half (see there).
- Coarse chroma noise is close: the wavelet is 5–12% lower.
- **Without the bias fix, the √ prototype darkened shadows by 5–30/1000** (up to −30 in blue, about 8 levels in 8-bit).
  With it, the shift is within ±8/1000, in line with or smaller than the bilateral's +5…+17.
- Speed is about the same on a 24 MP image, CPU: wavelet 1.1–1.7 s; bilateral 1.3–2.0 s, with one run at 3.3 s
  (DSC01664, first run).

**Second run (same day): one half at a time, an ISO 100 check, σ by brightness.**
- The add-back is now the variance each √ channel actually lost (`mean((s − ŝ)²)`). It is 0 when nothing is removed,
  so it follows the sliders.
- Two ISO 100 frames were added (`samples/DSC02368`, `DSC02423`).
- No timings in this run.
- Full table: `/Volumes/ExtSSD/rawflow/tmp/nr-probe/table-v2.md`.
- Command: `SIGMA3=1 BIASFIX=1 NOTIME=1 CONFIGS="b:100:0,b:0:100,b:100:100,w:2:0,w:0:3,w:1.5:3,w:2:3" nr_probe …`

| photo | ISO | variant | σY | σY÷4 | σC÷4 | edge/flat | dark shift R, G, B |
|---|---|---|---|---|---|---|---|
| DSC02773 | 6400 | bilateral 100/0 (luma only) | 0.0058 | 0.0110 | 0.0522 | 1.12 | +5.2, +6.8, +5.8 |
| | | wavelet 2/0 (luma only) | 0.0205 | 0.0184 | 0.0547 | 1.19 | +3.2, +6.9, +0.9 |
| | | bilateral 0/100 (colour only) | 0.0244 | 0.0194 | 0.0155 | 1.01 | +6.8, −0.7, +13.3 |
| | | wavelet 0/3 (colour only) | 0.0339 | 0.0178 | 0.0127 | 1.14 | +5.2, +0.5, +0.9 |
| | | wavelet 1.5/3 | 0.0104 | 0.0080 | 0.0125 | 1.21 | +7.9, −1.5, +10.8 |
| DSC02477 | 3200 | bilateral 100/0 | 0.0050 | 0.0066 | 0.0264 | 1.18 | +3.2, +3.0, +2.8 |
| | | wavelet 2/0 | 0.0098 | 0.0092 | 0.0268 | 1.67 | −0.7, +1.6, −0.7 |
| | | wavelet 1.5/3 | 0.0051 | 0.0042 | 0.0070 | 1.72 | +2.8, +0.6, −0.4 |
| DSC02368 | 100 | bilateral 100/100 | 0.0001 | 0.0031 | 0.0014 | 2.72 | +0.3, +0.1, −0.1 |
| | | wavelet 1.5/3 | 0.0013 | 0.0034 | 0.0013 | 1.45 | +1.2, +0.3, −0.8 |
| DSC02423 | 100 | bilateral 100/100 | 0.0001 | 0.0027 | 0.0013 | 3.37 | +0.7, +0.3, +0.2 |
| | | wavelet 1.5/3 | 0.0012 | 0.0030 | 0.0012 | 1.70 | +2.0, +0.4, −0.4 |

MAD noise σ of √Y in the dark, mid and bright thirds of each crop:

| photo | ISO | dark | mid | bright |
|---|---|---|---|---|
| DSC02773 | 6400 | 0.01576 | 0.01515 | 0.01488 |
| DSC02504 | 6400 | 0.01616 | 0.01532 | 0.01587 |
| DSC02450 | 5000 | 0.01347 | 0.01362 | 0.01488 |
| DSC02477 | 3200 | 0.01247 | 0.01211 | 0.01207 |
| DSC01664 | 2000 | 0.00944 | 0.00943 | 0.00968 |
| DSC02368 | 100 | 0.00235 | 0.00247 | 0.00304 |
| DSC02423 | 100 | 0.00266 | 0.00289 | 0.00395 |

**What the second run changes:**
- **Luma alone, the bilateral at 100 removes more coarse luma noise than the wavelet's luma half at 2**
  (0.0110 against 0.0184 on DSC02773), at a lower edge cost. The wavelet's combined lead comes from its chroma half:
  in √ opponent space the chroma planes also carry part of the display luma noise.
- **At ISO 100 the bilateral eats texture:** edge/flat 2.7–3.4 against 1.5–1.7. Its range σ is fixed, not tied to the
  photo's noise, so on a clean photo it treats texture as noise.
- **The residual add-back keeps shadows in line:** −5…+13/1000 at high ISO and within ±2 at ISO 100, the same size as
  the bilateral's +3…+17.
- **√ makes the noise even across brightness at ISO 2000–6400** (thirds within ±7%). At ISO 100 the bright third reads
  30–50% higher, probably texture counted as noise or read noise, so one σ per photo is less exact on clean frames.

**Third run: the built `detail.nr` (Option B, the wavelet; PIPELINE_VERSION 5).**
- This is the core's own `render::denoise`, not the prototype. It uses the closed-form add-back (S02 §3.4) and the
  noise σ measured once on the full decode, as preview and export do.
- Variants are luma/colour/detail. The timing is `denoise` alone on the full decoded image (σ measured inside the
  timed call), three runs each. Apple M1 Pro, CPU, release build. Load was not controlled.
- Crops: `/Volumes/ExtSSD/rawflow/tmp/nr-probe-v3/` (not committed).
- Command: `nr_probe <out dir> 6400:DSC02773.ARW … 100:DSC02423.ARW` with the default
  `CONFIGS="c:30:50:50,c:50:75:50,c:80:100:30"`. `edge/flat` and `dark shift` as above.

| photo | ISO | variant | σY | σC | σY÷4 | σC÷4 | edge/flat | dark shift R, G, B | ms (3 runs, full image) |
|---|---|---|---|---|---|---|---|---|---|
| DSC02773 | 6400 | none | 0.0254 | 0.0542 | 0.0199 | 0.0541 | — | — | |
| | | 30/50/50 | 0.0256 | 0.0111 | 0.0127 | 0.0193 | 1.18 | +1.6, −3.3, −9.2 | 322 / 289 / 281 |
| | | 50/75/50 | 0.0214 | 0.0060 | 0.0101 | 0.0121 | 1.18 | +4.9, −1.9, −10.0 | 283 / 290 / 349 |
| | | 80/100/30 | 0.0103 | 0.0036 | 0.0059 | 0.0077 | 1.20 | +9.4, +1.1, −9.0 | 307 / 341 / 283 |
| DSC02504 | 6400 | none | 0.0224 | 0.0472 | 0.0183 | 0.0481 | — | — | |
| | | 30/50/50 | 0.0217 | 0.0088 | 0.0122 | 0.0164 | 1.27 | −6.5, −3.6, −14.0 | 312 / 308 / 269 |
| | | 50/75/50 | 0.0178 | 0.0048 | 0.0099 | 0.0102 | 1.26 | −5.9, −2.0, −15.6 | 267 / 263 / 264 |
| | | 80/100/30 | 0.0081 | 0.0029 | 0.0062 | 0.0064 | 1.28 | −4.0, +0.9, −15.4 | 253 / 249 / 261 |
| DSC02450 | 5000 | none | 0.0233 | 0.0484 | 0.0204 | 0.0493 | — | — | |
| | | 30/50/50 | 0.0250 | 0.0095 | 0.0156 | 0.0176 | 1.18 | +5.1, +0.4, −10.2 | 278 / 251 / 278 |
| | | 50/75/50 | 0.0212 | 0.0050 | 0.0134 | 0.0112 | 1.21 | +9.1, +2.8, −11.3 | 288 / 267 / 297 |
| | | 80/100/30 | 0.0109 | 0.0031 | 0.0094 | 0.0073 | 1.24 | +14.6, +6.9, −10.4 | 263 / 252 / 248 |
| DSC02477 | 3200 | none | 0.0142 | 0.0239 | 0.0102 | 0.0264 | — | — | |
| | | 30/50/50 | 0.0112 | 0.0043 | 0.0060 | 0.0082 | 1.50 | −3.4, +0.6, −1.3 | 327 / 276 / 286 |
| | | 50/75/50 | 0.0091 | 0.0025 | 0.0047 | 0.0049 | 1.57 | −2.9, +1.7, −1.4 | 304 / 323 / 263 |
| | | 80/100/30 | 0.0043 | 0.0014 | 0.0028 | 0.0029 | 1.64 | −1.8, +3.4, −0.7 | 323 / 260 / 244 |
| DSC01664 | 2000 | none | 0.0164 | 0.0237 | 0.0109 | 0.0256 | — | — | |
| | | 30/50/50 | 0.0144 | 0.0113 | 0.0086 | 0.0153 | 1.06 | −4.3, −1.9, −1.3 | 272 / 273 / 271 |
| | | 50/75/50 | 0.0129 | 0.0075 | 0.0074 | 0.0118 | 1.06 | −4.8, −2.5, −1.7 | 249 / 304 / 267 |
| | | 80/100/30 | 0.0083 | 0.0051 | 0.0054 | 0.0093 | 1.08 | −4.5, −2.7, −2.0 | 280 / 256 / 260 |
| DSC02368 | 100 | none | 0.0033 | 0.0042 | 0.0050 | 0.0048 | — | — | |
| | | 30/50/50 | 0.0028 | 0.0007 | 0.0042 | 0.0016 | 1.23 | +0.9, +0.3, −0.6 | 278 / 250 / 264 |
| | | 50/75/50 | 0.0023 | 0.0004 | 0.0037 | 0.0010 | 1.29 | +1.4, +0.6, −0.7 | 274 / 273 / 275 |
| | | 80/100/30 | 0.0012 | 0.0003 | 0.0030 | 0.0007 | 1.49 | +2.0, +1.0, −0.6 | 270 / 325 / 275 |
| DSC02423 | 100 | none | 0.0030 | 0.0036 | 0.0043 | 0.0042 | — | — | |
| | | 30/50/50 | 0.0026 | 0.0006 | 0.0038 | 0.0015 | 1.44 | +1.4, +0.3, −0.4 | 283 / 249 / 266 |
| | | 50/75/50 | 0.0022 | 0.0004 | 0.0035 | 0.0010 | 1.49 | +2.1, +0.5, −0.4 | 306 / 259 / 271 |
| | | 80/100/30 | 0.0014 | 0.0003 | 0.0029 | 0.0007 | 1.69 | +3.0, +0.9, −0.2 | 288 / 280 / 268 |

**What the third run shows:**
- **Speed: 244–349 ms for a 24 MP image on the CPU**, against 1.1–1.7 s for the prototype and 1.3–3.3 s for the old
  bilateral filter. The core version runs rows and columns as separate parallel passes.
- **At detail 50 the finest luma scale is mostly kept** (σY 0.0254 → 0.0256 at 30/50/50 on DSC02773), while the coarse
  luma noise drops by 36% (σY÷4 0.0199 → 0.0127). This is the intended grain-keeping behaviour. Detail 30 at luma 80
  takes the fine scale too (σY 0.0103).
- **Coarse chroma noise at 80/100/30 is 0.0064–0.0093**, below the old bilateral at 100/100 (0.0069–0.0147 in the first
  run).
- **Edge cost is in line with the prototype** (1.06–1.64 at high ISO). At ISO 100 it is 1.23–1.69, under the bilateral's
  2.7–3.4.
- **Blue shadows drop by 9–16/1000 at ISO 5000–6400** (DSC02773, 02504, 02450), about 2–4 levels in 8-bit, at every
  strength, while red rises with strength on DSC02773 and 02450 (to +9 and +15): a warm shift in the deep shadows, larger
  than the prototype's residual add-back gave. Green stays within ±7. At ISO 3200 and below every channel is within ±5. The closed-form add-back
  assumes Gaussian noise of one σ per plane; a likely cause is a blue channel noisier than the plane average, which is
  under-corrected. This is a candidate for a per-channel add-back if the owner sees a cast in the crops.

**Goldens (same change).** The re-blessed images differ from the bilateral versions as follows (8-bit, R, G, B):
- `preset-candlelight` (nr 25/40): max 25, 7, 15; mean 0.43, 0.13, 0.40.
- `nr_luma` and `nr_color` also changed source image, to a per-channel noise chart, so their diffs mix both changes:
  `nr_luma` max 17, 15, 22, mean 2.95, 2.90, 3.05; `nr_color` max 33, 26, 33, mean 3.02, 3.03, 3.44.

**GPU.** With `nr` on, the preview adds six passes at `s = 1` (one into float planes, one per level) and four
`rgba32float` textures. GPU timings were not measured in this run. Parity with the CPU passes S02-A34, S03-A17 and
S03-A35 on the M1 Pro.

## v2 — Sony vignetting and lateral CA from the ARW: does the RAW need them? (2026-12-14)

**Probe:** `spikes/src/bin/lens_probe.rs` (throwaway). It reads SubIFD 0x7032 `VignettingCorrParams` and 0x7035
`ChromaticAberrationCorrParams` with darktable's reading (src/common/exif.cc, src/iop/lens.cc, Sony v1 branch, read
verbatim). The vignetting gain that undoes the falloff is `2^(2^(v/2^13) − 1)`; CA is a red and a blue radius scale
against green, `1 + v/2^21`. Nine a6100 frames from `samples/` with their camera JPEGs, all shot with Shading Comp.
and CA Comp. on Auto, 16–49 mm, ISO 100–6400.
- **Vignetting.** The RAW is decoded (scene-linear) and undistorted with rawflow's lens mapping. Both it and the
  linearised JPEG are box-averaged to 300×200. A tone map RAW → JPEG is fitted on the centre (r < 0.3). In each
  radius ring, the gain the camera applied is the median of `T⁻¹(J) / x`.
- **Noise.** The √-domain noise σ (`render::nr_sigma`) of 800×800 corner crops divided by the centre crop's, on the raw
  decode. A digital gain `g` would raise it by about √g.
- **CA.** On the undistorted RAW, red and blue are matched to green under a radial scale at strong edges, per ring
  (grid 1e-4, parabola refinement). The same fit runs on the camera JPEG.

```bash
cd spikes && CARGO_TARGET_DIR=/Volumes/ExtSSD/rawflow/target/denoise-spike cargo build --release --no-default-features --bin lens_probe
lens_probe samples/DSC02341.ARW …          # DIVIDE=1 divides the RAW by the knot gain first (probe sanity check)
```

Gain the camera JPEG has over the RAW, against the gain the knots ask for (i/(n−1) knot spacing):

| photo | focal, f | r 0.65 | r 0.75 | r 0.85 | r 0.95 | knots at 0.95 | corner σ ÷ centre |
|---|---|---|---|---|---|---|---|
| DSC02341 | 16 mm f/4 | — | 0.999 | 1.003 | 0.997 ¹ | 4.21 | 1.33, 0.53, 1.30, 1.31 |
| DSC02395 | 16 mm f/4 | 1.022 | 1.030 | 1.037 | 1.012 | 4.21 | 2.70, 2.21, 2.04, 1.82 |
| DSC02720 | 16 mm f/4 | 1.021 | 1.052 | 1.038 | 1.024 | 4.21 | 1.35, 0.22, 1.15, 1.16 |
| DSC02612 | 24 mm f/4.5 | 1.023 | 1.021 | 1.041 | 1.036 | 2.03 | 1.23, 1.33, 1.27, 0.68 |
| DSC02368 | 30 mm f/6.3 | 1.007 | 1.008 | 1.011 | 1.025 | 1.46 | 1.00, 1.00, 1.23, 1.10 |
| DSC02530 | 32 mm f/10 | 1.017 | 1.017 | 1.020 | 1.012 | 1.25 | 0.99, 1.04, 1.10, 1.02 |
| DSC02883 | 32 mm f/5 | 1.085 | 1.065 | 1.033 | 0.964 ¹ | 1.71 | 0.77, 1.08, 6.64, 5.54 |
| DSC03019 | 35 mm f/5.6 | 1.001 | 0.999 ¹ | — | 0.997 ¹ | 1.59 | 1.03, 1.80, 1.03, 1.08 |
| DSC02773 | 49 mm f/5.6 | 1.001 | 0.998 | 1.005 | 1.010 | 1.64 | 1.00, 0.94, 1.07, 0.97 |

¹ From the first run of the same probe (same vignetting code). — : not kept from the output.

**Sanity check:** with the RAW first divided by the knot gain (`DIVIDE=1`), the measured column follows the knots:
DSC02773 1.060 / 1.213 / 1.361 / 1.571 at r 0.55 / 0.75 / 0.85 / 0.95, against knots 1.074 / 1.237 / 1.398 / 1.639.
DSC02341 1.120 / 1.454 / 1.770 / 2.379, between the two knot spacings. So the probe sees a gain when there is one.

**CA:** the camera JPEG fits 1.0000 (±0.0001) on every frame with enough edges. The RAW fits scatter:
- **Scatter:** ring fits run 0.9970–1.0013 in red and 0.9998–1.0002 in blue, with sign changes between rings of one
  frame.
- **Knots:** they ask for at most 1.0006 (red, 16 mm, r 0.85), which is under 2 px at the corner.
- **Edges:** at a gradient threshold that drops noise, most frames keep fewer than 500 edge pixels per ring.

**What it says (measured, not a look verdict):**
- **The camera JPEG has the same corner brightness as the RAW** on all nine frames (within −4…+9%), while the knots
  ask for up to 4.2× at 16 mm. Either the ARW already has shading compensation baked in, or the JPEG was not corrected
  even with the setting on Auto. Applying the knots would make rawflow's corners up to 2 EV brighter than the camera's
  JPEG.
- **The noise test does not settle which.** Corner σ is up at 16 mm (1.2–2.7×), as a baked-in gain would make it. But
  DSC02773 (knots 1.64, so √g ≈ 1.28 expected) shows 0.94–1.07, and scene content moves single crops a lot (DSC02883
  6.6×).
- **Lateral CA in the RAW is below what this probe resolves** (about 1e-4 in scale, under 0.5 px). The knots' own size
  is under 2 px at the extreme corner.
- **The decisive test:** two ARWs of one evenly lit scene at 16 mm f/4, one with Shading Comp. Off and one on Auto. If
  the Auto frame's corners are brighter in the RAW, the gain is baked in.

## v2 — dehaze candidates on real hazy RAWs (2026-12-14)

**Probe:** `spikes/src/bin/dehaze_probe.rs` (throwaway). It uses rawflow's own formulas on the textbook haze model
(Koschmieder, as in He et al. 2009): `I = J·t + A·(1 − t)`, and it removes haze with `J = (I − A·(1 − t)) / max(t, floor)`.
- **Input:** the scene-linear decode, before exposure, box-averaged by 8 (a panel is the whole frame).
- **A (airlight):** the mean colour of the 0.1% of pixels with the highest min-filtered dark channel.
- **`d`:** the per-pixel dark channel of `I/A`. `R = min(w, h)/40`.
- **global:** one `t` per frame, from the 2nd percentile of `d`.
- **local:** `d` min-filtered (`R/4`), then box-blurred (`R`); `t = 1 − 0.95·s·D`.
- **guided:** the local `D` refined by a guided filter on luma (`R`, eps 1e-3).
- **fast guided (the buildable one):** the guided filter's smoothed coefficients `ā, b̄` are computed once on the 1/8
  map. Each full-resolution pixel then gets `D = ā·luma + b̄` from bilinear samples. This uses no neighbours at full
  resolution, so it adds no preview margin and no GPU passes.

```bash
SCORE=1 dehaze_probe <out> samples/*.ARW samples-sep/*.ARW     # rank by haze
dehaze_probe <out> samples/DSC02368.ARW …                       # whole-frame panels
CROP=0.72,0.12 TFLOOR=0.3 dehaze_probe <out> samples/DSC02368.ARW   # 1000×700 at 100%, full-res filters
```

Ranking: of 157 frames, the median `d` runs from 0.82 (DSC01453) down. DSC02368 (the owner's foggy valley) sits at
0.20, because its foreground is clear.

Whole frame, display-referred (contrast = RMS of luma in the top and bottom thirds; neutral edit, auto EV before
dehaze):

| photo | variant | contrast top | contrast bottom | luma < 0.02 | mean chroma | mean luma |
|---|---|---|---|---|---|---|
| DSC02368 | none | 0.1069 | 0.1192 | 0.00% | 0.0356 | 0.523 |
| | global 0.5 / 1 | 0.1167 / 0.1284 | 0.1369 / 0.1622 | 0.01 / 0.68% | 0.0409 / 0.0496 | 0.492 / 0.451 |
| | local 0.5 / 1 | 0.1442 / 0.2070 | 0.1335 / 0.1568 | 0.00 / 1.99% | 0.0450 / 0.0756 | 0.456 / 0.313 |
| | guided 0.5 / 1 | 0.1441 / 0.2061 | 0.1338 / 0.1579 | 0.00 / 1.93% | 0.0450 / 0.0756 | 0.455 / 0.313 |
| DSC01453 | none → guided 0.5 / 1 | 0.0329 → 0.0472 / 0.0747 | 0.0254 → 0.0373 / 0.0662 | 0 → 0.10 / 0.30% | 0.0768 → 0.0795 / 0.1018 | 0.454 → 0.425 / 0.294 |
| DSC02585 | none → guided 0.5 / 1 | 0.0780 → 0.0984 / 0.1222 | 0.0814 → 0.0738 / 0.0478 | 0 → 0 / 0.45% | 0.1395 → 0.1381 / 0.1480 | 0.462 → 0.398 / 0.224 |
| DSC02828 | none → guided 0.5 / 1 | 0.0982 → 0.1149 / 0.1367 | 0.0813 → 0.0763 / 0.0811 | 0 → 0.15 / 2.17% | 0.3551 → 0.3173 / 0.2486 | 0.454 → 0.400 / 0.287 |
| DSC02773 (not hazy) | none → guided 0.5 / 1 | 0.2324 → 0.2418 / 0.2515 | 0.2306 → 0.2324 / 0.2330 | 0 → 0.15 / 2.55% | 0.1422 → 0.1691 / 0.2091 | 0.466 → 0.429 / 0.384 |

100% crop of DSC02368, the far valley with tree tops, filters at full resolution (R = 100):
- **Fast against full-resolution guided:** `D` differs by max 0.060 and mean 0.041. Part of that is the min filter
  running on box-averaged pixels against full-resolution ones.
- **Top-band noise** (RMS of luma minus its 3×3 mean, top 120 rows): 0.0024 with none; 0.0040 at strength 0.5;
  0.0143 at strength 1 with floor 0.1, 0.0162 with floor 0.3.
- **Crop mean luma:** 0.690 with none, 0.625 at 0.5, 0.41 at 1.

**What it shows (measured, the look is the owner's call):**
- **Local and guided add the most far-field contrast** (top third ×1.35 at 0.5 on DSC02368). The global veil removal
  adds less and only where the haze is even.
- **Local's box blur leaves a dark halo at depth edges** (a black blob on a tree top against fog, at 100%). Guided and
  fast guided do not.
- **Dehaze darkens:** mean luma drops 6–14% at 0.5 and 26–52% at 1. Noise in fog and sky grows about 1.7× at 0.5 and
  6× at 1. The `t` floor (0.1 against 0.3) barely matters in this crop.
- **Coloured airlight** (DSC02828, A = 0.07, 0.17, 0.40) loses chroma: 0.355 → 0.317 at 0.5.
- **A clear frame** (DSC02773) gains chroma and a little contrast, and 0.15% of its pixels crush to black at 0.5.

### Dehaze timing (built, 2026-12-14)

The `TIME=1` mode of `dehaze_probe` times the core, three runs each, on an Apple M1 Pro (8 cores) in a release build
with no default features. It measures `render::haze_map` on the full decode, then `render::develop_region` over the
whole 24 MP frame with dehaze off and with dehaze at 50. The `on` runs are given the map, so on minus off is the
per-pixel step alone. Other sessions were idle, but other processes were not controlled.

```bash
TIME=1 dehaze_probe <out> samples/DSC02368.ARW samples-sep/DSC01453.ARW samples/DSC02341.ARW
```

| photo | size | map | `haze_map` ms | develop off ms | develop on (50) ms |
|---|---|---|---|---|---|
| DSC02368 | 6000×4000 | 750×500 | 66 / 64 / 63 | 303 / 830 / 729 | 982 / 934 / 887 |
| DSC01453 | 6000×4000 | 750×500 | 100 / 92 / 82 | 378 / 698 / 615 | 947 / 881 / 774 |
| DSC02341 | 6000×4000 | 750×500 | 101 / 94 / 85 | 339 / 666 / 625 | 999 / 945 / 920 |

An earlier run of DSC02368 in the same build gave map 166 / 148 / 146, off 940 / 654 / 572 and on 910 / 1728 / 873.
The runs scatter a lot. Read roughly: the map takes 60–170 ms once per decode, and the per-pixel step adds about
200–300 ms to a full 24 MP CPU develop. The first `off` run is often the fastest of its three, which is noise, not a
warm-up effect in dehaze.

## Blown highlights rebuilt at decode (2026-12-26, S02 §3.2a)

Where the sample sensors saturate, as camera RGB after rawler's Rescale (1.0 = its white level): Panasonic GH4 0.99–1.00,
Canon 6D 1.01, Pentax K-5 1.03, Sony A6100 and Nikon D750 1.05 and above. The Olympus file clips nothing. So "clipped"
ramps from 0.90 to 0.98.

**Two channels clip far more often than three.** On DSC02612, DSC02719, DSC02720 and DSC03046 green and blue are blown on
7–14 % of the frame and all three on 0–2.5 %; on DSC02883 it is 36 % and 33 % against none. Red still holds the clouds.

What the new decode moves, all 38 sample RAWs measured (release build, as-shot white balance). "Near clipping" = a camera
channel above 0.90 or a result above 1.0; every other pixel is decoded
to the old bytes, and 9 files are throughout. They can still render differently: the old fade to neutral started at
0.75, and it no longer runs on these files. Files
where neither auto EV, airlight nor σ moved are left out. σ is `nr_sigma` × 1000 for Y, C1, C2.

| Photo | % near clipping | auto EV | largest value | haze airlight | σ × 1000 |
|---|---|---|---|---|---|
| DSC02341 | 3.478 | +0.954 → +0.971 | 1.75 → 3.66 | 1.126 → 1.884 | 4.27 / 5.28 / 3.56 → 4.33 / 5.47 / 3.55 |
| DSC02395 | 0.117 | +0.580 → +0.579 | 2.06 → 5.35 | 0.237 → 0.237 | 3.36 / 4.72 / 3.17 → 3.36 / 4.72 / 3.17 |
| DSC02450 | 0.706 | +2.000 → +2.000 | 1.96 → 4.43 | 0.492 → 0.684 | 14.89 / 23.32 / 15.57 → 14.92 / 23.39 / 15.60 |
| DSC02477 | 0.507 | +2.000 → +2.000 | 1.98 → 4.84 | 0.524 → 0.422 | 12.32 / 18.11 / 12.81 → 12.31 / 18.15 / 12.86 |
| DSC02504 | 2.993 | +2.000 → +2.000 | 1.92 → 4.43 | 0.922 → 1.010 | 17.65 / 26.32 / 17.09 → 17.76 / 26.87 / 17.24 |
| DSC02557 | 0.657 | +1.450 → +1.467 | 1.83 → 4.11 | 1.108 → 1.855 | 2.31 / 3.05 / 2.08 → 2.32 / 3.06 / 2.08 |
| DSC02612 | 9.926 | +1.453 → +1.594 | 1.49 → 2.25 | 1.146 → 2.061 | 4.61 / 5.80 / 3.72 → 4.94 / 6.16 / 3.81 |
| DSC02639 | 0.707 | +2.000 → +2.000 | 1.97 → 4.85 | 1.580 → 3.459 | 7.76 / 11.46 / 7.61 → 7.77 / 11.47 / 7.63 |
| DSC02666 | 18.138 | +0.437 → +0.498 | 1.97 → 3.56 | 1.602 → 3.513 | 4.05 / 4.74 / 3.06 → 4.64 / 4.82 / 3.08 |
| DSC02693 | 4.677 | -0.002 → +0.001 | 1.96 → 3.54 | 1.600 → 3.509 | 5.06 / 6.92 / 4.44 → 5.13 / 7.01 / 4.50 |
| DSC02718 | 0.292 | +1.539 → +1.539 | 1.51 → 2.23 | 0.597 → 0.542 | 10.80 / 14.26 / 9.27 → 10.81 / 14.27 / 9.29 |
| DSC02719 | 14.329 | +2.000 → +2.000 | 1.89 → 4.08 | 1.520 → 3.234 | 3.90 / 4.48 / 2.92 → 4.28 / 4.92 / 2.92 |
| DSC02720 | 15.098 | +2.000 → +2.000 | 1.89 → 3.91 | 1.518 → 3.229 | 3.79 / 4.53 / 2.94 → 4.19 / 4.94 / 2.94 |
| DSC02746 | 0.662 | +1.093 → +1.093 | 1.90 → 4.61 | 0.587 → 0.589 | 6.79 / 8.95 / 5.68 → 6.81 / 8.98 / 5.71 |
| DSC02773 | 3.011 | +2.000 → +2.000 | 1.92 → 4.12 | 1.281 → 2.484 | 17.01 / 26.49 / 16.69 → 17.31 / 27.06 / 16.82 |
| DSC02801 | 3.925 | +1.346 → +1.346 | 1.19 → 1.91 | 0.694 → 0.716 | 7.44 / 8.79 / 5.56 → 7.50 / 8.87 / 5.69 |
| DSC02883 | 46.486 | +0.772 → +1.573 | 1.67 → 2.64 | 1.288 → 2.442 | 2.82 / 2.50 / 1.46 → 4.15 / 5.15 / 1.51 |
| DSC03046 | 8.452 | +1.263 → +1.275 | 1.83 → 4.46 | 1.245 → 2.383 | 3.40 / 3.23 / 2.17 → 3.72 / 3.26 / 2.16 |
| canon-eos6d | 0.884 | -0.069 → -0.068 | 1.54 → 2.78 | 0.762 → 0.765 | 1.86 / 2.46 / 1.90 → 1.86 / 2.48 / 1.91 |
| nikon-d750 | 0.162 | +2.000 → +2.000 | 1.45 → 2.87 | 0.118 → 0.121 | 1.46 / 2.00 / 1.65 → 1.46 / 2.00 / 1.65 |
| pentax-k5 | 1.458 | +1.329 → +1.328 | 1.50 → 2.59 | 0.930 → 0.546 | 2.16 / 3.38 / 2.58 → 2.19 / 3.44 / 2.62 |

- **Auto EV** ignores pixels at 0.99 and above. More of a blown sky now passes that, so the rest sets the exposure:
  DSC02883 gets 0.80 EV brighter, DSC02612 0.14 and DSC02666 0.06; the other files move by less than 0.02.
- **Haze airlight** rises up to 2.2 times where the sky is blown, and falls on three files (Pentax most: 0.930 → 0.546),
  so dehaze will act differently on photos with blown areas. Not judged.
- **Auto white balance** skips pixels above 0.95, so it reads other pixels now. `full` gains move by up to 0.069 a channel
  (DSC02612). `assist` stops at a 15 % correction: DSC02720 and the Nikon D750 file were just inside and are now outside,
  so they lose their half correction. No file gains one.
- **A sensor that saturates below the ramp kept its tint** until the level was read from the file (next section). A white
  scene at daylight white balance, green short of red
  and blue in camera RGB: 0.00 at 0.98 of the white level, 0.26 at 0.95, 0.55 at 0.93, 0.77 at 0.90. The old fade hid
  that. No sample file saturates below 0.99.
- **Time:** rawler's develop with its calibration against the new one, one run per file on a shared Mac: 157–304 ms
  against 165–295 ms for a 24 MP ARW. No difference that can be told from the noise.

## Where a sensor stops, read from the file (2026-12-26, S02 §3.2a)

Sensor data of the 38 sample RAWs. "Ratio" = values in the fullest 0.2 % slice at the top, over those in the 5 % below it.

| Channels | ratio |
|---|---|
| 56 that pile up at the top of the range (Sony at 1.0686, Nikon 1.055, Pentax 1.032, Canon 1.016, Panasonic 1.000) | 0.72 to 210 |
| DSC02746 green: clipped, with a larger bright area just below; its red has 3.7 | 0.20 |
| the others with more than 1 in 100,000 values in the slice | 0.004 to 0.12 |
| the others with fewer, which never count | up to 0.50 |

- **No sample decode changed:** all 38 give the same bytes with and without the rule, because none stops under 0.98.
- **Samples moved down:** 22 clipped files with the white level raised so that the sensor stops at 0.90, 0.93 and 0.95: the level is
  found in all 66 cases; fully blown pixels have a tint of 0.0000 and no pixel with green blown is magenta. 15 files that clip
  nothing, with their brightest value moved to 0.90 and 0.95: none found in all 30. The Panasonic file is in neither group.
- **Without the rule** the synthetic white scene at 0.90 is magenta by 1.10 (`S02-A58`, white balance 3.289 / 1 / 1.41); with it 0.0000.
- **What a preset takes rebuilt channels back to.** The preset against a decode at its coefficients, Tungsten and Shade, 14 clipped
  files, sum of the 28 shares of the frame that are off:

| `top` | > 2/255 | > 8/255 |
|---|---|---|
| after the demosaic, without the top 1 in 10,000 pixels | 8.31 % | 0.488 % |
| sensor data, without the top 1 in 10,000 | 6.68 % | 0.223 % |
| sensor data, without the top 1 in 100,000 | 9.86 % | 0.314 % |
| highest value | 11.23 % | 0.576 % |
| **the pile (shipped)** | **4.87 %** | **0.156 %** |

  1 in 10,000 was also too coarse the other way: on DSC02395, DSC02718, DSC02746, the Canon and the Nikon file it missed channels
  that do clip and gave 1.0.

## Tone limit (2026-12-26, S02 §3.3a)

Slope of log2 brightness out over log2 brightness in (below 0 = tones inverted), the lowest over −12 to +9 EV, and the
largest shift against the formula without the limit. The "before" slopes are from an f64 prototype of the old formula, the rest from
`S02-A61` on the shipped f32 code.

| Sliders | slope before | slope now | largest shift, EV |
|---|---|---|---|
| Highlights −80 | 0.142 | same | 0 |
| Highlights −100 | −0.072 | 0.055 | 0.178 |
| Shadows +100 | 0.142 | 0.159 | 0.029 |
| Whites −100, Whites +100 | 0.142 | same | 0 |
| Blacks −100, Blacks +100 | 0.428 | same | 0 |
| Shadows +60, Highlights −60 | 0.251 | same | 0 |
| Shadows +80, Highlights −80 | 0.002 | 0.062 | 0.086 |
| Shadows +100, Highlights −100 | −0.248 | 0.050 | 0.428 |
| Highlights −100, Whites −100 | −0.120 | 0.054 | 0.278 |

- **Lowest slope over 133,203 sets of totals** (all four sliders together, to ±250, and to ±100,000): 0.041.
- **Any mix within ±50:** at most 0.018 EV (+50, +50, +12.5, −50 for shadows, highlights, blacks, whites). **Within ±100:** at
  most 0.670 EV (+100, +100, +100, −100). Within ±30, for one slider up to ±80 and for every bundled preset: 0.
- **Highlights beyond −100 do almost nothing more:** the bump cannot fall faster without inverting, so it stops at about
  1.3 EV (prototype). A stronger highlight recovery needs a wider curve, not a bigger number.

## `wb_preset` without a decode (2026-12-26, S02 §3.5)

A preset applied to the as-shot decode against a decode with the preset's coefficients (what the app did before): 33 ARW
samples and 5 of other makers, Tungsten and Shade, neutral look, whole frame after auto exposure, 8-bit. Temporary probe, release build.

- **Unclipped pixels are the same.** The files with nothing clipped differ by at most 1/255, a few of them on under 0.0003 %
  of the pixels by more. The decode must keep negative values for that: clamped at 0, up to 18.4 % of the pixels of
  DSC02504 were off by more than 2/255.
- **Clipped pixels are close, not equal**, because the decode does not keep which channels clipped. The worst files:

| Photo | clipped % | preset | > 2/255 | > 8/255 | max | auto EV, new / old |
|---|---|---|---|---|---|---|
| DSC02612 | 7.7 | tungsten | 3.27 % | 1.15 % | 71 | 1.9857 / 1.9857 |
| DSC02666 | 17.2 | tungsten | 5.05 % | 1.48 % | 93 | 1.0209 / 1.0211 |
| DSC02719 | 13.7 | tungsten | 4.70 % | 1.78 % | 151 | 2.0000 / 2.0000 |
| DSC02720 | 14.4 | tungsten | 5.91 % | 1.78 % | 153 | 2.0000 / 2.0000 |
| DSC02883 | 39.4 | tungsten | 9.50 % | 0.004 % | 48 | 0.1876 / 0.1884 |
| DSC02883 | 39.4 | shade | 3.77 % | 0.011 % | 21 | 1.7337 / 1.7351 |
| DSC02504 | 1.7 | tungsten | 0.21 % | 0.06 % | 245 | 2.0000 / 2.0000 |

- **What the clipped channels go back to matters.** Undone to the white level (1.0), 18.95 % of DSC02883 was off by more
  than 8/255, because Sony sensors record up to 1.07; undone to the highest value of each channel in the file, 0.004 %. Now it is the level
  where the values pile up: § "Where a sensor stops".
- **Not covered:** a blue sky photographed as shot under lamps, with green and blue blown. Stage 1 lifts green there and the way back is wrong
  (`S02-A62`, synthetic): the sky turns white earlier than with a decode. On the samples such pixels are at most 0.017 % of a frame.
- **Auto EV and auto white balance** are measured at the preset's balance, as before. Measured as shot instead, Tungsten
  would come out 0.3 to 0.6 EV different from what it was.
- **Time:** the preset on a 24 MP frame takes 44–70 ms on its own (all cores), against 151–242 ms for the decode it
  replaces, file read not counted.

## Catmull-Rom resample, linear resize (2026-12-26, S02 §3.9, S08 §2.3)

Goldens re-blessed for the new sampler, old against new, R / G / B of 255: `slider-straighten` max 8 / 7 / 7, mean 0.097 / 0.090 / 0.087;
`nonraw_straighten` (through a JPEG) max 22 / 11 / 15, mean 0.508 / 0.424 / 0.581. No other existing golden changed.

Stage timers (`RAWFLOW_TIMINGS`) of `rawflow render` on a copy of DSC02719 (24 MP, lens corrected), release builds, old and new
run in turn, median of 7, on a Mac with other builds running.

| Stage | Load average | bilinear, encoded resize | new |
|---|---|---|---|
| geometry, first version of the sampler (rows copied) | 11 to 14 | 113 and 130 ms | 284 and 308 ms |
| geometry, shipped version (rows read in place, same JPEG bytes) | 20 | 200 ms | 425 ms (first version in the same runs: 508 ms) |
| resize to 2048 px (`render --size`, no sharpening) | 11 | 17.8 ms | 95.1 ms |

- **To be measured again on a quiet Mac:** the shipped sampler only has the row at load 20.
- One thread, sampler alone (a small program outside the repo): 11.8 ns a pixel bilinear, 39 rows copied, 19.8 rows read in place.
- **Accuracy** (calculated in f64 outside the repo): a wave of 5 px a cycle, straightened 3°, is off by 0.0372 with bilinear, 0.0076 with
  Catmull-Rom, 0.0075 without the limit to the 2 × 2 pixels around.
- **Resize and sharpening together** (calculated): waves of 8, 5, 3.7, 3 and 2.3 output pixels keep 0.99, 0.97, 0.91, 0.84 and 0.67
  of their strength, against 0.95, 0.88, 0.78, 0.68 and 0.52 without the sharpening; never above 1.

## Masks (2026-12-26, S02 §3.3c)

Temporary probe, release build, DSC02719.ARW (6000 × 4000, grid 1536 × 1024), 7 runs each. **The Mac was busy with other builds**
(load average 17 at the start, 48 at the end), so the lowest value says most; to be measured again on a quiet Mac.

| Grid of one mask | lowest | median | highest |
|---|---|---|---|
| gradient | 2.1 ms | 5.8 | 11.4 |
| ellipse | 2.1 ms | 5.7 | 22.0 |
| people (made-up model answer; the model's own time is not in it) | 23.9 ms | 30.1 | 94.1 |
| gradient with a brightness range | 18.3 ms | 33.2 | 79.8 |
| gradient with a colour range | 23.0 ms | 42.2 | 85.6 |
| brush, 1 stroke of 20 points, radius 0.02 | 1.1 ms | 9.4 | 12.8 |
| brush, 40 strokes, radius 0.02 | 4.6 ms | 16.4 | 32.9 |
| brush, 400 strokes of 20 points (the limit), radius 0.02 | 24.2 ms | 31.3 | 59.6 |
| brush, 400 strokes of 20 points at the largest radius, 0.25 | 1,512 ms | 1,659 | 1,908 |
| eight masks (2 gradients, 2 ellipses, 2 brushes of 40 strokes, both ranges) | 90.1 ms | 188.8 | 264.3 |

| `render` of the RAW to a full-size JPEG, `true-natural` | lowest | median | highest |
|---|---|---|---|
| no mask | 1,432 ms | 1,703 | 2,546 |
| 1 mask, a gradient, all nine sliders | 2,459 ms | 2,815 | 3,426 |
| the eight masks, all nine sliders | 3,115 ms | 3,716 | 4,404 |

- **The first mask costs most:** the slider formulas run per pixel instead of once per photo. Seven more add only their weights.
- **The largest brush** is far over the 10 ms the design allows before the preview should keep all but the last stroke.
- **"No person found", measured 2026-12-26** with `S02-A66` on 960 px copies of the 37 camera JPEGs, sorted by eye before. The 16 photos with people have a
  raw maximum of 0.98 to 1.0. Of the 17 without, 11 are under 0.25, one is at 0.71 (02722) and five at 0.99 to 1.0 (02273, 02274, 02423, 02721, 02723), which
  no limit can separate. Unclear ones: 02272 0.08; 02275, 02395 and 02938 1.0. `FOUND_MIN` stays at 0.5.
- **The people model runs on the CPU.** ONNX Runtime's macOS default, CoreML, compiled it for the Neural Engine for about 14 s in every process.
  One `render --size 900` of DSC02773.ARW with a people mask, release build: 16.8 s before, 1.8 s after (6.5 s the first time, file not yet
  cached); the two pictures differ by 55 dB PSNR. A long batch was not timed.

### Masks in the preview (2026-12-26, S03 §2.27)

Temporary probe, release build, DSC02719.ARW (6000 × 4000), `Fit` at 1600 × 1067, M1 Pro, `Frame.ms`: lowest / median / highest of 15 frames.
Load average 8 to 11 (another build ran), so the lowest value says most. A brush here is 40 strokes of 20 points at radius 0.02; the
eight masks are that brush, two more with the same strokes as each other (they share a grid, so 7 grids), 3 gradients and 2 ellipses, two of the eight with a range. All nine sliders are set.

| `Fit` frame | slider drag | newest stroke grows | a new stroke | slider with `show_mask` |
|---|---|---|---|---|
| GPU, no mask | 1.1 / 1.9 / 2.0 ms | | | |
| GPU, 1 mask (brush) | 1.6 / 1.8 / 2.3 | 4.1 / 4.7 / 6.5 | 5.7 / 5.9 / 6.3 | 5.5 / 5.8 / 7.0 |
| GPU, 8 masks | 1.8 / 2.2 / 2.7 | 4.0 / 4.3 / 4.7 | 4.7 / 4.9 / 8.3 | 5.8 / 5.9 / 7.5 |
| GPU, 1 brush of 400 strokes at radius 0.25 | 1.5 / 1.8 / 3.7 | 5.8 / 6.5 / 8.2 | 9.7 / 11.0 / 19.2 | 5.7 / 6.2 / 6.7 |
| CPU while dragging (half size), no mask | 3.0 / 3.4 / 4.4 | | | |
| CPU while dragging, 1 mask | 6.7 / 7.6 / 17.0 | 8.3 / 9.1 / 13.9 | 9.6 / 12.1 / 20.0 | 10.2 / 11.3 / 14.8 |
| CPU while dragging, 8 masks | 9.8 / 12.2 / 20.8 | 11.6 / 14.4 / 18.5 | 11.9 / 13.9 / 20.6 | 12.8 / 14.6 / 22.1 |
| CPU, no mask | 13.3 / 20.0 / 39.6 | | | |
| CPU, 1 mask | 30.8 / 46.4 / 68.9 | 31.3 / 50.8 / 77.5 | 32.6 / 46.4 / 67.2 | 31.5 / 36.7 / 44.3 |
| CPU, 8 masks | 40.5 / 42.6 / 47.2 | 43.0 / 46.6 / 72.0 | 39.5 / 51.1 / 76.6 | 38.9 / 44.8 / 52.5 |

- **First frame with the masks** (all grids built, one run each, GPU): 1 brush 13.6 ms, 8 masks 37.9 ms, the largest brush 846 ms (1,347 ms on the
  CPU path). It holds the photo's render lock.
- **Render lock at the first people mask**, with a made-up answer already there: the frame takes 11.9 / 13.6 / 16.3 ms on the GPU and
  36.3 / 37.8 / 47.5 on the CPU (7 runs), all of it under the lock. The model itself runs before that, outside the lock (`S03-A67`). **Its own time is not
  measured alone:** see the CPU note above.
- **Memory:** 1 brush 12.6 MB and 8 masks 69.2 MB beside the decode; on the GPU 3.1 MB and 25.2 MB. Eight different grids, two kept
  brushes and the tones of a range add up to 81.8 MB.

## Noise reduction during a slider drag (2026-12-26, S02 §3.4)

The GPU ran the `nr` passes on every frame of a drag, also when only a later step changed. Now the planes are kept with the
uploaded rectangle until something they were made from changes. Exposure moved in 60 steps through `Engine::render`, `nr` luma and
colour 60, on DSC02341.ARW in a 2400×1600 view, `dragging`; release build, Apple M1 Pro, temporary test. The first frame is left out.

| View | `nr` | Passes, before / after | Median, before / after | p95, before / after |
|---|---|---|---|---|
| Fit (1067×1600) | off | 3 / 3 | 4.96 / 4.29 ms | 8.61 / 5.65 ms |
| Fit | on | 7 / 3 | 9.63 / 4.58 ms | 14.78 / 8.44 ms |
| 1:1 (2400×1600) | off | 3 / 3 | 9.14 / 5.65 ms | 14.84 / 8.81 ms |
| 1:1 | on | 9 / 3 | 33.40 / 6.92 ms | 40.06 / 8.71 ms |

- **Measured on a loaded Mac** (load average 164 just after the second run), one run each: the "off" rows, which did not change, show how much
  that moves the numbers.
- A drag of a noise reduction slider itself still runs every pass.

## Faces and automatic exposure (2026-12-26, S02 §3.3d)

Automatic exposure lifts the median of the photo to 0.18 by up to 2 EV, which washes out a lit face in a dark scene. Temporary probe on
the 33 sample RAWs: the bundled YuNet detector on the decode, then the median luminance of the inner 60% of each box in the decode at the
measured auto EV ("skin") and in the camera's JPEG at the same place. The JPEG value is given in linear light and, to compare it with
the decode, put back through the neutral tone curve ("as scene"). Side = √(box area) / the photo's long side.

| Photo | Auto EV | Score | Side | Main | Skin | JPEG | JPEG as scene | EV used now |
|---|---|---|---|---|---|---|---|---|
| 02341 | +0.97 | 0.90 | 0.060 | yes | 0.27 | 0.40 | 0.37 | +0.97 |
| 02341 | +0.97 | 0.82 | 0.043 | yes | 0.12 | 0.13 | 0.14 | +0.97 |
| 02395 | +0.58 | 0.62 | 0.059 | no | 0.15 | 0.21 | 0.21 | +0.58 |
| 02477 | +2.00 | 0.92 | 0.118 | yes | 0.50 | 0.29 | 0.27 | **+1.25** |
| 02504 | +2.00 | 0.94 | 0.143 | yes | 0.63 | 0.35 | 0.33 | **+0.93** |
| 02612 | +1.59 | 0.84 | 0.051 | yes | 0.20 | 0.20 | 0.19 | +1.59 |
| 02612 | +1.59 | 0.72 | 0.023 | no | 0.19 | 0.17 | 0.17 | +1.59 |
| 02639 | +2.00 | 0.93 | 0.098 | yes | 0.52 | 0.33 | 0.31 | **+1.21** |
| 02666 | +0.50 | 0.94 | 0.119 | yes | 0.07 | 0.13 | 0.14 | +0.50 |
| 02693 | +0.00 | 0.91 | 0.095 | yes | 0.12 | 0.29 | 0.27 | +0.00 |
| 02746 | +1.09 | 0.91 | 0.043 | yes | 0.14 | 0.19 | 0.19 | +1.09 |
| 02773 | +2.00 | 0.93 | 0.093 | yes | 0.57 | 0.30 | 0.28 | **+1.08** |
| 02773 | +2.00 | 0.91 | 0.041 | no | 0.32 | 0.15 | 0.15 | **+1.08** |
| 02773 | +2.00 | 0.88 | 0.047 | no | 0.64 | 0.34 | 0.32 | **+1.08** |
| 02801 | +1.35 | 0.92 | 0.099 | yes | 0.05 | 0.05 | 0.07 | +1.35 |
| 02855 | +1.43 | 0.89 | 0.054 | yes | 0.04 | 0.04 | 0.06 | +1.43 |
| 02883 | +1.57 | 0.91 | 0.144 | yes | 0.10 | 0.09 | 0.10 | +1.57 |
| 02883 | +1.57 | 0.67 | 0.028 | no | 0.18 | 0.21 | 0.20 | +1.57 |
| 02883 | +1.57 | 0.66 | 0.020 | no | 0.16 | 0.16 | 0.16 | +1.57 |
| 02909 | +0.25 | 0.93 | 0.108 | yes | 0.06 | 0.11 | 0.12 | +0.25 |
| 02992 | -0.14 | 0.92 | 0.112 | yes | 0.03 | 0.09 | 0.11 | -0.14 |
| 03019 | +0.14 | 0.92 | 0.080 | yes | 0.01 | 0.00 | 0.01 | +0.14 |
| 03046 | +1.27 | 0.84 | 0.042 | yes | 0.06 | 0.05 | 0.07 | +1.27 |
| 03046 | +1.27 | 0.79 | 0.017 | no | 0.10 | 0.11 | 0.12 | +1.27 |
| 03046 | +1.27 | 0.76 | 0.016 | no | 0.10 | 0.12 | 0.13 | +1.27 |
| 03046 | +1.27 | 0.62 | 0.017 | no | 0.11 | 0.10 | 0.12 | +1.27 |

- **The limit is 0.30.** The main faces that wash out are at 0.50 to 0.63 (two smaller ones in 02773 at 0.32 and 0.64); the camera gives the brightest one in each photo 0.27 to
  0.33. Every other main face is at 0.27 or less and is not touched. 02341 is a painted portrait at 0.27: the nearest to the limit from below.
- **Four photos change:** 02773 by −0.92 EV, 02504 by −1.07, 02639 by −0.79, 02477 by −0.75. The other 29 are byte-identical
  JPEGs before and after (`render --size 1600`, `true-natural`).
- **No false face** with a score of 0.8 or more. No box at all on 02368, 02423, 02450, 02530, 02557, 02585, 02718, 02719, 02720, 02721, 02722, 02723, 02828, 02938, 02965, 03073, nor on the JPEGs 02273 and 02274
  (no RAW here, so no automatic exposure). 02395 has one at 0.62.
- **What the limits rest on:** the smallest main face that is alone or largest has side 0.042, unsure ones score 0.62 to 0.79. 0.8, 0.03 and 0.7 of the largest
  lie in the gaps of these samples: one camera and few people, so not many skin tones.
- **Small faces count less** (same day, after a review): at first a face counted from 0.4 of the largest one's side, and in full from side 0.03. The
  passer-by of side 0.047 then set 02773 to +0.91 EV. Now it takes 0.7 of the largest, and a face under side 0.06 takes only a part away, down to nothing at
  0.03. 02773 is the only sample that changed with this. 0.7 and 0.06 are judgement: no sample has a small lit face alone or beside a large dark one.
- **On the CPU instead of CoreML** (ONNX Runtime's macOS default): loading the two face models takes 40 ms instead of 4.6 s, one detection 15 to 24 ms
  (once 53) instead of 7 to 19; the boxes and skin values agree to 0.01. This is also what cull uses now.
- **Added time:** the small picture takes 25 to 37 ms (once 97) and the detection comes on top: about 45 ms once per export and once per opened
  photo, at its first frame, plus 40 ms for the first photo of a process. Only when the measured auto EV is above 0. One `render --size 1600` in its own
  process, 8 runs each, before / after, lowest and median: DSC02504 955 / 1,047 and 1,106 / 1,258 ms; DSC02883 969 / 1,002 and 1,179 / 1,294 ms. The
  Mac was busy (load average over 100), and the first frame in the app was not timed by itself.

## Straight lines and levelling (2026-12-28, S15 §3.5)

**Result: auto level does not pass, so it and Upright are not in the product.** Draw a line and Guided are (`crates/core/src/level.rs`).

Spike: `spikes/level` (`cargo run --release -- <cache dir> <raw>...`). Segment detector from textbook steps (Gaussian gradient, non-maximum suppression, regions of one direction,
split, least squares), then a vote over the tilt in which upright lines may fan out from the middle. Each photo is decoded, lens corrected, made 2,400 px long, turned in its pixels with
the product's resample by ±1, ±2.5, ±5 and ±8°, shrunk to 1,200 px and measured. The tilts found must differ by the turn. An answer under 0.3° is "nothing to do"; over 10° or weak is "not sure".

51 CC0 samples, 47 decoded (4 Nikon files are refused as damaged or incomplete), so 376 turned photos. The limits were chosen on every second photo (23) and then tried on the other 24.

| What "sure" needs | Half | Levels | Nothing to do | Not sure | Against the unturned photo: within 1° / beyond 2° | Between turned ones: within 1° / beyond 2° |
|---|---|---|---|---|---|---|
| First guess: 5 segments, total 0.8 of the long side, 30 % of all near lines, lead 1.5 | tuned | 45 of 184 (24 %) | 3 | 136 | 44 of 44 / 0 | 100 % / 0 of 161 |
| | held out | 43 of 192 (22 %) | 1 | 148 | 27 of 27 / 0 | 100 % / 0 of 131 |
| 3 segments, total 0.1, 25 %, lead 1.3 (the most that act with 3 agreeing) | tuned | 76 of 184 (41 %) | 4 | 104 | 72 of 72 / 0 | 99.6 % / 0 of 253 |
| | held out | 64 of 192 (33 %) | 2 | 126 | 47 of 47 / 0 | 98.4 % / 0 of 182 |
| 1 segment, total 0.15, 10 %, no lead (the most that act at all) | tuned | 100 of 184 (54 %) | 5 | 79 | 97.7 % of 88 / 0 | 95.0 % / 3 of 319 |
| | held out | 133 of 192 (69 %) | 3 | 56 | 123 of 123 / 0 | 98.6 % / 0 of 424 |

- **Why it fails:** with at least 3 segments agreeing it levels 140 of 376 (37 %), under the 40 % asked for (33 % on the photos it was not tuned on).
- **The last row meets the three numbers and is not a pass.** One branch or one roof edge is enough there. It turns with the photo, so this test calls it right. "Enough lines agree" is what the row gives up.
- **What this test cannot show:** whether a tilt is true, only that it follows the photo. By eye (an agent's, not a judgement): the −3° for `canon-eos-250d-3387` rests on floor tiles that run away from the
  camera, not on anything level. All 9 turned pictures of one photo also count as 9, though they are not independent.
- **Test 1c itself is not done.** It needs the owner's own hand-set angles, which were not used here.
- Many of these samples have few straight lines (woods, flowers, close-ups), so the share acted on may be higher on trips. Only test 1c can say.
- Upright was not built or measured: it needs the same agreement plus one more unknown.

**Can three sliders hold any guided lines?** No. Four lines (two level, two upright) ask for four things; straighten, vertical and horizontal are three. What is left over is a slant (shear), which no
slider makes. Up to three lines fit exactly unless a slider reaches its end. With four, Guided takes the best compromise and refuses when a line stays more than 1° off (1° is a proposal: `MAX_RESIDUAL_DEG`).

**Empty corners with Vertical and Horizontal** are cropped already, always (`geometry::Perspective`; test `perspective_crop_and_uncropped_stay_within_bounds`), so nothing was added.

## Smart lasso: pulling a loose line in to an edge (2026-12-28, S15 §3.6)

**Result: our own colour-and-edge method does not pass, so the product has the plain lasso only.** On clear objects it had never seen it was usable or better on 8 of 14 (57 %); 8 of 10 was asked for.
Speed is no problem: about 60 to 110 ms per loop.

Spike: `spikes/lasso` (`cargo run --release -- run <cache dir> fresh.txt <raw dir>`). Outside the line is background. Colours outside and inside are summed up as up to 16 blobs of colour and place each; every cell
of a 384-cell piece is priced as one or the other; the cheapest outline that likes to run along edges is found (total variation, Chambolle and Pock 2011), and the blobs are made again from it, five times. The largest
piece is kept without its holes. No model, no random numbers. 42 loose, wobbly loops on 18 CC0 samples, each decode shrunk to 3,000 px.

An agent looked at each overlay; **the owner has not judged them.** Good: the outline follows the object. Usable: one more loop or brush stroke repairs it. Bad: the rest.

| Set | Good | Usable | Bad |
|---|---|---|---|
| **Fresh (the gate): 14 clear objects, picked after the settings were fixed** | 4: apple, bananas, green toy, window | 4: chimney, yellow bin (with the fence behind it), white house (without its roof), tomatoes | 6: white flower (with its leaves), white cap (a third missing), firs at sunset (with the bright sky), orange house, two clay animals beside others |
| First gate: 16 clear objects, final settings | 7: toy, packet, two colour charts, ferry, salami, tower | 6: bottle, car, conifer, ship, barn, coffee bag | 3: tomato, red apple, coffee tin |
| Used from the start for tuning: 6 | 2 | 3 | 1: clay animal beside others |

- **The first settings** were usable or better on about 10 of the 16 in the first gate. That set was then used for tuning (85 random settings and some by hand), so its 13 of 16 is no proof. The fresh set is.
- **Why it fails:** (1) part of the object has a colour that is also outside the line, such as a red apple beside tomatoes or a clay animal beside two more: that part is cut off; (2) something inside the line
  is seen nowhere outside it, such as the bright strip of sky behind the firs: it is taken in. More tuning moved errors from one kind to the other. Colour and edges do not say what belongs together.
- **Where it is good:** one object with its own colours in front of something even. The ferry, the tower, the charts and the salami are close to exact.
- **Time per loop,** lowest and middle of 7 runs, all 42 loops: 56 to 108 ms and 58 to 112 ms, without the decode, on a busy Mac.
- **Six loops expected to be hard** (a ring, a trunk, three trees, a planted barrel) did better than expected: only the willow was bad. The ring's hole is always filled.
- **Next, if wanted:** the small model as an optional download (S15 §3.6). Its licence was not read and its lasso input not tested here.
