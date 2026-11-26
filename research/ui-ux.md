# UI/UX research: simple RAW editor for amateurs (import, cull, back up, edit, export, free the SD card)

Researched 2026-11-26. Most sources were read through search summaries, not full pages, so the findings below are paraphrased. Items marked **[thin]** have weak evidence and are design judgement, not findings. Imagen and Aftershoot coverage is mostly vendor-written or sponsored.

> Note (spec owner): the Import screen below proposes copying to `~/Pictures/<date>`. The spec instead decided on a temp cache copy (see `docs/SPEC.md`). Same principle applies: always tell the user where files are.

## (a) Key findings

**Presets and batch editing**
- Lightroom Classic previews a preset when you hover over it. Its Amount slider (0–200, added June 2022) only works if the preset was saved with "Support Amount Slider". The slider greys out if you then change any setting the preset controls, and users find this confusing. Sources: [Adobe Apply Presets](https://helpx.adobe.com/au/lightroom-classic/desktop/process-and-develop-photos/apply-presets.html), [June 2022 release notes](https://helpx.adobe.com/lightroom-classic/help/whats-new/2022-4.html), [community thread](https://community.adobe.com/questions-675/lightroom-classic-amount-slider-grayed-out-in-some-presets-and-not-others-977188).
- Lightroom's "Recommended" presets are generated per photo by AI and can be filtered by Subtle, Strong, B&W and similar. There is a "More like this" option. Lightroom does not explain why a preset was recommended. Source: [Adobe presets help](https://helpx.adobe.com/lightroom/desktop/edit-photos/presets.html).
- Lightroom Classic's Auto Sync stays switched on until you turn it off. Forum regulars say there are "many posts" from people who forgot it was on and edited many photos by accident. Batch Auto can also give different results from clicking Auto on each photo. Source: [community thread](https://community.adobe.com/questions-675/lightroom-classic-sync-settings-967746).
- Apple Photos lets you press and hold **M** (or hold a button) to see the original, and has Copy Edits / Paste Edits for multiple photos. Crop cannot be pasted. Source: [Apple Support](https://support.apple.com/guide/photos/pht304c2ace6/).
- Darkroom is praised for "edit one, apply the look to many", but users report it crashing on large libraries (about 1,500 photos). Source: [App Store listing and reviews](https://apps.apple.com/us/app/darkroom-photo-video-editor/id953286746?uo=4).
- Luminar Neo is praised for a clean interface. Reviewers call its preset panel a "workflow detour" and complain that it is slow. Sources: [Digital Camera World](https://www.digitalcameraworld.com/reviews/skylum-luminar-neo-review), [Creative Bloq](https://www.creativebloq.com/reviews/luminar-neo), [FredMiranda forum](https://www.fredmiranda.com/forum/topic/1916956/0).
- Snapseed's Stacks (an edit history you can revisit) is loved. Its habit of hiding tools behind a "⋮" menu is criticised. Source: [Stuff review](https://www.stuff.tv/app-reviews/snapseed/review).
- Aftershoot and Imagen adjust each photo differently instead of applying one preset to all. Both need large training sets (2,500–5,000 edited photos) and are built for professionals who edit in Lightroom. Imagen's Intelligent Studio (September 2026) says every AI change can be seen and undone. Sources: [Fstoppers](https://fstoppers.com/artificial-intelligence/ai-editing-lightroom-and-capture-one-aftershoot-revolution-638677), [PetaPixel 2026](https://petapixel.com/2026/09/29/imagens-new-intelligent-studio-aims-to-rethink-how-photographers-edit/).

**Culling**
- Lightroom Classic flags picks with **P** and rejects with **X**, then deletes them with Photo > Delete Rejected Photos, which asks "Remove vs Delete from Disk". Users confuse those two options. A June 2026 bug report (unverified) says the command deleted duplicates that were not rejected. Sources: [havecamerawilltravel](https://havecamerawilltravel.com/lightroom/delete-rejected-photos/), [bug report](https://community.adobe.com/bug-reports-674/p-delete-rejected-photos-in-duplicates-view-deletes-all-copies-1628661).
- Lightroom's Assisted Culling sorts photos into Select and Reject by subject sharpness, eye sharpness and eyes open. Hovering over a badge shows the criteria and scores, and one click overrides it. Users report missed closed eyes and sharp photos marked as blurry. Sources: [Adobe help](https://helpx.adobe.com/lightroom/desktop/organize-photos/assisted-culling.html), [early-access thread](https://community.adobe.com/questions-675/early-access-assisted-culling-lrclassic-983825).
- Photo Mechanic is fast because it shows the JPEG preview embedded in each RAW file instead of rendering the RAW. One caveat: some Sony bodies embed smaller previews. Sources: [Digital Photography School](https://digital-photography-school.com/speed-up-your-post-processing-workflow-with-photo-mechanic/), [Adobe forum](https://community.adobe.com/t5/lightroom-classic-discussions/embed-previews-on-older-files-in-classic/m-p/9463528).
- FastRawViewer never deletes anything while you cull. It moves rejects to a `_Rejected` folder and offers focus peaking and over/under-exposure warnings. Source: [Photography Life](https://photographylife.com/how-to-cull-your-images-faster-with-fastrawviewer).
- Narrative Select groups similar frames into scenes and ranks them. It shows face close-ups, with colour-coded eye and focus indicators and a score when you hover. Sources: [Narrative](https://narrative.so/select/face-assessments), [Shotkit](https://shotkit.com/narrative-select-review/).
- **[thin]** I found nothing that measures which culling method amateurs find fastest, and no detector of "tilted" photos in these tools.

**Backup and freeing the SD card**
- Standard practice is to check copies with checksums before deleting originals, and never to format the card until the copies are confirmed. Sources: [Backblaze](https://www.backblaze.com/blog/protecting-your-data-from-camera-to-archive/), [PetaPixel](https://petapixel.com/2018/10/02/lessons-from-losing-a-week-of-photos-to-memory-card-failure/).
- Google Drive stores an MD5 hash for each file, so `rclone check` can compare hashes. Between providers with no hash in common, it only compares size. Source: [rclone forum](https://forum.rclone.org/t/how-to-compare-md5sum-hashes-after-copying-files-from-dropbox-to-google-drive/7457).
- rclone's built-in Google client ID is shared by all rclone users and is globally rate-limited, so the docs tell users to create their own. That is too technical for amateurs. Source: [rclone forum quoting docs](https://forum.rclone.org/t/google-drive-error-403-rate-limit-exceeded-when-authorizing-rclone/34565).
- Google's `drive.file` scope is "non-sensitive" and only reaches files the app created. Full-Drive scopes are "restricted" and require a security assessment. Source: [Google Drive scopes](https://developers.google.com/workspace/drive/api/guides/api-specific-auth).
- The Drive API recommends resumable uploads for files over 5 MB. Drive for desktop shows a queued-items count and per-file sync icons. Sources: [Drive uploads](https://developers.google.com/drive/manage-uploads?hl=nl), [Drive help](https://support.google.com/a/users/answer/10096660?hl=en).

**Status, import, export and accessibility**
- Lightroom Classic only gained an exported / not exported filter in 13.3 (May 2024). I found **no** precedent for a "changed since export" state, so this is a real gap the app can fill. Source: [Adobe](https://helpx.adobe.com/lightroom-classic/help/export-filter.html).
- Beginners lose photos after Lightroom's "Copy" import puts them in a new folder; the catalog is "the single biggest source of confusion". Source: [community thread](https://community.adobe.com/t5/lightroom-classic-discussions/missing-photos-and-failed-imports/m-p/13859012/highlight/true).
- Lightroom's export progress bar has been reported as inaccurate, showing 0% while 40% was done on 2,268 RAW files. Source: [bug report](https://community.adobe.com/t5/lightroom-classic-bugs/p-shows-incorrect-export-job-progress-bar-and-percentage-value-of-completion/idi-p/13015511).
- Colour perception depends on what surrounds the photo. Lightroom's default surround is 50% neutral grey, and users complain that a black surround makes them edit too dark. Sources: [Tuts+](https://photography.tutsplus.com/tutorials/want-better-color-use-neutral-gray-themes-in-adobe-photoshop-and-lightroom--cms-23342), [Adobe idea thread](https://community.adobe.com/t5/lightroom-ecosystem-cloud-based-ideas/p-ability-to-change-the-interface-background-color/m-p/15415005).
- WCAG says colour must not be the only way information is shown (1.4.1), and UI controls and meaningful icons need 3:1 contrast (1.4.11). Sources: [Use of Color](https://w3.org/WAI/WCAG22/Understanding/use-of-color.html), [Non-text Contrast](https://w3.org/WAI/WCAG22/Understanding/non-text-contrast).

**Creator attribution**
- VSCO credits preset authors with "created with <Name>" and sample photos captioned with the photographer's name. It does not link to each creator. Source: [VSCO Creator Presets](https://www.vsco.co/features/photo-filters/creator-presets).
- Polarr lets creators choose whether their username appears on shared filters. Lightroom Community has author profiles with About and Follow. Sources: [Polarr help](https://support.polarr.com/hc/en-us/articles/360043492891-Creating-and-saving-Polarr-filters), [Adobe](https://helpx.adobe.com/ee/lightroom/mobile/get-started/follow-and-manage-photographers-in-community.html).

## (b) Recommended v1 screens

**Status model:** each photo has two independent badge slots, always shown as **icon + text label**, never colour alone. A top bar shows counts that double as one-click filters.
- **Cull state:** Kept / Rejected / Suggested reject (the AI flag, not yet confirmed).
- **Pipeline state:** Not backed up / Backing up / ☁✓ Backed up (verified) / ✓ Exported / ⟳ Changed since export / Left.

Use a neutral dark grey (around #2b2b2b to #333) behind the photo, not pure black.

**1. Import.** Drag in a folder, or click the detected SD card. The default is "Copy to Pictures/<date>" with a clear message that the originals stay on the card until you free it. Never use a hidden catalog. Show thumbnails immediately from the embedded JPEGs, and add RAW rendering and auto exposure/white balance in the background.
```
+------------------------------------------------------+
|  [SD card: SONY 287 photos]   or  drop a folder here |
|  Copy to: ~/Pictures/2026-11-26  [change]            |
|  Originals stay on the card until you free it.       |
|                [ Import 287 photos ]                 |
+------------------------------------------------------+
```

**2. Cull** (first tab after import). One photo is shown large, with the filmstrip below. Keys: **P** or **→** to keep, **X** to reject, **U** to clear, **Z** to zoom to 100%. Rejects never delete anything; they only hide. A banner shows "Suggested rejects: 14 (blurry 9, tilted 3, eyes closed 2)" and opens a grid where each photo carries its reason chip. The user unticks any wrong ones, then clicks Confirm. Rejects can be undone at any time.
```
| 142/287  Kept 120  Rejected 9  Suggested 14 [Review]|
|                [   large photo   ]  "blurry 0.81"   |
| [P Keep] [X Reject]  ← →                           |
| [■][■][■][▣][■][■][■][■]  filmstrip with ✕ / ⚠ marks |
```

**3. Edit (grid + single photo).** The grid is the home view and the filmstrip is used in single-photo view. The right panel holds the presets. Each preset shows a live thumbnail rendered from the current photo, a Strength slider (0–150%) that always works, and an author line ("by Jane Doe · X · IG · web") that opens a small card on click. The auto-picked preset shows a "why" chip, for example "Auto: *Golden Hour* 70% — sunset scene, ISO 100, 85mm" with an [Override] option. The single-photo view has: Rotate (R), Straighten slider plus "Auto level", Crop with aspect-ratio presets, and an Exposure nudge (−/+). Hold **\\** or **M** to see the original. Ctrl/⌘Z undoes changes and "Reset photo" restores the auto look. "Apply to selected" is an explicit one-shot action with a count, never a sticky mode.
```
| Kept 273 | ☁ 273/273 | Exported 0 | Left 273 | [Filter▾]|
| [img✓☁][img⟳☁][img ☁][img ☁]  |  Presets (this photo) |
| [img ☁][img ☁][img ☁][img ☁]  |  [thumb] Golden Hour  |
| [img ☁][img ☁][img ☁][img ☁]  |   by Jane Doe  X IG ↗ |
|                               |  Strength ====o== 70% |
|                               |  Why: sunset, ISO100  |
```

**4. Backup.** Clicking "Back up" for the first time opens a choice: **Google Drive (recommended)** opens the browser sign-in through the app's own OAuth client with the `drive.file` scope, while **Use my rclone remote** shows a dropdown of `rclone listremotes` results. Progress is shown as "184/287 · 3.1 GB of 7.2 GB · ~12 min · paused when offline". Uploads resume after the app restarts. Each photo's badge turns ☁✓ only after the hash or size check passes.

**5. Export, then free the SD card.** The default button is **Export remaining (273)**. Changed-since-export photos are included and listed separately. Progress reads "142/300 · 2 failed [details]" and can be cancelled. When it finishes it offers [Reveal in Finder]. Next, **Free SD card** is enabled only when every kept photo is verified-backed-up *and* copied to the computer. A confirmation dialog states the counts and requires an explicit click. Rejects are deleted from the computer by moving them to the system Trash, not deleting them permanently.
```
| Export 273 kept photos → ~/Pictures/.../export  JPEG 90 |
| [============>        ] 142/273 · 2 failed [view]  [Cancel]|
| ---------------------------------------------------------- |
| Free SD card: 287 on card · 287 copied · 273 ☁ verified    |
|   14 rejects: local copies → Trash.   [ Free card… ]       |
```

## (c) Core flow and click count (first run, 287 photos)
1. **Import:** click the card, then Import = **2 clicks**.
2. **Cull:** review suggestions and confirm = **2 clicks**. Manual picks are keyboard only (about 1 key per photo you want to change).
3. **Back up:** Back up, Google Drive, then Allow in the browser = **3 clicks** the first time, **1** after that. It runs in the background while you edit.
4. **Edit:** looks are already applied automatically (0 clicks). Fixing about 5 photos at roughly 3 clicks each (open, rotate/crop/nudge, back) = **~15 clicks**.
5. **Export:** Export remaining, then Start = **2 clicks**.
6. **Free the card:** Free card…, then Confirm = **2 clicks**.

**Total: about 11 clicks plus the per-photo fixes, about 26 in all.** Repeat shoots skip the 2 backup-setup clicks.

## (d) Patterns to avoid
- **Sticky batch modes** like Auto Sync. Make batch actions one-shot, show the count, and allow undo.
- **A strength slider that silently disables itself.** Every preset in the app should support strength.
- **Import that copies or moves files into a hidden catalog.** Always state where the files went.
- **Progress shown only as a percentage.** Show counts, failures and Cancel.
- **Deleting from the card before verification,** or making "Remove" and "Delete from disk" look alike in one dialog.
- **AI rejects that apply silently.** Suggestions need a reason and a confirm step, as Lightroom does with scores shown on hover.
- **Asking amateurs to create a Google Cloud client ID,** or requesting full-Drive scopes.
- **A pure black surround,** status shown by colour alone, and tools hidden in overflow menus (the Snapseed complaint).
- **Slow preset panels** (Luminar) and **instability on large batches** (Darkroom). Thumbnails should be generated progressively and cancelled when no longer needed.

## (e) Open questions
- **Rendering and culling speed:** does the Sony ARW embedded preview give enough resolution for 100% focus checks, or does the app need a fast RAW decode? This needs testing.
- **Blur and tilt detectors:** is accuracy good enough to show at all? Lightroom users report false positives. Consider a confidence threshold and a "nothing flagged" state.
- **Drive verification:** confirm that Drive's MD5 is available under `drive.file` for files the app uploaded, and what Google's current OAuth verification requires.
- **Uploading rejects:** should rejects be uploaded at all? The proposed default is no. (Spec decision: ask the user each time.)
- **What "Left" means** when a photo is backed up but not exported. The two-slot model is a proposal and needs a usability test with amateurs.
- **Attribution data:** how verified creator links are handled, and how link safety works. No marketplace precedent for verifying links was found **[thin]**.
- **Evidence gaps:** no usability studies were found on filmstrip vs grid, split-view vs hold-to-compare, onboarding and empty states, or whether amateurs cull faster with keyboard or mouse.

Some claims rest on community threads rather than Adobe's documentation: Lightroom's "\\" and "Y" before/after shortcuts, and the Auto Sync complaints. I could not confirm Lightroom's "X" shortcut for rotating the crop.
