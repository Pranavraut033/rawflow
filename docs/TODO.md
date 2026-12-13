# TODO

Small leftovers and known issues. Owner tasks (manual checks, real-window reviews) live in
`docs/v2/STATE.md` § "Owner tasks the run cannot do", not here. Remove an item when it is done.

## Direction: native first (2026-12-13)

1. Bring the SwiftUI app (`mac/`) up to the Tauri app (`app/src`), view by view. The checklist lives in
   `docs/v2/native-parity.md` (the parity session writes it).
2. When it matches, tag the commit `native-parity`. From then on new features go into the native app only.
3. Tauri catches up later from `git log native-parity..main`. No separate change list.

## Tests

- `crates/core/tests/share.rs` `s06_a68_other_formats_big_images_and_the_ninth_code_are_not_found` (4,000 px QR
  read) fails in full `cargo test` runs and passes when run alone. Likely a timeout or memory limit under load.

## Docs

- `CLAUDE.md` lines that no longer match the code:
  - "v2 (planned, not built)", although `app/` and `mac/` exist.
  - The edit model is credited to `look.rs`; the v2 one is `edit.rs`.
  - Backup, free card and card are all called two-step; only `free-card` has `--plan`/`--apply`.
  - `RAWFLOW_SAMPLES_SEP` is listed as needed, but only `tools/phase-gates.sh` and S11 use it.
- `docs/agents/native-mac.md` and `testing.md` still describe `feat/serve` and `perf/memory` as unmerged
  side branches; both are on `main` now. Run `/sync-docs`.

## Code

- The core frees the card without asking. The CLI and the Tauri app each ask first, so every new front end
  (`rawflow serve` clients, the Mac app) must add its own confirmation.

## Housekeeping

- `.claude/launch.json` is untracked and nobody owns it: commit it or delete it.
- The old Svelte desktop shell is kept as tag `archive/desktop-shell` (its native menu and window-state ideas).
