# Noise reduction: findings and plan (2026-12-13, waiting for the owner's OK)

Nothing here is built yet. The measured numbers are in `docs/spikes.md` § "noise reduction". The crops for judging by eye
are in `/Volumes/ExtSSD/rawflow/tmp/nr-probe-biasfix/*.png`. Each one shows, left to right: none, bilateral 100/100,
wavelet 1.5/3.

## What exists

`detail.nr` has two sliders, `luma` and `color` (0–100).
- **Where it runs:** in scene-linear, after the clamp and highlight desaturation, before the exposure gain
  (`render.rs` `nr_denoise`, S02 §3.4).
- **What it is:** a bilateral filter. Luma uses a 5×5 window and chroma a 7×7 window (R−Y, B−Y). The range test runs on
  √Y.
- **GPU preview:** the same filter is in `preview.wgsl` `nr_window`.
- **Below scale 0.2** the luma half is skipped, because σd = 1.5·s falls under 0.3.
- **Presets:** only `presets/candlelight.json` sets it (25/40).

On the five ISO 2000–6400 a6100 frames:
- At 100 it removes the finest grain almost entirely (the waxy look).
- It leaves about half the coarse, blotchy luma noise. The windows are too small to reach it, and the slider tops out
  there.
- It brightens shadows a little, by +5…+17/1000. Averaging before the concave tone curve does that, and it is expected.

## Proposal

Replace the bilateral filter inside `detail.nr` with **wavelet shrinkage**. It stays at the same spot in the pipeline.

1. **Algorithm** (rawflow's own code, from textbook maths: à-trous B3 spline, Starck & Murtagh; no darktable code):
   - √ of each channel first: photon noise grows with √signal, so after √ it is about the same everywhere.
   - Turn the result into opponent planes: Y, C1, C2.
   - Split each plane into 5 detail bands plus a residual and soft-threshold each band.
     - Luma uses bands 1–3, with the `detail` control (below) protecting band 1.
     - Chroma uses all 5 bands, because colour blotches are coarse.
   - Back to RGB, square, and add each channel's noise variance back (the unbiased inverse). Without that step the
     prototype darkened shadows by up to 30/1000.
2. **The noise σ is measured once per photo**, on the full decode, the same way auto EV is (MAD of the finest band).
   It is stored beside auto EV, so export, the CPU preview and the GPU see the same σ. A preview rectangle never
   measures its own, which keeps S03-A17 (region = export) true.
   - This makes the sliders noise-aware: `luma 40` means "shrink by 0.4 × this photo's noise", so one preset value works
     at ISO 200 and ISO 6400.
   - At preview scale `s < 1` the σ is scaled by `s` (a box downscale averages the noise). S03 item 14 already allows
     an approximate preview below `s = 1`.
3. **Controls (schema change):**
   - Keep `nr.luma` and `nr.color` (0–100). Their meaning changes to strength in noise σ.
   - Add one new field, `nr.detail` (0–100, default 50). It sets how much of the finest luma band is kept, so fine
     texture is not turned to wax.
   - No `smoothness` or `contrast` sliders yet. Add them if the owner misses them after trying it.
4. **Versioning:** old documents and `candlelight` will render differently, so `PIPELINE_VERSION` goes from 4 to 5.
   - Under S02 rule 4, every export with NR on then shows as "changed".
   - `candlelight` is re-tuned so it looks the same to the owner, and its golden and the two `nr_*` goldens are
     re-blessed once.
   - The bilateral code is deleted, not kept as a legacy mode. Owner decision, see the questions.
5. **GPU preview:** NR adds 12 passes when it is on and none when it is neutral.
   - 1 pass to take √ and turn to opponent planes, 5 levels × 2 separable 5-tap passes, and 1 recombine pass.
   - The intermediates are `rgba32float`.
   - The soft threshold runs the same f32 maths as the CPU, summed in the same order.
   - The parity test gets an NR-on case. The tolerance stays at max 2/255 and mean 0.25/255.
6. **Preview margin (S03 §3.3):** five levels reach 2·(1+2+4+8+16) = 62 px, so the NR part of the margin grows from
   3 to 62 px. Each side of the uploaded texture grows by about 118·s px.
7. **Speed budget:** the CPU prototype takes 1.1–1.7 s on 24 MP (bilateral: 1.3–2.0 s). The GPU cost is measured after
   the build and recorded as measured (12 passes; the current whole frame is about 5 ms).
8. **Tests:**
   - Goldens: uniform image unchanged (S02-A26 kept); `detail` 0 and 100; a dark chart for the mean shift.
   - A unit test against an independent f64 loop.
   - A parity case.
   - The probe numbers re-run on the built code, recorded in `docs/spikes.md`.

Wiring: the `Nr` struct (`edit.rs`), `Params.nr_detail` (`look.rs`), the S01, S02 and S03 spec rows, and
`docs/preset-schema.md`. The CLI and `crates/api` need nothing new, because the field travels inside the edit document.

## The other options asked about

| Option | Verdict | Why |
|---|---|---|
| Non-local means | drop | Best quality of the classic filters, but 10–50× slower and hard to run at preview rates on the GPU. |
| Guided filter | drop | An edge-preserving smoother like the bilateral, with the same waxy result. (`subject.rs` uses one for masks; that's a different job.) |
| Chroma in a proper colour space | in the plan | Opponent planes on √RGB, with the unbiased inverse. A perceptual space (Lab) would put the √ step's noise model in the wrong place. |
| Denoise on the raw data, before demosaic | defer | rawler's `develop_intermediate` takes the `RawImage`, so we could denoise `RawImage.data` where `wb_preset` already hooks in (`render.rs` 265–288). But then every NR slider move would need a fresh decode (the S03 item 6 path, about 1 s): no live slider. Where NR runs now (linear, before exposure) already gets the simple noise model. Revisit with an AI demosaic and denoise (blueprint tier L). |
| Hot pixels | defer | The samples have no long exposures (the longest at high ISO is 1/20 s), so nothing to measure on. A cheap fix is to replace a pixel brighter than k× all 8 neighbours with their median. Build it when the owner sees hot pixels. |
| Banding | drop | No banding seen in the a6100 samples, and the sensor is not known for it. |
| "Degrain" (film grain on scans) | no separate op | The same wavelet tool on a JPEG or TIFF scan. σ is measured per photo, so it adapts. A coarser grain needs only the luma bands moved up a level, which `detail` 0 already does. |
| AI denoise | blueprint tier L | Unchanged. |

## Questions for the owner

1. OK to replace the bilateral filter, with `PIPELINE_VERSION` 5 and every NR export marked "changed"? Or keep it as a
   legacy mode for old edits?
2. Is one new control (`detail`) enough to start?
3. Any photos above ISO 6400, or from another camera at high ISO? The test set is five a6100 frames, two of them at 6400.
4. Judge the crops: does the right-hand panel look better than the middle one to you?

## Concepts this uses (learning mode)

- **Variance stabilisation and Jensen's bias:** √ makes photon noise the same size everywhere. Squaring back after
  smoothing loses the noise's own energy, so shadows go dark unless you add σ² back.
- **À-trous wavelets and soft thresholding:** blur repeatedly with growing holes. Each difference between two blur
  steps is one band of detail. Small values in a band are mostly noise, so shrink them towards 0.
- **One measurement, shared by CPU and GPU:** like auto EV, the noise σ is measured once on the whole photo and passed
  down, so a zoomed preview rectangle matches the export.
