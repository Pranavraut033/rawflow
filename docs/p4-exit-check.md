# P4 exit check: cull + backup + free card

Status: **the exit criterion's tests pass. Waiting on the owner for two measurements:** the cull review result, and a real backup to one of the owner's remotes (both in §4).

**Exit criterion (SPEC §5):** tests against rclone `local` and a crypt remote show that:
- free-card never deletes an unverified file;
- a plan refuses after a change;
- an interrupted backup resumes.

## 1. Exit tests: `crates/core/tests/backup.rs` (passing)

**Setup:**
- It runs offline with rclone 1.73.1.
- `RCLONE_CONFIG` points at an empty temp file, and the remotes come only from `RCLONE_CONFIG_*` env vars, so the owner's real remotes can't be reached.
- The card is a fake one in a temp dir.

| Check | Result |
|---|---|
| Plan before any backup | 0 files |
| Backup to a **crypt** remote (`cryptcheck`), with rejects and videos | 7/7 verified |
| **Hashless trap:** plain `rclone check` against crypt | 0 verified. rclone itself exits 0 there ("hashes could not be checked") |
| **Interrupted backup:** a wrapper cuts `rclone copy` after ~250 KB, then a normal re-run | 1st run: some files verified, the rest failed. 2nd run: skips what was verified, finishes the rest; 4/4 |
| **Unverified file:** a photo imported after the backups | Not in the plan; still on the card after apply |
| **RAW+JPG pair**, only the ARW backed up | Neither file planned ("partner can't be freed yet") |
| **Change after plan:** one byte flipped on the card, same size and mtime | `apply` refuses, nothing deleted |
| **Change after plan:** remote copy corrupted | `apply` refuses ("no longer verifies"), nothing deleted |
| **Index changed after plan:** a verified copy no longer recorded | `apply` refuses ("index changed"), nothing deleted |
| **Plan file edited by hand** | Rejected on load (its id no longer matches its contents) |
| Everything intact | Deletes exactly the 7 planned files. The unverified ARW and an unknown `NOTES.TXT` stay. |
| Same plan applied twice | Refused |
| **Rejects without backup:** planned only with `--rejects-without-backup`; photo then set back to keep | Refused; the photo stays |

**CLI checks** (fake card in the scratchpad):
- `free-card --apply` with no terminal → exit 4, nothing deleted.
- `config set free_card.allow_noninteractive true` with no terminal → exit 4.
- Under `expect`, a wrong answer deletes nothing, and typing `yes` deletes the 4 planned files.

**Never run against the real card.** The 259-photo index points at scratchpad copies, not `/Volumes/…`.

## 2. Cull suggestions on the 259-photo shoot (measured 2026-11-26)

**Speed:**
- `cull suggest` takes **38.6–67.5 s for 259 photos** with 4 workers on the owner's Mac, including faces, eyes and animals. Two runs; the Mac was also busy with other sessions.
- A half-size raw decode takes 214 ms per photo.

**Result:**
- **Tags (final run):**
  - `ok` 196
  - `best_of_burst` 33
  - `softer` 15
  - `blurry` 10
  - `eyes_closed` 5
- **In total, 30 photos are suggested as rejects:**
  - DSC01411, 01413, 01419, 01421, 01431, 01475, 01484, 01493
  - DSC01504, 01511, 01512, 01517, 01529, 01533, 01539, 01591
  - DSC01596, 01597, 01605, 01606, 01615, 01630, 01633, 01637
  - DSC01643, 01648, 01653, 01654, 01663, 01674
- **What each photo's score was based on:**
  - focus point: 126
  - faces: 72
  - whole image: 61
  - animals: 0 (both animal detections were inflatables away from the focus point)
- 77 photos have a counted face; 7 show "N of M faces soft".
- **Untuned:** every threshold is a first guess until the owner's cull review comes back. DSC01484 is a likely false "blurry": its focus point is on a smooth inflatable seal.

### Findings that changed the design

- **Real bursts are rare on this shoot.** Sony `SequenceNumber` shows only 7 two-frame bursts. Most "takes" are single shots of the same scene 2–10 s apart. Groups are therefore "similar frames": consecutive frames ≤ 10 s apart.
- **Mean thumbnail difference failed.**
  - Blue-sky frames of *different* kites scored 0.058–0.069, as "similar" as true repeats (0.06–0.08).
  - Normalised correlation of 32×32 grey thumbnails separates them: true repeats scored ≥ 0.74 (one moved kite scored 0.20), and different kites ≤ 0.21. The threshold is 0.7, giving 33 groups covering 82 frames.
- **Raw high-frequency energy ÷ contrast depended on content.**
  - Sharp smooth skin scored 0.07, and noisy dark foliage scored 1.5.
  - It was replaced by an edge ratio: on the strongest 5% of edges, the peak fine gradient over the gradient after a 5×5 blur. A synthetic crisp step gives 2.5; a slightly blurred one gives 1.4.
  - Relative rules compare the **detail above 1.0**, because the score has a floor near 1.0 (no detail):
    - "softer" means ≥ 35% less detail than the best frame of its group;
    - a "soft face" has < 50% of the sharpest face's detail.
  - On real crops, out-of-focus areas score 1.3–1.5, and sharp faces 1.8–2.0.
  - Some content dependence remains (fine foliage and water score high). So comparing within a group is the main signal, and the absolute floor is set low:
    - 1.5 for the focus point or whole image;
    - 1.3 for faces, about the bottom 10% of face scores.
- **Minimum face size:** §3e's starting value of 1.5% of the frame dropped two-person portraits, where each face was 0.9% (DSC01539). It's now 0.4%.
- **Detectors:**
  - **YuNet:** matches OpenCV's own `FaceDetectorYN` on the large faces (boxes within a few px). We run it at 640 px, so faces below the size threshold are missed, which is intended.
  - **Face Mesh eye aspect ratio:** 0.018 for closed eyes and 0.41 for open ones (DSC01539, checked by eye). Closed is anything under 0.15.
  - **YOLOX:** the planned `int8bq` file fails in the ONNX Runtime that ort ships ("block_size must be 0"), and CoreML (ort's macOS default) can't run the int8 files. So we switched to the plain **int8** file (9.08 MB, BLAKE3 `54e6aa6c…`) on CPU. Its person boxes match the fp32 model's.

## 3. Licences (primary sources, 2026-11-26)

See `docs/p4-plan.md` §2 and `crates/core/models/NOTICE.md`:
- YuNet: MIT
- MediaPipe Face Mesh V2: Apache-2.0, converted with `scripts/convert-facemesh.py`
- YOLOX: Apache-2.0

## 4. Still open (owner)

1. **Cull review:** `out/p4/cull-review.html` (local only). Mark ✗ on every frame you'd delete for being soft or blinking, then paste "Copy result". I'll record precision and recall here and tune `cull::Tuning`.
2. **Real backup timing:** needs your choice of remote and folder. It uploads about 10.4 GB (an estimate) of your photos.
3. **Free-card on the real card:** your step, after 1–2.
4. **Still open from P3:** the % accepted on the subject-lift review.

## 5. Lens distortion correction (added 2026-11-26, owner report: "more fish-eye than the camera")

**Cause:** rawflow had no lens correction. The camera corrects its own JPEG (the "before" in the review) whenever `DistortionCorrectionSetting` (maker-note 0x2013) is on. The 16-50 kit lens forces it on.
- On this shoot: 166 shots with the 16-50 are corrected by the camera; 27 with the 35 mm and 66 with the 55-210 are not (setting Off).

**Fix:** the render applies the camera's own knots (SubIFD 0x7037 `DistortionCorrParams`, scale `1 + v/2^14` from centre to corner) only when the camera did. It then scales so the frame edge meets the sensor edge.

**Check:** `lens::lens_vs_camera`, the NCC of edge maps against the camera preview (higher = closer match):

| Shot | Lens | Corner correction | Before fix | After fix |
|---|---|---|---|---|
| DSC01504 | 16-50 @16 | −11.3% | 0.30 | 0.64 |
| DSC01506 | 16-50 @16 | −11.6% | 0.38 | 0.75 |
| DSC01600 | 16-50 @28 | −2.8% | 0.62 | 0.97 |
| DSC01540 | 16-50 @50 | +1.4% | 0.40 | 0.94 |
| DSC01406 | 35 mm (camera: off) | — | 0.98 | 0.98 |
| DSC01455 | 55-210 (camera: off) | — | 0.97 | 0.97 |

- **16 mm, remaining gap:** a further 0.5% zoom-out would reach 0.83–0.87. It's left as is: it is preview-vs-render framing, and the shapes now match by eye.
- **Changed for every 16-50 photo:** `PIPELINE_VERSION` is now 3, so those exports show as "changed".

## 6. Owner's cull review (2026-11-27)

The result is in `out/p4/cull-review-result.json` (local only). The owner marked ✗ on 94 of 259 photos and used the reason pills:
- **Shot problems:** 20 photos in total.
  - missed focus: 16
  - subject blurred: 4
  - framing: 6
  - eyes closed: 1
- **Edit problems:**
  - desaturated: 62
  - too bright: 34
  - contrast: 31
  - halo: 28
  - too dark: 9
  - colour: 2
  - skin: 1
  - look: 1

So most ✗ were about the edit, not the shot.

### Cull suggestions against the 17 soft/blink frames

| | Suggested | Match | Precision | Recall |
|---|---|---|---|---|
| Before tuning | 30 | 7 | 23% | 41% |
| After tuning (face floor 1.3 → 1.45, whole-image floor 1.5 → 1.8) | 39 | 10 | 26% | 59% |

- **Faces separate well:** owner-soft faces score 1.11–1.51, while 90% of clean faces score ≥ 1.55.
- **Focus-point and whole-image scores overlap** between soft and clean photos. Only the lowest are flagged.
- **Precision is understated:** the review mostly recorded edit problems. Several "false" suggestions are real; for example DSC01539 has closed eyes (checked by eye) but was tagged only "desaturated".

### Edit fixes from the review

- **Halo (28 photos):** all were subject-lifted, and the lift's soft mask edge brightened the sky around the subject. Several were kites the person model took for people (DSC01462, DSC01486).
  - The lift now applies only to dark pixels: full below linear luma 0.05, fading to none at 0.16. The sky next to a subject stays put.
  - Checked by eye: the halo is gone on DSC01486 and DSC01462, and the people in DSC01434 and DSC01664 are still lifted.
- **Clean Bright (35 photos: 19 desaturated, 18 too bright, 17 contrast):** they all came from the "flowers" rule.
  - Flowers now get Vivid Landscape 70%.
  - Clean Bright 1.1.0 (now food, beach, snow): exposure target +0.5 → +0.2, contrast −10 → +5, saturation −5 → +5, vibrance 10 → 15.
- **Muted Slide 1.1.0 (20/55 desaturated, 5 too dark):** saturation −20 → −8, contrast 15 → 10, blacks −10 → −5, blue saturation −15 → −5.
- **Warm Negative 400 1.1.0 (16/41 desaturated):** fade 10 → 5, saturation 0 → +5, orange saturation −5 → 0, green saturation −15 → −5.
- **Goldens re-blessed** for these 3 presets only (the others are unchanged).

**Not changed:**
- "too bright" in True Natural (5), and "contrast" outside Clean Bright: too few, and in mixed directions.
- DSC01669 (wrong look, colour) and DSC01670 (skin).

The owner's before/after check of the 201 affected photos is `out/p4/tweak-review.html`.

## 7. Second look review (2026-11-27)

The result is in `out/p4/tweak-review-result.json`: 163 of 201 changed photos are fine.

| Issue | Round 1 | Round 2 |
|---|---|---|
| halo | 28 | **0** |
| desaturated | 62 | 7 |
| too bright | 34 | 1 |
| contrast | 31 | 27 |
| skin | 1 | 8 |
| colour cast | 2 | 6 |
| too dark | 9 | 7 |

- **"Contrast" now means flat, and the round-1 halo fix caused it.** 23 of the 27 are lifted photos, and skin (7 of 8) is the same cause.
  - The round-1 lift applied only to dark pixels. Inside a person that lifts the shadows more than the highlights, which flattens the face and greys the skin (DSC01648, DSC01497 against the camera).
- **Fix:** the lift mask is now refined edge-aware:
  - a guided filter (He et al. 2010) on a 640² grid, guided by the photo's own luminance;
  - then a fade where the image is ≥ 1.8–2.8× brighter than the subject's median (sky behind a backlit person, which the filter alone left ~40% lifted).
  - The whole person gets one gain, so their contrast survives, and the sky next to them gets none.
  - Checked by eye: DSC01486 has no halo, and DSC01648, DSC01497 and DSC01434 have brighter faces that keep their contrast.
- **Colour cast (DSC01505–01511, train interior):**
  - It isn't a white-balance error. Full grey-edge WB is worse (yellow-green), and True Natural looks the same as Warm Negative.
  - The camera's own colour rendering is redder and more saturated, with more contrast. Matching that is colour-science work and is left open.
  - New edit key `auto_wb=off|assist|full` for single photos.
- **Still open:**
  - 4 "contrast" marks on photos that weren't lifted.
  - "Too dark" on street and crowd photos with Muted Slide (4).
  - Desaturated Muted Slide photos (6): that look is meant to be muted.

## 8. Third look review (2026-11-27)

The result is in `out/p4/tweak2-review-result.json`: 108 of 123 lifted photos are fine.
- Still flagged: contrast 14, too bright 3, halo 1.
- Every one of these sat at the 1 EV cap. Against the camera, their faces look pale and flat (DSC01430, DSC01520, DSC01658, DSC01497).

**Fix:**
- The lift now needs the subject to be ≥ 0.7 EV darker than the frame (was 0.5).
- It aims 0.8 EV under mid-grey (was 0.5) and is capped at **0.6 EV** (was 1.0).
- Lifted pixels get +15% saturation per EV of lift, because brightening alone reads as paler.
- **Result:** 112 photos are lifted (90 at the cap). By eye, faces are closer to the camera.
