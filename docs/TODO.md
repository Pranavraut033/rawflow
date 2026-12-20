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
  read) fails on CI and, on 2026-12-20, alone on the owner's Mac too ("No QR code was found", 5.5 s). Optimising
  `rqrr`/`image`/`png` in the dev profile did not fix it, so it is not only the 5 s `QR_DEADLINE`. Still open.
- `crates/core/tests/parity.rs` `s03_a18_108_megapixel_texture_is_bounded` fails on the GitHub macos-15 runner
  (`Memory { context: "open" }` from `gpu.open_linear`; the runner's virtual GPU) and passes locally. Needs a
  `common::skip("gpu", …)` when the adapter's limits are too small, or a smaller CI case.

## Code

- Library's "Suggested rejects" list (trip rows, cull list and batch reject moved to core 2026-12-18;
  the Tauri app still computes them in TS: switch it to `card_trips_rows`/`card_trips_merge`/`library_set_flags`).
- Crop: `canSwap` and the lock ratio are guessed in Swift; have the core return them with the crop frame.
- Tauri's flip (`app/src/views/edit/session.ts`) sets the flag but doesn't mirror the crop. Call the core's `edit_flip`, as
  the Mac app does.
- Close-ups share the main preview lane (gated). A separate view lane in serve would stop a superseded render.
- No unit tests for the crop lock in `mac/`.
- The core frees the card without asking. The CLI and the Tauri app each ask first, so every new front end
  (`rawflow serve` clients, the Mac app) must add its own confirmation.

## Housekeeping

- `.claude/launch.json` is untracked and nobody owns it: commit it or delete it.
- The old Svelte desktop shell is kept as tag `archive/desktop-shell` (its native menu and window-state ideas).
