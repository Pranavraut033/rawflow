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
- [ ] Choose the public name.

## D. Not built

Filled in at the end.

## E. Known defects

Filled in at the end.

## Where things stand

- 2026-12-07: Phase 0 (spec sheets) in progress: 8 of 12 sheets accepted, app-shell sheet in
  fix-up, three to go. No v2 product code yet. Performance study running.
