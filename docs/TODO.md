# TODO

Small leftovers and known issues. Owner tasks (manual checks, real-window reviews) live in
`docs/v2/STATE.md` § "Owner tasks the run cannot do", not here. Remove an item when it is done.

## Direction: native first (2026-12-13)

1. Bring the SwiftUI app (`mac/`) up to the Tauri app (`app/src`), view by view. The checklist lives in
   `docs/v2/native-parity.md` (the parity session writes it).
2. When it matches, tag the commit `native-parity`. From then on new features go into the native app only.
3. Tauri catches up later from `git log native-parity..main`. No separate change list.

## Tests

- `crates/core/tests/share.rs` `s06_a68_other_formats_big_images_and_the_ninth_code_are_not_found` and cli
  `s06_a50` (16 MP QR reads) fail with `E_QR_NOT_FOUND` when the machine is loaded. The cause is the 5 s wall-clock
  `QR_DEADLINE` (`share.rs`): a 16 MP read in a debug build runs past it. Running the test alone doesn't always help;
  on 2026-12-14 s06_a68 failed 4 of 4 times alone while other sessions were building. The fix is parked by the owner.

## Code

- The core frees the card without asking. The CLI and the Tauri app each ask first, so every new front end
  (`rawflow serve` clients, the Mac app) must add its own confirmation.

## Housekeeping

- `.claude/launch.json` is untracked and nobody owns it: commit it or delete it.
- The old Svelte desktop shell is kept as tag `archive/desktop-shell` (its native menu and window-state ideas).
