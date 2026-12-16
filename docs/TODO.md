# TODO

Small leftovers and known issues. Owner tasks (manual checks, real-window reviews) live in
`docs/v2/STATE.md` § "Owner tasks the run cannot do", not here. Remove an item when it is done.

## Direction: native first (2026-12-13)

1. The SwiftUI app (`mac/`) reached the Tauri app on tag `native-parity`. New features go into the native app only.
2. Tauri catches up later from `git log native-parity..main`. No separate change list.
3. Not yet seen in a running app: crop corners, ratio lock, level joystick, Card, Export, Settings, Presets,
   Close-ups, photo notes, the Details tab, straighten's kept frame, Reset and the Edit gaps (paste picker, batch Auto, `\` hold). One real-window pass covers them.

## Ideas for later

- Expand image (owner, 2026-12-15): make the canvas bigger than the photo and fill the new area, for example the
  corners a straighten cuts off. Open: how to fill (plain, mirrored edge, or an AI model whose licence we can ship).

## Tests

- `crates/core/tests/share.rs` `s06_a68_other_formats_big_images_and_the_ninth_code_are_not_found` (4,000 px QR
  read) fails in full `cargo test` runs and passes when run alone. Likely a timeout or memory limit under load.

## Code

- Card trip rows (already imported / adds to trip, merge next, name clashes, cull suggestions) are worked out in
  Swift, ported from the TS. Move them to core: the plan returns the tag, a merge-rows command, cull returns its
  suggested list. Also Library's "Suggested rejects" list and the card-run banner.
- Crop: `canSwap` and the lock ratio are guessed in Swift; have the core return them with the crop frame.
- Tauri's flip (`app/src/views/edit/session.ts`) sets the flag but doesn't mirror the crop. Call the core's `edit_flip`, as
  the Mac app does.
- Close-ups share the main preview lane (gated). A separate view lane in serve would stop a superseded render.
- No unit tests for the Card, Export and Settings models or the crop lock in `mac/`.
- The core frees the card without asking. The CLI and the Tauri app each ask first, so every new front end
  (`rawflow serve` clients, the Mac app) must add its own confirmation.

## Housekeeping

- `.claude/launch.json` is untracked and nobody owns it: commit it or delete it.
- The old Svelte desktop shell is kept as tag `archive/desktop-shell` (its native menu and window-state ideas).
