# rawflow v2 — state (updated 2026-12-07)

Phase 0 (spec sheets and two spikes). Nothing is committed by the Phase 0 session; no v2 product code, no `app/`.
Rule (blueprint §7): no stopping for sign-off; where the owner would decide, the recommended option is taken and
logged below. **This rule covers only the run started 2026-12-07; a later run must ask the owner again.**

## Sheets

| Sheet | Tier | Status | Rounds | Worker context at end | Notes |
|---|---|---|---|---|---|
| S01 Edit model | orchestrator | **accepted** | reviewer ×2 | reviewer 0.14 M | 266 lines, 37 cases. Amended after acceptance for later sheets (`wb_pick`, `sync` origin, `dev_*`, `history.rev`/`doc_hash`, `restore` edge cases, curve point spacing) |
| K1, K2 spikes | sonnet | done, numbers in `docs/spikes.md` | 1 | 3.1 M (delegate count) | GPU p95 6.66 ms synthetic, 5.20 ms real photo (target 50); buffer route p95 17 ms |
| S02 Pipeline | opus | **accepted** | draft, 12 decisions, reviewer fix-up (12 findings), 16-bit amendment | 0.25 M | 341 lines; the 16-bit amendment and the colour-space table were not re-reviewed |
| S03 Preview | opus | **accepted** | draft, 12 decisions, reviewer fix-up (10 findings, 2 blockers) | 0.14 M | 239 lines; the rewritten zoom model was not re-reviewed |
| S04 Library | sonnet | **accepted** | draft, 10 decisions, reviewer fix-up (10 findings, 1 blocker) | 0.12 M | 285 lines |
| S05 Workflow | sonnet | **accepted** | draft, 10 decisions, reviewer fix-up (10 findings, 2 blockers) | 0.09 M | 269 lines, 59 cases |
| S06 Presets | sonnet | **accepted** | draft, 24 decisions, reviewer fix-up (10 findings, 2 blockers) | 0.12 M | 301 lines, 81 cases |
| S07 Sync | orchestrator | **accepted** | reviewer ×2 (12 findings with 2 blockers, then 8 with none) | reviewer 0.07 M | 243 lines, 27 cases |
| S08 Export | sonnet | **accepted** | draft, 13 decisions, reviewer fix-up (8 findings, 2 blockers), 16-bit amendment | 0.12 M | 267 lines, 53 cases |
| S09 App shell | opus | accepted | accepted after 3 fix-ups; adds E_JOB_BUSY, settings tables, `ts` feature | 0.43 M | 317 lines |
| S10 Views | sonnet | pending | | | after the safe point |
| S11 Tests | sonnet | pending | | | after the safe point |
| S12 Guidance | sonnet | pending | | | after S10 |
| Consistency pass | multi-agent workflow | pending | | | covers every sheet, including the parts not re-reviewed |

Every reviewer finding was applied; "not re-reviewed" means the text written in the last fix-up round has not had
its own reviewer pass. Sheets are over the 250-line target where reviewer fixes needed the room.

## Decided by default — owner may overturn

Each entry: the situation, what was chosen, the other options, and what it changes for the user.

**1. How much of v2 to build**
- Situation: no time or effort budget was given for v2.
- Chosen: build every must-have feature; leave the nice-to-have list (perspective, dehaze, glow, colour labels, watermark and so on) for later.
- Other options: add some nice-to-haves now; or cut must-haves to ship sooner.
- For the user: v2 has the full editor, presets, sharing and sync, without the extras.

**2. What the app is built with**
- Situation: the app's screen layer needs a web toolkit.
- Chosen: React, TypeScript, Vite and Tailwind.
- Other options: Svelte or Solid (smaller), or plain HTML.
- For the user: nothing visible; it affects how fast screens can be built and tested.

**3. What sync moves**
- Situation: syncing every original photo can use a lot of cloud space.
- Chosen: edits, ratings and presets always sync; original photos sync only for folders you switch on.
- Other options: sync all originals by default; or never sync originals.
- For the user: a second device sees all edits at once, and downloads a photo only when asked, unless the folder is switched on.

**4. How photos are stored in the cloud**
- Situation: cloud copies can be kept in your folder layout or under a technical name.
- Chosen: each original is stored under its content fingerprint, not its file name.
- Other options: mirror your folders in the cloud.
- For the user: renaming or moving a photo never causes a second upload, but the cloud folder cannot be browsed by hand; rawflow shows the names.

**5. What happens when two devices edit the same photo**
- Situation: both edits cannot be the current one.
- Chosen: one wins by a counter (not by clock time); the other is kept in that photo's History as "from <device>", on every device. The 10 most recent such edits per photo are kept.
- Other options: keep both as two copies of the photo; or ask the user each time.
- For the user: nothing is lost silently; the other version is one click away in History.

**6. Rating, flag and settings conflicts**
- Situation: the same clash can happen for a star rating, a pick/reject flag or an app setting.
- Chosen: the newer change wins and the other is not kept.
- Other options: keep the losing rating in History too.
- For the user: a rating changed on two devices ends as one of the two, with no record of the other.

**7. Deleting from the cloud**
- Situation: "Remove from cloud" on one device could also ask the other devices.
- Chosen: it moves the cloud copy to a cloud trash and stops other devices from uploading it again; nothing local is deleted anywhere, so other devices are not asked. Deleting a preset is asked on each device.
- Other options: ask on every device for every removal.
- For the user: local photos are never deleted by sync. The cloud trash is emptied only on request, and never the last copy of a photo.

**8. What travels with a synced photo**
- Situation: the plan said a photo's edit file carries part of its history.
- Chosen: it carries the current edit and the kept conflict versions only; full undo history stays on each device.
- Other options: sync the whole history.
- For the user: undo steps made on one device are not available on another.

**9. Preview on screen**
- Situation: two ways to show the live preview were measured.
- Chosen: the photo is rendered on the graphics card and sent to the window as an image (measured about 17 ms per frame, inside the 50 ms goal).
- Other options: draw directly under the window's interface; faster on paper, but it needs your eye to confirm it shows, and it uses a private macOS feature.
- For the user: none expected; slider response is measured again in the first working build.

**10. Preview sharpness when zoomed**
- Situation: a preview rendered small and stretched would hide sharpening and noise.
- Chosen: the preview is always rendered at the size shown; at 100 % it matches the export.
- Other options: one fixed preview size (faster, but misleading when zoomed).
- For the user: what you see at any zoom is what the export gives, within rounding.

**11. More than 8-bit output**
- Situation: you asked for more than 8 bits.
- Chosen: the pipeline keeps full precision to the end; export offers 8-bit JPEG (default), 16-bit TIFF and 16-bit PNG. Camera details (EXIF) are written to JPEG only.
- Other options: EXIF in TIFF and PNG too; 8-bit TIFF/PNG; compression options.
- For the user: smoother gradients in 16-bit files for further editing or printing; those files carry no camera data or GPS.

**12. Colour profile in exports**
- Situation: files without a colour profile are guessed at by other apps.
- Chosen: every export carries a standard sRGB profile.
- Other options: none embedded.
- For the user: colours look the same in other apps. A default JPEG differs from a v1 JPEG only by this tag.

**13. One-time "changed" mark after the update**
- Situation: keeping precision through rotation and lens correction changes export bytes slightly.
- Chosen: accept it; after v2 lands, already-exported photos show as "changed" once.
- Other options: keep the old 8-bit geometry (loses precision, and preview would differ from export).
- For the user: one re-export brings everything up to date; old exports stay valid files.

**14. 8-bit and 16-bit exports of the same photo**
- Situation: the request was that the 8-bit file equals the 16-bit one rounded.
- Chosen: both are rounded from the same full-precision image, so they agree for at least 99.9 % of values and never differ by more than one level.
- Other options: derive 8-bit from the 16-bit file exactly, which would change every JPEG compared with v1.
- For the user: no visible difference.

**15. White-balance picker and presets**
- Situation: the existing temperature slider cannot correct strong colour casts.
- Chosen: the grey-point picker stores its own correction; Daylight, Cloudy, Shade, Tungsten, Fluorescent and Flash use fixed colour temperatures (5500, 6500, 7500, 2850, 3800, 6000 K) and work on RAW files only.
- Other options: widen the slider instead.
- For the user: clicking a grey area fixes even tungsten-under-daylight shots; on JPEGs the presets are greyed.

**16. Tone curve**
- Situation: a brightness curve can be applied in two ways.
- Chosen: it shifts brightness without multiplying colour.
- Other options: scale colour with brightness (richer, but speckles in deep shadows).
- For the user: lifting blacks does not colour the shadows.

**17. Camera JPEGs beside RAW files**
- Situation: a folder often has a JPEG and a RAW of the same shot.
- Chosen: the JPEG is hidden beside its RAW unless you turn on "show paired JPEGs".
- Other options: always show both.
- For the user: one tile per shot by default.

**18. Opening big folders**
- Situation: fingerprinting 1,000 photos on an external drive takes time.
- Chosen: photos appear at once and are fingerprinted in the background; a photo is fingerprinted immediately when you first edit or rate it.
- Other options: wait for all fingerprints first.
- For the user: no waiting screen; a short spinner on a tile at most.

**19. Limits**
- Situation: some sizes need a cap.
- Chosen: 200 undo steps per photo; 5,000 photos per batch action; 2 GiB thumbnail cache; 1.5 GiB of opened photos in memory; shared preset file at most 8 MiB, preset code at most 16,384 characters, QR image at most 16 megapixels.
- Other options: other numbers.
- For the user: none expected in normal use.

**20. Export never overwrites other files**
- Situation: an export name can clash with an existing file.
- Chosen: rawflow replaces only a file it wrote itself and that has not changed since; anything else is kept and the new export gets "-2".
- Other options: ask each time; or overwrite.
- For the user: an export can never destroy an original or a file from another app.

**21. Preset catalogue**
- Situation: the 58 built-in presets are a proposal you have not reviewed.
- Chosen: use `docs/v2/preset-catalogue.md` as the list; every preset still needs your approval on real photos before it ships.
- Other options: a different split or count.
- For the user: none until the presets are built in Phase 5.

Already accepted by the owner (2026-12-07): presets keep their exposure target and auto-white-balance setting;
history drops the redo steps after a new edit and the oldest beyond 200; new photos start with the "True Natural" look.

**22. Speed rules**
- Situation: you asked for "lightning fast without compromising quality".
- Chosen: speed-ups that change nothing are always on; ones that change any pixel by at most 1/255 (lookup tables for two curves) are on by default after a measured gain; anything larger would sit behind a "Faster processing" switch, off by default (none planned). All pixel-changing items land with the precision change of entry 13, so exports show "changed" once.
- Other options: exact maths only; or allow bigger differences by default.
- For the user: faster exports and sliders with no visible difference.

## Conflicts between the performance plan and accepted sheets (for the planning session)

- §3.6c item 10 composes resize into the one geometry resample. S02 keeps resize as its own `Triangle` pass on the
  float frame after the single geometry resample: a bilinear sample cannot downscale by more than 2× without
  aliasing. Kept as in S02; the gain of item 10 is still taken for lens, straighten and crop.
- §3.6c item 9 (lookup tables) changes stage 2–4 bytes, which S02 promised stay byte-identical to v1. Resolved
  without changing that promise: the exact formulas stay as a test-only path that the v1 hashes check; the table
  path is the default and is bounded against the exact path (S02 §2, "Speed").
- §3.6c item 12 (baked 3D table for the CPU fallback preview) is limited to dragging and thumbnails, because S03's
  rule is that a frame at rest matches export within the parity tolerance; a 33³ table is not proved to meet it.

## Owner tasks the run cannot do

1. Look at one window: run `cargo run --release --manifest-path spikes/k2/Cargo.toml -- surface-hold` and say whether a
   coloured pattern shows behind the text "K2 overlay". Until then the direct-drawing preview route (entry 9) stays unused.
2. Judge wireframes, preset batches and the contact sheet for each new tool when they are collected (later phases).
3. Create the Google and Microsoft sign-in apps before sync is built (Phase 6).
4. Sign and notarise the final app with your Developer ID (Phase 7).

## Known gaps

- K1 measured four stand-in steps, not the real pipeline, on one synthetic image and one real photo (`DSC02341.ARW`).
  The real chain is measured in the Phase 1 slice.
- The colour-temperature formula in S02 was written from memory; it must be checked against its source before the
  white-balance preset tests are fixed (Phase 2).
- Unrun spikes: K3 (does a preset fit a QR code), K4 (OneDrive hash check), K5 (own Google/Microsoft sign-in).
- No EXIF reader exists in the core (`exif.rs` only writes); S04 schedules `exif::read` for Phase 4, and S08's metadata
  rules depend on it.
- Which sRGB profile file is bundled (its licence must be read first), the rclone version to bundle, and whether a
  real-window test driver exists for Tauri 2 on macOS are open until their phase.
- Whether a build using macOS's private transparency feature passes notarisation is unverified (only matters for entry 9's other option).

## Notes for the next session

- Owner: all work stays on `main` (no `v2` branch); no commits by build sessions unless the owner asks. The planning
  session runs `/clock-out` at each SAFE POINT.
- Real test photos: `RAWFLOW_SAMPLES=/Volumes/ExtSSD/rawflow-samples` (33 A6100 ARW, their 33 camera JPGs, 4 JPG-only).
  Never modify that folder (copy to a temp dir if a test writes); never touch `/Volumes/Sony A6100`; never commit photos.
- Second, labelled set: `/Volumes/ExtSSD/rawflow-samples-sep` (124 ARW from 12–13 Sep 2026, plus the owner's v1 review
  files `cull-review-result.json`, `tweak-review-result.json`, `tweak2-review-result.json`). S11 uses the first for
  format and pairing tests and this one for cull and auto-look regression; tests are gated on an env var.
- The internal disk has about 15 GB free: later phases set `CARGO_TARGET_DIR` to a folder on `/Volumes/ExtSSD`.
- Phases 1–7 are started by the planning session in fresh sessions; the run ends with `docs/v2/REVIEW-CHECKLIST.md`.
- The plan is `docs/v2/PLAN-phase0.md` (`.claude/` is not writable from the Phase 0 session).
- `spikes/Cargo.toml` and `Cargo.lock` are modified; `spikes/k2/`, `spikes/src/bin/k1.rs` are new. `spikes/out/` is ignored.
- Carried forward: S10 and S12 implement blueprint §3.2a (essentials-first panel, adaptive panel, learning mode) on
  the wireframe basis `design/wireframes/v2-edit-library.html`.
