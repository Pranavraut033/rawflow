# Noise reduction: findings and plan (2026-12-13)

**Status: Option B (wavelet) is built**, chosen by the owner on 2026-12-13. It replaced the bilateral filter and added
`detail.nr.detail`; PIPELINE_VERSION is 5. Spec: S02 §3.4, S03 §3.3. Numbers: `docs/spikes.md`, third run. Crops of the
built version: `/Volumes/ExtSSD/rawflow/tmp/nr-probe-v3/*.png` (left to right: none, 30/50/50, 50/75/50, 80/100/30).
Noise-aware sharpen masking (below) was not approved and is not built. The rest of this file is the plan as written
before the build.
- **Numbers:** `docs/spikes.md` § "noise reduction", two runs.
- **Crops for judging by eye:** `/Volumes/ExtSSD/rawflow/tmp/nr-probe-v2/*.png`. Each one shows, left to right: none,
  today's NR at 100/100, wavelet prototype 1.5/3.

## What exists

`detail.nr` has two sliders, `luma` and `color` (0–100).
- **Where it runs:** in scene-linear, after the clamp and highlight desaturation, before the exposure gain
  (`render.rs:1696` `nr_denoise`, S02 §3.4).
- **What it is:** a bilateral filter. Luma uses a 5×5 window and chroma a 7×7 window (R−Y, B−Y). The range test runs on
  √Y.
- **GPU preview:** the same filter is in `preview.wgsl:175` `nr_window`.
- **Presets:** only `presets/candlelight.json` sets it (25/40).
- **Sharpening already runs after it.** `detail.sharpen` is an unsharp mask on Y with amount, radius and masking, in the
  display stage (`render.rs:1810`).

## What the measurements say

On five a6100 frames at ISO 2000–6400 and two at ISO 100:

1. **Luma at high ISO: today's filter holds up.** At 100 it removes more coarse luma noise than the wavelet's luma half,
   at a lower edge cost. It also wipes out the finest grain entirely, which is the waxy look; how much that matters is
   the owner's call by eye.
2. **Chroma: the wavelet is better.** Coarse colour blotches are 5–12% lower, and in √ space its chroma half also cleans
   part of the coarse luma noise. Both halves together leave 8–36% less coarse luma noise than bilateral 100/100.
3. **Clean photos: today's filter eats texture.** At ISO 100 it takes 2.7–3.4× more from edges than from flat areas,
   against 1.5–1.7× for the wavelet. Its strength isn't tied to the photo's noise, so `luma 50` means something very
   different at ISO 100 and ISO 6400.
4. **Shadows:** both move shadow colour a little (+3…+17/1000). An early prototype darkened shadows by up to 30/1000.
   Adding back the variance each √ channel lost fixed it.

## Two options

**A. Small: tune what exists** (recommended if the owner can't see a clear win in the crops)
- Measure the photo's noise σ once at decode, the same way auto EV is measured, and set the bilateral's range σ from
  it. The sliders then mean the same thing at every ISO, and clean photos keep their texture (finding 3).
- Widen the colour window, for the blotches (finding 2).
- Same structure, same GPU passes. Only constants and one uniform change.

**B. Full: replace it with wavelet shrinkage** (recommended if the right-hand crops look better to the owner)
1. **Algorithm** (rawflow's own code, from textbook maths: à-trous B3 spline, Starck & Murtagh):
   - √ of each channel, then opponent planes Y, C1, C2.
   - Split each plane into 5 bands and soft-threshold them by `k × σ` × a per-band constant.
   - Back to RGB and square, then add back the variance each channel lost.
   - Luma gets deeper levels than the prototype did (finding 1).
2. **The noise σ is measured once per photo** on the full decode and stored beside auto EV. Export, the CPU preview and
   the GPU all see the same σ, so a zoomed preview rectangle still matches the export (S03-A17).
3. **Controls:** keep `nr.luma` and `nr.color`, now meaning strength in units of the photo's noise. Add `nr.detail`
   (0–100, default 50): how much of the finest luma band survives.
4. **GPU:** 12 extra passes when on, none when neutral.
   - 1 pass to take √ and turn to opponent planes, 5 × 2 separable 5-tap passes, and 1 recombine pass.
   - Intermediates are `rgba32float`.
   - A parity case is added with the tolerance unchanged.
   - The cost is measured after the build.
5. **Preview margin (S03 §3.3):** the NR reach grows from 3 to 62 full-resolution pixels.
6. **Preview scale (open):** at `Fit` (s ≈ 0.27) a preview level is about two levels coarser than at full size. Either
   drop the two finest levels and scale σ by `s`, or accept a coarser preview (S03 item 14 already allows an approximate
   preview below `s = 1`). To be decided in the spec.

**Both options:**
- **Versioning:** old NR edits and `candlelight` render differently, so `PIPELINE_VERSION` goes from 4 to 5 and every
  export with NR shows as "changed". The old filter is not kept as a legacy mode. `candlelight` is re-tuned and the
  `nr_*` and `candlelight` goldens are re-blessed once.
- **Wiring:** B's `nr.detail` field is a schema change. It touches:
  - `edit.rs` `Nr`, its range table and canonical key order;
  - `look.rs` `Params`;
  - the S01, S02 and S03 rows and `docs/preset-schema.md`;
  - the JSON Schema, and with it the generated Swift types in `mac/` (`mac/tools/gen.sh`) and the TS bindings.

  The parity session is working in `mac/`, so that regeneration lands after its work or is coordinated with it. A
  needs no schema change.

## Your question: NR softens the photo, so add a sharpening pass?

A second pass already exists: `detail.sharpen` runs after NR, so turning both on already does "denoise, then sharpen".
What can make that pair work better, without a new op:

1. **Noise-aware sharpen masking** (small, comes with either option). Sharpening also sharpens the noise left over after
   NR. With the photo's σ measured, `sharpen.masking` can default to a threshold just above the noise. Edges get
   sharpened, the leftover grain doesn't.
2. **Keep fine detail instead of rebuilding it.** That is what B's `nr.detail` control is for. Sharpening after the fact
   can't bring back texture NR removed; it only adds contrast to edges.
3. **Texture slider** (`docs/v2/feature-gaps.md` #6): boosting the mid wavelet bands brings back the "bite" of surfaces
   without sharpening the noise. It reuses B's wavelet code.

So no new feature is needed. My suggestion is item 1, folded into whichever option you pick.

## The other options asked about

| Option | Verdict | Why |
|---|---|---|
| Non-local means | drop | 10–50× slower, and hard to run at preview rates on the GPU. |
| Guided filter | drop | An edge-preserving smoother like the bilateral, with the same waxy result. |
| Chroma in a proper colour space | in B | Opponent planes on √RGB, with the unbiased inverse. |
| Denoise on the raw data, before demosaic | defer | We could denoise `RawImage.data` before `develop_intermediate`, where `wb_preset` already hooks in (`render.rs:265`–`288`). But every NR slider move would then need a fresh decode (about 1 s, the S03 item 6 path): no live slider. Revisit with AI denoise (blueprint tier L). |
| Hot pixels | defer | The longest high-ISO exposure in the samples is 1/20 s, so nothing to measure on. The fix is cheap: replace a pixel brighter than k× all 8 neighbours with their median. |
| Banding | drop | None seen in the a6100 samples. |
| "Degrain" (film grain on scans) | no separate op | The same tool with σ measured per photo. Coarse grain needs more luma levels, which is a tuning question for B. |

## Open risks

- **One σ per photo:** at high ISO the √ step evens the noise out (thirds within ±7%). At ISO 100 the bright third
  reads 30–50% higher, so the σ is less exact on clean photos, which need the least NR.
- **Test set:** all from one camera, nothing above ISO 6400.

## Questions for the owner

1. Look at the crops. Is the right-hand panel better than the middle one? Option B if yes, option A if no or unclear.
2. OK with `PIPELINE_VERSION` 5 (every NR export marked "changed")?
3. Add noise-aware sharpen masking (your sharpening question)?
4. Any photos above ISO 6400, or high-ISO photos from another camera?

## Concepts this uses (learning mode)

- **Variance stabilisation and Jensen's bias:** √ makes photon noise the same size everywhere. Squaring back after
  smoothing loses the energy that was removed, so shadows go dark unless you add it back.
- **À-trous wavelets and soft thresholding** (option B): blur repeatedly with growing gaps. Each difference between two
  blur steps is one band of detail. Small values in a band are mostly noise, so shrink them towards 0.
- **One measurement, shared by CPU and GPU:** like auto EV, the noise σ is measured once on the whole photo and passed
  down, so a zoomed preview matches the export.
