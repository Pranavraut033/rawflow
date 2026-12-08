# rawflow v2 — state (updated 2026-12-07)

Phase 0 (spec sheets and two spikes). Nothing is committed by the Phase 0 session; no v2 product code, no `app/`.
Rule (blueprint §7): no stopping for sign-off; where the owner would decide, the recommended option is taken and
logged below. **This rule covers only the run started 2026-12-07; a later run must ask the owner again.**

## Sheets

| Sheet | Tier | Status | Rounds | Worker context at end | Notes |
|---|---|---|---|---|---|
| S01 Edit model | orchestrator | **accepted** | reviewer ×2 | reviewer 0.14 M | 277 lines, 38 cases. Amended after acceptance for later sheets (`wb_pick`, `sync` origin, `dev_*`, `history.rev`/`doc_hash`, `restore` edge cases, curve point spacing) |
| K1, K2 spikes | sonnet | done, numbers in `docs/spikes.md` | 1 | 3.1 M (delegate count) | GPU p95 6.66 ms synthetic, 5.20 ms real photo (target 50); buffer route p95 17 ms |
| S02 Pipeline | opus | **accepted** | draft, 12 decisions, reviewer fix-up (12 findings), 16-bit amendment | 0.25 M | 358 lines, 55 cases; the 16-bit amendment and the colour-space table were not re-reviewed |
| S03 Preview | opus | **accepted** | draft, 12 decisions, reviewer fix-up (10 findings, 2 blockers) | 0.14 M | 249 lines, 47 cases; the rewritten zoom model was not re-reviewed |
| S04 Library | sonnet | **accepted** | draft, 10 decisions, reviewer fix-up (10 findings, 1 blocker) | 0.12 M | 306 lines, 57 cases |
| S05 Workflow | sonnet | **accepted** | draft, 10 decisions, reviewer fix-up (10 findings, 2 blockers) | 0.09 M | 276 lines, 59 cases |
| S06 Presets | sonnet | **accepted** | draft, 24 decisions, reviewer fix-up (10 findings, 2 blockers) | 0.12 M | 303 lines, 67 cases |
| S07 Sync | orchestrator | **accepted** | reviewer ×2 (12 findings with 2 blockers, then 8 with none) | reviewer 0.07 M | 277 lines, 29 cases |
| S08 Export | sonnet | **accepted** | draft, 13 decisions, reviewer fix-up (8 findings, 2 blockers), 16-bit amendment | 0.12 M | 289 lines, 54 cases |
| S09 App shell | opus | accepted | accepted after 3 fix-ups; adds E_IPC_ARG, E_INTERNAL, E_JOB_BUSY, E_V1, settings tables, `ts` feature | 0.43 M | 332 lines, 45 cases |
| S10 Views | sonnet | accepted | accepted after 1 fix-up; orchestrator decided Q4 (one `pinned` order) and Q5 (UI edits document JSON, core validates) | 1.0 M | 368 lines, 56 cases |
| S11 Tests | sonnet | accepted | accepted after 1 fix-up; orchestrator decided 7 open items; S10 rows added by orchestrator | 2.2 M | 283 lines, 18 cases |
| S12 Guidance | opus | accepted | accepted after 2 fix-ups; orchestrator decided Q4 (`LongEdge` no larger than the input writes nothing); S12 rows added to S11 and S03-A47 (`explain_doc`) by orchestrator | | 308 lines, 40 cases |
| Consistency pass | multi-agent workflow | done | 3 rounds over S01–S12, 5 dimensions (API names, errors, storage, case mapping, numbers), each finding verified before fixing; confirmed 77 / 43 / 41 (majors 31 / 14 / 8); round 3 checked against a closed list (39 of 41 resolved by editors, last 2 fixed by the orchestrator), no fourth sweep run, so new minor gaps may remain | finders and verifiers 3.35 M; editors and checkers 5.79 M; closed-list check 0.42 M | lists in the run's scratchpad (`consistency-findings*.json`) |

Every reviewer finding was applied; "not re-reviewed" means the text written in the last fix-up round has not had
its own reviewer pass. Sheets are over the 250-line target where reviewer fixes needed the room.

## Phase 1 build (2026-12-08, run stopped at SAFE POINT; nothing committed)

| Cluster | Worker | Rounds | Result |
|---|---|---|---|
| v1 hashes, fixtures, `failpoint` | orchestrator | — | `tests/golden/v1-hashes.json` recorded before any core change; golden 4/4 incl. `s02_a2_v1_hashes_exact` |
| S: spikes K3, K6, baseline | sonnet | 2 (reviewer 9 items) | numbers in `docs/spikes.md`; K4, K5 are owner tasks |
| A: pipeline split + preview engine (S02/S03) | opus | 2 (reviewer 12 items) | GPU + CPU engine, latest-wins lanes, parity ≤ 2/255; engine latency beside K1 in `docs/spikes.md` |
| B1: edit document (S01 subset) | sonnet | 2 (reviewer 7 items) | `edit.rs`, 14 tests |
| B2: library + export (S04/S08 subset) | sonnet | 2 (reviewer 1 blocker + 9) | 25 library, 19 export, 4 failpoint tests |
| C: test mechanisms (S11) | sonnet | 2 (reviewer 6 items) | kill/rerun, skip log, invisible check, `cases` check, `tools/ab-compare.sh` |
| D: Tauri shell, commands, bindings (S09) | sonnet | 2 (reviewer 9 items) | 23 commands, 33 tests (+1 ignored writer), `bindings_are_current` |
| E: UI slice (S10 Library/Edit subset) | sonnet | 2 (reviewer 15 items) | 21 component tests incl. S03-A11/A15/A26 |

Round-2 fixes of every cluster were checked by their tests, not by a second full review. B2's no-clobber fix had a
focused re-review; it found one more blocker (export over a file that appears late on exFAT), fixed by the
orchestrator with a test that fails on the old code (entry 31). Gates run at the safe
point with no worker editing (`CARGO_TARGET_DIR` on ExtSSD, `RAWFLOW_SAMPLES` set): `cargo fmt
--all --check`; clippy default, `--no-default-features` and `-p rawflow-core --features failpoints,ts` (`-D warnings`,
no-panic lints on every new v2 module); `cargo test` (workspace) and `cargo test -p rawflow-core
--no-default-features`; `fp_preview`/`fp_export`/`fp_mechanisms` with `--features failpoints -- --test-threads=1`;
`cases -- --ignored` (Phase 1 dry run); `presets validate presets`; in `app/`: typecheck, lint, test, bindings:check;
`design/check_contrast.py`. All pass. One test fixed by the orchestrator at the gate: `preview::gpu::tests::f16_rounding`
asserted a non-tie as a tie (the code was right); and `s09_a34_thin_slice_sample_arw`'s job wait went from 60 s to
300 s (a debug 24 MP decode and export takes about 30 s alone and over 60 s under the parallel workspace run). Run with
`RAWFLOW_NO_SKIP=1`: no test skipped (GPU, samples, rclone all present). `npm run build` bundles the frontend.

Phase 1 exit as far as an agent can take it: the slice runs through the command layer on a real ARW
(`s09_a34_thin_slice_sample_arw`) and through component tests; the real window, the in-app slider latency and every
visual judgement are owner tasks 5–7 below. Missed and logged: open → first image ≤ 110 ms (entry 34).

## New dependencies in Phase 1 (licence read, why, what it replaces)

Rust (`app/src-tauri` only; the core and CLI gain none):
- `tauri` 2.13.0, `tauri-build` 2.8.0 — Apache-2.0 OR MIT (read in the crate files) — the desktop shell (S09); replace nothing.
- `tauri-plugin-dialog` 2.9.0 — Apache-2.0 OR MIT (read by the orchestrator in the crate's `Cargo.toml` and licence files) — native folder picker; replaces nothing. It pulls in `tauri-plugin-fs` 2.8.0 (Apache-2.0 OR MIT, read the same way); the fs plugin is not registered and no fs capability is granted.
- `ts-rs` 12.0.1 (already a core dependency behind the `ts` feature) gains the `serde-json-impl` feature for the generated bindings.

npm (`app/`, all `devDependencies`, licences from `npm view`, not from the source repositories):
vite 8.4.2 MIT; @vitejs/plugin-react 6.3.1 MIT; typescript 6.0.3 Apache-2.0 (7.x is outside typescript-eslint's peer
range); react 19.3.1 MIT; react-dom 19.3.1 MIT; @types/react 19.3.3 MIT; @types/react-dom 19.3.0 MIT; tailwindcss 4.3.5
MIT; @tailwindcss/vite 4.3.5 MIT; vitest 5.1.2 MIT; jsdom 31.0.1 MIT; @testing-library/react 16.3.3 MIT;
@testing-library/jest-dom 8.0.0 MIT; @testing-library/dom 10.4.2 MIT; eslint 10.16.0 MIT; typescript-eslint 8.75.0 MIT;
eslint-plugin-react-hooks 7.1.1 MIT; @tauri-apps/api 2.13.0 Apache-2.0 OR MIT; @tauri-apps/plugin-dialog 2.9.0 MIT OR
Apache-2.0; @tauri-apps/cli 2.13.0 Apache-2.0 OR MIT. All fit GPL-3.0-or-later. Spikes (`spikes/`, not shipped): see
`docs/spikes.md` K3/K6 for qrcode, rqrr, flate2, base64, crc32fast, ort.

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
- For the user: colours look the same in other apps. The tag itself does not change any pixel.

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

**22. Speed rules**
- Situation: you asked for "lightning fast without compromising quality".
- Chosen: speed-ups that change nothing are always on; ones that change any pixel by at most 1/255 (lookup tables for two curves) are on by default after a measured gain; anything larger would sit behind a "Faster processing" switch, off by default (none planned). All pixel-changing items land with the precision change of entry 13, so exports show "changed" once.
- Other options: exact maths only; or allow bigger differences by default.
- For the user: faster exports and sliders with no visible difference.

**23. Which controls show first in the Edit panel**
- Situation: the blueprint names the short default set; the rest needed a place.
- Chosen: front: Auto, Exposure, Contrast, Highlights, Shadows, Temperature, Vibrance, Crop, Rotate. Everything else sits behind "More" in its group (Light, Colour, Detail, Effects, Geometry, Optics). Detail, Effects and Optics show only their header and "More".
- Other options: add Whites/Blacks or Clarity to the front.
- For the user: a short panel on first run; every tool is one click away.

**24. How the panel adapts**
- Situation: the blueprint says a tool you keep using moves to the front, starting at "3 separate sessions".
- Chosen: a tool changed in 3 different app runs is added at the end of its group at the next start, at most 2 per start, with one notice and Undo. Undo means it is never added again. "Show everything" pins all tools; "Reset layout" returns to the default and also clears the counts on your other devices at their next start.
- Other options: a higher threshold; promote mid-session; no cap.
- For the user: the panel changes only when the app starts, never under your mouse.

**25. Learning-mode tips**
- Situation: learning mode shows occasional one-line tips.
- Chosen: four tips to start (highlights clipped, shadows clipped, photo dark, high ISO without noise reduction); at most one on screen, one per photo, three per app run; "don't show again" is remembered on this device only.
- Other options: more tips; sync dismissed tips.
- For the user: a few hints at the start, which go away when you dismiss them.

**26. Upscale details**
- Situation: the blueprint leaves the exact method, size limit and file handling to S12.
- Chosen: Standard is Lanczos plus light sharpening (the owner's Backlot settings). AI models run at 4×, then scale down, in 256 px tiles with soft blended seams. The output limit is 200 MP and 20,000 px on the long edge. The upscale always writes a new file and records the model name and its checksum. Which model fills each role is decided after spike K6.
- Other options: a larger limit (memory); hard tile edges (visible grid).
- For the user: enlargements never replace a file and say which model made them.
- Also chosen: asking for a long edge no larger than the photo writes nothing and says "already large enough".

**27. Test hooks**
- Situation: several sheets test "the app was killed half-way" and need a way to stop the code at a named point.
- Chosen: a small switchable hook in the core (compiled only for tests, no new library). For kill tests, the command-line tool is run and aborted at the named point.
- Other options: an outside library for this.
- For the user: none (tests only).

**28. Choices made in the consistency pass**
- Situation: checking the sheets against each other turned up places where two sheets disagreed on what the user sees.
- Chosen: an old-style export command with no output folder still uses v1's folder `~/Pictures/rawflow/<shoot>`. Re-exporting a photo never overwrites its enlarged copy (`-up` files are tracked apart). A preset kept by another device after a delete comes back for good. The 1,000-photo scroll test allows no frame longer than one screen refresh, as the blueprint says.
- Other options: make old commands name a folder (breaks v1 scripts); allow frames up to 1.5 refreshes to absorb timing noise in the test.
- For the user: old export commands keep working, enlarged copies are never lost, and scrolling must be perfectly smooth on the owner's Mac.

**29. Sync conflict check and CLI names (planning-session read, 2026-12-08)**
- Situation: a photo edited twice on one device while the other device was closed showed as a false conflict; and the library and cull functions had no stated CLI commands.
- Chosen (at the planning session's direction): each synced value carries a version vector `vv` (one counter per device, at most 64 entries) beside its `(rev, device)`; a newer vector on one side is adopted with no conflict, two vectors that each lack the other's change are a conflict and `pick` decides. New columns `state.vv_*` (S01), `preset_revs.vv` (S07), `ui_settings.vv` (S09). `merge3` is now `merge(local, remote)`. Review choices: equal content is never a conflict; a version the winner already contains is never kept as a loser; a vector over 64 entries drops its smallest entries (may turn a no-conflict into a conflict); a copied library re-stamps its unsynced changes so they compare as concurrent; which of two copies keeps the device id depends on which syncs first; unknown UI-setting keys from a newer app are kept, not dropped. CLI: `photo show|rate|flag|thumbnail|export-state <photo>`, `photo exif <path>`, `edit snapshot|reset <photo>`, `library add|remove|folders|scan|hash|query`; `<photo>` is a hash, a path or a v1 `<shoot>/<id>`.
- Other options: a bounded ancestry list of the last 16 versions, as CouchDB does (no new columns, but a device more than 16 uploads behind gets a false conflict).
- For the user: no spurious "From <device>" entries in History; every library action can be scripted.

**30. Phase 1 draws new-style edits through the v1 pipeline (Phase 1 run, 2026-12-08)**
- Situation: the slice needs a live preview and an export now, but the new pixel stages (S02's lens, white-balance presets, new ops) are Phase 2 work.
- Chosen: a v2 edit document is converted to v1 settings (`edit::to_v1`) before drawing. New ops are read and stored but not drawn yet. A white-balance preset decodes "as shot". The preview has no lens correction, its grain pattern uses seed 0, and its "before" view is ignored.
- Other options: build the new stages now (doubles Phase 1); block the slice until Phase 2.
- For the user: in Phase 1 only Exposure (and the v1 look settings) change the picture; every other new control does nothing on screen yet.

**31. Phase 1 export is the smallest safe version (Phase 1 run)**
- Situation: S08 describes a full export system (formats, resize, naming, metadata, locks); the slice needs one JPEG.
- Chosen: JPEG only, from RAW files only (camera JPEGs are skipped with "format unsupported"), quality fixed at 90, one photo at a time. Files are written to a temporary name first and moved into place only when complete; an existing file is never overwritten, and a second run with nothing changed writes nothing. No "would overwrite" or "export busy" errors and no lock yet. The folder is flushed to disk after the move, but not with macOS's stronger flush (`F_FULLFSYNC`).
- Other options: build all of S08 now (Phase 2 per the plan).
- Also chosen (after a focused re-review found a blocker): on drives without hard links (exFAT SD cards, FAT, some network shares) the export first claims the name with an exclusive create and then moves the file over its own placeholder, so a file that appears at the last moment is kept and the photo gets the next name. One small window remains: when re-exporting over rawflow's own earlier file, a save the user makes to that file in the same instant can be lost (closing it needs a system call that is not in the standard library). New test hooks `export.before_link` and `export.no_hard_link` (add to S11 §3.4).
- For the user: export makes a correct full-size JPEG and never damages an existing file, but has no options yet.

**32. Library pieces left for later (Phase 1 run)**
- Situation: S01/S04 include v1 import, a library lock, undo/redo, removing a folder, settings tables and a thumbnail size cap.
- Chosen: none of these are in Phase 1. The export folder is chosen in a dialog each time. No single-instance guard and no log file in the app yet. The thumbnail of an edited photo still shows the unedited image.
- Other options: build them now (each belongs to a later phase in S11).
- For the user: opening the app twice on one library is not prevented yet; edited thumbnails look unedited until Phase 2/4.

**33. Test fixture preset (Phase 1 run)**
- Situation: the parity tests need a preset with both grain and split tone; no bundled preset has both.
- Chosen: a test-only preset `crates/core/tests/fixtures/preset-grain-split.json`, not shipped.
- Other options: add grain to a bundled preset (changes a look the owner approved).
- For the user: none.

**34. First image after opening a photo is slower than S03 asks (Phase 1 run)**
- Situation: S03 §2.22 wants the camera's built-in preview on screen within 110 ms of opening. The review asked that the built-in preview belong to the open photo's session, and a session exists only after the full RAW decode (about 330–510 ms on the owner's Mac).
- Chosen: keep it tied to the session (no wrong-photo flash) and accept the slower first image in Phase 1. Fix in Phase 2: `open` hands out the session at once and decodes in the background.
- Other options: show the built-in preview by file path before the session exists (fast, but a quick photo switch could briefly show the wrong photo).
- For the user: after clicking a photo, about half a second passes before anything shows.

**35. Spec wording the run settled (Phase 1 run; for the planning session to fold into the sheets)**
- Colour lookup tables are read with tetrahedral interpolation, not trilinear (S02/S03): it matches v1's bytes.
- An edit's preset version may use `0-9 A-Z a-z . + _ -`. A rotation other than 0/90/180/270 is "document invalid". The migrate-row error has a plain display text.
- A new test hook name `preview.lane_free` is used by the preview tests; add it to S11 §3.4.
- K3: a preset QR code does not fit the 842-byte figure in the blueprint (lines 446 and 601), so "capacity is not the limit" is wrong; S06 should round curve values. Numbers in `docs/spikes.md`.
- K6: there is no official ONNX release; the available conversions take fixed 128 px input, so S12's 256 px tiles are not possible as written; the "Faithful" role has no model; licences still need reading at the source.

**36. App security settings and the trust in paths from the window (Phase 1 run)**
- Situation: S09 §3.8's content-security rule has no source for Tauri's message channel, so big preview frames would silently take a slow fallback route. Separately, the window passes file paths (folder to add, photo to open, export folder) that are not tied to a dialog result.
- Chosen: the rule now also allows `connect-src ipc: http://ipc.localhost` and `http://asset.localhost` for images (S09 §3.8 needs the same amendment). Paths from the window are trusted as S09 says; the core still refuses to export over an original or outside the chosen folder.
- Other options: keep the strict rule (slow previews); add a core rule that the export folder cannot be a photo's own folder or the app's data folder.
- For the user: previews use the fast route; only code inside the app's own bundle can ask for other folders.

**37. The Phase 1 app is a reduced version of the approved wireframe (Phase 1 run)**
- Situation: the wireframe shows the full Library and Edit views; the slice needs only add folder, grid, one slider, canvas and export.
- Chosen: Library has the grid, the add-folder step, progress and an export action; Edit has the canvas, the filmstrip, a working Exposure slider (−3 to +3 EV in 0.05 steps) and Export…. Contrast, Highlights and Shadows show as disabled sliders. No folders panel, filter chips, presets panel, histogram or tool strip yet. The full-quality picture is drawn when the slider is released, not after 150 ms of stillness. Scan progress says "n of total" without a failed count.
- Other options: build the full views now (Phases 3–4 per S11).
- For the user: the first app only shows the core path; most buttons in the wireframe are not there yet.

**38. App behaviour choices in the shell (Phase 1 run)**
- Situation: a few S09 behaviours needed a Phase 1 answer.
- Chosen: if the library cannot be opened at start, the app prints the error and quits with no window (no start screen yet). The "library changed" signal is sent after every add-folder, rating and flag, even if nothing changed (the core does not yet say whether it wrote). Quitting during an export does not wait for it; the half-written temporary file is cleaned up on the next start.
- Other options: a start screen with the error (S10 §2.7.1, Phase 2); a core "did it write" flag.
- For the user: a broken library shows nothing when the app is double-clicked; the grid may refresh a little more often than needed.

Already accepted by the owner (2026-12-07): presets keep their exposure target and auto-white-balance setting;
history drops the redo steps after a new edit and the oldest beyond 200; new photos start with the "True Natural" look.

## Conflicts between the performance plan and accepted sheets (for the planning session)

- §3.6c item 10 composes resize into the one geometry resample. S02 keeps resize as its own `Triangle` pass on the
  float frame after the single geometry resample: a bilinear sample cannot downscale by more than 2× without
  aliasing. Kept as in S02; the gain of item 10 is still taken for lens, straighten and crop.
- §3.6c item 9 (lookup tables) changes stage 2–4 bytes, which S02 promised stay byte-identical to v1. Resolved
  without changing that promise: the exact formulas stay as a test-only path that the v1 hashes check; the table
  path is the default and is bounded against the exact path (S02 §2, "Speed").
- §3.6c item 12 (baked 3D table for the CPU fallback preview) is limited to dragging and thumbnails, because S03's
  rule is that a frame at rest matches export within the parity tolerance; a 33³ table is not proved to meet it.

- Blueprint §5 says Phase 3 passes every S10 case, but S10's Library, Presets, Sync and Card views are built in
  Phases 4–6 (blueprint §5's own rows). S11 maps each S10 case to the phase that builds its view; Phase 3 covers
  Edit, Start, the adaptive panel, the keys and the Library workspace's empty, offline and open-folder states
  (S09-A22, A31); Phase 4 builds the rest of the Library view.
- Blueprint §5 says Phase 3 passes every S09 case, but S09-A35 (rclone sidecar in the built bundle) is Phase 7
  packaging. S11 maps it to Phase 7.
- Blueprint §5 row 7 lists "Guided mode". S12 ships learning mode (§3.2a item 3; S12-A1–A19) in Phase 3 with the
  Edit workspace; Phase 7 keeps only the N-tier guidance items (histogram coaching, colour-blind aids).
- Blueprint §5 row 7 lists "export options". The tier-M export options (resize, naming, metadata, only-what-changed,
  16-bit TIFF/PNG, ICC; S08-A1–A53) are built and tested in Phase 2 (S11 §7 item 4), and the Export view in Phase 3
  (S10-A15, A16, A47). Phase 7 keeps only the Enlarge hook (S08-A54) and N-tier export extras.
- Blueprint §5 puts spike K6 in Phase 1; S12 says "before Phase 7". Both hold; Phase 1 is the plan.
- Blueprint §5 lists batch apply under Phase 4, but its Phase 3 exit requires every S05 case. S11 maps the batch
  core and its S05 cases (A20, A22, A41, A59) to Phase 3; Phase 4 adds only the Library multi-select screens (S10-A49).

## Owner tasks the run cannot do

1. Look at one window: run `cargo run --release --manifest-path spikes/k2/Cargo.toml -- surface-hold` and say whether a
   coloured pattern shows behind the text "K2 overlay". Until then the direct-drawing preview route (entry 9) stays unused.
2. Judge wireframes, preset batches and the contact sheet for each new tool when they are collected (later phases).
3. Create the Google and Microsoft sign-in apps before sync is built (Phase 6).
4. Sign and notarise the final app with your Developer ID (Phase 7).
5. Phase 1 slice in the real window (no agent has launched the window; this command is untested): `cd app && npm install && npx tauri dev`, add a folder of copies from
   `/Volumes/ExtSSD/rawflow-samples`, open a photo, drag Exposure, release, Export… one JPEG. Judge how it looks against
   `design/wireframes/v2-edit-library.html` (the layout is reduced: no folders panel, filter chips, presets panel,
   histogram or tool strip yet).
6. In-app latency: open the app with `?perf` (dev builds show it anyway), drag Exposure for a few seconds and copy the
   help-line "Slider → screen p50 / p95" into `docs/spikes.md` under "Phase 1: the real preview engine". Also say
   whether big frames arrive fast (the fast IPC route is unconfirmed until a window runs; STATE entry 36).
7. S03-A28 and the preview-vs-export check: compare the Edit view at rest with the exported JPEG of the same photo by eye.
8. K3 QR scan: scan the images in `/Volumes/ExtSSD/rawflow-spikes/k3/` with your phone (`docs/spikes.md` K3).
9. K4 and K5 setup as written in `docs/spikes.md` (agents never use your rclone remotes).
10. K6: judge the crops `/Volumes/ExtSSD/rawflow-spikes/k6/*-crop.jpg`, and read the model licences at their source.
11. CI (owner-only push): add a step `cargo test -p rawflow-core --features failpoints --test fp_preview --test fp_export
    --test fp_mechanisms -- --test-threads=1`, and the app gates `cd app && npm ci && npm run typecheck && npm run lint
    && npm test && npm run bindings:check`.

## Known gaps

- K1 measured four stand-in steps, not the real pipeline, on one synthetic image and one real photo (`DSC02341.ARW`).
  The real chain is measured in the Phase 1 slice.
- The colour-temperature formula in S02 was written from memory; it must be checked against its source before the
  white-balance preset tests are fixed (Phase 2).
- Unrun spikes: K3 (does a preset fit a QR code), K4 (OneDrive hash check), K5 (own Google/Microsoft sign-in).
- No EXIF reader exists in the core (`exif.rs` only writes); S04 schedules `exif::read` for Phase 2, because S08's metadata
  and `{date}` rules (S08-A7, A13, A15, A36, Phase 2) depend on it; S04 calls it when a file is hashed from Phase 4.
- Which sRGB profile file is bundled (its licence must be read first), the rclone version to bundle, and whether a
  real-window test driver exists for Tauri 2 on macOS are open until their phase.
- Phase 1 slice gaps (decided entries 30–36): no embedded first image within 110 ms; the scan progress shows no
  failed count (`JobProgress` has no `failed` field); no tile spinner, no idle full-quality render (only on release),
  no re-open after `E_PREVIEW_SESSION`, no virtual grid (every tile asks for its thumbnail at once).
- No end-to-end driver for the real Tauri window (S09 Q12, S11 `app/e2e/`): the thin slice is tested through the
  command layer (`s09_a34_thin_slice_sample_arw`, gated on `RAWFLOW_SAMPLES`) and through jsdom component tests,
  not through the webview. The owner runs it (task 5).
- Whether a build using macOS's private transparency feature passes notarisation is unverified (only matters for entry 9's other option).

## Notes for the next session

- 2026-12-08: Phase 1 exited by the planning session under the no-sign-off rule (all gates pass; committed b797092..fdd33c6). Its owner checks (real window, slider latency, preview vs export, K3 scan, K4/K5, K6 crops) are owner tasks 5–11 and do not block Phase 2. Missed target: first image within 110 ms (entry 34).

- S01–S12 accepted (2026-12-08). Consistency pass done in 3 rounds (see the Sheets table); S11 maps all 565 case ids. Phase 0 stops here at SAFE POINT: the owner tasks below (appetite, blueprint Unknowns) are open.

exited_phase: 1

(Read by S11's `cases` check; the planning session raises it at each phase exit.)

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
