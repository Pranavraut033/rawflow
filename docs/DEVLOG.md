# Devlog

How rawflow gets built: a short entry per milestone, then counts of the agents and work behind it.
Refresh the counts with `python3 tools/devlog.py`. Decisions and their reasons are in `DECISIONS.md`.

## Log

Newest first. This log starts with the pro tools build; earlier work is in `CHANGELOG.md` and git, and in the counts below.

### 2026-12-28: Looking at every page in a test copy

- A pretend card was imported twice, once per style. That found four faults no test had: Auto after an import failed the whole job when no photo was left without an edit
  or a card held more than 5000, so a finished import was called stopped; the page before the import still called photos imported when their copies were gone;
  the start after any import showed "Your edits are here"; and the app had no File menu, so Export and Import had no shortcut.
- Import shows its film first, with the Import button always in sight. Crop no longer tints the photo. Nikon High Efficiency files are called unsupported, not damaged.
- **Looked at:** Import with both styles and the form for a backup (light only), Export (light and dark). The smallest window: Export and Settings.
  **Not looked at:** a backup running, "Which do you prefer?", quick edit in use.

### 2026-12-28: A calmer app, steps 2 to 5

- **History and Details:** each step says what changed and from what to what. Resting the pointer on one shows it on the photo, a click goes there, and a step can be named.
- **Auto:** one button for everything, one for Fine-tune, one per section, with a list of what it did and "Take back" per part. A badge warns before it replaces
  a value set by hand. Library has a quick edit for one or many photos, and "Which do you prefer?" for a first edit.
- **The pages:** Import is film that clears once a copy is checked; Export is a tray under a red light with presets and a real sample; Back up shows pairs of film;
  Settings is an ordinary window with tabs. Backing up and clearing the card are hidden behind a setting.
- **Crop:** Draw a line, and Guided with two to four lines.
- **Left out, each after its own test:** Auto straighten and Upright (acted on 37 % of 376 turned photos, bar 40 %) and the smart lasso (8 of 14 clear objects, bar 8 of 10).
- **Review:** one, in four slices, each finding checked by a second reader: 22 problems, 21 fixed. The worst: Import could call a photo safe when its only
  other copy was gone, and a pause while dragging a quick slider added the value twice. The last one, location kept in exports by default, was the owner's to decide: it is now left out.
- **Trouble:** the first workers were refused or wrote into the wrong folders, so all of them were restarted in their own copies. One missing field in a test's pretend answer hung the
  whole Swift suite for ten minutes.
- **Not tried:** a trackpad pinch, VoiceOver, keyboard only, Reduce Motion, 750 photos, a real card, and a person new to the app. The owner has not judged the look.

### 2026-12-28: A calmer app, step 1 (Edit)

- Edit has one place for tools, on the right with names, and one bar at the top. Pressing on the photo shows Before. The curve and the histogram name their parts.
- Photos in a row look like film, in Edit and Library.
- The owner asked to go on without a stop and to test lightly, so the other steps followed the same day.

### 2026-12-27: First trip, wireframes and a shorter blueprint

- A page to try the new Edit, Library, Import, Back up, Export and Settings: `design/wireframes/v2-first-trip.html`.
  Spec S15 is a draft; no app code was written.
- `BLUEPRINT.md` went from 664 to about 240 lines. It still said "nothing in v2 is built". Its history is in `blueprint-history.md`.
- The owner chose for Import: the drying cupboard as the default, the light table as a second style in Settings; the third version went.
  Rows of photos now look like film strips, as the brand's look; the red stays.
- **Checks:** 59 scripted checks on the page, the `cases` test, and every section number that other files cite still exists.
- **Trouble:** two of the links in a study of LightCraft's issues did not say what the study claimed; found by opening them. The app's browser pane showed the page without its
  script, so without pictures; it is now served by a local server.
- **Not tried:** the page in Safari, on a real trackpad pinch, or by a person new to the app.

### 2026-12-27: Pro tools, cards

- The owner tried the app with a real card, and "Reading the card" looked stuck. It read each 25 MB RAW in full for one date, about
  four a second. It now reads the first 128 KiB.
- New on Import, at the owner's request: work straight from the card without copying. Edits stay on the Mac. The app also remembers
  the import folder.
- **Review:** one, 4 problems, all fixed. The worst was older than this change: with another card at the same path, an edit or an
  export could use the wrong photo. Pulling a card early also dropped its unread photos from the library.
- **Checks:** the Rust and Swift suites, and a pretend card (a disk image) pulled out, swapped and put back.
- **Not tried:** a real card pulled out, and the time the new reading takes on one.
- **Trouble:** the external SSD disconnected at least three times, once in the middle of a build.

### 2026-12-26: Pro tools, faces keep their detail

- The owner saw faces lose detail on the before and after sheets. The new processing did not blur them: automatic
  exposure lifted night portraits by its full 2 EV, in the old app too, and washed out the skin.
- Automatic exposure now looks for faces with the bundled detector and stops before the skin washes out. It only ever
  holds brightening back. Of 33 sample RAWs, 4 change (night portraits from +2.00 to about +1 EV); the other 29 gave the
  same files byte for byte with the first version of the rule.
- **Review:** one, 2 problems, both fixed: a small lit face could darken the whole photo, and opening a photo could wait
  behind a cull.
- **Checks:** the Rust suite (927 passed, none failed). The Swift and Tauri tests were not run again, as neither changed.
- **Cost:** about 45 ms when a photo that would be brightened is opened or exported.
- **Verdict:** the owner looked at the night portraits and said they look right.
- **Not solved:** noise in night photos, and strong presets that turn a face in shadow nearly black.

### 2026-12-26: Pro tools, phase 4 (masks)

- Masks in the Mac app (M): gradient, radial, brush, people and a simple sky mask, each with its own sliders, handles on
  the photo, and painting that adds to or erases from any mask. The same masks work in the CLI and in export.
- **Reviews:** one, 6 problems, 5 fixed. A re-check of those fixes found 2 rare ways to lose a mask change, both fixed.
- **People model:** a first people mask took 16.8 s in one render and now takes 1.8 s, because the model no longer gets
  compiled for the Neural Engine in every process. The "no person found" limit held on 37 photos: it kept all 16 with
  people and turned away 11 of the 17 without.
- **Checks on the final branch:** the Rust suite (1,054 passed; the 2 that failed in a side runner pass through cargo),
  215 Swift tests against the real engine, and 267 Tauri tests.
- **Not tried:** nobody has clicked through the new tools in the running app.
- **Out of this round:** automatic sky selection (stopped before it measured anything), picking a colour range, and
  renaming or reordering masks.

### 2026-12-26: Pro tools, phase 5 (whole-photo tools)

- Colour grading with midtones, a black and white mix, manual distortion for any lens, and Clone in Retouch.
- Noise reduction on the GPU is kept while its input is the same: a zoomed-in Exposure step went from 33 to 7 ms, one
  run each on a busy Mac.
- **Dropped:** Texture. It made a zoomed-in preview frame 76 % slower, over the 30 % limit set for it.
- **Review:** one, 6 problems. 4 fixed, 1 fixed in part (the retouch ring), 1 left to the owner (whether a crop follows
  the picture under manual distortion).
- Built beside the masks in its own worktree, then merged with them.

### 2026-12-26: Pro tools, phase 3 (image quality and the Edit panel)

- White balance as its own section with colour tracks, Fine-tune starting at Light with the histogram pinned, the new
  Look tab and double-click zoom.
- Highlight rebuilding, tone sliders that never invert, sharper resampling, export sharpening, and the clip level read
  from each RAW. Model downloads in Settings.
- **Reviews:** one for the panel and one for image quality, which found 9 problems.
- **Blocked 03:28 to 12:02:** macOS stopped answering file requests for the external SSD, where all build output lives.
  Restarting the Mac fixed it.
- **Waiting for the owner:** a verdict on the before and after sheets, needed before anything goes into `main`.

### 2026-12-26: Pro tools, phase 2 (edit format)

- Edit document version 3 with fields for local masks, midtones, manual distortion and clone spots. It is written only
  when an edit uses one of them, so other edits keep their exact bytes.

### 2026-12-26: Pro tools, phase 1 (any camera's card, no lost work)

- Card import for every supported camera, crop and undo fixes, and a daily library copy with restore.
- `EditView.swift` and `EditModel.swift` split into one file per topic.
- **Reviews:** one review and one re-check. The re-check found 5 problems, all fixed in `20fa864`.

### 2026-12-25: Pro tools, plan

- A read-only pass over the app found 69 code issues, and a review of the first design found 15 problems.

## Stats

<!-- stats:start -->
Counted on 2026-12-28 10:17 by `tools/devlog.py`. Don't edit this part by hand.

### Whole project

| | |
|---|---|
| Messages from the owner | 606 |
| Agents started | 794 (Opus 459, Sonnet 298, Haiku 23, Fable 14) |
| Agent running time, added up | 118.6 h |
| Workflow runs | 84 |
| Tool calls | 32,772 |
| Tokens written | 24.7 M (Opus 15.7 M, Sonnet 7.7 M, Fable 1.0 M, Haiku 308 k) |
| Tokens read, mostly from cache | 3.89 B |
| Commits, merges left out | 363 |
| Lines changed, lock files left out | +447,259 / −28,967 |
| Code on this branch | Rust 113,109 lines, Swift 48,646, TypeScript 21,726 |
| Tests on this branch | Rust 1,207, Swift 268 |

### By day

| Day | Owner messages | Agents | Agent time | Tool calls | Tokens written | Commits | Lines |
|---|--:|--:|--:|--:|--:|--:|--:|
| 2026-12-28 | 13 | 31 | 11.3 h | 1,750 | 1.7 M | 46 | +22,990 / −4,382 |
| 2026-12-27 | 71 | 4 | 0.4 h | 899 | 600 k | 22 | +3,472 / −1,159 |
| 2026-12-26 | 36 | 60 | 19.8 h | 2,823 | 2.5 M | 43 | +28,756 / −4,094 |
| 2026-12-25 | 20 | 30 | 9.2 h | 1,235 | 1.1 M | 2 | +6,410 / −4,383 |
| 2026-12-24 | 34 | 16 | 2.2 h | 534 | 469 k | 6 | +9,044 / −1,018 |
| 2026-12-23 | 53 | 120 | 5.8 h | 2,223 | 1.7 M | 13 | +7,434 / −592 |
| 2026-12-22 | 5 | 9 | 0.9 h | 191 | 151 k | 8 | +1,024 / −380 |
| 2026-12-21 | 8 | 36 | 4.6 h | 767 | 916 k | 23 | +9,702 / −3,643 |
| 2026-12-20 | 6 | 0 | 0.0 h | 140 | 67 k | 15 | +365 / −46 |
| 2026-12-19 | 1 | 1 | 2.5 h | 112 | 33 k | 6 | +3,932 / −490 |
| 2026-12-18 | 13 | 13 | 1.7 h | 561 | 215 k | 11 | +4,825 / −176 |
| 2026-12-16 | 1 | 0 | 0.0 h | 11 | 6 k | 1 | +16 / −1 |
| 2026-12-15 | 21 | 34 | 4.0 h | 1,478 | 792 k | 17 | +8,070 / −534 |
| 2026-12-14 | 53 | 49 | 8.0 h | 2,833 | 1.8 M | 26 | +14,867 / −608 |
| 2026-12-13 | 67 | 66 | 11.3 h | 3,240 | 2.2 M | 41 | +39,234 / −2,052 |
| 2026-12-12 | 40 | 70 | 6.7 h | 1,726 | 1.2 M | 11 | +18,919 / −1,803 |
| 2026-12-11 | 9 | 0 | 0.0 h | 252 | 128 k | 0 | +0 / −0 |
| 2026-12-10 | 3 | 0 | 0.0 h | 18 | 9 k | 0 | +0 / −0 |
| 2026-12-09 | 2 | 21 | 5.3 h | 2,179 | 1.5 M | 12 | +26,809 / −1,372 |
| 2026-12-08 | 20 | 196 | 20.1 h | 6,686 | 4.9 M | 15 | +37,708 / −1,628 |
| 2026-12-07 | 30 | 30 | 4.3 h | 1,628 | 1.6 M | 6 | +5,577 / −8 |
| 2026-12-02 | 7 | 0 | 0.0 h | 59 | 31 k | 1 | +15 / −8 |
| 2026-12-01 | 3 | 0 | 0.0 h | 21 | 10 k | 0 | +0 / −0 |
| 2026-11-29 | 4 | 0 | 0.0 h | 29 | 26 k | 1 | +583 / −1 |
| 2026-11-27 | 10 | 0 | 0.0 h | 104 | 79 k | 6 | +295 / −45 |
| 2026-11-26 | 76 | 8 | 0.6 h | 1,273 | 1.0 M | 31 | +197,212 / −544 |

### Workflow runs

| Started | Workflow | Agents | Tool calls | Time | Ended as |
|---|---|--:|--:|--:|---|
| 2026-12-28 08:00 | s15-review | 8 | 204 | 0.1 h | completed |
| 2026-12-28 07:29 | s15-wire | 5 | 232 | 0.5 h | completed |
| 2026-12-28 04:02 | s15-build | 9 | 440 | 3.3 h | completed |
| 2026-12-28 03:25 | s15-core-lanes | 2 | 65 | 0.6 h | killed |
| 2026-12-26 18:46 | rawflow-8-face-exposure | 3 | 77 | 1.0 h | completed |
| 2026-12-26 17:46 | first-launch-blueprint-holes | 5 | 97 | 0.1 h | completed |
| 2026-12-26 17:15 | rawflow-7-masks-screen | 3 | 148 | 0.9 h | completed |
| 2026-12-26 17:14 | rapidraw-blog-and-native-claim | 7 | 241 | 0.2 h | completed |
| 2026-12-26 14:45 | rawflow-first-launch-concept | 9 | 249 | 0.2 h | completed |
| 2026-12-26 14:41 | rawflow-6-sky-core | 1 | 25 | 0.1 h | killed |
| 2026-12-26 13:02 | rawflow-4-masks | 3 | 145 | 2.0 h | killed |
| 2026-12-26 12:53 | rawflow-5-pro-tools | 5 | 183 | 1.8 h | completed |
| 2026-12-26 02:27 | rawflow-3u-edit-panel | 6 | 395 | 3.3 h | completed |
| 2026-12-26 00:43 | rawflow-1d-library-copy | 3 | 176 | 1.6 h | completed |
| 2026-12-25 23:54 | rawflow-contract-and-pixels | 7 | 419 | 6.8 h | completed |
| 2026-12-25 22:46 | rawflow-phase1-review | 4 | 159 | 1.5 h | completed |
| 2026-12-25 21:30 | rawflow-1b-1c | 2 | 152 | 0.9 h | completed |
| 2026-12-25 19:32 | rawflow-1a-swift-split | 3 | 69 | 2.0 h | completed |
| 2026-12-25 18:37 | rawflow-pro-tools-design | 5 | 150 | 0.2 h | completed |
| 2026-12-25 17:47 | rawflow-product-gap-map | 9 | 356 | 0.3 h | completed |
| 2026-12-24 00:46 | flow-clusters-3-4 | 6 | 189 | 0.8 h | completed |
| 2026-12-24 00:05 | rawflow-site-launch-review | 4 | 69 | 0.1 h | completed |
| 2026-12-23 23:25 | flow-clusters-1-2 | 6 | 198 | 1.3 h | completed |
| 2026-12-23 22:26 | deslop-languages | 14 | 61 | 0.0 h | completed |
| 2026-12-23 22:23 | deslop-languages | 14 | 61 | 0.0 h | completed |
| 2026-12-23 22:22 | deslop-languages | 7 | 13 | 0.0 h | killed |
| 2026-12-23 22:01 | review-site | 9 | 109 | 0.2 h | completed |
| 2026-12-23 21:55 | translate-site | 14 | 88 | 0.1 h | completed |
| 2026-12-23 21:39 | review-step-scenes | 4 | 32 | 0.1 h | completed |
| 2026-12-23 21:18 | photo-versions | 5 | 154 | 1.2 h | completed |
| 2026-12-23 19:51 | retouch-mac | 4 | 82 | 0.5 h | completed |
| 2026-12-23 19:07 | retouch-core | 4 | 135 | 0.7 h | completed |
| 2026-12-23 19:02 | retouch-understand | 3 | 52 | 0.1 h | completed |
| 2026-12-23 13:46 | retouch-tools-research | 7 | 174 | 0.2 h | completed |
| 2026-12-23 13:12 | review-waitlist-wiring | 4 | 16 | 0.0 h | completed |
| 2026-12-23 13:05 | waitlist-wiring-docs | 2 | 44 | 0.1 h | completed |
| 2026-12-23 11:03 | attack-waitlist-worker | 6 | 23 | 0.0 h | completed |
| 2026-12-23 10:40 | card-triage-creative | 7 | 188 | 0.0 h | completed |
| 2026-12-23 10:01 | review-gallery-change | 2 | 15 | 0.0 h | completed |
| 2026-12-23 01:18 | site-audit | 4 | 36 | 0.0 h | completed |
| 2026-12-23 01:04 | photo-triage | 7 | 164 | 0.0 h | completed |
| 2026-12-22 17:14 | clipboard-source-preview | 3 | 20 | 0.3 h | completed |
| 2026-12-22 13:14 | rawflow-ui-pass-2b | 5 | 86 | 0.5 h | completed |
| 2026-12-21 23:12 | rawflow-ui-pass-2 | 10 | 256 | 0.8 h | completed |
| 2026-12-21 21:34 | rawflow-ui-polish | 16 | 288 | 0.8 h | completed |
| 2026-12-21 21:08 | ui-polish-research | 6 | 64 | 0.1 h | completed |
| 2026-12-15 10:26 | review-edit-feedback | 4 | 49 | 0.1 h | completed |
| 2026-12-15 09:42 | diagnose-edit-feedback | 7 | 82 | 0.1 h | completed |
| 2026-12-15 02:32 | review-edit-gaps | 6 | 120 | 0.1 h | completed |
| 2026-12-14 19:32 | geometry-v2-core-design | 4 | 119 | 0.3 h | completed |
| 2026-12-14 17:37 | slider-lag | 4 | 66 | 0.1 h | completed |
| 2026-12-14 17:16 | preset-base-design | 3 | 74 | 0.2 h | completed |
| 2026-12-14 17:09 | edit-slice5-design | 5 | 123 | 0.1 h | completed |
| 2026-12-14 13:32 | slice4-core-design | 5 | 153 | 0.3 h | completed |
| 2026-12-13 18:39 | edit-parity-map | 5 | 159 | 0.1 h | completed |
| 2026-12-13 17:32 | parity-understand-shell-library | 5 | 58 | 0.0 h | completed |
| 2026-12-13 13:43 | n1-close-out | 5 | 125 | 0.6 h | completed |
| 2026-12-13 13:03 | n1-swift-codegen | 2 | 141 | 0.6 h | completed |
| 2026-12-13 12:00 | n1-complete | 6 | 266 | 1.0 h | completed |
| 2026-12-13 11:26 | n1-serve-and-ui | 3 | 91 | 0.2 h | completed |
| 2026-12-13 11:23 | api-parity-audit | 5 | 34 | 0.0 h | completed |
| 2026-12-13 03:41 | rawflow-memory-build | 16 | 286 | 1.3 h | completed |
| 2026-12-13 02:56 | n1-step2-api-extraction | 1 | 29 | 0.3 h | killed |
| 2026-12-13 00:47 | n1-first-clusters | 7 | 157 | 1.3 h | completed |
| 2026-12-13 00:10 | n1-spec-s14 | 4 | 149 | 0.5 h | completed |
| 2026-12-12 23:46 | fix-trips-review | 2 | 98 | 0.5 h | completed |
| 2026-12-12 23:39 | native-app-understand | 4 | 78 | 0.1 h | completed |
| 2026-12-12 23:20 | build-trips | 7 | 124 | 0.4 h | completed |
| 2026-12-12 18:08 | k7b-native-edit-spike | 7 | 148 | 0.7 h | completed |
| 2026-12-12 17:56 | rawflow-memory-build | 1 | 10 | 0.0 h | killed |
| 2026-12-12 17:39 | rawflow-memory-audit | 32 | 46 | 0.0 h | completed |
| 2026-12-12 17:33 | review-library-card-curve | 4 | 33 | 0.0 h | completed |
| 2026-12-12 14:37 | rawflow-views-build | 4 | 51 | 0.1 h | completed |
| 2026-12-08 09:13 | s07-vv-review | 29 | 142 | 0.1 h | completed |
| 2026-12-08 04:03 | rawflow-v2-closed-list-verify | 6 | 30 | 0.0 h | completed |
| 2026-12-08 04:01 | rawflow-v2-consistency-fixes-3 | 26 | 155 | 0.0 h | completed |
| 2026-12-08 03:47 | rawflow-v2-consistency-pass-3 | 10 | 179 | 0.2 h | completed |
| 2026-12-08 03:45 | rawflow-v2-consistency-fixes-2 | 26 | 151 | 0.0 h | completed |
| 2026-12-08 03:37 | rawflow-v2-consistency-pass-2 | 10 | 169 | 0.1 h | completed |
| 2026-12-08 03:34 | rawflow-v2-consistency-fixes | 0 | 0 | 0.0 h | failed |
| 2026-12-08 03:34 | rawflow-v2-consistency-fixes | 28 | 230 | 0.0 h | completed |
| 2026-12-08 03:23 | rawflow-v2-consistency-pass | 10 | 163 | 0.2 h | completed |
| 2026-12-07 23:21 | rawflow-v2-performance | 3 | 69 | 0.2 h | completed |
| 2026-12-07 21:09 | rawflow-v2-research | 5 | 96 | 0.1 h | completed |

Agent time runs from an agent's first reply to its last and workflow time from start to end, so both include waiting for builds and for a blocked drive. Agents that ran side by side are added up. "Completed" means that the run ended, not that its work passed every check. Lines include presets, test data and generated files. Work done outside Claude Code is not counted.
<!-- stats:end -->
