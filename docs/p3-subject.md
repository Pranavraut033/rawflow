# Automatic subject lift (owner request after the P3 review, 2026-11-26)

**Problem:** 11 of the 14 photos the owner rejected in P3 were people darker than a bright sky. Exposure is metered on the whole frame, so the sky came out right and the people stayed dark. A global Shadows/Highlights lift helped the people but flattened the whole photo (`out/p3/global-lift-test.jpg`). The owner chose an automatic, subject-only lift ("option A") over manual masking tools, which stay in advanced mode (post-v1).

## How it works

1. **look auto:** for scenes where people are likely (people, crowd, street, kite, none; a `subject_lift` modifier in `presets/rules.json`), it runs a person-segmentation model on the embedded preview. It compares the people's median brightness with the whole frame's.
2. **When it lifts:** only when the people are ≥ 0.5 EV darker than the frame and cover 1–70% of it. The lift aims them half a stop under mid-grey, **capped at +1 EV**.
3. **Stored:** the EV goes into the photo's edit as `normalize.subject_lift`, and the reason says so, for example *"… crowd (90%), people in shadow lifted ~+0.8 EV …"*.
4. **render:** it finds the mask again on a 320² copy of the photo, softens the edges (two box-blur passes, about 2% of the frame), and applies exactly the stored EV inside the mask, in scene-linear light before the tone curve. The photo and its reason always agree.
5. **By hand:** `rawflow edit set <id> subject_lift=0.6` sets the lift (0–1.5 EV); `subject_lift=0` turns it off.

## Model

The model is `u2net_human_seg.onnx`: U-2-Net human segmentation by Xuebin Qin et al. It is **Apache-2.0**, 176 MB, and the file comes from the rembg project's v0.0.0 release assets (rembg itself is MIT). The size and BLAKE3 are pinned in `crates/core/src/subject.rs`. It is an opt-in download: `rawflow models fetch subject` (asks first; `--yes` for scripts).

It was chosen over `u2netp` (4.6 MB, a general salient-object model) after a side-by-side on the 14 rejects. u2netp often picked clouds, a house or a bridge instead of the people. human_seg found the people in 11 of 11 people photos.

## Tuning on the owner's shoot

- **First try (+2 EV cap):** people were brighter, but at +2 EV they looked cut out and pasted on (DSC01434). The preview estimate and the render also disagreed on DSC01664.
- **Fix:** cap at +1 EV, aim half a stop lower, softer mask edges. look auto decides the EV once and render uses that stored value.
- **Not fixed:** scenes without people (DSC01533 house, DSC01581 church, DSC01636 bridge) are unchanged. Those are dark overcast scenes, not dark subjects.

## Speed

- **First version:** loading the 176 MB model for every photo made the 259-photo review take **1486 s**.
- **Fix:** one model per worker thread. A full 259-photo export (1024 px, 3 jobs, lift on 123 photos) now takes **335 s**, in line with P1/P2.
- **look auto:** runs CLIP and the subject check on previews in **79 s** for 259 photos.

## Result on the shoot

123 of 259 photos get a lift. The owner's re-review is pending (`out/p3/review2.html`; before/after comparison in `out/p3/subject-lift.html`).
