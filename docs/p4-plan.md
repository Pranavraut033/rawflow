# P4 plan: cull + backup + free card (CLI)

Status: **proposal, waiting for the owner's OK.** The scope is SPEC §5 P4, with §3c (free-card rule) and §3e (subject sharpness and blinks).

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
- "Misaligned" (§5 scope) means a tilted horizon. Tilt suggestions are after v1 (§5a #9).
- P4 keeps manual straighten. "Auto level" belongs to the P5 app.

## 2. Models: licences checked from primary sources (2026-11-26)

| Model | Use | Licence (where I read it) | Size | Ship as |
|---|---|---|---|---|
| YuNet `face_detection_yunet_2023mar.onnx` (opencv_zoo @ `48b10fa`) | faces + 5 points | **MIT**, per the model folder's LICENSE and README ("All files in this directory are licensed under MIT") | 0.23 MB | **bundled in the repo** |
| MediaPipe Face Mesh V2 (Google `face_landmarker.task`, float16) | eye landmarks → blinks, eye crops | **Apache-2.0**, from Google's model card PDF ("LICENSED UNDER Apache License, Version 2.0", dated 2022-09-15) | 3.8 MB task file | TFLite only: **convert it once to ONNX** with a committed script (`scripts/convert-facemesh.py`, tf2onnx), then bundle the ONNX (~2.5 MB) with Google's notice |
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
- **Local copy** (the "Keep a local copy" option): `backup --local <dir>` copies and re-hashes with BLAKE3. No rclone is needed.

### Index changes
- The camera JPG's BLAKE3 gets its own column. Today the JPG is copied but its hash isn't stored, and free-card needs it.
- New table `backups(photo_id, file, remote, remote_path, state, method, verified_at)`.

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
- **Re-checks everything first:** every file's size, mtime and verification is checked again. **Any change at all → exit 4 and nothing is deleted.**
- **Hashing the card:** "nothing changed" means the size and mtime must match. With `--rehash`, each card file is also re-hashed against the import BLAKE3. This is slower: it reads the card again.
- **A human confirms (§3c #4):**
  - An interactive prompt lists the counts and sizes and asks you to type `yes`.
  - With no TTY → exit 4, unless you turned on the opt-in setting yourself with `rawflow config set free_card.allow_noninteractive true`. That setting is never set by a flag, and agents must not set it.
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

**Remotes:** both are configured through env vars, so no rclone.conf is touched:
- rclone **`local`**: a temp dir;
- a **crypt** remote layered on a temp dir, with a fixed test password.

The cases:
1. **Unverified file:** a backup with verification off or failed → `free-card --plan` doesn't list the file, and `--apply` deletes nothing.
2. **Hashless remote:** one with no common hash (simulated with `--ignore-checksum`, or a remote type with no hash) → refused.
3. **Change after plan:** change a card file after `--plan`, by touching its mtime, changing its size or editing a byte with `--rehash` → `--apply` exits 4. The same happens after a remote file is deleted or corrupted, because `--apply` re-runs `check` for those files.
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
  - bundling YuNet (0.23 MB) and a converted Face Mesh ONNX (~2.5 MB) in the repo, with their notices;
  - YOLOX as an opt-in 9.7 MB download.
- **Real backup run:** may I upload the 259-photo shoot to one of your remotes (`hetzner-crypt:`? `gdrive-crypt:`?), into a test folder you name? It's about 6.3 GB, or about 11 GB with the JPGs. This publishes your photos to that remote, so I need you to choose it. If you'd rather not, the offline tests still cover the exit criterion.
- **Cull review:** about 15 minutes of marking the soft or blinking frames on a review page.
- **Free-card on the real card** stays your step, after the tests pass.
- **Disk:** only 36 GB is free (92% used).
  - The 6 GB temp copies stay until the P3 review and the P4 tuning are done.
  - Half-size crops are not kept.
  - The models add about 13 MB.
