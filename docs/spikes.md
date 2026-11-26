# P0 spikes: results

Machine: Apple M1 Pro, 16 GB, macOS (Darwin 25.5). Rust 1.90, release builds.
Status: **in progress.** The source reading below is done. Every measured number still needs the owner's A6100 ARWs.

## S1. What `rawler` 0.8.0 returns (from reading its source, not measured yet)

- `decoder.raw_image()` returns the **raw mosaic**: `cpp=1` for Bayer, plus `wb_coeffs`, black/white levels, `active_area`, `crop_area`, `orientation` and colour matrices.
- `RawDevelop` is a built-in develop. Its steps can be configured: Rescale → Demosaic (**PPG** for Bayer) → CropActiveArea → WhiteBalance → Calibrate (camera→XYZ D65 matrix, then sRGB primaries) → CropDefault → **SRgb (gamma)**.
- The default step list bakes in sRGB gamma. Dropping the `SRgb` step gives **linear f32 RGB**, so the answer to the three-way question is (b): a **built-in develop that stays linear when configured**. P1 does **not** need its own demosaic or colour matrix. It uses `RawDevelop::new_with([...without SRgb])`.
- **Half-size path:** a superpixel demosaic exists (`imgop/sensor/bayer/superpixel.rs`). Whether it is selectable through `RawDevelop` still needs to be confirmed when the spike runs.
- **Highlights:** I found no highlight reconstruction in the develop path. Clipped channels are clipped. To be measured: how many pixels clip on bright skies, and whether we need our own blend.
- **Embedded JPEG:** the ARW decoder's `preview_image()` reads EXIF `JPEGInterchangeFormat` from IFD0. The resolution is still to be measured.
- **A6100 support:** `data/cameras/sony/a6100.toml` is present, and rawler's rawdb has an `ILCE-6100 ISO 100 14-bit compressed` sample.

## Spike harness

`spikes/` is a separate crate and not a workspace member. Run it with:

```bash
cargo run --release --manifest-path spikes/Cargo.toml -- <dir-with-ARWs> <out-dir>
```

For each file it prints: raw dimensions/WB/levels/crop, decode ms, preview and thumbnail size and ms, linear develop ms, min/max, % clipped, median luminance, JPEG write ms, and peak RSS. It also writes `.dev.jpg` and `.preview.jpg` side by side so colour can be compared by eye.

## Still to measure

S1–S3 numbers on 5 ARWs · S4 `rsraw` comparison · S5 CLIP latency/size/licence · S6 `rclone cryptcheck` on `hetzner-crypt:` (its underlying remote is SFTP).
