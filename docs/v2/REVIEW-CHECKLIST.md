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

## B. What to test in the app

Filled in when the app runs: short steps, expected result, tick box, per workspace.

## C. Tasks only you can do

- [ ] Run `cargo run --release --manifest-path spikes/k2/Cargo.toml -- surface-hold` and note whether
      a coloured pattern shows behind "K2 overlay" (decides whether option A10's faster route is possible).
- [ ] Approve or change the wireframes in `design/wireframes/v2-edit-library.html` (revised Edit panel).
- [ ] Approve presets on real photos, in batches (when built).
- [ ] Create the Google and Microsoft app registrations for cloud sign-in (before sync can use them).
- [ ] Sign and notarise the release with your Apple Developer ID.
- [ ] Test with two people who have never used a RAW editor (five set tasks).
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

## D. Not built

Filled in at the end.

## E. Known defects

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
