# P4 plan: cull + backup + free card (CLI)

Status: **approved by the owner on 2026-11-26 and built.** Results are in `docs/p4-exit-check.md`, and changes made during the build are listed at the end. The scope is SPEC §5 P4, with §3c (free-card rule) and §3e (subject sharpness and blinks).

**Exit criterion (SPEC §5):** tests against rclone `local` and a crypt remote show that:
- free-card never deletes an unverified file;
- a plan refuses after a change;
- an interrupted backup resumes.

Still open from P3: the owner's % accepted on the subject-lift review (`out/p3/review2.html`). It doesn't block P4.

## 1. Culling

### Flags
- `cull set <ids> keep|reject|clear` stores the cull state in the index.
- `status` shows it, and `export` skips rejects.
- Suggestions never change a flag. Only a human does (§3).

### `cull suggest [ids] [--json]`
Writes per-photo suggestions with a reason, like the P3 look reasons. Examples:
- "best of burst (4 frames)"
- "softer than best of burst by 38%"
- "1 of 3 faces soft"
- "eyes closed"
- "likely blurry"

The four parts:

1. **Bursts.** Consecutive frames are grouped by capture time and by how similar they look.
   - **Time:** less than about 1.5 s apart, using EXIF `DateTimeOriginal` and `SubSecTime`.
   - **Similarity:** a 16×16 grey thumbnail of the embedded preview, with a mean-difference threshold.
   - Both thresholds are tuned on the 259-photo shoot.
   - The sharpest frame is "best of burst". The others are scored relative to it, not against one fixed threshold.
2. **Subjects** (offline, ONNX Runtime, which is already used for CLIP):
   - **People:** faces from YuNet. Eye landmarks from MediaPipe Face Mesh V2 on each face crop.
     - Faces smaller than about 1.5% of the frame are ignored (tuned in P4).
     - The **main subjects** are the largest and most central faces; they decide whether the photo is "sharp".
     - Other counted faces that are soft or have closed eyes are listed.
   - **Animals:** YOLOX-S, COCO animal classes (bird, cat, dog, horse, sheep, cow, …), scored on the head or upper part of the box. Animal *eyes* come after v1 (§3e).
   - **Blinks:** the eye aspect ratio from the mesh landmarks, shown as a separate "eyes closed" suggestion.
3. **Sharpness metric:** high-frequency energy (Laplacian) divided by local contrast.
   - It is measured on crops from a **half-size decode**, because the 1616×1080 preview is too small for eyes (§3e).
   - The eye regions are scored for people and the head region for animals.
4. **No person or animal:** the whole-image score, plus the focus-point area.
   - The focus point comes from the Sony maker-note `FocusLocation` (0x2027), which I parse myself. rawler doesn't expose it, and exiftool would add Perl (spikes S7).
   - It is ignored when it reports the frame centre in Manual or Multi AF, because that means "no specific point".

**Speed target:** a half-size decode is roughly 0.5 s per photo, across 4–6 workers. I'll measure it on 259 photos and record the result.

**Accuracy check:** you mark the truly soft, misaligned and blinking frames on the 259-photo shoot with the same review page (✓/✗). I record how many suggestions matched (precision and recall) in `docs/p4-exit-check.md`.
- "Misaligned shots" is an open question for you (§8).

## 2. Models: licences checked from primary sources (2026-11-26)

| Model | Use | Licence (where I read it) | Size | Ship as |
|---|---|---|---|---|
| YuNet `face_detection_yunet_2023mar.onnx` (opencv_zoo @ `48b10fa`) | faces + 5 points | **MIT**, per the model folder's LICENSE and README ("All files in this directory are licensed under MIT") | 0.23 MB | **bundled in the repo** |
| MediaPipe Face Mesh V2 (`face_landmarks_detector.tflite` from Google's `face_landmarker.task`, float16, task sha256 `64184e22…0bc9ff`) | eye landmarks → blinks, eye crops | **Apache-2.0**, from Google's model card PDF ("LICENSED UNDER Apache License, Version 2.0", dated 2022-09-15) | 2.55 MB TFLite → **4.92 MB ONNX** (measured) | Google ships TFLite only. **Converted once with a committed script** (`scripts/convert-facemesh.py`, tf2onnx 1.16.1, TF 2.15, opset 13); the ONNX is bundled with Google's notice. **Spike done 2026-11-26:** it converts and runs in ONNX Runtime, giving 478×3 landmarks, max difference from TFLite 3e-4 on the same input. TensorFlow is a dev-only tool; users never need it. |
| YOLOX-S `object_detection_yolox_2022nov_int8bq.onnx` (opencv_zoo @ `48b10fa`) | animals (COCO) | **Apache-2.0**, per the folder's LICENSE and README | 9.7 MB | **opt-in download**, pinned URL + BLAKE3, like CLIP |

- **Not used:** InsightFace/SCRFD (non-commercial) and Ultralytics YOLO (AGPL), as §3e says.
- **Third-party conversions:** I also found Face Mesh ONNX copies on Hugging Face, from py-feat and a personal repo. I'd rather convert Google's own file than trust someone else's conversion.
- After this, the SPEC §8 row "Face/eye/animal detector licences" can move to **Verified**.

## 3. Backup (rclone, any existing remote)

### `backup --remote <remote:path> [--rejects] [--videos]`
- **What it uploads:** each kept or unflagged photo's ARW **plus its camera JPG** (a pair is one photo, §3). The copies come from the cache, never from the card.
- **Layout:** `<remote:path>/<YYYY-MM-DD shoot>/<file>`, flat inside the folder (§3).
- **Rejects:** with `--rejects`, they go to `<…>/rejects/`.
- **Videos:** with `--videos`, they go to `<…>/videos/`, copied straight from the card (read-only), because videos are never cached.

### Resumable
- rclone `copy` skips files that are already there.
- The index records each file's state: `pending`, `uploaded` or `verified`, together with the remote path and `verified_at`.
- A re-run does only what's left.
- **Interrupt test:** kill rclone mid-run, then re-run. The run should finish and verify.

### Verify (§3c #2)
- I pick the check by remote type:
  - **Remotes with a common hash** (Drive MD5, local, SFTP md5/sha1): `rclone check --one-way`.
  - **Crypt remotes:** `rclone cryptcheck`. P0 measured it working on `hetzner-crypt:`.
- Either way, I also compare against the import BLAKE3: rclone hashes the cache copy, and the cache copy is itself checked against the index hash first.
- **If the remote has no common hash, verification fails.** That photo then can't be freed from the card. Size-only never counts.
  - **Measured trap (rclone 1.73.1):** plain `rclone check` against a crypt remote prints "1 hashes could not be checked", calls it "1 matching files", and **exits 0**. That is a size-only check passing as success.
  - So verification never trusts `check`'s exit code alone:
    1. It reads the remote's hash types with `rclone backend features`; a crypt remote reports `[]`.
    2. It uses `cryptcheck` for crypt, and `check` only when there is a common hash.
    3. It treats any "could not be checked" count above 0 as a failure.
  - Verification is per file: it uses `--combined` output, and a file counts as verified only on an explicit match.
- **Local copy** (the "Keep a local copy" option): `backup --local <dir>` copies and re-hashes with BLAKE3. No rclone is needed.

### Index changes
- The camera JPG's BLAKE3 gets its own column. Today the JPG is copied but its hash isn't stored, and free-card needs it.
- New table `videos(path, size, mtime, blake3)`.
  - Today `import` only counts videos. They are not cached, so `backup --videos` hashes each one with BLAKE3 while it reads it from the card (read-only), then uploads.
  - A video without that hash is never listed by free-card.
- New table `backups(file, remote, remote_path, state, method, verified_at)`. It covers ARW, JPG and video files.

### rclone binary
`rclone` on PATH (you have v1.73.1). Bundling it is P5 (§5a #5).

## 4. Free card (§3c, the only command that deletes)

### `free-card --plan [--card <dir>]`
- Lists each card file that may be deleted: the ARW, its JPG, and videos that were moved and verified.
- For each file it records the size, the BLAKE3 from import, and the verification (remote, method, time).
- A file is listed only when **all** of these hold:
  - the card file's size and mtime still match import, and the cache/remote copy maps to it;
  - at least one verified backup exists;
  - it is not a reject, unless rejects were backed up, or you passed `--rejects-without-backup` on purpose (§3, "Rejects").
- The plan is written as JSON in app data, and its id is a hash of its contents.

### `free-card --apply <plan-id>`
- **Re-checks everything first:**
  - every card file is **re-hashed with BLAKE3** against the import hash; this always happens, there is no switch to skip it;
  - its size and mtime are checked;
  - its remote copy is verified again.
  - **Any change at all → exit 4 and nothing is deleted.**
  - The re-read costs about 70 s for 6 GB, and it's worth it on the one irreversible command.
- **A human confirms (§3c #4):**
  - An interactive prompt lists the counts and sizes and asks you to type `yes`.
  - With no TTY → exit 4.
  - The only exception is an opt-in setting you turn on yourself: `rawflow config set free_card.allow_noninteractive true`.
    - That setting is never set by a flag.
    - Setting that key itself needs a TTY and a typed confirmation, so an agent or script can't turn it on.
- **Cloud-only warning (§3c #5):** when no local copy is enabled, it warns once per remote before the first free-card.
- **Deleting:** it deletes the exact plan files with `remove_file`, one at a time, and logs each one to the plan's result file.
  - It touches nothing outside the plan.
  - There is no `--force`.

### Safety while I build it
**I never run `--apply` against `/Volumes/…`.** All tests use a fake card folder in a temp dir. Running it on the real card is your step, after you've seen it work.

## 5. Videos
- `import` already reports "N videos found (X GB)".
- P4 adds `backup --videos` (above) and `--local <dir>` for videos. They are then freed from the card by the same plan/apply rule.
- Videos never go into the cache or the grid.

## 6. Tests for the exit criterion (offline, in `crates/core/tests/backup.rs`)

**Isolation:** tests set `RCLONE_CONFIG` to an empty temp file and define their remotes only through `RCLONE_CONFIG_<NAME>_*` env vars, so they can never reach your real remotes. The remotes:
- rclone **`local`**: a temp dir;
- a **crypt** remote layered on a temp dir, with a fixed test password.

The cases:
1. **Unverified file:** a backup with verification off or failed → `free-card --plan` doesn't list the file, and `--apply` deletes nothing.
2. **Hashless remote:** plain `check` against the crypt test remote. This is the real case measured above: rclone exits 0 there, and rawflow must still refuse.
3. **Change after plan:** change a card file after `--plan`, by touching its mtime, changing its size, or flipping one byte with the same size and mtime restored → `--apply` exits 4. The same happens after a remote file is deleted or corrupted, because `--apply` verifies those files again.
4. **Interrupted backup:** kill rclone after N files → the re-run uploads only what's left and ends verified.
5. **No TTY:** with no opt-in → exit 4.
6. **Pairs:** the JPG is backed up and freed together with its ARW, or not at all.

One more check by hand: a real backup of the 259-photo shoot to one of your remotes, timed (needs your OK and your choice of remote, §8).

## 7. Order of work

1. Index: cull state, JPG hash, `backups` table, migration. `cull set` and `status`.
2. Sony `FocusLocation` parser, burst grouping, sharpness metric, whole-image/focus-point blur.
3. Model wiring: YuNet (bundled), Face Mesh conversion script + bundled ONNX, YOLOX opt-in. Faces, eyes, blinks and animals in `cull suggest`.
4. Tuning on the 259-photo shoot with your ✓/✗ review, then precision/recall recorded.
5. Backup + verify + resume (rclone local/crypt tests).
6. `free-card --plan/--apply`, the confirmation, the opt-in setting, the exit tests.
7. Videos, `docs/cli.md`, `docs/p4-exit-check.md`.

## 8. Needs from you

- **OK on this plan**, especially:
  - bundling YuNet (0.23 MB) and the converted Face Mesh ONNX (4.92 MB) in the repo, with their notices;
  - YOLOX as an opt-in 9.7 MB download.
- **Real backup run:** may I upload the 259-photo shoot to one of your remotes (`hetzner-crypt:`? `gdrive-crypt:`?), into a test folder you name? It's 6.3 GB of ARWs (measured), or **about 10.4 GB with the JPGs**. That total is an estimate: 259 × the card's average JPG size of 15.8 MB. This publishes your photos to that remote, so I need you to choose it. If you'd rather not, the offline tests still cover the exit criterion.
- **"Misaligned shots" (listed in the P4 scope):** what did you mean?
  - **(a)** A tilted horizon. The SPEC puts automatic tilt suggestions after v1 (§5a #9). P4 would keep manual straighten, and "Auto level" would come in the P5 app.
  - **(b)** A missed frame, where the subject is cut off or off-centre. This isn't in the SPEC yet.
  - I'd keep (a) as decided and leave (b) out of P4 unless you want it.
- **Cull review:** about 15 minutes of marking the soft or blinking frames on a review page.
- **Free-card on the real card** stays your step, after the tests pass.
- **Disk:** only 36 GB is free (92% used).
  - The 6 GB temp copies stay until the P3 review and the P4 tuning are done.
  - Half-size crops are not kept.
  - The models add about 15 MB.

## 9. Changed during the build (measured on the 259-photo shoot)

| Planned | Built | Why |
|---|---|---|
| YOLOX `int8bq`, 9.7 MB | YOLOX **`int8`**, 9.08 MB, run on CPU | `int8bq` fails in the ONNX Runtime ort ships ("block_size must be 0"). CoreML (ort's macOS default) can't run either int8 file. Same licence, same source, same commit. |
| Face Mesh ONNX "~2.5 MB" | 4.92 MB | Measured after conversion (float16 → float32). |
| Bursts: < 1.5 s apart, 16×16 mean thumbnail difference | ≤ 10 s apart, 32×32 thumbnail **correlation** ≥ 0.7 | Only 7 real bursts on this shoot. Mean difference called different sky shots "the same". |
| Faces under ~1.5% of the frame ignored | under **0.4%** | 1.5% dropped clear two-person portraits (0.9% per face). |
| High-frequency energy ÷ contrast | **Edge ratio**: peak fine gradient ÷ gradient after a 5×5 blur, on the strongest edges | The first metric ranked sharp skin below noisy foliage. |
| Half-size decode | Half-size grey from the raw mosaic (2×2 sums) | Same resolution, no demosaic needed; 214 ms per photo. |
| Animals scored whenever found | Only an animal at the camera's focus point | Animal-shaped kites and inflatables at the kite festival. |
| `--apply`: re-hash + re-verify | Also rebuilds the plan from the index and refuses unless it is identical; a hand-edited plan file is rejected | Found in review: a reject set back to keep after a `--rejects-without-backup` plan would otherwise have been deleted. |
