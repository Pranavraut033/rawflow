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
| S14 Native shell (Phase N1) | orchestrator | accepted by owner 2026-12-13 (§7 proposed answers; ring 4 slots) | reviewer (fail: 1 blocker, 10 majors, 4 minors), one fix-up round | | 766 lines, 40 cases; S11 §3.3 rows carry placeholder Phase 6 until S14 §7 Q7 is settled; Q1–Q11 decided |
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

## New dependencies in Phase 3 (licence read, why, what it replaces)

- `log` 0.4.35 (core and app) — MIT OR Apache-2.0 (read in the crate's LICENSE files) — the logging facade the app's
  rotating log file plugs into (S09 §2 item 12); replaces nothing.
- `tauri-plugin-single-instance` 2.5.5 (app) — Apache-2.0 OR MIT (read in the crate's `Cargo.toml` and LICENSE files)
  — one app process, the second start focuses the first window (S09-A25); replaces nothing. Adds about 420 lines of
  Linux/Windows-only dependencies to `Cargo.lock` (zbus and friends), not compiled on macOS.

## New dependencies in Phase 5 (licence read at the repository, why, what it replaces)

- The 39 new bundled presets (S06-A47/A48) are original recipes written in this run: licence `CC0-1.0`, author
  "rawflow", no LUT and no third-party data, so there is no outside licence to read; the trademark check passes.
- `qrcode` 0.14/0.15 (core, default features off) — MIT OR Apache-2.0 (read `LICENSE-MIT.txt` at github.com/kennytm/qrcode-rust;
  "Copyright (c) 2016 kennytm") — writes the share QR code (S06 item 12); replaces nothing.
- `rqrr` 0.11 (core) — (MIT OR Apache-2.0) AND ISC (read `LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-ISC` at
  github.com/WanzenBug/rqrr; the ISC part is quirc, "Copyright (C) 2010-2012 Daniel Beer", which rqrr is based on; which
  files are ported is not stated) — reads QR codes from dropped images (S06 item 12); replaces nothing.
- `miniz_oxide` (core, already in the lock file) — MIT (read `LICENSE-MIT.md` at github.com/Frommi/miniz_oxide) — raw
  DEFLATE for share codes and `.rawflowpreset` zips with stop-at-limit inflating; replaces nothing.
- `base64` (core, already in the lock file) — MIT OR Apache-2.0 (read `LICENSE-MIT` at github.com/marshallpierce/rust-base64)
  — strict base64url for share codes.
- `crc32fast` (core, already in the lock file) — MIT OR Apache-2.0 (read `LICENSE-MIT` at github.com/srijs/rust-crc32fast) —
  the IEEE CRC-32 of share codes and zip entries.
- Pulled in by `rqrr`: `g2p`, `g2gen`, `g2poly` 1.2.2 — MIT OR Apache-2.0 (LICENSE-MIT "Copyright (c) 2018 Moritz
  'WanzenBug' Wanzenböck", repository github.com/WanzenBug/g2p; read in the published crate files); `lru` 0.18.5 — MIT
  ("Copyright (c) 2016 Jerome Froelich", github.com/jeromefroe/lru-rs; read in the published crate's LICENSE).
- `tauri-plugin-opener` 2 (app) — Apache-2.0 OR MIT (read the workspace `LICENSE_MIT`, `LICENSE_APACHE-2.0` and the
  plugin's `Cargo.toml` at github.com/tauri-apps/plugins-workspace, branch v2) — opens a credit link in the browser
  after the confirm dialog (S09 §3.8); replaces nothing.
- Pulled in by `tauri-plugin-opener` 2.7.3: `open` 5.4.5 — MIT (github.com/Byron/open-rs, `LICENSE.md` in the published
  crate); `is-docker` 0.2.0 and `is-wsl` 0.4.0 — MIT ("Copyright (c) 2023 Sean Larkin", github.com/TheLarkInn; published
  crates' LICENSE). The latter two are Linux-only checks, not compiled on macOS.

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

**39. New tools' reference pictures are fixed before the owner sees them (Phase 2 run, 2026-12-08)**
- Situation: each new tool (flip, curve, sharpen, noise reduction, white-balance presets and picker) needs a stored reference picture for its test, and the owner judges how the tools look from a contact sheet. The run does not stop for sign-off.
- Chosen: the reference pictures are stored when the tool is built; the contact sheets are made afterwards by the orchestrator in `/Volumes/ExtSSD/rawflow/spikes/phase2-contact/`. S02 §2 item 4 allows the new tools' settings to be tuned until the owner's sheet is accepted; a change after that raises the pipeline version.
- Other options: stop Phase 2 until the owner has looked at every sheet.
- For the user: if a tool looks wrong on its sheet, say so; it can still be tuned without breaking anything.

**40. One digit of the colour-temperature formula corrected (Phase 2 run)**
- Situation: S02 §3.5 gives the first x term of the colour-temperature curve as `0.2343589e6`; the formula was written from memory (Known gaps).
- Chosen: `0.2343580e6`, as both primary sources print it (US 7024034 B2 equation text at patents.google.com, and Wikipedia "Planckian locus", both read 2026-12-08). The other coefficients match. The branches are picked by the temperature alone, as Wikipedia writes them (the patent picks the y branch from x; the result is the same within the ranges).
- Other options: keep the spec's digit (a 9 × 10⁻⁷ error in the coefficient, far below anything visible).
- For the user: no visible change; the white-balance presets follow the published formula exactly.

**41. Bundled colour profile (S08 Q1, Phase 2 run)**
- Situation: every export must carry an sRGB colour profile whose licence is read at the source.
- Chosen: `sRGB-v2-magic.icc` (736 bytes) from Compact-ICC-Profiles by saucecontrol, CC0 1.0 (the repository's licence file and readme read 2026-12-08), saved as `crates/core/assets/sRGB-v2-magic.icc` with its source and SHA-256 in `crates/core/assets/README.md`. The v2 profile reads in every viewer; its 182-point curve is the collection's accurate variant, chosen because exports can be 16-bit.
- Other options: `sRGB-v2-micro.icc` (456 bytes; its author calls it adequate for 8-bit images only); `sRGB-v4.icc` (exact curve but older viewers ignore v4); the ICC's own `sRGB2014.icc` (3 KB, licence with conditions).
- For the user: exported photos show the same colours in every app.

**42. Faster JPEG encoder not adopted (S08 Q2, blueprint §3.6c item 11, Phase 2 run)**
- Situation: a faster JPEG encoder could cut export time, if encoding is a large share of it.
- Chosen: not adopted in Phase 2. Measured at `jobs` 1 on 124 photos: encode (with EXIF, write and rename) is 244 ms of 1886 ms per photo (13 %); decode and the v1 geometry step are 26 % each. A new encoder would also be a new dependency with its own licence check and an output-difference check.
- Other options: try `mozjpeg` or `jpeg-encoder` now and measure.
- For the user: export speed comes from the parallel geometry step instead; the encoder can be revisited later.

**43. RAW files from other camera makers, for the decode check (Phase 2 run)**
- Situation: the blueprint asks that photos from at least three camera makers decode; the owner's photos are all Sony.
- Chosen: five public-domain (CC0) files from raw.pixls.us — Canon EOS 6D (CR2), Nikon D750 (NEF), Olympus E-M10 (ORF), Panasonic DMC-GH4 (RW2), Pentax K-5 (PEF) — in `/Volumes/ExtSSD/rawflow/samples-makers/` (outside git), with source URLs and SHA-256 in `SOURCES.txt` there. Each file's CC0 mark was read in the site's repository table and none of these cameras is in its non-CC0 list. The test reads them through a new variable `RAWFLOW_SAMPLES_MAKERS`.
- Other options: ask the owner for photos from friends' cameras.
- For the user: rawflow is checked against five other makers' files, not only Sony.

**44. Start screen stays out of Phase 2 (Phase 2 run)**
- Situation: the Phase 2 brief mentions S10 §2.7.1 (the start screen), but every S10 case is Phase 3 in S11.
- Chosen: not built in Phase 2; a library that cannot open still quits with no window (entry 38).
- Other options: build it now without its cases.
- For the user: unchanged until Phase 3.

**45. Slow first image after opening a photo stays (entry 34, Phase 2 run)**
- Situation: entry 34 planned the fix for Phase 2, but no Phase 2 case covers it and the preview code is busy with the new tools on the graphics card.
- Chosen: deferred to Phase 3, when the Edit view is built.
- Other options: fix it in the preview cluster now.
- For the user: about half a second still passes before a photo shows.

**46. Presets stay in the v1 file format during Phase 2 (Phase 2 run)**
- Situation: the new tools (curve, sharpen, noise reduction) could be part of presets, but the v2 preset file format belongs to S06 (Phase 5).
- Chosen: preset files are unchanged. The core can already combine a preset made of new-style steps with a photo's edit (tested with presets built in memory), so Phase 5 only adds the file format.
- Other options: extend the preset file now (a second format change in Phase 5).
- For the user: bundled presets look the same; presets that use curves come with Phase 5.

**47. Safety rules on the pixel loops are checked by bytes and time (Phase 2 run)**
- Situation: ENGINEERING §1 brings every core module under the "no crash on bad index" lint in Phase 2, including the per-pixel loops that set export speed.
- Chosen: the loops are rewritten with iterators or checked reads; every reference picture and the v1 byte hashes must stay identical, and export time is measured before and after (`docs/spikes.md`).
- Other options: exempt the pixel loops from the lint.
- For the user: no change in pictures; any slowdown is recorded.

**48. Link-time optimisation not adopted (blueprint §3.6c item 7, Phase 2 run)**
- Situation: item 7 keeps a link-time-optimised release build if it is at least 5 % faster with identical output.
- Chosen: dropped. Both `lto = "fat"` (with one codegen unit) and `lto = "thin"` fail to link the release CLI: ONNX Runtime's prebuilt objects (from `ort-sys`) need the symbol `___isPlatformVersionAtLeast`, which the optimised link does not provide. No speed number exists, because no binary was produced. `Cargo.toml` is unchanged.
- Other options: pass the compiler runtime library to the linker by hand, or measure the no-CLIP build only (not the build that ships).
- For the user: no change; this can be retried if ONNX Runtime is updated.

**49. Mirrored camera orientations are left as stored (Phase 2 run)**
- Situation: a JPEG or TIFF can carry an EXIF orientation that mirrors the picture (values 2, 4, 5, 7). S02 §3.2 says those values leave the image unchanged; Phase 1's preview un-mirrored them, so preview and export disagreed.
- Chosen: the spec. Orientations 3, 6 and 8 still turn the picture; 2, 4, 5 and 7 leave it as stored, in preview and export, the same as for RAW files.
- Other options: mirror them in both preview and export (and amend S02 §3.2 and A10).
- For the user: a phone or scanner photo tagged "mirrored" now shows and exports unmirrored. This is rare and differs from v1's preview.

**50. White-balance presets need the camera's daylight colour table (Phase 2 run)**
- Situation: Tungsten, Shade and the other presets turn a colour temperature into camera colours through the camera's colour table for daylight (D65). A few cameras list only other tables.
- Chosen: daylight table only. A camera without one keeps "As shot", and the preset is listed as ignored.
- Other options: adapt another listed table to daylight (Bradford), which rawler itself does not do.
- For the user: on such a camera the preset buttons do nothing yet. All five test makers and the Sony files have the daylight table.

**51. Export date for photos without a capture date is in UTC (Phase 2 run)**
- Situation: the `{date}` part of an export name comes from the capture date; a screenshot or scan without one falls back to the file's change time. S08 asks for the local date, but the standard library has no time-zone source and a new dependency was not worth it for this.
- Chosen: the fallback uses the UTC date (photos with a capture date are unaffected).
- Other options: add a time-zone crate and use the local date.
- For the user: a file without a capture date changed late in the evening may be named with the next day's date.

**52. A file you changed in the export folder is never written over (Phase 2 run)**
- Situation: S08-A24 says a changed export target is "written again"; S08 §2.10 and A38 say no file of the user is destroyed.
- Chosen: if the earlier export was deleted, the new one goes to the same name; if it was changed by you, it is kept and the new export gets "-2".
- Other options: overwrite your edited file.
- For the user: your edits to exported files are safe; you may see a "-2" copy.

**53. A database failure during export stops the run but reports what was written (Phase 2 run)**
- Situation: if recording an export in the library fails after the file is written, S08 is unclear whether the run stops.
- Chosen: that photo is listed as failed, the run stops, and the report still lists every photo already written. The next run repairs the half-recorded rows.
- Other options: carry on with the next photo.
- For the user: a disk or database problem stops the batch early instead of producing many failures.

**54. Re-export after a size change (Phase 2 run)**
- Situation: whether a RAW needs exporting again depends on the output size; the decoded RAW can differ from the camera's recorded size by a few pixels.
- Chosen: at "Original size" a 2 % (at least 64 px) difference still counts as current; when you set a long edge, the long edge must match exactly.
- Other options: always re-export.
- For the user: changing the long edge from 2000 to 2048 re-exports, as you would expect.

**55. 16-bit TIFF/PNG exports ignore the quality and metadata settings when deciding what to redo (Phase 2 run)**
- Situation: TIFF and PNG are lossless and carry no EXIF in Phase 2, so quality and metadata do not change their bytes.
- Chosen: changing quality or metadata does not mark 16-bit exports as out of date.
- Other options: treat every setting change as a reason to re-export.
- For the user: a scope-"All" export with a new JPEG quality leaves existing TIFFs alone.

**56. Re-running "look auto" re-scores scenes (Phase 2 run)**
- Situation: v1 kept CLIP scene scores in its per-shoot index; v2 edits live in the library, which has no place for them yet.
- Chosen: no score cache. A re-run with CLIP costs about 75 ms more per photo (cold CLIP about 130 ms per photo, measured from the 124-photo set).
- Other options: add a scene-score table to the library (a schema change).
- For the user: re-running auto-look on a large shoot takes a little longer.

**57. "look auto" records its choice even when the look is unchanged (Phase 2 run)**
- Situation: if auto-look picks the look the photo already has, the edit does not change, and nothing was being recorded.
- Chosen: the choice and its reason are stored without a new history step or revision.
- Other options: also add a history step.
- For the user: every photo auto-look decided shows "auto" and its reason.

**58. Plain `rawflow export` keeps working on v1 shoots (Phase 2 run)**
- Situation: export now runs on the v2 library; migrated v1 photos belong to no library folder.
- Chosen: `export` with no photo names exports the chosen (`--shoot`) or newest migrated shoot, minus rejects; a missing `--out` folder is created, and `--plan` reports it as "will be created".
- Other options: require `library add` first.
- For the user: your v1 commands still work after the upgrade.

**59. Truncated JPEG files are refused (Phase 2 run)**
- Situation: the image decoder fills a cut-off JPEG with grey and does not report an error.
- Chosen: a JPEG without its end marker gives "file is damaged" (E_DECODE_CORRUPT).
- Other options: export the partial picture.
- For the user: a damaged JPEG is reported instead of exporting half-grey. Cameras pad a JPEG with zero bytes after
  its end marker (Sony: up to about 32 KB); those are skipped first, so real camera JPEGs open.

**60. "Skip work that cannot change a pixel" not built (§3.6c item 8, Phase 2 run)**
- Situation: item 8 was to be decided from the stage timers. After the tables and the float geometry, a photo takes
  1102 ms at 1 job; the stages item 8 would touch (scene-linear 128 ms, tone 152 ms) are 25 % of it; decode (39 %)
  and encode (22 %) are the large ones and item 8 does not reach them (`docs/spikes.md`, §3.6c after-numbers).
- Chosen: not built in Phase 2.
- Other options: build it now for at most part of 280 ms per photo, with its own byte-equal proof.
- For the user: nothing changes; export is already about 40 % faster at 1 job.

**61. "look auto" is not 3× faster (§3.6c item 6 target missed, Phase 2 run)**
- Situation: the target was ≥ 3×. Measured under heavy background load: 22.00 s with CLIP (before 20.73 s) and
  10.69 s without (before 13.96 s, 1.31×). Presets load once per run; the preview decode is not lazy and the writes
  are not one transaction; v2 has no CLIP score cache (entry 56).
- Chosen: recorded as missed; the command works and is not slower without CLIP.
- Other options: lazy preview decode, one transaction and a scene-score table in the library (a schema change).
- For the user: auto-look on 124 photos takes about 11 s, or 22 s with scene tags.

**Spec wording (Phase 2 run).** Settled while building; folded into the sheets at the safe point:
S02 A23 (blue/red ratio *rises* from Tungsten to Shade, measured 0.297 → 1.630); A48 (cut RAW → E_DECODE_UNSUPPORTED);
§3.2 and A10 (orientations 2, 4, 5, 7 unchanged, entry 49); §3.5 (camera table = daylight only, entry 50); §3.7 (a curve
whose x values do not rise, or with a non-finite point, counts as the identity); §3.10 (`render` returns `RenderError`,
encoder errors are E_RENDER_ENCODE; `RenderInfo.width/height` are the size after stage 5 and resize); §3.13
(`develop_region` takes `raw`); sharpen radius default 1.0; tables are the default from `PIPELINE_VERSION` 4, exact
formulas a test switch. S01 §3.5 `commit` (entry 57); `restore` drops the redo tail like a commit. S03 §2.6 (one held
decode per session; switching back re-decodes; an ignored `wb_preset` does not re-decode). S08 §2.8/§2.12 (entry 55),
§2.10/A24 (entry 52), §2.15 (entry 53), §3.1/A7 (entry 51), §3.5 (no ids = shoot photos minus rejects, `will_create`,
`--dest` ≠ `--out` is E_ARG; numeric flags too large for their type give E_ARG, out-of-range values E_EXPORT_SETTING),
A23 (kill after the third rename: 8 left; after the third record: 7 left). Migration holds `library/migrate.lock` for
the whole run.

Already accepted by the owner (2026-12-07): presets keep their exposure target and auto-white-balance setting;
history drops the redo steps after a new edit and the oldest beyond 200; new photos start with the "True Natural" look.

**62. Sync, sharing and enlarge parts of app-shell cases wait for their phase (Phase 3 run)**
- Situation: S11 put eight app-shell cases in Phase 3 and said Phase 3 builds the sync and preset-sharing functions "only as far as these cases need". Those cases need a real sync run (status events while syncing), the cloud sign-in with its rclone process, preset files and QR import, and the link opener; sync is Phase 6, sharing Phase 5, enlarge Phase 7.
- Chosen: no stand-in sync or sharing code now. S09-A16 (sync status events) moves to Phase 6, S09-A28 and A37 (link opener, preset file import/export) to Phase 5; the sync/enlarge clauses of A10, A12, A24 and A43 join those cases' tests in Phases 6 and 7. The rest of each case is tested now. S11 §3.3 updated.
- Other options: build cut-down sync and sharing functions in Phase 3 that Phases 5–6 would rewrite.
- For the user: nothing you can see changes; these checks run when sync and sharing exist. Listed as not met at the Phase 3 exit.

**63. Start, Export and Settings screens get their own wireframe (Phase 3 run; approved by the owner 2026-12-08)**
- Situation: the approved wireframe covers Edit and Library and says Export/Sync and Settings follow later; Phase 3's cases include the Start screen, the Export tab and Settings.
- Chosen: drawn in `design/wireframes/v2-start-export-settings.html`; the owner approved it in the session on 2026-12-08 ("Wireframe approved, build Start, Export and Settings"); the three screens are built to it.
- Other options: build them from the spec text without a picture (breaks the wireframe rule).
- For the user: nothing to do; you approved it.

**64. Auto on one photo gets its own command (Phase 3 run; S10 Q6)**
- Situation: the app had only the many-photos Auto; pressing A or the Auto button on one photo needs a one-photo call.
- Chosen: a core function that works out the auto look for one photo without saving it, and a command for it; the app then saves it as one undoable step labelled Auto, with its reason.
- Other options: use the many-photos Auto with one photo (its result is a batch report, not a step you can undo with ⌘Z).
- For the user: A and the Auto button behave like any other edit: one ⌘Z undoes them.

**65. The presets panel lists the built-in presets with the final list format (Phase 3 run)**
- Situation: the Edit view shows presets in Phase 3; the new preset format and its list come in Phase 5.
- Chosen: the list uses Phase 5's entry format, filled from today's preset files (all marked built-in).
- Other options: a temporary list format replaced in Phase 5.
- For the user: you see and apply the current presets; saving and sharing your own comes in Phase 5.

**66. One table drives keyboard shortcuts and the menu bar (Phase 3 run)**
- Situation: S10 wants every shortcut also in the macOS menu bar, with no key used twice.
- Chosen: the shortcut table is one data file the app's key handling and the menu bar both read; Tab, Space and Esc stay ordinary focus/press/close keys and are not menu items.
- Other options: two lists kept in step by hand.
- For the user: every shortcut is listed in the menus; the shortcut overlay and the menus cannot disagree.

**67. Small dialogs inside Edit are built from the spec text (Phase 3 run)**
- Situation: the paste picker, "show details" after a batch, the shortcut overlay and the history list are not drawn in the wireframe; they live inside the approved Edit view.
- Chosen: built from the S05/S10 text as part of the Edit view, no separate wireframe.
- Other options: draw and wait for each.
- For the user: judge them with the rest of Edit when you edit your 20 photos.

**68. The app uses scene detection for Auto (Phase 3 run)**
- Situation: Phase 1 left scene detection out of the app (about 30 MB) because nothing used Auto.
- Chosen: on, as in the command-line tool; without the model file Auto uses the rules only.
- Other options: rules only in the app (smaller, but Auto picks differ from the command line).
- For the user: Auto picks the same look in the app as `rawflow look auto`; the app is about 30 MB larger.

**69. A library that cannot open shows on the first call, not through a start command (Phase 3 run)**
- Situation: the start screen must show "newer library", "damaged" and "in use" with Retry; S09 has no start command.
- Chosen: the app no longer quits when the library cannot open; every library call answers with that error, and for "in use" the next call tries again, so Retry is simply asking again. Nothing is written when it fails.
- Other options: a dedicated start command (not in S09).
- For the user: you see the reason on screen instead of the app closing at once.

**70. "?" explain renders always run on the CPU and keep nothing (Phase 3 run)**
- Situation: an explain Fit render shared the main view's cached Fit level and GPU upload, so a "?" render could force the main view to re-downscale and re-upload.
- Chosen: explain Fit and Crop always render on the CPU from the decode (box-downscaled on the fly), keep no level and upload nothing; an explain Fit frame is the same size as a main Fit at viewport (480, 320), so its long edge is at least 512 (512×341 on a 3:2 photo) and the pane scales it down.
- Other options: a third cached level slot (more memory per session); GPU explain with its own texture key.

**71. The app always runs the v1 import at start; Start stays blank for 300 ms (Phase 3 run)**
- Situation: there is no command that says "v1 data waits to be imported", and S10 says a first run must open Library, not Start.
- Chosen: Start always runs the import job (a run that finds nothing is quick) and stays a plain background for its first 300 ms; if the run found nothing, Library opens without the card ever showing; otherwise the card shows progress and then the summary.
- Other options: a separate "is there v1 data" check command (one more command for one screen); always show the card briefly (a flash on every start).

**72. Removing a folder waits for Phase 4 (Phase 3 run)**
- Situation: the app's "remove folder" command (and its test of removing a folder while it is being read) needs the library's folder-removal step, which the plan puts in Phase 4 with the rest of the Library screen.
- Chosen: that case moves to Phase 4; Phase 3 has no remove-folder command.
- Other options: build the folder-removal step now, ahead of its own tests.

**73. Copy, Paste, Select All, Undo and Redo in the Edit menu are the standard Mac items (Phase 3 run)**
- Situation: the same keys mean "copy edits", "paste edits" and "undo the photo" in the photo view, but text in a search or name field must copy and undo as text. A custom menu item would catch the key before the text field.
- Chosen: the Edit menu uses the standard Mac items for those five; the photo-view meanings of ⌘C, ⌘V, ⌘A, ⌘Z, ⇧⌘Z are handled by the app's own key handling outside text fields and appear in their menus without a shortcut of their own.
- Other options: custom items that forward to the text field (fragile in the web view).

**74. Log lines hide folder names, including paths with spaces (Phase 3 run)**
- Situation: log lines may hold full paths, which name the user and their folders.
- Chosen: every log line, from any library, has paths cut to their last part; the home folder, app folders and added photo folders are replaced first so paths with spaces are caught.
- Other options: cut only rawflow's own messages.

**75. An error in the help line leaves after 8 seconds (Phase 3 run)**
- Situation: the spec says how long the Auto reason stays (8 s) but not how an error message leaves the help line.
- Chosen: errors also stay 8 s (or until cleared), then the line falls back to what was there.
- Other options: keep the error until the next action; a close button.

**76. Toasts stay until closed (Phase 3 run)**
- Situation: the spec does not say whether toasts (e.g. "1 photo could not be read") disappear by themselves.
- Chosen: they stay until closed or replaced, so a slow reader never misses one, and an Undo in a toast does not vanish.
- Other options: auto-hide after a few seconds.

**77. Export covers the photos the Library is showing (Phase 3 run)**
- Situation: the Export screen must know which photos to plan, but picking several photos in the Library arrives in Phase 4, and the wireframe's "Selected" choice has no counterpart in the export settings.
- Chosen: Export plans over the photos the Library currently shows (the open folder, or all folders), then applies the export setting "Pending" or "All".
- Other options: export only the photo open in Edit; wait for Phase 4 selection.

**78. "Open folder" after an export is shown but switched off (Phase 3 run)**
- Situation: opening the export folder in Finder needs the opener permission, which arrives with sharing in Phase 5.
- Chosen: the button is drawn disabled with that reason; the same for "Show" next to the app's folders in Settings.
- Other options: hide the buttons until Phase 5.

**79. Start's Quit closes the window (Phase 3 run)**
- Situation: Start needs a Quit button, and closing the only window quits the app (with the same 10-second wind-down as ⌘Q).
- Chosen: Quit closes the window.
- Other options: a dedicated quit command.

**80. Theme choices are the four "Studio" colour sets (Phase 3 run)**
- Situation: Settings offers System, Light, Dark and High contrast; design/themes.json holds 12 named themes with those variants each.
- Chosen: the app uses the "Studio" theme's dark, light and high-contrast colours; picking among the 12 named themes is not offered yet.
- Other options: a theme picker now.

**81. "?" samples are asked for again once the photo holds still for 250 ms (Phase 3 run)**
- Situation: when a "?" sample is replaced by a newer one, S12 says ask again "once the main view is idle", but the panel cannot see the photo view's render queue.
- Chosen: it asks again when the document has not changed for 250 ms.
- Other options: a "main view idle" signal from the photo view.

**82. A control that was promoted once is never promoted again by itself (Phase 3 run)**
- Situation: S10-A29's starting state has Whites already promoted, and without a rule it would be promoted again at the next start.
- Chosen: a control listed as promoted is not promoted again, even if it was unpinned since.
- Other options: promote again whenever it is not pinned.

**83. A typed value commits when you leave the field (Phase 3 run)**
- Situation: S05 says a typed value commits on Enter and the blur right after commits nothing; it does not say what happens if you type and click away without Enter.
- Chosen: leaving the field commits the typed value once; after Enter, leaving commits nothing.
- Other options: discard a typed value without Enter.

**84. Settings' "Show everything" and "Reset layout" use the panel's own steps (Phase 3 run)**
- Situation: both are in the Edit panel's menu and in Settings.
- Chosen: Settings runs the same steps and shows the same notice, with Undo, as the app's message at the bottom of the window.
- Other options: Settings switches to Edit first.

**85. Pasting on the open photo uses the batch paste with one photo (Phase 3 run)**
- Situation: S10 says paste on the active photo commits through the ordinary save, but the core's paste exists only as the batch paste.
- Chosen: the open photo is pasted as a batch of one, which still makes one undoable step labelled Paste.
- Other options: a separate one-photo paste command.

**86. "Nothing to undo", "Nothing copied yet" and the slower-preview notice use the help line's error slot (Phase 3 run)**
- Situation: they must always show, and the help line hides control text and tips when learning mode is off.
- Chosen: they use the slot errors use, which always shows and clears after 8 s.
- Other options: a separate always-on status slot.

**87. A missing preset leaves the controls working (Phase 3 run)**
- Situation: S10 §4 says a photo whose preset is not installed turns its controls off; S05 says edits keep working and a banner shows.
- Chosen: S05's rule: the banner shows and every control works (S10 §4's wording is corrected).
- Other options: switch the controls off until the preset is installed.

**88. The white-balance picker works at Fit only (Phase 3 run)**
- Situation: the picker request carries a point on the photo but not the view, so a click while zoomed in would land on the wrong spot.
- Chosen: clicking to pick while zoomed in is refused with a help-line message; Enter picks the centre of the view.
- Other options: send the view with the pick (a command change).

**89. Several photos can be chosen in the Edit filmstrip (Phase 3 run)**
- Situation: "Apply to N selected" and Auto on several photos need a selection, and the Library's multi-select is Phase 4.
- Chosen: ⌘-click, ⇧-click and ⌘A choose photos in the Edit filmstrip, and an "Auto on N selected" button sits beside "Apply to N selected".
- Other options: wait for Phase 4's selection.

**90. The Card screens wait for the owner's OK on a new wireframe (Phase 4 run)**
- Situation: the approved Library wireframe has no Card screens (Import, Cull, Back up, Free card).
- Chosen: drawn in `design/wireframes/v2-card.html` on 2026-12-09 and sent to the owner; the core functions and the six card commands are built meanwhile, only the screens wait. **Owner approved it 2026-12-09**, so the screens are built.
- Other options: build the screens from S10's text without a wireframe.

**91. A card is a folder the person chooses (Phase 4 run)**
- Situation: Import needs a source; detecting a mounted card automatically is not specified.
- Chosen: "Choose card folder…" opens the folder dialog; no automatic detection.
- Other options: list mounted volumes that hold a DCIM folder.

**92. An imported shoot shows in Library at once (Phase 4 run)**
- Situation: rawflow 1's import copies photos into a working copy that Library does not know about.
- Chosen: the import job also adds the shoot's working-copy folder to Library and scans it (if it sits inside a folder already added, that folder is scanned instead).
- Other options: run the rawflow 1 migration after each import; leave imported photos out of Library.

**93. rawflow 1 logic that lived in the command-line tool moves into the core (Phase 4 run)**
- Situation: the cull suggestion loop, the default shoot name and the "only copy" check were written inside the command-line tool, and the app may not hold logic the core lacks.
- Chosen: they become core functions (plus a backup plan that writes nothing, and progress and cancel for import, backup and free card); the command-line tool calls them and prints what it printed before.
- Other options: let the app call the command-line tool.

**94. Back up offers a folder or a typed rclone remote (Phase 4 run)**
- Situation: the Back up screen needs a destination; signing in to Google Drive or OneDrive and listing remotes belong to sync (Phase 6).
- Chosen: a folder on a drive, or the name of an rclone remote the person set up; the plan shows what would be copied before anything runs.
- Other options: list rclone remotes now.

**95. In the app, the delete dialog is the person's confirmation for Free card (Phase 4 run)**
- Situation: rawflow 1 asks the person to type "yes" in a terminal before freeing the card; the app has no terminal.
- Chosen: an alert dialog with focus on Cancel, where Enter never deletes and the delete button sits at the far end; applying re-checks every file and deletes nothing if anything changed. The "only copy" warning shows every time, not once per destination.
- Other options: also make the person type "yes" in the dialog.

**96. "Suggested rejects" is the last cull result of this run (Phase 4 run)**
- Situation: S10 defines the smart list as "the result of card_cull", which lives in rawflow 1's shoot index, not in Library.
- Chosen: the app keeps the last cull result in memory for the run, matched to Library photos by their content hash; confirming the suggestions sets the reject flag on each photo.
- Other options: store suggestions in the library database (a schema change).

**97. The Card screen works on the shoot just imported, else the newest one (Phase 4 run)**
- Situation: Cull, Back up and Free card act on one shoot, and the screen has no shoot picker.
- Chosen: the shoot imported in this run, else the most recent shoot; its name shows in the top bar.
- Other options: a shoot picker.

**98. The database upgrade mechanism is built but has no upgrade yet (Phase 4 run)**
- Situation: S04 asks for a step-by-step database upgrade with backups, but nothing has shipped, so the schema is still version 1.
- Chosen: the mechanism exists and is tested with test-only upgrade steps; the real list of steps is empty.
- Other options: write a dummy version 2.

**99. One selection for Library and the Edit filmstrip (Phase 4 run)**
- Situation: Phase 3 gave the Edit filmstrip its own selection (entry 89) and Export the photos the Library shows (entry 77), both waiting for Library selection.
- Chosen: one selection shared by Library and the filmstrip; "Export…" exports the selection, or the photos shown when nothing is selected.
- Other options: keep separate selections per workspace.

**100. Filter chips show no counts (Phase 4 run)**
- Situation: the wireframe shows counts on chips ("Kept 120"); S10 says no number on a chip.
- Chosen: S10's rule; the result count shows once in the grid header.
- Other options: counts on chips as drawn.

**101. The rule that keeps a selection through hashing lives in the core and in the app (Phase 4 run)**
- Situation: S04 names a pure function that swaps a pending photo's key for its hash in the selection; the app applies it on every "photo hashed" event, which would be one round trip per photo.
- Chosen: the core has the function (with its tests) and the app applies the same rule itself, tested with the same cases.
- Other options: call the core for every event.

**102. Edited thumbnails are made when first asked for (Phase 4 run)**
- Situation: S04 says the edited thumbnail is made in the background after a change, without saying who starts it.
- Chosen: asking for an edited thumbnail that does not exist yet renders it; the app asks in the background after each change. A RAW without a built-in preview gets its plain thumbnail from a half-size decode the same way, with a neutral tile meanwhile.
- Other options: the core starts a background render after every save.

**103. Card tests never touch the real data folders or remotes (Phase 4 run)**
- Situation: rawflow 1's card code finds its shoots and plans through process-wide folders and may call rclone.
- Chosen: card tests run in their own test programs with both folders pointed at a temporary folder first, a fake card folder, and only a local destination or a fake rclone.
- Other options: none considered safe.

**104. A RAW without a built-in preview gets its plain thumbnail from a full render (Phase 4 run)**
- Situation: S04 says such a file's thumbnail comes from a half-size decode, but the pipeline has no half-size decode.
- Chosen: a full render at the default look, scaled to 512 px, made when the thumbnail is first asked for (1–3 s for such a file). No sample file without a preview exists, so this path is not covered by a test.
- Other options: add a half-size decode to the pipeline.

**105. Card jobs show real progress and can be cancelled (Phase 4 run)**
- Situation: S09 says the four card jobs send only "0 of 1" and "1 of 1" and cannot be cancelled, while the Card wireframe shows "84 of 212" with Cancel.
- Chosen: they report progress per file and Cancel stops between files; what was copied, checked or deleted stays, and running again does only the rest.
- Other options: follow S09 as written.

**106. Scanning a folder that is removed meanwhile stops without leftovers (Phase 4 run)**
- Situation: a scan could keep adding pending rows for a folder removed while it ran, and those showed as ghost tiles.
- Chosen: each batch first checks the folder still exists; if it is gone the scan stops (as cancelled), and the grid never shows pending rows of a removed folder.
- Other options: lock folders while a scan runs.

**107. The Presets view was drawn and approved before building (Phase 5 run)**
- Situation: S10 gives the Presets view as a brief only; a view needs a wireframe and the owner's OK first.
- Chosen: `design/wireframes/v2-presets.html` (view, Save as preset, Share with Code / QR code / File tabs, Import with the credit first); the owner approved it on 2026-12-09.
- Other options: build from the brief alone.

**108. A photo's preset is found by its id alone (Phase 5 run)**
- Situation: the app only accepted the exact version a photo stored, so bumping a built-in preset's version (as the rewrite to the new format does) would have made every photo using it show "preset missing".
- Chosen: the version a photo stores is for information only (as S06 says); the installed preset with that id is used. The list of presets is read fresh, so a preset you add, change or delete shows at once.
- Other options: keep every old version installed side by side.

**109. Changed presets are detected by their content, not their file (Phase 5 run)**
- Situation: rawflow noticed a changed preset by hashing its file bytes; S06 hashes its content instead, so rewriting a file in the new format does not count as a change.
- Chosen: the content hash. Photos exported before this version show as "changed" once (the file rewrite would have caused that anyway).
- Other options: keep the byte hash and accept "changed" after every reformat.

**110. Two new tables for deleted presets, without a database upgrade (Phase 5 run)**
- Situation: deleting a preset must leave a record (for sync, Phase 6) in tables S07 defines, which did not exist yet.
- Chosen: the tables `preset_revs` and `tombstones` are added when missing; the database version stays 1, because an older rawflow simply ignores them.
- Other options: raise the database version and add an upgrade step.

**111. Adding, changing and deleting presets work on the library (Phase 5 run)**
- Situation: S06 names `install`, `update`, `delete` without the library, but each must write a record row in the library's database.
- Chosen: they take the library as their first input; your own presets live in the `presets` folder inside rawflow's data folder.
- Other options: a separate small database for presets.

**112. The renderer reads presets in the new format (Phase 5 run)**
- Situation: the renderer still carried the rawflow 1 preset form, which cannot hold a tone curve, sharpening or noise reduction.
- Chosen: it carries the new (schema 2) preset; the old form stays only to read old files and for the byte-for-byte checks against rawflow 1.
- Other options: keep both forms in the renderer.

**113. Reference images of the 39 new presets are made from the recipes as written (Phase 5 run)**
- Situation: every built-in preset needs a reference image, but your approval of the new looks on real photos cannot happen inside the run.
- Chosen: the images are made now; your approval on contact sheets is an owner task, and any recipe you change gets a new image then. The 19 existing images are never remade.
- Other options: hold the new presets back until you approve them.

**114. The preset catalogue is taken as proposed (Phase 5 run)**
- Situation: the 58-preset list (`docs/v2/preset-catalogue.md`) was never reviewed (S06 Q20).
- Chosen: its names, categories and counts as written.
- Other options: wait for your review before writing recipes.

**115. Preset files are read with rawflow's own strict zip reader (Phase 5 run)**
- Situation: a shared preset with a colour table (LUT) is a small zip, and S06 lists many ways a hostile zip must be refused.
- Chosen: a small reader and writer inside rawflow (only "stored" and "deflate"), so every rule is checked byte by byte; no zip library is added.
- Other options: a zip library plus extra checks around it.

**116. New preset ids get their 6 random letters from the standard library (Phase 5 run)**
- Situation: a preset saved or imported under a taken id gets a fresh one with 6 random hex characters.
- Chosen: Rust's built-in random hasher seed; no new dependency.
- Other options: add the `rand` crate.

**117. The "saved preset looks the same" bound is measured, not assumed (Phase 5 run)**
- Situation: S06 Q1 asks whether a preset saved from a photo renders within 2/255 of the original.
- Chosen: a test measures it on the test chart and the number is recorded as measured.
- Other options: leave the bound unverified.

**118. "A shared preset imports identically on another Mac" is tested inside one machine (Phase 5 run)**
- Situation: the phase exit asks for two machines; the run has one.
- Chosen: a test renders with a preset, shares it as a code, imports it into a second empty data folder and renders again; both renders must have the same hash. The two-Mac run is an owner task.
- Other options: none inside the run.

**119. An interrupted preset delete is finished when the library opens (Phase 5 run)**
- Situation: if rawflow stops after recording a delete but before removing the file, the file would come back.
- Chosen: opening the library finishes any such delete.
- Other options: finish it on the next sync.

**120. Two new core modules (Phase 5 run)**
- Situation: S06 names functions `preset::…` and `share::…`; the old `presets` module reads the built-in folder.
- Chosen: `preset.rs` (the preset format and your own presets) and `share.rs` (file, code, QR, credit); `presets.rs` stays the built-in folder layer.
- Other options: one large module.

**121. Credit links open through Tauri's opener, called from the core's check (Phase 5 run)**
- Situation: a credit link must open in the browser only when it is http or https and only after you confirm.
- Chosen: the app's `open_external` command re-checks the link in the core and opens it with the opener plugin; the app's permission file allows only http and https links.
- Other options: let the web page open links itself.

**122. A deleted preset's record names this computer by its id (Phase 5 run)**
- Situation: the delete record has a "device name" field, but rawflow has no device name yet (sync setup brings one in Phase 6).
- Chosen: the computer's id stands in until then.
- Other options: use the Mac's host name now.

**123. A saved preset is black and white when the photo was, or when its preset was at half strength or more (Phase 5 run)**
- Situation: a photo can use a black-and-white preset at partial strength, but a saved preset can only be black and white or not.
- Chosen: black and white if the photo itself is, or if the preset is and its strength is at least 0.5.
- Other options: only when the strength is 1.

**124. "Save as preset" copies the source preset's colour table only with the "Current preset" choice (Phase 5 run)**
- Situation: S06 does not say whether a saved preset keeps the source preset's LUT when "Current preset" is not ticked.
- Chosen: the LUT counts as part of the preset's look, so it is copied only when "Current preset" is ticked.
- Other options: always copy it.

**125. Preset thumbnails use the photo open in Edit, else a plain tile (Phase 5 run)**
- Situation: the approved wireframe shows each preset on "the last-opened photo, else a bundled sample", but rawflow bundles no sample photo and a render needs an open photo.
- Chosen: while a photo is open in Edit, the Presets list fills its thumbnails from that photo one by one; otherwise each row shows a plain tile.
- Other options: bundle a CC0 sample photo and render on it.

**126. Reading a QR image: the first readable code decides (Phase 5 run)**
- Situation: S06 says a QR holding plain text ("hello") is "damaged code" (A42) but also that an image whose first 8 codes are not presets is "no QR code found" (A68).
- Chosen: up to 8 codes are read; the first that starts like a rawflow code is used; if none does but some text was read, the first text is treated as a code ("damaged"); if nothing could be read, "No QR code was found". A68's nine-code image whose others hold text therefore says "damaged".
- Other options: always "no QR code found" unless a rawflow code is among the first 8.

**127. Presets travel between the app's screen and its core as JSON text (Phase 5 run)**
- Situation: the app's commands pass presets back and forth; a typed object would need a second, hand-kept description of every preset field for the screen.
- Chosen: a preset goes over as its JSON text and is checked by the core's reader every time it comes back; an import reply also carries its credit.
- Other options: a generated typed object.

**128. Goldens for the 39 new presets (Phase 5 run)**
- Situation: S06-A47 asks for a golden image for every bundled preset; the 39 new ones had none.
- Chosen: their goldens were made from the current pipeline in one blessing run; the 19 existing preset goldens and every other golden were checked byte-for-byte unchanged. Whether the looks themselves are right is the owner's contact-sheet review (Part C).
- Other options: none; a golden records today's output, it does not judge it.

**129. A `preset_get` command for the screens (Phase 5 run)**
- Situation: S09 §3.1 has no command that returns a preset by id, so the Presets view could not show an installed preset's credit, its share code or its tags, or save from the current preset.
- Chosen: `preset_get(id) -> preset JSON text` (bare id or `id@version`; unknown id is `E_PRESET_UNKNOWN`), added to S09 §3.1; the view loads every listed preset's JSON once per list read.
- Other options: put authors, licence and tags in `PresetEntry` (a CLI output change and a wider row for every caller).

**130. Older tests aligned with the Phase 5 preset format (Phase 5 run)**
- Situation: three tests from earlier phases assumed the old preset files. The v1 hash check rendered every installed preset, though only the 19 v1 ones have v1 hashes. The S08-A28 test "edited" a preset by adding a newline, which the content fingerprint now ignores. The S08-A36 test wrote a LUT reference without the `input_space` that schema 2 requires.
- Chosen: the v1 hash check covers the presets named in `v1-hashes.json` (that file is untouched); A28 changes the preset's saturation; A36 writes a valid LUT reference. Every expectation is the same.
- Other options: none that keep the tests' intent.

**131. Presets screens: the file pickers and the Share dialog's first tab (Phase 5 run)**
- Situation: the app's API object only offers a folder picker, and the wireframe does not say which Share tab opens first.
- Chosen: the Presets dialogs call the dialog plugin's file open and save pickers directly (`views/presets/parts.ts`, mocked in tests); Share opens on the Code tab.
- Other options: widen the shared API object (a protected file) for two pickers.

**132. A two-hour deadline: Phase 6 and the release cut run together (Phase 5 run, 2026-12-10)**
- Situation: the owner set a deadline: the product must be finished within 2 hours. Phase 6 (sync) can be built and tested against a local rclone remote, but real Google and OneDrive sign-in needs the owner's own sign-in apps (OAuth clients).
- Chosen: Phase 5 closes at its gate (failures fixed only where they block a working build; slow or flaky tests noted, not chased). One last run builds Phase 6 (core sync engine and its tests first, screens second; tested on a local remote only) and then cuts the release (unsigned app build, smoke run, checklist). Real-account sign-in and spikes K4/K5 wait for the owner (Part C); the upscale (§3.6b) moves to v2.1. If time runs short, sync ships behind a setting and what is left is written down.
- Other options: skip sync for v2.1; build Phase 6 without the deadline.

**133. The GPU parity tests left out of the Phase 5 gate (Phase 5 run, 2026-12-11)**
- Situation: in the gate's `cargo test` run, `tests/parity.rs` ran for 10 hours without ending: S03-A10 (now 58 bundled presets at 6000×4000, was 19), S03-A17 and S03-A18 never finished, at about 250 % CPU. The cause was not found.
- Chosen (owner, 2026-12-11: "skip the parity tests and finish the gate"): the gate ran every other step with `parity.rs` left out; the other parity tests had passed in that run. The hang is a known defect for the next run to find.
- Other options: find the cause now; shrink A10 to the v1 presets.

**Spec wording (Phase 3 run)** — settled while building; folded into the sheets at the SAFE POINT (S03, S05, S06, S09, S10, S11, S12 edited).
- S05 §2.10: an item whose document equals the current one is `unchanged`; with origin `auto` or `preset` its look
  source and reason are still stored (as `Library::commit`), and `undo_batch` has nothing to undo for it.
- S05 §3.3 `resolve_keys`: a `Pending` key that hashes to a hash already in the list collapses onto it (reported once,
  under the first key); only `E_FILE_UNREADABLE` from hashing is a skip, any other error ends the batch.
- S05 §3.3 `BatchItem.expect_cursor`: `Some(0)` means "the photo has no history yet".
- S05 §2.4 `reset_group`: `Preset` and `Normalize` return the document unchanged (reset only by "Reset all").
- S05 §2.13 / S10 Q6: `workflow::auto_one(&Library, hash) -> Result<AutoDoc, AutoError>` (`AutoDoc { doc, reason,
  expect_cursor }`; `AutoError` = `EditError` or S02 `RenderError`, same codes as `auto_batch` skips); command
  `workflow_auto` (Q) in S09 §3.1. A scene-model error falls back to rules only.
- S05 §2.9: single-photo paste reads its target inside the writing transaction.
- S09 §3.7: `set_setting` returns the keys whose value changed (the command sends `settings_changed` with them);
  a write of an unchanged value writes nothing and does not raise `rev`. `Setting::from_json(key, value)` is the
  boundary for untyped input (unknown key or wrong type → `E_ARG`). `apply_remote_settings` breaks an equal
  `(rev, device)` by the higher BLAKE3 of the canonical JSON (S07 `pick`), and refuses `rev > i64::MAX`, a `vv` over
  64 entries, a non-32-hex device or a `vv` value < 1 (`E_ARG`). `settings()` gives the default for a stored known key
  whose value is invalid.
- S06 §3.5 `PresetEntry` (Phase 3 loader): v1 presets have no category (`""`); a file that fails or repeats an id is a
  `Problem` row whose `id` is its file name; `schema` > 1 gives `NeedsNewer`.
- S12 §2.2: the auto-look fragment ", people in shadow lifted ~+N.N EV" has no text key and is shown as written.
- S11 §3.3: S09-A16 → Phase 6, S09-A28 and A37 → Phase 5; sync/upscale clauses of A10, A12, A24, A43 → 6/7 (entry 62).
- S10 §2.5: keys.json is the table; Tab, ⇧Tab, Space, Esc are platform keys, not menu items (entry 66).
- S03-A47: "returns a 480×320 Frame" → "returns a Frame with kind = Explain equal to render_doc at Fit with viewport (480, 320) (long edge at least 512, as every Fit level; the pane scales it down)". Explain Fit renders are not retained as the session's Fit level and do not replace the Main upload.
- S03-A34: the Fit half compares against a CPU render at the same Fit scale (box downscale of the full Linear, then develop) fed the gains measured at open, not a downscale of the s = 1 sRGB render.

- S09-A41 → Phase 4 (entry 72). S10 §4: `E_PRESET_MISSING` keeps the controls working (entry 87). S09 §3.1: `workflow_auto` row added.

**Spec wording (Phase 4 run)** — settled while building; folded into the sheets at the SAFE POINT (S04, S09 edited).
- S09 §3.2 Progress/Cancel: the four card jobs report the core's progress per file and are cancellable between files (entry 105).
- S09 §3.1 v1 row: every card request carries `shoot: Option<String>` (None = newest shoot); `card_free_apply` takes `plan_id` and its result has `refused` (precheck problems, nothing deleted); `card_free_plan` returns `only_copy`; `card_import` also adds and scans the shoot's working copy (entry 92). `E_V1.detail` is absent (v1 errors carry no code).
- S04 item 13b: under the `failpoints` feature `scan` commits per row (S11 `scan.after_row`); production batches of 500 are tested by a cancel between batches.
- S04 item 25: a `Hash` key's thumbnail uses only a path whose size and mtime equal its `paths` row; `thumbnail(Hash, Edited)` returns `base` when the document is newer, unreadable, its preset missing, or the render fails.
- S04 item 28: each migration step is its own transaction with its own backup; steps that completed stay when a later one fails. `schema_version` < 1 is `E_LIBRARY_IO`.
- S04 item 9: a scan whose folder is removed mid-way stops (entry 106); `query` never returns pending rows of a removed folder.
- S04-A53: the "entry removed between listing and stat" clause is tested with a folder whose entries cannot be stat'ed.

**Spec wording (Phase 5 run)** — settled while building; folded into the sheets at the SAFE POINT (S06, S11 edited; `preset_get` added to S09 §3.1).
- S06 §2.1 / §3.3: `attribution.notes` may hold U+000A (line feed), the only control character allowed anywhere; the
  §3.2 migration turns other control characters in the folded lines into a space.
- S06 §3.1 / §3.3: `name` must hold a non-whitespace character; each tag and each link key is 1–24 characters.
- S06 §2.6: the fingerprint is the first 16 hex characters of the BLAKE3 (the index stores 16, S01 §3.4).
- S06 §2.17 / S07 §2.6: `preset::loser_identity(&Preset, device_name)`; its 8 hex are the BLAKE3 of the loser's canonical JSON.
- S06 §2.5: install writes the `.cube` and the JSON under unique temporary names and publishes each with an exclusive
  link; a `.cube` already there with other bytes counts as a taken id. `update` raises the patch of the stored version.
- S11 §3.4: new failpoint `delete.after_json` (S06-A58: between the JSON and the LUT removal).
- S06 §2.6 (Phase 5 run, entry 109): the user folder is part of the preset cache's key with its modification time.
- S06 §2.16 / A65: `presets list` prints `{ "presets": [ … ] }` (the CLI's JSON output is always an object); rows have
  exactly `id` (bare), `name`, `version`, `category`, `builtin`, `has_lut`. `presets import` prints `{ credit, installed }`.
- S06 §2.12: reading a QR image has a 5 s deadline (a hostile image tiled with finder patterns otherwise takes
  minutes); the image handed to the decoder checks the clock and stops the search itself, so nothing runs on after
  the call returns; a timeout or a decoder panic is `E_QR_NOT_FOUND`. A68's nine-code image whose
  first eight hold text gives `E_SHARE_CORRUPT` (entry 126).
- S06 §3.5 `export_path`: the protected check applies to a new target too (nearest existing folder canonicalised);
  without `overwrite` the file is published with an exclusive link. `import_path` refuses anything but a regular file.
- S06 §4 `E_PRESET_INVALID` paths: a duplicate op is `look.ops[i]` (the second one); a field inside an op is
  `look.ops[i].<kind>.<field>`; an author field `attribution.authors[i].<field>`.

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
   `/Volumes/ExtSSD/rawflow/samples`, open a photo, drag Exposure, release, Export… one JPEG. Judge how it looks against
   `design/wireframes/v2-edit-library.html` (the layout is reduced: no folders panel, filter chips, presets panel,
   histogram or tool strip yet).
6. In-app latency: open the app with `?perf` (dev builds show it anyway), drag Exposure for a few seconds and copy the
   help-line "Slider → screen p50 / p95" into `docs/spikes.md` under "Phase 1: the real preview engine". Also say
   whether big frames arrive fast (the fast IPC route is unconfirmed until a window runs; STATE entry 36).
7. S03-A28 and the preview-vs-export check: compare the Edit view at rest with the exported JPEG of the same photo by eye.
8. K3 QR scan: scan the images in `/Volumes/ExtSSD/rawflow/spikes/k3/` with your phone (`docs/spikes.md` K3).
9. K4 and K5 setup as written in `docs/spikes.md` (agents never use your rclone remotes).
10. K6: judge the crops `/Volumes/ExtSSD/rawflow/spikes/k6/*-crop.jpg`, and read the model licences at their source.
11. CI (owner-only push): add a step `cargo test -p rawflow-core --features failpoints --test fp_preview --test fp_export
    --test fp_mechanisms -- --test-threads=1`, and the app gates `cd app && npm ci && npm run typecheck && npm run lint
    && npm test && npm run bindings:check`.

12. Phase 2 contact sheets: judge the eight sheets in `/Volumes/ExtSSD/rawflow/spikes/phase2-contact/` (flips, aspect
    crop, curve, sharpen, noise reduction, WB presets, WB picker, JPEG/PNG/TIFF input); `README.txt` there lists what
    each tile is; `make-sheets.sh` remakes them from the release CLI.
13. Re-run the `--jobs` sweep and the §3.6c after-numbers on an idle Mac (`docs/spikes.md`, "v2 Phase 2 — task one"
    and "§3.6c after-numbers"): background apps used about 3.6 cores during the before-run and about 7 during the
    after-run.
14. Mirrored phone or scanner pictures now stay as stored in the preview too (checklist A57): look at one if you have it.

15. First-time-user test (Phase 3 exit, owner task): you and two people who have never used a RAW editor each do five
    set tasks in the app — open a folder, fix a dark photo, apply and adjust a preset, crop, export — with the time and
    every stumble written down.
16. Edit 20 of your own photos in the app without the command line and note what got in the way (checklist Part C).
17. Real-window checks (S11 §5a, Phase 3 rows): start the app twice and shrink the window (S09-A25); the CSP test page and
    thumbnail-vs-original check (S09-A27, A29); quit during a 100-photo export (S09-A42); start offline and watch for
    outgoing connections (S09-A31); Dark then restart, no theme flash (S10-A19); Tab through Edit (S10-A39); contrast in
    the four theme modes (S10-A40); the two "?" panes fill within 1 s after a drag (S12-A17).
18. Write the real About and licences text for Settings (the current wording is a placeholder written by the build).
19. Speed gate S10-A41 / blueprint Phase 4 exit (S11 §5a): scroll a 1,000-photo folder (and a 300-photo one) top to
    bottom in 5 s in the built app on the M1 Pro; record the rate and frame times in `docs/spikes.md`. Not measured by
    the run (no real-window driver).
20. Look at the Library workspace and the four Card screens in a real window (layout, remove-folder button, chips,
    selection panel, Info card, the free-card dialog); nobody has seen them outside jsdom.
21. Run the card flow once on a copy of a real card (never the only copy): import, cull, back up to a folder, free the
    copy; check the photos appear in Library and the suggested rejects list fills.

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

- Phase 2 (2026-12-08):
  - `library remove` is not built (no core call; S04-A58 does not list it). `rawflow status` still reads the v1 index, so
    it is stale after migration; `look set`, `render`, `export`, `look auto`, `edit`, `cull` use the library.
  - Preview at zoom below 100 %: the tile margin scales with the zoom but noise reduction and sharpening reach a fixed
    number of pixels, so the outermost 1–2 px of a tile can differ from a full render (S03 calls zoomed-out views
    approximate).
  - The GPU wait runs under one engine-wide lock: a hung graphics driver stalls every open photo, not one.
  - S03-A27 uses made-up lens values, not a RAW with the camera's own, until such a fixture exists.
  - The old 8-bit geometry (`render::apply_geometry`, `straighten`, `lens::undistort`) stays only for the v1 byte-hash
    tests; nothing renders with it.
  - The exact/table maths switch is one process-wide setting that tests flip under a lock.
  - Export on exFAT/SMB: a kill between claiming the name and the rename can leave an empty file, which the next run
    treats as yours and avoids with "-2". Two exports recorded in the same second fall back to name order.
  - A photo's reject flag is stored by content, so the same file in two shoots shares one flag.
  - `look auto --only-left` is accepted and ignored (as in v1); exporting a reject by name exports it.

- Phase 3 (2026-12-08):
  - No end-to-end driver for the real window: every Phase 3 screen is tested in jsdom against mocked commands and the
    command layer is tested in Rust; nobody has looked at the screens in the built app (owner tasks 15–17).
  - App test `s09_a13` (third job waits for a slot) failed once while other builds loaded the machine and passed 6 times
    after; timing-sensitive.
  - The S08-A27 full-disk test builds its 6 MB disk image under `/private/tmp`: hdiutil refused to attach an image on the
    external disk that `TMPDIR` pointed at.
  - Tests still leave temporary folders behind; the gate script points `TMPDIR` at `/Volumes/ExtSSD/rawflow/tmp`.
  - A batch cancel is "too late" from the last progress step on (the core has no commit-start hook); a cancel racing
    the final check can return true and still commit.
  - The two quick-command threads S09 reserves are Tauri's own async pool, not a separate pool; S09-A13's test proves only
    that a third job waits for a slot.
  - A menu accelerator string that Tauri's parser rejects is caught only at run time (the item then has no shortcut and
    a log line says so); no test parses them with Tauri's own parser.
  - Crop, rotate and the white-balance picker do not raise their control's usage count (the panel cannot see them).
  - `strength` has no "?" (it lives in the presets panel); S12-A16's `strength` clause is untested.
  - The tone curve is edited as a list of points, not drawn.
  - The "Auto on N selected" button and filmstrip multi-select are not in the wireframe (entry 89).

- Phase 4 (2026-12-09):
  - The Card screens, Library and remove-folder UI are tested only in jsdom against mocked commands; nobody has looked
    at them in a real window (owner tasks 19–21).
  - A RAW with no embedded preview gets its thumbnail from a full render (entry 104); untested (no such sample file).
  - The scan's "k failed" count in the top bar is not shown (`JobProgress` has no failed count; Phase 1 gap); failures
    go to the end notice.
  - The "Suggested rejects" list is held in memory for the run (entry 96); Cull tiles show text only, no thumbnails; Cull
    Z (zoom) and "Show all photos" are not built; Card state is lost when you leave the Card view (jobs keep running).
  - The wireframe's "remote gives no hashes, keep a local copy instead?" note on Back up is not built.
  - `library_remove_folder` gives up after 30 s with `E_JOB_BUSY` if a scan of that folder does not stop; the 30 s and
    quit paths are untested.
  - `hash_pending` still commits one file per transaction (S04 item 13b asks up to 50).
  - S04-A53's "entry removed between listing and stat" is tested with an unsearchable folder, not a real race.
  - App tests `s09_a13` (third job waits for a slot) and Edit `S05-A46` each failed once under heavy machine load and
    passed on re-runs; timing-sensitive.

- Phase 5 (2026-12-09):
  - `open_external` takes the whole `Credit` from the screen (S09 §3.1); the core re-checks that the link is http(s),
    but a screen could hand it any http(s) link of its own. The opener permission the capability file needs (S09-A28)
    would also let page script open http(s) links directly. Both stay within "http(s) only"; no file or app link opens.
  - A preset's LUT crosses IPC as a JSON number array (up to 5 MiB → ~15–20 MB of text); slow but rare.
  - "Update from photo" on one of your presets is not built: the screens have no clean way to keep the preset's id while
    building a new version from the photo (`preset_from_edit` makes a new preset). Save as preset covers the need.
  - Preset rows in the Presets view show a plain tile, not a thumbnail: no preview session is open while that view is
    shown (entry 125).
  - Favourites and hidden presets are kept by bare id, so they stay marked across version updates.
  - `crates/core/tests/parity.rs` S03-A10, S03-A17 and S03-A18 did not finish in 10 hours in the Phase 5 gate (debug
    build, ExtSSD target); the gate left the file out (entry 133). Run them alone in a release build to find the cause.
  - `app/src/views/Edit.test.tsx` S05-A46 (the `libraryCommit` order) can miss its 1 s wait when the machine is busy
    with a parallel cargo run; it passed 5 runs of 5 when idle. Run the app tests alone in the gate.

## Notes for the next session

- 2026-12-13: Phase N1 is built in part and not exited. All 10 gates pass. S14 cases with no test: A12, generated
  Swift types and `gen.sh` (not built); A16, which decodes only `panel.json` with hand-written types and has no
  `mac_fixtures.rs`; and A26, the restart after a SIGKILL (not written). The owner cases A21, A22, A23, A38 and the
  Finder half of A24 have not been run. The full list, and the two points that need the owner's word, are in
  `docs/v2/N1-skipped.md`. The S14-A24 text was amended to two history entries, which matches the core's cursor
  model (S01 §2.10).

- 2026-12-13: Phase N1 (native macOS shell, blueprint §5) starts with its spec step. Work is on branch `feat/serve` in
  the worktree `../rawflow-serve`, an owner exception to "all work stays on `main`" (blueprint decisions log
  2026-12-12); merged to `main` only with the owner's OK. Owner decisions of 2026-12-12: SwiftUI on macOS over
  `rawflow serve`, Tauri kept buildable for Windows/Linux and not shipped; a shared `crates/api` so Tauri and serve use
  one command table; N1 runs before Phase 6 (sync); the approved compact Edit mockup covers the SwiftUI version, with
  glass on the chrome only, never on or around the photo. Spec step: new sheet `docs/v2/specs/S14-native-shell.md`
  (reviewer, one fix-up round, then the owner's sign-off before any code; the no-sign-off rule has lapsed) and pointer
  edits in the blueprint, S03, S09, S11, `docs/ENGINEERING.md` and `CLAUDE.md`. `exited_phase` stays 5. Exit criterion:
  blueprint §5 Phase N1.

- 2026-12-12: Run stopped by the owner ("wrap up whatever is done"). Phase 5 (presets and sharing) is built and
  committed; its gate ran everything except `parity.rs` (A141), so `exited_phase` stays 5. The whole app was then
  restyled to the compact, icon-led mockup `design/wireframes/v2-edit-compact.html` (A142; `lucide-react`, 12 px
  density, presets as a drawer); app tests 215/215, `npm run build`, lint and contrast pass; screenshots of Edit,
  presets drawer, Library, Presets, Export and Settings were sent to the owner. Not seen on screen: the Card views and
  the last photo-fit fix in `app/src/views/edit/Canvas.tsx` (the window refused automated clicks). A140 is superseded:
  Phase 6 (sync) was NOT built. Not done (also checklist Part D): Phase 6 sync engine and screens, spikes K4/K5,
  OAuth clients (owner), Phase 7 (upscale §3.6b, signed/notarised .dmg, release), checklist Parts B–E final pass, the
  `parity.rs` hang, the owner's real-window checks. Next run: start at Phase 6, planned on Opus (owner rule
  2026-12-08), after the owner reviews the compact UI. Release builds need ExtSSD mounted (internal disk < 6 GB free).

- 2026-12-09: Phase 4 (Library and workflow screens) exited by its own session under the lean run (§6.1a), planned on
  Opus, built by Sonnet workers L1 (S04 core: remove/merge folders, migration runner, edited thumbnails, 2 GiB cap,
  `swap_key`, case-id tests), C1 (v1 card logic lifted into the core), U1/U1b (Library workspace, shared selection,
  remove folder), A1 (`library_remove_folder`, six `card_*` commands, four job kinds), U2 (Card screens to the
  wireframe the owner approved 2026-12-09); plan in `docs/v2/PLAN-phase4.md`. Reviewer on L1, C1, A1 (one fix-up each).
  All 16 gates pass with `RAWFLOW_NO_SKIP=1` and `RAWFLOW_AB=1` (`tools/phase-gates.sh 4`, logs
  `/Volumes/ExtSSD/rawflow/p4-gates/`): workspace tests 1844 s, core no-default 1728 s; app 194 component tests.
  `cases` Phase 4 dry run: 0 unhomed (64 at start). 300-file listing 0.01–0.02 s (`docs/spikes.md`). No new dependency.
  Entries 90–106; owner tasks 19–21 (scroll speed gate, real-window look, card flow on a copied card). Next: Phase 5
  (Presets and sharing).
  Lessons for Phase 5 briefs: (1) `app/src/text/index.ts` `validate()` rejects any `en.json` key it does not know, so
  a UI worker cannot add `library.*`/`card.*` keys; views use inline strings unless the brief also owns `text/**`.
  (2) A large Sonnet cluster (L1, ~60 cases) hit the worker's 80-turn limit; resume it with SendMessage, or split it.
  (3) Two Rust workers in one crate see each other's half-written files fail fmt/clippy; tell them to wait and retry.
  (4) The verdict's test run happens while other builds load the machine; Testing Library waits of 1 s flake there
  (S10-A50 needed 4 s). (5) Card/v1 tests must point `RAWFLOW_DATA_DIR`, `RAWFLOW_CACHE_DIR`, `RCLONE_CONFIG` at a temp
  dir under one lock before any call (`crates/core/tests/card_flow.rs`, `app/src-tauri/tests/card.rs`).

- 2026-12-08: Phase 3 (Editor) exited by its own session under the lean run (§6.1a), planned on Opus, built by Sonnet
  workers in clusters W1–W5 (core workflow, settings, guidance, preview, app commands) and F0–F3 (shell, Edit, panel,
  Start/Export/Settings); plan in `docs/v2/PLAN-phase3.md`. All gates pass with `RAWFLOW_NO_SKIP=1` and `RAWFLOW_AB=1`
  (logs: `/Volumes/ExtSSD/rawflow/p3-gates/`; `tools/phase-gates.sh 3` runs them all): workspace tests 1754 s, core
  no-default 1320 s (failed first on a presets-folder test race and a test that assumed Auto always changes a photo;
  both fixed in tests, then passed). `cases` Phase 3 dry run: 0 unhomed. App: 153+ component tests. Entries 62–89;
  owner tasks 15–18; nobody has looked at the Phase 3 screens in a real window yet. Gate runs need
  `TMPDIR=/Volumes/ExtSSD/rawflow/tmp` (the internal disk fills up). Next: Phase 4 (Library and workflow screens).

- 2026-12-08: Phase 2 exited by its own session under the lean run (§6.1a). All gates pass with `RAWFLOW_NO_SKIP=1`
  (logs: `/Volumes/ExtSSD/rawflow/p2-gates/`); `cases` Phase 2 dry run: 0 unhomed; S11-A9 A/B harness passes with
  `RAWFLOW_AB=1` (it now links the uncommitted `*.onnx` models into its worktrees). `PIPELINE_VERSION` 3→4 once.
  §3.6c: items 5, 9, 10 kept (export 1886 → 1102 ms a photo at 1 job), 7 and 11 dropped, 8 not built (entry 60),
  6 missed its 3× target (entry 61). Owner tasks 12–14 open (contact sheets, idle re-run, mirrored pictures).
  Gate env needs `RAWFLOW_DATA_DIR=/Volumes/ExtSSD/rawflow/gate-data` (models linked there) so S02-A20 runs; S03-A40
  re-runs itself with an empty data dir. Phase 3 runs on Opus for planning (BLUEPRINT §6.1a, owner 2026-12-08).

- 2026-12-08: Phase 1 exited by the planning session under the no-sign-off rule (all gates pass; committed b797092..fdd33c6). Its owner checks (real window, slider latency, preview vs export, K3 scan, K4/K5, K6 crops) are owner tasks 5–11 and do not block Phase 2. Missed target: first image within 110 ms (entry 34).

- S01–S12 accepted (2026-12-08). Consistency pass done in 3 rounds (see the Sheets table); S11 maps all 565 case ids. Phase 0 stops here at SAFE POINT: the owner tasks below (appetite, blueprint Unknowns) are open.

exited_phase: 5

(Read by S11's `cases` check; the planning session raises it at each phase exit.)

- Owner: all work stays on `main` (no `v2` branch); no commits by build sessions unless the owner asks. The planning
  session runs `/clock-out` at each SAFE POINT.
- Real test photos: `RAWFLOW_SAMPLES=/Volumes/ExtSSD/rawflow/samples` (33 A6100 ARW, their 33 camera JPGs, 4 JPG-only).
  Never modify that folder (copy to a temp dir if a test writes); never touch `/Volumes/Sony A6100`; never commit photos.
- Second, labelled set: `/Volumes/ExtSSD/rawflow/samples-sep` (124 ARW from 12–13 Sep 2026, plus the owner's v1 review
  files `cull-review-result.json`, `tweak-review-result.json`, `tweak2-review-result.json`). S11 uses the first for
  format and pairing tests and this one for cull and auto-look regression; tests are gated on an env var.
- The internal disk has about 15 GB free: later phases set `CARGO_TARGET_DIR` to a folder on `/Volumes/ExtSSD`.
- Phases 1–7 are started by the planning session in fresh sessions; the run ends with `docs/v2/REVIEW-CHECKLIST.md`.
- The plan is `docs/v2/PLAN-phase0.md` (`.claude/` is not writable from the Phase 0 session).
- `spikes/Cargo.toml` and `Cargo.lock` are modified; `spikes/k2/`, `spikes/src/bin/k1.rs` are new. `spikes/out/` is ignored.
- Carried forward: S10 and S12 implement blueprint §3.2a (essentials-first panel, adaptive panel, learning mode) on
  the wireframe basis `design/wireframes/v2-edit-library.html`.
