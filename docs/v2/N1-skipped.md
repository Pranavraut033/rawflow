# Phase N1: what is still not done (2026-12-13)

This note lists what Phase N1 has not built, tested or decided yet, so phase exit (S14 §2.16, BLUEPRINT N1 exit) can
close it. Phase N1 is **not done** while any line stays. Delete the note when every line is done.

The phase gate run of 2026-12-13 passed all 10 gates: fmt, both clippy builds, `rawflow-api --features
serve,ts,schema` clippy, `cargo test --no-fail-fast`, serve failpoints, `rawflow-cli --features schema`, `presets
validate`, `check_contrast.py`, and `swift build -c release && swift test`. The review fixes after it re-ran the gates
they touch, and all pass. S14-A12, S14-A16 and S14-A26 are built and pass (A26 with `RAWFLOW_SERVE_BIN` set and
`RAWFLOW_NO_SKIP=1`); the §6 quicktype Unknown is Verified, with the `commands.mjs` enum fallback taken.

## S14 cases not run or not written
- **Owner cases, not run:**
  - A21: glass and materials in the real window;
  - A22: screenshots of the six §2.14 states;
  - A23: the `--perf` sweep, with numbers for `docs/spikes.md` and STATE;
  - A24: the Finder launch of `Rawflow.app` (its serve half, `s14_a24_edit_round_trip_through_serve`, passes);
  - A38: VoiceOver, Full Keyboard Access, and the reduce-motion, reduce-transparency and increase-contrast settings.
- **The app half of S14-A14** (`S14-A14 controls.ts matches panel.json`): not written. No test in `app/` reads
  `panel.json`; writing it needs the app's `node_modules`, a download the owner has not approved.

STATE.md's 2026-12-13 note points to this list.

## Not done: owner steps
- CI does not run `npm ci --prefix mac/tools` and `mac/tools/gen.sh` with its drift check; `ci.yml` is the owner's to
  push.

## Not built: Rust (`rawflow serve`)
- `share_qr_png` answers `E_IPC_ARG` in serve until the Presets slice (`ponytail:` in `server.rs`).
- `open_external` has no URL opener in serve, so it answers its "no opener" error.
- An empty Raw payload answers `E_INTERNAL` (logged as a bug).

## Not built: Swift (`mac/`)
- **Rendering:**
  - only the main lane is used (no hover or explain lanes);
  - the frame copy runs on the ServeClient actor (`ponytail:`).
- **Not shown or not used:**
  - composite controls (curve, HSL, split tone, crop, rotate, WB picker, auto) render nothing;
  - Library, Export and the preset strip are placeholders, and `lookThumbs` is unused;
  - `\` (`view.before_hold`) toggles the before frame; it does not show it only while held.
- **Focus:** Tab inside the rail, the action bar and the right panel, and when leaving them, is AppKit's key-view
  loop, so the S10 §2.7.3 order there is not enforced (`ponytail:` in `EditView.swift`); S14-A38 checks it by hand.
- **Accessibility pass deferred (owner, 2026-12-13):** functional UI first. The photo and filmstrip still take focus
  (bare keys need it) but draw no region ring, and the help line is not a focus stop; S14 §2.13 item 4 and the
  S10 §2.7.3 help-line stop come back in the accessibility pass.
- **Not checked in a running app:** the Swift UI behaviour beyond the unit tests: frames, nudges, the typed field,
  quit, the reopen after `E_PREVIEW_SESSION`, the empty-library text, the split divider, its handle and chips (their
  look is the owner's to judge), the focus ring and order, and the re-read when the window becomes key (it skips
  while an edit, its commit, or a failed commit is pending).

## Not run: Tauri front end
- `tsc` and `npm run tauri dev` were not run (no `node_modules` in the worktree, the same download). The Rust side of
  the Tauri app passes its tests.
