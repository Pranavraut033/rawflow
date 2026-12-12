# rawflow v2 — owner review checklist

> This is the one file you need to read. It is kept up to date while the build runs.
> Part A lists every decision made on your behalf, with the other options, so you can overturn any.
> Parts B–E (what to test in the app, your tasks, what was not built, known defects) are filled in
> as phases finish. Status of the build: see "Where things stand" at the bottom.
>
> How to use it: tick what you agree with; write under **Your note** where you want a change.

## A. Decisions made for you

Each entry: the situation in one or two lines, what was chosen, what else was possible.
Nothing here is irreversible; most are still only on paper.

### A1. How the panel adapts to you
- **Situation:** you asked for an interface that brings the controls you use often to the front.
  A layout that moves by itself can break muscle memory.
- **Chosen:** controls are promoted only when the app starts, are added at the end of their group,
  nothing visible moves or disappears, a notice with Undo says what was added, and "Reset layout"
  restores the default.
- **Other options:** (a) adapt live while you work; (b) also hide controls you never use;
  (c) suggest only ("Pin Dehaze?") and never move anything without a click.
- [ ] OK as chosen  **Your note:**

### A2. What "two-way sync" moves
- **Situation:** you chose full two-way sync. Edits and presets are tiny; original photos are
  20–30 MB each and syncing them everywhere fills disks and cloud quota.
- **Chosen:** edits, ratings and your presets always sync. Original photos sync only for folders
  you switch it on for.
- **Other options:** (a) originals sync for every folder by default; (b) originals never sync,
  backup only.
- [ ] OK as chosen  **Your note:**

### A3. Sync engine
- **Situation:** rclone has a ready-made two-way command (`bisync`), but it can bring deleted files
  back and cannot merge two edits of the same photo.
- **Chosen:** rawflow has its own merge rules; rclone only moves files. A deletion on one device is
  proposed on the others and never applied silently. A missing file is never treated as deleted.
- **Other options:** (a) use `rclone bisync` (less to build, weaker safety); (b) one-way backup only.
- [ ] OK as chosen  **Your note:**

### A4. Scope: must-haves only
- **Situation:** no time budget was given. Features are sorted into must-have, nice-to-have, later.
- **Chosen:** build every must-have; leave nice-to-haves (perspective, dehaze, texture, 3-way
  colour grading, glow, lens profiles for other cameras, watermark, snapshots, match-look,
  histogram coaching) for after your review.
- **Other options:** name any nice-to-have you want pulled into this build.
- [ ] OK as chosen  **Your note:**

### A5. App technology
- **Situation:** the app window is a web UI inside Tauri; a UI framework had to be picked.
- **Chosen:** React + TypeScript + Vite + Tailwind v4 (most widely known, so fewer agent mistakes).
- **Other options:** Svelte (smaller, less code), Vue, or plain web components.
- [ ] OK as chosen  **Your note:**

### A6. The 58 built-in presets
- **Situation:** 19 presets exist; you asked for 50+.
- **Chosen:** the list in `docs/v2/preset-catalogue.md` (58 in 11 categories). New ones are
  original recipes owned by the project, with no film-stock or brand names. Two to look at:
  "Red Filter Sky" needs a feature that is only a nice-to-have, and "Deep Tone Portrait".
- **Other options:** a different split or names; fewer, better presets first.
- **You still approve each preset on real photos**; that is listed in Part C.
- [ ] OK as chosen  **Your note:**

### A7. More than 8 bit
- **Situation:** your RAW files are 14-bit and the pipeline is float, but v1 rounded to 8 bit before
  crop/rotate and only wrote 8-bit JPEG.
- **Chosen:** keep full precision to the very end; add 16-bit TIFF and 16-bit PNG export as
  must-haves. Side effect: every photo already exported with v1 shows as "changed" once, because
  the pixels differ very slightly.
- **Other options:** keep 16-bit export as a nice-to-have.
- [ ] OK as chosen  **Your note:**

### A8. Wide colour and HDR (10-bit HEIF/AVIF/JPEG XL, Display P3, HDR)
- **Situation:** Mac screens show more colour than standard sRGB, and newer formats hold more.
  Supporting them means colour management through the whole pipeline, every preset and the tests.
  Files that other apps misread look washed out or oversaturated.
- **Chosen:** not in v2. To keep the door open, the pipeline states its working colour space and
  every export embeds an sRGB profile.
- **Other options:** (a) Display P3 preview and export in v2 (large); (b) one extra format only.
- **What you lose for now:** very saturated photos look slightly less vivid than a Mac could show.
- [ ] OK as chosen  **Your note:**

### A9. Speed versus exact pixels
- **Situation:** you said a big speed gain is worth a difference nobody can see, optionally behind
  a setting with a warning.
- **Chosen:** three tiers. Identical output: always on. Differs by at most 1 level in 255 per
  channel with a large gain: on by default. Anything more: behind a "Faster processing" setting,
  off by default, with a warning.
- **Other options:** a looser threshold (2 or 3 in 255); or everything visible-but-small on by default.
- [ ] OK as chosen  **Your note:**

### A10. GPU preview
- **Situation:** the live preview was measured at 6.66 ms per slider step on the GPU against
  137.84 ms on the CPU (your M1 Pro, synthetic image). Exports must be reproducible and testable.
- **Chosen:** preview on the GPU; export, CLI and tests on the CPU pipeline, with a test that keeps
  the two within tolerance. The picture reaches the screen by passing it to the web UI (17 ms per
  frame). Machines without a usable GPU get a slower CPU preview.
- **Other options:** draw the GPU image directly under the UI (faster, but relies on a private
  macOS setting and it is unconfirmed that Apple's notarisation accepts it).
- [ ] OK as chosen  **Your note:**

### A11. Storage
- **Situation:** v1 copied photos into a cache and kept one database per shoot.
- **Chosen (you confirmed):** photos are edited where they are; one library database. Added on your
  behalf: the keep/reject flag now lives only in that library, and backup and free-card read it
  from there.
- **Other options:** keep the v1 copy-to-cache model.
- [ ] OK as chosen  **Your note:**

### A12. Spec sheets accepted without your signature
- **Situation:** you asked not to be stopped for sign-off during this run.
- **Chosen:** each sheet is accepted after the reviewer agent reports no blocker and the planning
  session has read it. The edit-model sheet got one extra fix round beyond the planned one.
- **Other options:** read any sheet in `docs/v2/specs/` yourself; each has its open questions at the end.
- [ ] OK as chosen  **Your note:**

### A13. Commits
- **Situation:** you said to stay on `main` and to run the clock-out flow after each major step.
- **Chosen:** clock-out (which commits, split by topic) runs on `main` at each point where no
  worker is running. Nothing is pushed.
- **Other options:** no commits until you review; or a separate branch.
- [ ] OK as chosen  **Your note:**

### A14. Where big files go
- **Situation:** the Mac's internal disk had 15 GB free.
- **Chosen:** test photos and (from Phase 1) build output live on `ExtSSD`:
  `/Volumes/ExtSSD/rawflow-samples` (33 RAW from the Salzburg card) and
  `/Volumes/ExtSSD/rawflow-samples-sep` (124 September photos with your v1 review marks, fetched
  from your Hetzner backup). The build needs `ExtSSD` plugged in.
- **Other options:** free space on the internal disk and keep everything there.
- [ ] OK as chosen  **Your note:**

### A15. Layout and learning-mode settings across devices
- **Situation:** your personalised panel and the learning-mode switch are per-device settings.
- **Chosen:** they sync as one small file, like presets.
- **Other options:** keep them per device.
- [ ] OK as chosen  **Your note:**

### A16. Cost of the final cross-check
- **Situation:** ultracode is on, so the spec-sheet session will run its final consistency check
  across all sheets with several agents instead of one reviewer.
- **Chosen:** left as is (more thorough, more tokens).
- **Other options:** a single-reviewer pass.
- [ ] OK as chosen  **Your note:**

### A17. Upscaling with a local model
- **Situation:** you asked for upscaling that runs on your machine with a downloaded model, each
  model described with what it is good and bad at, following your Backlot tools.
- **Chosen:** a must-have, built in the last phase. It is an export-time "Enlarge" step and a
  separate "Upscale…" action; it always writes a new file. Four choices: Standard (no download),
  Fast, Detailed, Faithful, each with a "best for / avoid for" card. Each download asks first and
  shows size and licence. No anime models and no face-restoration models (they change faces).
  The exact models are picked only after their licences and speed are checked.
- **Other options:** (a) make upscaling a live edit step instead of export-time (much heavier);
  (b) include face restoration; (c) fewer choices (Standard plus one model).
- [ ] OK as chosen  **Your note:**

### A18. How the app is made fast
- **Situation:** you asked for a lightning-fast app using tricks such as lookup tables, and said a
  difference no eye can see is acceptable for a big gain. A study of the code found where time
  goes; nothing has been timed yet, so the gains are estimates.
- **Chosen:** measure first, then build twelve items (blueprint §3.6c). The ones you will feel:
  the camera's embedded picture appears at once and is replaced by the real render; thumbnails
  are cached and only visible ones are drawn; a photo is decoded once and kept; slider moves
  render only the latest position. Lookup tables replace slow maths in the export path
  (estimated 3–5× on the main step, with at most 1 level in 255 of difference on under 1 % of
  values, to be proved by test). Exports made by v1 show as "changed" once.
- **Other options:** (a) keep exports bit-identical and use lookup tables for preview only
  (slower exports, zero pixel change); (b) allow a looser threshold for more speed;
  (c) smaller, faster JPEGs with reduced colour resolution (not chosen; would sit behind a setting).
- [ ] OK as chosen  **Your note:**

### A19. How photos are named in the cloud
- **Situation:** cloud copies can keep your folder layout or use a technical name.
- **Chosen:** each original is stored under its content fingerprint. Renaming or moving a photo never causes a second upload, but the cloud folder cannot be browsed by hand; rawflow shows the names.
- **Other options:** mirror your folders in the cloud (browsable, but a rename re-uploads).
- [ ] OK as chosen  **Your note:**

### A20. Two devices edit the same photo
- **Situation:** both edits cannot be the current one.
- **Chosen:** one wins by a counter, not by clock time. The other is kept in that photo's History as "from <device>" on every device; the 10 most recent such versions per photo are kept.
- **Other options:** (a) keep both as two copies of the photo; (b) ask you each time.
- [ ] OK as chosen  **Your note:**

### A21. Rating, flag and settings clashes
- **Situation:** the same clash can happen for a star rating, a pick/reject flag or a setting.
- **Chosen:** the newer change wins and the other is not kept.
- **Other options:** keep the losing rating in History too.
- [ ] OK as chosen  **Your note:**

### A22. Removing a photo from the cloud
- **Situation:** "Remove from cloud" on one device could also ask the other devices.
- **Chosen:** it moves the cloud copy to a cloud trash and stops other devices uploading it again. Nothing local is ever deleted by sync. The trash is emptied only on request and never the last copy. Deleting a preset is asked on each device.
- **Other options:** ask on every device for every removal.
- [ ] OK as chosen  **Your note:**

### A23. Undo history across devices
- **Situation:** a photo's undo steps could travel with it.
- **Chosen:** only the current edit and the kept clash versions sync; undo steps stay on the device that made them.
- **Other options:** sync the whole history (more data, more ways to clash).
- [ ] OK as chosen  **Your note:**

### A24. Preview sharpness when zoomed
- **Situation:** a preview rendered small and stretched would hide sharpening and noise.
- **Chosen:** the preview is always rendered at the size shown; at 100 % it matches the export.
- **Other options:** one fixed preview size (faster, but misleading when zoomed).
- [ ] OK as chosen  **Your note:**

### A25. Colour profile in exports
- **Situation:** files without a colour profile are guessed at by other apps.
- **Chosen:** every export carries a standard sRGB profile. A default JPEG differs from a v1 JPEG only by this tag.
- **Other options:** no profile embedded.
- [ ] OK as chosen  **Your note:**

### A26. One-time "changed" mark after the update
- **Situation:** keeping full precision through rotation and lens correction changes export bytes slightly.
- **Chosen:** accept it; photos exported by v1 show as "changed" once, and one re-export brings them up to date. Old exports stay valid files.
- **Other options:** keep the old 8-bit geometry (loses precision; preview would differ from export).
- [ ] OK as chosen  **Your note:**

### A27. 8-bit and 16-bit exports of one photo
- **Situation:** the two files should agree.
- **Chosen:** both are rounded from the same full-precision image: they agree for at least 99.9 % of values and never differ by more than one level. 16-bit TIFF and PNG carry no camera data or GPS; JPEG does.
- **Other options:** (a) derive 8-bit from the 16-bit file exactly, which would change every JPEG compared with v1; (b) write camera data into TIFF and PNG too.
- [ ] OK as chosen  **Your note:**

### A28. White-balance picker and presets
- **Situation:** the temperature slider cannot fix strong colour casts.
- **Chosen:** the grey-point picker stores its own correction. Daylight, Cloudy, Shade, Tungsten, Fluorescent and Flash use fixed temperatures (5500, 6500, 7500, 2850, 3800, 6000 K) and work on RAW files only; on JPEGs they are greyed out.
- **Other options:** widen the slider instead.
- [ ] OK as chosen  **Your note:**

### A29. Tone curve
- **Situation:** a brightness curve can be applied in two ways.
- **Chosen:** it shifts brightness without multiplying colour, so lifting blacks does not colour the shadows.
- **Other options:** scale colour with brightness (richer, but speckles in deep shadows).
- [ ] OK as chosen  **Your note:**

### A30. Camera JPEGs beside RAW files
- **Situation:** a folder often has a JPEG and a RAW of the same shot.
- **Chosen:** one tile per shot; the JPEG is hidden beside its RAW unless you turn on "show paired JPEGs".
- **Other options:** always show both.
- [ ] OK as chosen  **Your note:**

### A31. Opening big folders
- **Situation:** fingerprinting 1,000 photos on an external drive takes time.
- **Chosen:** photos appear at once and are fingerprinted in the background; a photo is fingerprinted immediately when you first edit or rate it.
- **Other options:** wait for all fingerprints before showing the folder.
- [ ] OK as chosen  **Your note:**

### A32. Limits
- **Situation:** some sizes need a cap.
- **Chosen:** 200 undo steps per photo; 5,000 photos per batch action; 2 GiB thumbnail cache; 1.5 GiB of opened photos in memory; shared preset file up to 8 MiB, preset code up to 16,384 characters, QR image up to 16 megapixels.
- **Other options:** other numbers.
- [ ] OK as chosen  **Your note:**

### A33. Export never overwrites other files
- **Situation:** an export name can clash with an existing file.
- **Chosen:** rawflow replaces only a file it wrote itself and that has not changed since; anything else is kept and the new export gets "-2".
- **Other options:** (a) ask each time; (b) overwrite.
- [ ] OK as chosen  **Your note:**

### A34. Which controls show first in the Edit panel
- **Situation:** the short default set was named; every other tool needed a place.
- **Chosen:** on the front: Auto, Exposure, Contrast, Highlights, Shadows, Temperature, Vibrance, Crop, Rotate. Everything else sits behind "More" in its group (Light, Colour, Detail, Effects, Geometry, Optics). Detail, Effects and Optics show only their header and "More".
- **Other options:** add Whites/Blacks or Clarity to the front.
- [ ] OK as chosen  **Your note:**

### A35. When the panel adapts (detail of A1)
- **Situation:** "a tool you keep using moves to the front" needed exact rules.
- **Chosen:** a tool changed in 3 different app runs is added at the end of its group at the next start, at most 2 per start, with one notice and Undo. Undo means it is never added again. "Show everything" pins all tools; "Reset layout" returns to the default on every device. The panel never changes under your mouse.
- **Other options:** (a) a higher threshold; (b) promote during a session; (c) no cap per start.
- [ ] OK as chosen  **Your note:**

### A36. Learning-mode tips
- **Situation:** learning mode shows occasional one-line tips.
- **Chosen:** four tips to start (highlights clipped, shadows clipped, photo dark, high ISO without noise reduction); at most one on screen, one per photo, three per app run; "don't show again" is remembered on this device only.
- **Other options:** (a) more tips; (b) sync dismissed tips between devices.
- [ ] OK as chosen  **Your note:**

### A37. Upscaling details (detail of A17)
- **Situation:** the method, size limit and file handling were left to the spec sheet.
- **Chosen:** Standard is Lanczos plus light sharpening (your Backlot settings). AI models run at 4× then scale down, in 256 px tiles with soft blended seams. Output limit: 200 megapixels and 20,000 px on the long edge. An upscale always writes a new file and records the model name and checksum. Which model fills each role is decided after a speed and licence test.
- **Other options:** (a) a larger limit (needs more memory); (b) hard tile edges (faster, visible grid).
- [ ] OK as chosen  **Your note:**

### A38. Small choices from the cross-check
- **Situation:** checking all twelve sheets against each other found places where two sheets disagreed.
- **Chosen:** old-style export commands with no output folder keep using v1's folder; re-exporting never overwrites an enlarged copy; a preset another device chose to keep after a delete comes back for good; the 1,000-photo scroll test allows no frame longer than one screen refresh.
- **Other options:** make old commands name a folder (breaks v1 scripts); allow slightly slower frames in the scroll test.
- [ ] OK as chosen  **Your note:**

### A39. How sync tells an update from a clash
- **Situation:** the first rule flagged a false clash when one device made two edits while the other was closed.
- **Chosen:** version vectors, as Syncthing uses: each synced value carries one counter per device, so rawflow can tell exactly whether one copy already contains the other's changes. A real clash still keeps the losing edit in History. Every library action also gets a command-line command (rate, flag, add folder, scan, search), so it can be scripted.
- **Other options:** a list of the last 16 versions, as CouchDB does (simpler, but a device more than 16 edits behind would see a false clash); a rawflow server that orders edits, as Figma does (needs an account and hosting).
- [ ] OK as chosen  **Your note:**

### A40. Phase 1 preview draws only the old tools
- **Situation:** the first working slice needed a live preview before the new tools exist.
- **Chosen:** in Phase 1 an edit is converted to v1 settings before drawing; only Exposure and the v1 look settings change the picture. The new tools (curves, sharpening, noise reduction, white-balance presets, flips) are stored but drawn from Phase 2.
- **Other options:** build all new tools now (doubles Phase 1); hold the slice until Phase 2.
- [ ] OK as chosen  **Your note:**

### A41. Phase 1 export is minimal
- **Situation:** the full export system (formats, resize, naming, metadata) is Phase 2 work.
- **Chosen:** Phase 1 exports one full-size JPEG at quality 90, from RAW files only. It writes to a temporary name first and never overwrites an existing file.
- **Other options:** build all export options now.
- [ ] OK as chosen  **Your note:**

### A42. Things left for later phases
- **Situation:** undo/redo, removing a folder, importing v1 edits, the settings screen, the app log and stopping a second copy of the app opening are scheduled for later phases.
- **Chosen:** none are in the Phase 1 slice. Edited photos still show unedited thumbnails until Phase 2/4.
- **Other options:** build them now.
- [ ] OK as chosen  **Your note:**

### A43. First picture after opening a photo
- **Situation:** the camera's built-in preview should appear within about 0.1 s of a click.
- **Chosen:** in Phase 1 it appears after about half a second, because it waits for the full RAW decode. This avoids briefly showing the previous photo after a quick switch. Phase 2 makes it instant.
- **Other options:** show it at once by file name (faster, small risk of a wrong-photo flash).
- [ ] OK as chosen  **Your note:**

### A44. Upscaling models
- **Situation:** the upscale test found working models for Fast and Detailed, none for Faithful, and no published terms for the trained weights.
- **Chosen:** Fast (about 25 s per 24 MP photo) and Detailed (about 2 min) use Real-ESRGAN; they are offered for download only after their weights' terms are confirmed. Faithful stays hidden until a model runs within memory (Swin2SR crashed at about 24 GB). Tiles follow the model's fixed size (128 px).
- **Other options:** ship Standard only; convert Swin2SR ourselves with a smaller tile (needs PyTorch, several GB).
- [ ] OK as chosen  **Your note:**

### A45. App security setting and file paths from the window
- **Situation:** the app's security rule (which content the window may load) blocked the fast channel for big preview frames, so previews would have quietly fallen back to a slow route. The window also hands the core file paths (folder to add, photo, export folder) that are not checked against a file-picker result.
- **Chosen:** the rule now allows the app's own message channel and image route; nothing from the internet is allowed. Paths from the window are trusted, because only the app's own bundled code can send them; the core still refuses to export over an original or outside the chosen folder.
- **Other options:** keep the strict rule (slow previews); also forbid exporting into a photo's own folder or the app's data folder.
- [ ] OK as chosen  **Your note:**

### A46. The first app shows only the core path
- **Situation:** your approved wireframe shows the full Library and Edit views; Phase 1 only needs add a folder, see the grid, move one slider and export.
- **Chosen:** Library has the grid, adding a folder, progress and Export. Edit has the picture, the filmstrip, a working Exposure slider (−3 to +3) and Export…; Contrast, Highlights and Shadows show greyed out. No folders panel, filters, presets panel, histogram or tool strip yet; they arrive in Phases 3–4. The sharp picture is drawn when you let go of the slider.
- **Other options:** build the full views now.
- [ ] OK as chosen  **Your note:**

### A47. Small app behaviours for now
- **Situation:** a few app behaviours needed an answer before the full start screen exists.
- **Chosen:** if the library cannot be opened, the app quits without a window (a start screen with the error comes in Phase 2). The grid refreshes after every add, rating and flag, even when nothing changed. Quitting during an export does not wait; the half-written temporary file is removed at the next start.
- **Other options:** show an error window now; refresh only when something really changed.
- [ ] OK as chosen  **Your note:**

### A48. New tools are tuned after you see them
- **Situation:** each new tool (flip, curve, sharpen, noise reduction, white-balance presets and picker) has a stored test picture, and you judge how the tools look from a contact sheet.
- **Chosen:** the test pictures are stored as each tool is built; the contact sheets go to `/Volumes/ExtSSD/rawflow-spikes/phase2-contact/`. Until you accept a sheet, its tool can still be tuned without affecting anything else.
- **Other options:** stop Phase 2 until you have looked at every sheet.
- [ ] OK as chosen  **Your note:**

### A49. Colour-temperature formula
- **Situation:** the white-balance formula in the spec was written from memory and had one wrong digit.
- **Chosen:** corrected to the published value (the patent and Wikipedia agree). No visible change.
- **Other options:** keep the old digit (an error far too small to see).
- [ ] OK as chosen  **Your note:**

### A50. Colour profile inside every export
- **Situation:** every exported photo needs an sRGB colour profile with a licence we have read.
- **Chosen:** a small free (CC0) profile, 736 bytes, the accurate variant because exports can be 16-bit. Colours look the same in every app.
- **Other options:** an even smaller one meant for 8-bit only; the newer v4 profile (older apps ignore it); the official 3 KB profile (licence has conditions).
- [ ] OK as chosen  **Your note:**

### A51. No faster JPEG encoder for now
- **Situation:** a faster JPEG encoder would help only if encoding takes much of the export time.
- **Chosen:** not adopted: saving the JPEG is 13 % of export time; reading the RAW and straightening/cropping are 26 % each, so speed work goes there.
- **Other options:** try a faster encoder now and measure.
- [ ] OK as chosen  **Your note:**

### A52. Photos from other camera makers
- **Situation:** all your photos are Sony; rawflow must also read other makers' RAW files.
- **Chosen:** five free (CC0) sample files from raw.pixls.us: Canon, Nikon, Olympus, Panasonic, Pentax. Kept outside git in `/Volumes/ExtSSD/rawflow-samples-makers/` with their sources.
- **Other options:** use photos from friends' cameras.
- [ ] OK as chosen  **Your note:**

### A53. Start screen and the slow first picture wait for Phase 3
- **Situation:** the error start screen and the faster first picture (A43, A47) were pencilled in for Phase 2, but their tests belong to Phase 3's Edit and Library work.
- **Chosen:** both move to Phase 3. Until then a broken library quits without a window, and a photo takes about half a second to show.
- **Other options:** build them now without their tests.
- [ ] OK as chosen  **Your note:**

### A54. Presets keep their file format until Phase 5
- **Situation:** the new tools could go into presets, but the new preset file format is Phase 5's job.
- **Chosen:** preset files are unchanged now; the core can already apply new-style presets, so Phase 5 only adds the file format. Bundled presets look the same.
- **Other options:** change the preset file now (a second format change later).
- [ ] OK as chosen  **Your note:**

### A55. Safety checks inside the pixel loops
- **Situation:** the project's safety rule (no crash on a bad index) now covers the loops that touch every pixel, which also decide export speed.
- **Chosen:** the loops are rewritten safely; every test picture must stay identical to the byte, and export time is measured before and after.
- **Other options:** exempt the pixel loops from the rule.
- [ ] OK as chosen  **Your note:**

### A56. No "link-time optimised" build
- **Situation:** a build setting that can make the program a little faster was to be kept if it gained 5 % with identical pictures.
- **Chosen:** dropped. The optimised build cannot be linked at all, because of a component the scene-recognition library ships pre-built, so there is no speed number.
- **Other options:** work around the link error by hand, or measure only the build without scene recognition.
- [ ] OK as chosen  **Your note:**

### A57. Mirrored photos stay as stored
- **Situation:** a phone or scanner picture can be tagged "mirrored". The spec says such pictures are shown and exported as stored; the Phase 1 preview un-mirrored them.
- **Chosen:** follow the spec, in the preview and the export alike, and the same as for camera RAW files. Turned pictures (90°, 180°, 270°) still turn.
- **Other options:** un-mirror them everywhere.
- [ ] OK as chosen  **Your note:**

### A58. White-balance presets need the camera's daylight colour table
- **Situation:** Tungsten, Shade and the other white-balance presets use the camera's colour table for daylight. A few cameras list only other tables.
- **Chosen:** on such a camera the presets do nothing and the photo keeps "As shot". Your Sony and all five test cameras have the daylight table.
- **Other options:** convert another table to daylight, which the RAW decoder itself does not do.
- [ ] OK as chosen  **Your note:**

### A59. Export date for files without a capture date
- **Situation:** the date in an export file name comes from the capture date. A screenshot or scan without one uses the date the file was last changed, which the spec wants in your local time.
- **Chosen:** that fallback uses UTC (world time), to avoid a new add-on library. Photos with a capture date are unaffected.
- **Other options:** add a time-zone library and use local time.
- [ ] OK as chosen  **Your note:**

### A60. Your edits to exported files are never written over
- **Situation:** if you change an exported JPEG in another app and export again, the spec says both "write it again" and "never destroy your file".
- **Chosen:** a deleted export is written again under the same name; a changed one is kept and the new export gets "-2".
- **Other options:** overwrite your changed file.
- [ ] OK as chosen  **Your note:**

### A61. A database problem stops an export batch
- **Situation:** if the library cannot record a finished export (disk or database problem), the spec did not say whether the batch goes on.
- **Chosen:** that photo is listed as failed, the batch stops, and the report still lists every photo already written. The next export tidies up.
- **Other options:** carry on with the next photo.
- [ ] OK as chosen  **Your note:**

### A62. When an export counts as "already done"
- **Situation:** a RAW's decoded size can differ from the camera's recorded size by a few pixels.
- **Chosen:** at "Original size" a small difference still counts as done; when you set a long edge, it must match exactly. TIFF and PNG exports are not redone when only the JPEG quality or the metadata choice changes, since neither affects them.
- **Other options:** redo every export after any settings change.
- [ ] OK as chosen  **Your note:**

### A63. Auto-look re-scores scenes on each run
- **Situation:** v1 kept its scene-recognition scores per shoot; the new library has no place for them yet.
- **Chosen:** no score memory. A repeat auto-look run costs about 75 ms more per photo (about 9 s per 124 photos).
- **Other options:** add a score table to the library now.
- [ ] OK as chosen  **Your note:**

### A64. Auto-look always records its choice
- **Situation:** when auto-look picks the look a photo already has, nothing changed, so nothing was recorded and the photo did not show as auto-chosen.
- **Chosen:** the choice and its reason are stored without adding an undo step.
- **Other options:** add an undo step too.
- [ ] OK as chosen  **Your note:**

### A65. Your v1 commands keep working on old shoots
- **Situation:** export and auto-look now run on the new library, where old shoots belong to no folder.
- **Chosen:** with no photo names they act on the chosen or newest old shoot (rejects left out); a missing output folder is created, as in v1.
- **Other options:** require adding the folder to the library first.
- [ ] OK as chosen  **Your note:**

### A66. Damaged JPEG files are refused
- **Situation:** the picture decoder fills a cut-off JPEG with grey without complaint.
- **Chosen:** a JPEG without its proper ending is reported as damaged instead of exported half grey.
- **Other options:** export what is there.
- [ ] OK as chosen  **Your note:**

### A67. One planned speed-up left out
- **Situation:** the plan had an item "skip work that cannot change a pixel", to be decided once export was
  timed. After the other speed-ups a photo exports in about 1.1 s (was 1.9 s); that item could save at most a
  quarter of it, and the slow parts left (reading the RAW, writing the JPEG) are untouched by it.
- **Chosen:** not built now.
- **Other options:** build it now for a small further gain.
- [ ] OK as chosen  **Your note:**

### A68. Auto-look did not get 3× faster
- **Situation:** the target was three times faster. Measured: about 11 s for 124 photos without scene tags
  (was 14 s) and 22 s with them (was 21 s), on a busy machine.
- **Chosen:** recorded as missed; it works and is no slower without scene tags.
- **Other options:** read previews only when needed, save all choices in one go, and remember scene scores
  between runs (needs a new table in the library).
- [ ] OK as chosen  **Your note:**

### A69. Each phase is planned by the stronger model, built by the cheaper ones
- **Situation:** to save allowance, phases from 3 on were to run wholly on the cheaper Sonnet model, planning
  included. You then asked for planning and briefs on Opus.
- **Chosen:** each phase session runs on Opus and writes its own plan and briefs; the building is handed to
  Sonnet or Haiku workers.
- **Other options:** a Sonnet phase session that plans its own phase (cheaper, weaker plans).
- [ ] OK as chosen  **Your note:**

### A70. Sync, sharing and enlarge parts of app-shell cases wait for their phase
- **Situation:** The test plan put eight app-shell cases in Phase 3 and said Phase 3 builds the sync and preset-sharing functions "only as far as these cases need". Those cases need a real sync run (status events while syncing), the cloud sign-in with its rclone process, preset files and QR import, and the link opener; sync is Phase 6, sharing Phase 5, enlarge Phase 7.
- **Chosen:** no stand-in sync or sharing code now. The checks for sync status move to Phase 6, the link opener and preset files to Phase 5, and the sync and enlarge parts of four other checks to Phases 6 and 7. The rest of each case is tested now. The test plan is updated.
- **Other options:** build cut-down sync and sharing functions in Phase 3 that Phases 5–6 would rewrite.
- [ ] OK as chosen  **Your note:**

### A71. Start, Export and Settings screens get their own wireframe
- **Situation:** the approved wireframe covers Edit and Library and says Export/Sync and Settings follow later; Phase 3's cases include the Start screen, the Export tab and Settings.
- **Chosen:** drawn in design/wireframes/v2-start-export-settings.html; the owner approved it in the session on 2026-12-08 ("Wireframe approved, build Start, Export and Settings"); the three screens are built to it.
- **Other options:** build them from the spec text without a picture (breaks the wireframe rule).
- [ ] OK as chosen  **Your note:**

### A72. Auto on one photo gets its own command
- **Situation:** the app had only the many-photos Auto; pressing A or the Auto button on one photo needs a one-photo call.
- **Chosen:** a core function that works out the auto look for one photo without saving it, and a command for it; the app then saves it as one undoable step labelled Auto, with its reason.
- **Other options:** use the many-photos Auto with one photo (its result is a batch report, not a step you can undo with ⌘Z).
- [ ] OK as chosen  **Your note:**

### A73. The presets panel lists the built-in presets with the final list format
- **Situation:** the Edit view shows presets in Phase 3; the new preset format and its list come in Phase 5.
- **Chosen:** the list uses Phase 5's entry format, filled from today's preset files (all marked built-in).
- **Other options:** a temporary list format replaced in Phase 5.
- [ ] OK as chosen  **Your note:**

### A74. One table drives keyboard shortcuts and the menu bar
- **Situation:** The spec wants every shortcut also in the macOS menu bar, with no key used twice.
- **Chosen:** the shortcut table is one data file the app's key handling and the menu bar both read; Tab, Space and Esc stay ordinary focus/press/close keys and are not menu items.
- **Other options:** two lists kept in step by hand.
- [ ] OK as chosen  **Your note:**

### A75. Small dialogs inside Edit are built from the spec text
- **Situation:** the paste picker, "show details" after a batch, the shortcut overlay and the history list are not drawn in the wireframe; they live inside the approved Edit view.
- **Chosen:** built from the spec text as part of the Edit view, no separate wireframe.
- **Other options:** draw and wait for each.
- [ ] OK as chosen  **Your note:**

### A76. The app uses scene detection for Auto
- **Situation:** Phase 1 left scene detection out of the app (about 30 MB) because nothing used Auto.
- **Chosen:** on, as in the command-line tool; without the model file Auto uses the rules only.
- **Other options:** rules only in the app (smaller, but Auto picks differ from the command line).
- [ ] OK as chosen  **Your note:**

### A77. A library that cannot open shows on the first call, not through a start command
- **Situation:** the start screen must show "newer library", "damaged" and "in use" with Retry; there is no start command.
- **Chosen:** the app no longer quits when the library cannot open; every library call answers with that error, and for "in use" the next call tries again, so Retry is simply asking again. Nothing is written when it fails.
- **Other options:** a dedicated start command (not in S09).
- [ ] OK as chosen  **Your note:**

### A78. The "?" sample pictures never slow the main photo view
- **Situation:** the two small sample pictures behind "?" shared the main view's stored copy of the photo, so asking for them could make the main view redo work it had already done.
- **Chosen:** the samples are always made by the processor (not the graphics chip) and keep nothing; they come out slightly larger than the 480 × 320 pane (512 px on the long side) and are shrunk to fit.
- **Other options:** a third stored copy per photo (more memory); samples on the graphics chip with their own storage.
- [ ] OK as chosen  **Your note:**

### A79. The app always runs the v1 import at start; Start stays blank for 300 ms
- **Situation:** there is no command that says "v1 data waits to be imported", and the spec says a first run must open Library, not Start.
- **Chosen:** Start always runs the import job (a run that finds nothing is quick) and stays a plain background for its first 300 ms; if the run found nothing, Library opens without the card ever showing; otherwise the card shows progress and then the summary.
- **Other options:** a separate "is there v1 data" check command (one more command for one screen); always show the card briefly (a flash on every start).
- [ ] OK as chosen  **Your note:**

### A80. Removing a folder waits for Phase 4
- **Situation:** the app's "remove folder" command (and its test of removing a folder while it is being read) needs the library's folder-removal step, which the plan puts in Phase 4 with the rest of the Library screen.
- **Chosen:** that case moves to Phase 4; Phase 3 has no remove-folder command.
- **Other options:** build the folder-removal step now, ahead of its own tests.
- [ ] OK as chosen  **Your note:**

### A81. Copy, Paste, Select All, Undo and Redo in the Edit menu are the standard Mac items
- **Situation:** the same keys mean "copy edits", "paste edits" and "undo the photo" in the photo view, but text in a search or name field must copy and undo as text. A custom menu item would catch the key before the text field.
- **Chosen:** the Edit menu uses the standard Mac items for those five; the photo-view meanings of ⌘C, ⌘V, ⌘A, ⌘Z, ⇧⌘Z are handled by the app's own key handling outside text fields and appear in their menus without a shortcut of their own.
- **Other options:** custom items that forward to the text field (fragile in the web view).
- [ ] OK as chosen  **Your note:**

### A82. Log lines hide folder names, including paths with spaces
- **Situation:** log lines may hold full paths, which name the user and their folders.
- **Chosen:** every log line, from any library, has paths cut to their last part; the home folder, app folders and added photo folders are replaced first so paths with spaces are caught.
- **Other options:** cut only rawflow's own messages.
- [ ] OK as chosen  **Your note:**

### A83. An error in the help line leaves after 8 seconds
- **Situation:** the spec says how long the Auto reason stays (8 s) but not how an error message leaves the help line.
- **Chosen:** errors also stay 8 s (or until cleared), then the line falls back to what was there.
- **Other options:** keep the error until the next action; a close button.
- [ ] OK as chosen  **Your note:**

### A84. Toasts stay until closed
- **Situation:** the spec does not say whether toasts (e.g. "1 photo could not be read") disappear by themselves.
- **Chosen:** they stay until closed or replaced, so a slow reader never misses one, and an Undo in a toast does not vanish.
- **Other options:** auto-hide after a few seconds.
- [ ] OK as chosen  **Your note:**

### A85. Export covers the photos the Library is showing
- **Situation:** the Export screen must know which photos to plan, but picking several photos in the Library arrives in Phase 4, and the wireframe's "Selected" choice has no counterpart in the export settings.
- **Chosen:** Export plans over the photos the Library currently shows (the open folder, or all folders), then applies the export setting "Pending" or "All".
- **Other options:** export only the photo open in Edit; wait for Phase 4 selection.
- [ ] OK as chosen  **Your note:**

### A86. "Open folder" after an export is shown but switched off
- **Situation:** opening the export folder in Finder needs the opener permission, which arrives with sharing in Phase 5.
- **Chosen:** the button is drawn disabled with that reason; the same for "Show" next to the app's folders in Settings.
- **Other options:** hide the buttons until Phase 5.
- [ ] OK as chosen  **Your note:**

### A87. Start's Quit closes the window
- **Situation:** Start needs a Quit button, and closing the only window quits the app (with the same 10-second wind-down as ⌘Q).
- **Chosen:** Quit closes the window.
- **Other options:** a dedicated quit command.
- [ ] OK as chosen  **Your note:**

### A88. Theme choices are the four "Studio" colour sets
- **Situation:** Settings offers System, Light, Dark and High contrast; the design file holds 12 named themes with those variants each.
- **Chosen:** the app uses the "Studio" theme's dark, light and high-contrast colours; picking among the 12 named themes is not offered yet.
- **Other options:** a theme picker now.
- [ ] OK as chosen  **Your note:**

### A89. "?" samples are asked for again once the photo holds still for 250 ms
- **Situation:** when a "?" sample is replaced by a newer one, the spec says ask again "once the main view is idle", but the panel cannot see the photo view's render queue.
- **Chosen:** it asks again when the document has not changed for 250 ms.
- **Other options:** a "main view idle" signal from the photo view.
- [ ] OK as chosen  **Your note:**

### A90. A control that was promoted once is never promoted again by itself
- **Situation:** one of the spec's test situations has Whites already promoted, and without a rule it would be promoted again at the next start.
- **Chosen:** a control listed as promoted is not promoted again, even if it was unpinned since.
- **Other options:** promote again whenever it is not pinned.
- [ ] OK as chosen  **Your note:**

### A91. A typed value is saved when you leave the field
- **Situation:** another part says a typed value is saved on Enter and leaving the field right after saves nothing; it does not say what happens if you type and click away without Enter.
- **Chosen:** leaving the field saves the typed value once; after Enter, leaving saves nothing.
- **Other options:** discard a typed value without Enter.
- [ ] OK as chosen  **Your note:**

### A92. Settings' "Show everything" and "Reset layout" use the panel's own steps
- **Situation:** both are in the Edit panel's menu and in Settings.
- **Chosen:** Settings runs the same steps and shows the same notice, with Undo, as the app's message at the bottom of the window.
- **Other options:** Settings switches to Edit first.
- [ ] OK as chosen  **Your note:**

### A93. Pasting on the open photo uses the batch paste with one photo
- **Situation:** the spec says pasting on the open photo saves through the ordinary save, but the core's paste exists only as the batch paste.
- **Chosen:** the open photo is pasted as a batch of one, which still makes one undoable step labelled Paste.
- **Other options:** a separate one-photo paste command.
- [ ] OK as chosen  **Your note:**

### A94. "Nothing to undo", "Nothing copied yet" and the slower-preview notice use the help line's error slot
- **Situation:** they must always show, and the help line hides control text and tips when learning mode is off.
- **Chosen:** they use the slot errors use, which always shows and clears after 8 s.
- **Other options:** a separate always-on status slot.
- [ ] OK as chosen  **Your note:**

### A95. A missing preset leaves the controls working
- **Situation:** one part of the spec says a photo whose preset is not installed turns its controls off; another part says edits keep working and a banner shows.
- **Chosen:** the second rule: the banner shows and every control works.
- **Other options:** switch the controls off until the preset is installed.
- [ ] OK as chosen  **Your note:**

### A96. The white-balance picker works only when the whole photo is in view
- **Situation:** the picker request carries a point on the photo but not the view, so a click while zoomed in would land on the wrong spot.
- **Chosen:** clicking to pick while zoomed in is refused with a help-line message; Enter picks the centre of the view.
- **Other options:** send the view with the pick (a command change).
- [ ] OK as chosen  **Your note:**

### A97. Several photos can be chosen in the Edit filmstrip
- **Situation:** "Apply to N selected" and Auto on several photos need a selection, and the Library's multi-select is Phase 4.
- **Chosen:** ⌘-click, ⇧-click and ⌘A choose photos in the Edit filmstrip, and an "Auto on N selected" button sits beside "Apply to N selected".
- **Other options:** wait for Phase 4's selection.
- [ ] OK as chosen  **Your note:**

### A98. The Card screens were drawn first and waited for your OK
- **Situation:** The Library wireframe you approved has no screens for importing from a card, culling, backing up and freeing the card.
- **Chosen:** A new wireframe (design/wireframes/v2-card.html) was drawn and sent to you; you approved it on 2026-12-09 and the screens were built to it.
- **Other options:** Build the screens from the written spec without a drawing.
- [ ] OK as chosen  **Your note:**

### A99. A card is a folder you choose
- **Situation:** Import needs to know where the card is; finding a mounted card by itself was not specified.
- **Chosen:** "Choose card folder…" opens the folder dialog. There is no automatic card detection.
- **Other options:** List mounted drives that hold a DCIM folder and offer them.
- [ ] OK as chosen  **Your note:**

### A100. Imported photos show in Library at once
- **Situation:** Rawflow 1's import copies photos into a working copy that Library did not know about.
- **Chosen:** The import also adds that working copy to Library as a folder and reads it, so the photos appear straight away (if it sits inside a folder you already added, that folder is read instead).
- **Other options:** Bring them in only through the rawflow 1 migration; leave imported photos out of Library.
- [ ] OK as chosen  **Your note:**

### A101. rawflow 1 logic moved out of the command-line tool
- **Situation:** Suggesting rejects, naming a shoot and the "only copy" warning were written inside the command-line tool, and the app may not hold logic of its own.
- **Chosen:** They moved into the shared core, with a backup preview that writes nothing and progress and Cancel for import, backup and freeing the card. The command-line tool prints what it printed before.
- **Other options:** Have the app run the command-line tool.
- [ ] OK as chosen  **Your note:**

### A102. Back up goes to a folder or to an rclone remote you type
- **Situation:** Signing in to Google Drive or OneDrive and listing remotes belong to sync, which comes later.
- **Chosen:** You pick a folder on a drive, or type the name of an rclone remote you set up yourself. Before anything runs, the screen shows what would be copied.
- **Other options:** List your rclone remotes now.
- [ ] OK as chosen  **Your note:**

### A103. In the app, the delete dialog is your confirmation for freeing the card
- **Situation:** Rawflow 1 makes you type "yes" in a terminal before it deletes from the card; the app has no terminal.
- **Chosen:** An alert dialog with the focus on Cancel; Enter never deletes, and the Delete button sits at the far end. Applying re-checks every file and deletes nothing if anything changed. The "this will be the only copy" warning shows every time, not only once per destination.
- **Other options:** Also make you type "yes" in the dialog.
- [ ] OK as chosen  **Your note:**

### A104. "Suggested rejects" is the last cull of this session
- **Situation:** The spec defines that smart list as the result of the cull step, which lives in rawflow 1's shoot files, not in Library.
- **Chosen:** The app remembers the last cull result while it runs, matched to Library photos by their content; confirming the suggestions marks each photo Rejected. After a restart the list is empty until you cull again.
- **Other options:** Store suggestions in the library (a database change).
- [ ] OK as chosen  **Your note:**

### A105. The Card screen works on the shoot just imported, else the newest
- **Situation:** Cull, Back up and Free card act on one shoot, and the screen has no shoot picker.
- **Chosen:** The shoot imported in this session, otherwise the most recent shoot; its name shows at the top.
- **Other options:** A shoot picker.
- [ ] OK as chosen  **Your note:**

### A106. The library upgrade mechanism exists but has nothing to upgrade yet
- **Situation:** The spec asks for step-by-step database upgrades with a backup before each step, but nothing has shipped, so the database is still at its first version.
- **Chosen:** The mechanism is built and tested with test-only steps; the real list of steps is empty. Each step keeps its own backup, and steps that finished stay if a later one fails.
- **Other options:** Write a dummy second version now.
- [ ] OK as chosen  **Your note:**

### A107. One selection for Library and the Edit filmstrip
- **Situation:** Phase 3 gave the filmstrip its own selection (A97) and made Export cover the photos Library shows, both until Library could select.
- **Chosen:** One selection shared by Library and the filmstrip. "Export…" exports the selection, or the photos shown when nothing is selected.
- **Other options:** A separate selection in each workspace.
- [ ] OK as chosen  **Your note:**

### A108. Filter chips show no counts
- **Situation:** The wireframe shows counts on chips ("Kept 120"); the written spec says no number on a chip.
- **Chosen:** The spec's rule: the result count shows once, above the grid.
- **Other options:** Counts on the chips as drawn.
- [ ] OK as chosen  **Your note:**

### A109. Keeping your selection while photos are being read
- **Situation:** A newly added photo is known by its file path until its content is read, then by its content; your selection must survive that switch.
- **Chosen:** The rule lives in the core (with its tests) and the app applies the same rule itself, tested with the same cases, so it does not ask the core once per photo.
- **Other options:** Ask the core for every photo.
- [ ] OK as chosen  **Your note:**

### A110. Edited thumbnails are made when first asked for
- **Situation:** The spec says a thumbnail of the edited photo is made in the background after a change, without saying who starts it.
- **Chosen:** Asking for an edited thumbnail that does not exist yet makes it; the app asks again for the visible tiles after each change.
- **Other options:** The core starts a background render after every save.
- [ ] OK as chosen  **Your note:**

### A111. Card tests never touch your real folders, card or cloud
- **Situation:** Rawflow 1's card code finds its shoots and plans through app-wide folders and may call rclone.
- **Chosen:** Every card test points those folders at a temporary folder first, uses a fake card folder, and backs up only to a temporary folder or a fake rclone.
- **Other options:** None considered safe.
- [ ] OK as chosen  **Your note:**

### A112. A RAW without a built-in preview gets its thumbnail from a full render
- **Situation:** The spec says such a file's thumbnail comes from a quick half-size decode, which the pipeline does not have.
- **Chosen:** A full render at the default look, scaled down, the first time the thumbnail is asked for (1–3 s for such a file; a plain tile shows meanwhile). No test file without a preview exists, so this path is untested.
- **Other options:** Add a half-size decode to the pipeline.
- [ ] OK as chosen  **Your note:**

### A113. Card steps show real progress and can be cancelled
- **Situation:** The spec said the card steps show only start and end and cannot be cancelled; the approved wireframe shows "84 of 212" with Cancel.
- **Chosen:** Progress per file, and Cancel stops between files. What was copied, checked or deleted stays, and running again does only the rest.
- **Other options:** Follow the spec as written.
- [ ] OK as chosen  **Your note:**

### A114. Reading a folder that is removed meanwhile stops cleanly
- **Situation:** A folder could be removed from Library while it was still being read, which left ghost tiles.
- **Chosen:** Reading checks the folder still exists before each batch and stops if it is gone; the grid never shows leftovers of a removed folder.
- **Other options:** Lock folders while they are read.
- [ ] OK as chosen  **Your note:**

### A115. The Presets view was drawn and approved before building
- **Situation:** S10 gives the Presets view as a brief only; a view needs a wireframe and the owner's OK first.
- **Chosen:** `design/wireframes/v2-presets.html` (view, Save as preset, Share with Code / QR code / File tabs, Import with the credit first); the owner approved it on 2026-12-09.
- **Other options:** build from the brief alone.
- [ ] OK as chosen  **Your note:**

### A116. A photo's preset is found by its id alone
- **Situation:** the app only accepted the exact version a photo stored, so bumping a built-in preset's version (as the rewrite to the new format does) would have made every photo using it show "preset missing".
- **Chosen:** the version a photo stores is for information only (as S06 says); the installed preset with that id is used. The list of presets is read fresh, so a preset you add, change or delete shows at once.
- **Other options:** keep every old version installed side by side.
- [ ] OK as chosen  **Your note:**

### A117. Changed presets are detected by their content, not their file
- **Situation:** rawflow noticed a changed preset by hashing its file bytes; S06 hashes its content instead, so rewriting a file in the new format does not count as a change.
- **Chosen:** the content hash. Photos exported before this version show as "changed" once (the file rewrite would have caused that anyway).
- **Other options:** keep the byte hash and accept "changed" after every reformat.
- [ ] OK as chosen  **Your note:**

### A118. Two new tables for deleted presets, without a database upgrade
- **Situation:** deleting a preset must leave a record (for sync, Phase 6) in tables S07 defines, which did not exist yet.
- **Chosen:** the tables `preset_revs` and `tombstones` are added when missing; the database version stays 1, because an older rawflow simply ignores them.
- **Other options:** raise the database version and add an upgrade step.
- [ ] OK as chosen  **Your note:**

### A119. Adding, changing and deleting presets work on the library
- **Situation:** S06 names `install`, `update`, `delete` without the library, but each must write a record row in the library's database.
- **Chosen:** they take the library as their first input; your own presets live in the `presets` folder inside rawflow's data folder.
- **Other options:** a separate small database for presets.
- [ ] OK as chosen  **Your note:**

### A120. The renderer reads presets in the new format
- **Situation:** the renderer still carried the rawflow 1 preset form, which cannot hold a tone curve, sharpening or noise reduction.
- **Chosen:** it carries the new (schema 2) preset; the old form stays only to read old files and for the byte-for-byte checks against rawflow 1.
- **Other options:** keep both forms in the renderer.
- [ ] OK as chosen  **Your note:**

### A121. Reference images of the 39 new presets are made from the recipes as written
- **Situation:** every built-in preset needs a reference image, but your approval of the new looks on real photos cannot happen inside the run.
- **Chosen:** the images are made now; your approval on contact sheets is an owner task, and any recipe you change gets a new image then. The 19 existing images are never remade.
- **Other options:** hold the new presets back until you approve them.
- [ ] OK as chosen  **Your note:**

### A122. The preset catalogue is taken as proposed
- **Situation:** the 58-preset list (`docs/v2/preset-catalogue.md`) was never reviewed (S06 Q20).
- **Chosen:** its names, categories and counts as written.
- **Other options:** wait for your review before writing recipes.
- [ ] OK as chosen  **Your note:**

### A123. Preset files are read with rawflow's own strict zip reader
- **Situation:** a shared preset with a colour table (LUT) is a small zip, and S06 lists many ways a hostile zip must be refused.
- **Chosen:** a small reader and writer inside rawflow (only "stored" and "deflate"), so every rule is checked byte by byte; no zip library is added.
- **Other options:** a zip library plus extra checks around it.
- [ ] OK as chosen  **Your note:**

### A124. New preset ids get their 6 random letters from the standard library
- **Situation:** a preset saved or imported under a taken id gets a fresh one with 6 random hex characters.
- **Chosen:** Rust's built-in random hasher seed; no new dependency.
- **Other options:** add the `rand` crate.
- [ ] OK as chosen  **Your note:**

### A125. The "saved preset looks the same" bound is measured, not assumed
- **Situation:** S06 Q1 asks whether a preset saved from a photo renders within 2/255 of the original.
- **Chosen:** a test measures it on the test chart and the number is recorded as measured.
- **Other options:** leave the bound unverified.
- [ ] OK as chosen  **Your note:**

### A126. "A shared preset imports identically on another Mac" is tested inside one machine
- **Situation:** the phase exit asks for two machines; the run has one.
- **Chosen:** a test renders with a preset, shares it as a code, imports it into a second empty data folder and renders again; both renders must have the same hash. The two-Mac run is an owner task.
- **Other options:** none inside the run.
- [ ] OK as chosen  **Your note:**

### A127. An interrupted preset delete is finished when the library opens
- **Situation:** if rawflow stops after recording a delete but before removing the file, the file would come back.
- **Chosen:** opening the library finishes any such delete.
- **Other options:** finish it on the next sync.
- [ ] OK as chosen  **Your note:**

### A128. Two new core modules
- **Situation:** S06 names functions `preset::…` and `share::…`; the old `presets` module reads the built-in folder.
- **Chosen:** `preset.rs` (the preset format and your own presets) and `share.rs` (file, code, QR, credit); `presets.rs` stays the built-in folder layer.
- **Other options:** one large module.
- [ ] OK as chosen  **Your note:**

### A129. Credit links open through Tauri's opener, called from the core's check
- **Situation:** a credit link must open in the browser only when it is http or https and only after you confirm.
- **Chosen:** the app's `open_external` command re-checks the link in the core and opens it with the opener plugin; the app's permission file allows only http and https links.
- **Other options:** let the web page open links itself.
- [ ] OK as chosen  **Your note:**

### A130. A deleted preset's record names this computer by its id
- **Situation:** the delete record has a "device name" field, but rawflow has no device name yet (sync setup brings one in Phase 6).
- **Chosen:** the computer's id stands in until then.
- **Other options:** use the Mac's host name now.
- [ ] OK as chosen  **Your note:**

### A131. A saved preset is black and white when the photo was, or when its preset was at half strength or more
- **Situation:** a photo can use a black-and-white preset at partial strength, but a saved preset can only be black and white or not.
- **Chosen:** black and white if the photo itself is, or if the preset is and its strength is at least 0.5.
- **Other options:** only when the strength is 1.
- [ ] OK as chosen  **Your note:**

### A132. "Save as preset" copies the source preset's colour table only with the "Current preset" choice
- **Situation:** S06 does not say whether a saved preset keeps the source preset's LUT when "Current preset" is not ticked.
- **Chosen:** the LUT counts as part of the preset's look, so it is copied only when "Current preset" is ticked.
- **Other options:** always copy it.
- [ ] OK as chosen  **Your note:**

### A133. Preset thumbnails use the photo open in Edit, else a plain tile
- **Situation:** the approved wireframe shows each preset on "the last-opened photo, else a bundled sample", but rawflow bundles no sample photo and a render needs an open photo.
- **Chosen:** while a photo is open in Edit, the Presets list fills its thumbnails from that photo one by one; otherwise each row shows a plain tile.
- **Other options:** bundle a CC0 sample photo and render on it.
- [ ] OK as chosen  **Your note:**

### A134. Reading a QR image: the first readable code decides
- **Situation:** S06 says a QR holding plain text ("hello") is "damaged code" (A42) but also that an image whose first 8 codes are not presets is "no QR code found" (A68).
- **Chosen:** up to 8 codes are read; the first that starts like a rawflow code is used; if none does but some text was read, the first text is treated as a code ("damaged"); if nothing could be read, "No QR code was found". A68's nine-code image whose others hold text therefore says "damaged".
- **Other options:** always "no QR code found" unless a rawflow code is among the first 8.
- [ ] OK as chosen  **Your note:**

### A135. Presets travel between the app's screen and its core as JSON text
- **Situation:** the app's commands pass presets back and forth; a typed object would need a second, hand-kept description of every preset field for the screen.
- **Chosen:** a preset goes over as its JSON text and is checked by the core's reader every time it comes back; an import reply also carries its credit.
- **Other options:** a generated typed object.
- [ ] OK as chosen  **Your note:**

### A136. Goldens for the 39 new presets
- **Situation:** S06-A47 asks for a golden image for every bundled preset; the 39 new ones had none.
- **Chosen:** their goldens were made from the current pipeline in one blessing run; the 19 existing preset goldens and every other golden were checked byte-for-byte unchanged. Whether the looks themselves are right is the owner's contact-sheet review (Part C).
- **Other options:** none; a golden records today's output, it does not judge it.
- [ ] OK as chosen  **Your note:**

### A137. A `preset_get` command for the screens
- **Situation:** S09 §3.1 has no command that returns a preset by id, so the Presets view could not show an installed preset's credit, its share code or its tags, or save from the current preset.
- **Chosen:** `preset_get(id) -> preset JSON text` (bare id or `id@version`; unknown id is `E_PRESET_UNKNOWN`), added to S09 §3.1; the view loads every listed preset's JSON once per list read.
- **Other options:** put authors, licence and tags in `PresetEntry` (a CLI output change and a wider row for every caller).
- [ ] OK as chosen  **Your note:**

### A138. Older tests aligned with the Phase 5 preset format
- **Situation:** three tests from earlier phases assumed the old preset files. The v1 hash check rendered every installed preset, though only the 19 v1 ones have v1 hashes. The S08-A28 test "edited" a preset by adding a newline, which the content fingerprint now ignores. The S08-A36 test wrote a LUT reference without the `input_space` that schema 2 requires.
- **Chosen:** the v1 hash check covers the presets named in `v1-hashes.json` (that file is untouched); A28 changes the preset's saturation; A36 writes a valid LUT reference. Every expectation is the same.
- **Other options:** none that keep the tests' intent.
- [ ] OK as chosen  **Your note:**

### A139. Presets screens: the file pickers and the Share dialog's first tab
- **Situation:** the app's API object only offers a folder picker, and the wireframe does not say which Share tab opens first.
- **Chosen:** the Presets dialogs call the dialog plugin's file open and save pickers directly (`views/presets/parts.ts`, mocked in tests); Share opens on the Code tab.
- **Other options:** widen the shared API object (a protected file) for two pickers.
- [ ] OK as chosen  **Your note:**

### A140. A two-hour deadline: sync is built now, the upscale waits
- **Situation:** You set a deadline: the product must be finished within 2 hours. Sync can be built and tested against a local folder remote, but real Google and OneDrive sign-in needs your own sign-in apps (OAuth clients).
- **Chosen:** Phase 5 closes at its gate (failures fixed only where they block a working build; slow or flaky tests noted, not chased). The last run builds sync (the engine and its tests first, the screens second) and then cuts the release (unsigned app build, a smoke run, this checklist). Real-account sign-in and two cloud checks wait for you (Part C); the upscale moves to v2.1. If time runs short, sync ships behind a setting and what is left is written down.
- **Other options:** Leave sync for v2.1; build sync without the deadline.
- [ ] OK as chosen  **Your note:**

### A141. The GPU match tests left out of the Phase 5 check
- **Situation:** three tests that compare the GPU preview with the exported picture (all bundled presets, one region, a 108-megapixel photo) ran for 10 hours without finishing.
- **Chosen:** as you asked, the Phase 5 check ran everything else and left that test file out; the other GPU match tests had passed. The hang is listed under E and is for the next run to find.
- **Other options:** find the cause first; test only the 19 older presets.
- [ ] OK as chosen  **Your note:**

### A142. A compact, icon-led app (lucide icons, 12 px density, presets as a drawer)
- **Situation:** In the release build you found the UI unusable: oversized text buttons, two button columns taking a third of the width, a small photo and no icons. On 2026-12-11 you approved the compact mockup `design/wireframes/v2-edit-compact.html` and asked for the whole app to follow it.
- **Chosen:** `lucide-react` (ISC) is the one icon set; icon buttons carry a tooltip with the shortcut from `keys.json` and an aria-label with the old button text. Density: 12 px base text, 28 px controls, one-line slider rows (label, slider, typed value), and fold-away groups on the right (Light and Colour open; History is a group there). Edit gets one slim top bar (Library/Edit switch, undo, redo, before/after, progress, card, presets, export/sync, settings, and Export as the primary button), a 44 px tool rail, a floating action bar on the photo and a 272 px right panel. The presets list becomes a drawer over the photo, opened from the rail, ⌘F or the look line. Tips float at the top right of the photo. The other views use the same top bar, list rows, chips and compact controls. Colours come only from the `--rf-*` tokens; the contrast check passes. This changes presentation only: no command or core logic changed, and every control that existed is still reachable.
- **Other options:** Keep the presets as a fixed column (it costs 220 px beside the photo). Use a heavier icon set or hand-drawn SVGs (more to maintain). Use an overlay title bar with traffic lights inside the top bar (it saves about 28 px; listed as a follow-up).
- [ ] OK as chosen  **Your note:**

### A143. The run stops here: Phase 6 and Phase 7 are not built
- **Situation:** On 2026-12-12 you asked to wrap up what was done, commit everything and close the sessions. This replaces A140: sync was **not** built.
- **Chosen:** Phase 5 and the compact UI rework are committed on `main` (not pushed). Phase 6 (sync) and Phase 7 (upscale, signed release) are listed under D for the next run, which starts at Phase 6 planned on Opus.
- **Other options:** Keep the run going to build sync; ship now with sync stubbed behind a setting.
- [ ] OK as chosen  **Your note:**

## B. What to test in the app

Filled in when the app runs: short steps, expected result, tick box, per workspace.

## C. Tasks only you can do

- [ ] Run `cargo run --release --manifest-path spikes/k2/Cargo.toml -- surface-hold` and note whether
      a coloured pattern shows behind "K2 overlay" (decides whether option A10's faster route is possible).
- [ ] Approve or change the wireframes in `design/wireframes/v2-edit-library.html` (revised Edit panel).
- [ ] Approve the 58 bundled presets on real photos, in batches (S06-A47): each needs your OK on a contact sheet
      before release; the 39 new ones were written from the catalogue (`docs/v2/preset-catalogue.md`, A122) and have
      only reference images on a test chart so far. Change any recipe you dislike and its reference image is remade.
- [ ] Create the Google and Microsoft app registrations for cloud sign-in (before sync can use them).
- [ ] Sign and notarise the release with your Apple Developer ID.
- [ ] Test with two people who have never used a RAW editor, and yourself (about 1 hour): each does five set tasks in
      the app — open a folder, fix a dark photo, apply and adjust a preset, crop, export. Write down the time for each
      task and every place someone got stuck.
- [ ] Edit 20 of your own photos in the app without the command line (`cd app && npx tauri dev`) and note what got in
      the way; judge how every Phase 3 screen looks (Start, Library empty state, Edit, Export, Settings, the "?"
      samples, tips) — no one has looked at them in a real window yet.
- [ ] Real-window checks for Phase 3 (about 30 min, steps in `docs/v2/specs/S11-tests.md` §5a, Phase 3 rows): start
      the app twice and shrink the window; the security test page; quit during a 100-photo export; start with the
      network off; pick Dark and restart (no flash of the wrong theme); Tab through Edit (order and focus ring); check
      the four colour modes; the two "?" samples fill within 1 s after a drag.
- [ ] Write the real About and licences text for Settings (the current text is a placeholder).
- [ ] Test sync between two real machines.
- [ ] Scan the four preset QR test images with your phone (10 min): steps in `docs/spikes.md`, section "K3 remaining (c)";
      files in `/Volumes/ExtSSD/rawflow-spikes/k3/`.
- [ ] OneDrive check (10 min, throwaway rclone remote): steps in `docs/spikes.md`, section "K4".
- [ ] Google and Microsoft sign-in apps, tried from someone else's account: steps in `docs/spikes.md`, section "K5".
- [ ] Compare the upscale sample crops in `/Volumes/ExtSSD/rawflow-spikes/k6/` (Fast vs Detailed).
- [ ] Try the Phase 1 app (20 min): `cd app && npm install && npx tauri dev`, add a folder of copies from
      `/Volumes/ExtSSD/rawflow-samples`, open a photo, drag Exposure, release, export one JPEG. Check that the preview
      follows your hand without stutter (no one has watched the fast route in a real window yet), compare the Edit view
      at rest with the exported JPEG by eye, and copy the "Slider → screen p50 / p95" line into `docs/spikes.md`
      ("Phase 1: the real preview engine"). Layout is reduced for now: no folders panel, filters, presets or histogram.
- [ ] Read the Real-ESRGAN weights' licence terms at their source (decides whether A44's downloads can be offered).
- [ ] When you next push CI: add the kill-test step and the app checks listed in `docs/v2/STATE.md`, "Owner tasks", item 11.
- [ ] Phase 2 contact sheets (15 min): eight pictures in `/Volumes/ExtSSD/rawflow-spikes/phase2-contact/` (mirror
      flips, crop to a shape, tone curve, sharpening, noise reduction, white-balance presets, white-balance picker, and
      JPEG/PNG/TIFF files with and without an edit). Say for each whether it looks right; `README.txt` there names every
      tile, and `make-sheets.sh` remakes them.
- [ ] Re-run the export speed sweep and the after-numbers on an otherwise idle Mac (steps in `docs/spikes.md`,
      "v2 Phase 2 — task one" and "§3.6c after-numbers"): other apps used about 7 cores during the agent's runs, so
      the best number of parallel exports and the exact gains are not settled.
- [ ] Choose the public name.
- [ ] Phase 4 speed check (10 min, on the M1 Pro): in the built app open a folder of 1,000 photos (and one of 300),
      scroll top to bottom in about 5 s, and note whether anything stutters; record the frame times in `docs/spikes.md`.
      Not met yet: nobody has measured it (the target is no dropped frames).
- [ ] Look at the Library workspace and the four Card screens in a real window (folders with "Remove from library…",
      chips, the selection panel, the Info card, the Free card dialog): nobody has seen them outside the test runner.
- [ ] Share a preset between two Macs (15 min): on one, Presets → Share… → Code, copy it; on the other, Import… → paste
      → check the credit → Add preset; apply it to the same photo on both and compare by eye. Repeat with the QR image
      (Save image…, then drop it in Import) and with the file. Only the one-machine version is tested (A126).
- [ ] Look at the Presets screens in a real window (Presets view, Save as preset, Share with its three tabs, Import with
      the credit, the Edit panel's Save / Share / Import): nobody has seen them outside the test runner.
- [ ] Run the card flow once on a copy of a real card (never your only copy): import, cull, back up to a folder, free
      the copy; check the photos appear in Library and "Suggested rejects" fills.

## D. Not built

- **Sync (Phase 6):** two-way sync with Google Drive and OneDrive, its screens, and spikes K4 (`rclone check` by
  hash on OneDrive) and K5 (Google `drive.file` and Microsoft sign-in without verification). Needs your own Google and
  Microsoft OAuth clients first (owner-only).
- **Upscale (blueprint §3.6b, Phase 7):** local-model upscaling; read the Real-ESRGAN licence first (Part C).
- **Release (Phase 7):** a signed and notarised `.dmg` (you run signing; your Apple Developer ID), release notes.
  Today there is only an unsigned `rawflow.app` built at `/Volumes/ExtSSD/rawflow-target/release/bundle/macos/`.
- **Compact UI, unchecked parts:** the Card screens and the last photo-fit fix (`Canvas.tsx`) were not seen on
  screen; the title-bar overlay (saves ~28 px) is a follow-up (A142).
- **Speed targets not met or not measured:** first picture after opening a photo (0.4–0.5 s, target 0.11 s);
  auto-look 3× (A68); 1,000-photo scroll speed; in-app slider latency.
- **This checklist:** Parts B, C and E need a final pass at the end of the next run.

## E. Known defects

- The GPU match tests (`crates/core/tests/parity.rs` S03-A10, S03-A17, S03-A18) did not finish in 10 hours in the Phase 5 check; cause not found yet (A141).
- An app test (`Edit.test.tsx`, S05-A46) can miss its 1-second wait while the Mac is busy; it passes when run alone.

Filled in at the end.

## Where things stand

- 2026-12-08: Phase 0 done: all 12 spec sheets accepted and cross-checked (three rounds), committed on
  `main` (not pushed).
- 2026-12-08: Phase 1 done: a first working app (add a folder, open a photo, drag Exposure, export a JPEG),
  the GPU preview engine (slider step about 10 ms in the engine; target 50 ms), and the upscale and QR tests.
  Committed on `main` (not pushed). Not met: the first picture after opening a photo takes 0.4–0.5 s (target 0.11 s).
  Your checks are in Part C. Phase 2 (new editing tools, undo history, JPEG/PNG/TIFF input) starting.
- 2026-12-08: Phase 2 done: the new editing tools (mirror flips, crop to a shape, tone curve, sharpening, noise
  reduction, white-balance presets and picker), undo history, JPEG/PNG/TIFF input, old edits and presets still
  load, and the new command-line commands. Export is about 40 % faster one photo at a time (1.9 s → 1.1 s a photo).
  Committed on `main` (not pushed). Not met: auto-look is not three times faster (A68). Your checks are in Part C
  (eight contact sheets, a speed re-run on an idle Mac). Phase 3 (the Edit screen) is next.
- 2026-12-08: Phase 3 done: the editor in the app. Every editing tool in the right panel (it adapts to the tools you
  use), undo and redo, history, copy and paste of edits to one or many photos, before/after and split view,
  histogram and clipping warnings, zoom, crop, the white-balance picker, Auto with its reason, learning mode (help
  line, "?" samples on your own photo, tips), keyboard shortcuts and the menu bar from one table, and the Start,
  Export and Settings screens (to the wireframe you approved). Committed on `main` (not pushed). Not met: nobody has
  looked at the screens in a real window yet, and the timed first-time-user test is yours (Part C); sync, sharing
  and removing a folder arrive in their own phases (A70, A80).
- 2026-12-09: Phase 4 done: the full Library workspace (folders with offline marks and "Remove from library…", smart
  lists, filter chips, sort, thumbnail size, a grid that draws only what is on screen, selection by keyboard and mouse
  shared with the Edit filmstrip, ratings and flags on the selection, photos read in the background with the visible
  ones first, the Info card) and the Card screens you approved (Import, Cull, Back up, Free card, each planned and
  confirmed before it acts). Removing or merging folders and the database upgrade steps are crash-safe. All checks pass
  with nothing skipped. Committed on `main` (not pushed). Not met: the 1,000-photo scroll speed is not measured, and
  nobody has looked at these screens in a real window yet (Part C). A RAW with no built-in preview gets a slower
  thumbnail (A112). Phase 5 (presets and sharing) is next.
- 2026-12-12: Phase 5 done (presets and sharing: 61 bundled presets (39 new) with credits, save a preset from an edit, import,
  share by file, code or QR). Then the whole app was restyled to the compact, icon-led layout you approved (A142);
  you have screenshots of six screens. Committed on `main` (not pushed). **The run stopped here at your request
  (A143): sync (Phase 6) and the upscale and signed release (Phase 7) are not built** — see D. Not met: the GPU match
  tests hang (A141); the Card screens and the last photo-fit fix have not been looked at in a real window.
