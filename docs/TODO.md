# TODO

Small leftovers and known issues. Owner tasks (manual checks, real-window reviews) live in
`docs/v2/STATE.md` § "Owner tasks the run cannot do", not here. Remove an item when it is done.

## Direction: native first (2026-12-13)

1. The SwiftUI app (`mac/`) reached the Tauri app on tag `native-parity`. New features go into the native app only.
2. Tauri catches up later from `git log native-parity..main`. No separate change list.
3. Not yet seen in a running app: crop corners, ratio lock, level joystick, Card, Export, Settings, Presets,
   Close-ups, photo notes, Cloud accounts (Settings), cloud places in Back up, the Google Photos album in Export, the Details tab, straighten's kept frame, Reset and the Edit gaps (paste picker, batch Auto, `\` hold). One real-window pass covers them.

## Ideas for later

- Expand image (owner, 2026-12-15): make the canvas bigger than the photo and fill the new area, for example the
  corners a straighten cuts off. Open: how to fill (plain, mirrored edge, or an AI model whose licence we can ship).

## Cloud accounts (2026-12-25), waiting on the owner

- Google is retiring the OAuth client rclone shares (its docs: during 2026). Make our own (Desktop app; `drive.file` and the
  Photos Library API) and build with `RAWFLOW_GOOGLE_CLIENT_ID` and `RAWFLOW_GOOGLE_CLIENT_SECRET`.
- No provider has been signed in to for real: tests use a fake rclone. Try each once, OneDrive with spike K4.

## Tests

- `crates/core/tests/share.rs` `s06_a68_other_formats_big_images_and_the_ninth_code_are_not_found` (4,000 px QR
  read) fails on CI and, on 2026-12-20, alone on the owner's Mac too ("No QR code was found", 5.5 s). Optimising
  `rqrr`/`image`/`png` in the dev profile did not fix it, so it is not only the 5 s `QR_DEADLINE`. Still open.
  The cli `s06_a50` (also a 16 MP QR read) fails the same way with `E_QR_NOT_FOUND` when the machine is loaded.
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
- Photo notes (merged 94df3a3), review leftovers:
  - The `photo_check` job can't be cancelled mid-measure. Check `job.cancel` before `cull::measure`, and cancel the
    stale check when the user opens another photo.
  - An offline original gives `E_FILE_UNREADABLE` ("the original is not on disk"), not an offline code.
  - `photo_checks` rows are never purged when a photo leaves the library, and `card_cull` stores hashes that may
    not be in the library.
  - `photo_notes` reads EXIF from the RAW on every call (`notes_meta` in `crates/api/src/commands.rs`). Read
    `photo_meta` from the library first.
  - `measure_photo` has not been run on a real ARW: add a `RAWFLOW_SAMPLES` test.
  - `notes.eyes_soft` fires only with two or more faces, because `FaceNote.soft` is relative to the sharpest face.
    A solo portrait gets `subject_soft` instead. An absolute eye-band threshold would fix it.
  - Tauri still computes its tips in TS (`app/src/views/edit/panel/tips.ts`). Switch it to `photo_notes`.
- The core frees the card without asking. The CLI and the Tauri app each ask first, so every new front end
  (`rawflow serve` clients, the Mac app) must add its own confirmation.

## Housekeeping

- `.claude/launch.json` is untracked and nobody owns it: commit it or delete it.
- The old Svelte desktop shell is kept as tag `archive/desktop-shell` (its native menu and window-state ideas).

## Waiting on the owner (coordination, logged 2026-12-20)

- native-parity [`local_9d797ccb-d09c-41de-9b89-5f99fcef91c4`]: crop steps 1 (crop core) and 2 (whole turned photo
  shown faded outside the frame) are uncommitted. Commit only after the owner says yes. Its `/clock-out` was held,
  because clock-out's git-commit step would commit without asking.
- native-parity step 3 (wiring crop into the app) is in progress. Step 4 (visible crop controls) needs the owner to
  check it in the running app; the owner judges visuals.
- core-denoise [`local_27f917d6-f580-4a4b-8b8d-da9ce27ad249`]: clocked out. Its commit `022e4ee` is on
  `claude/core-denoise-8fde4f`, one ahead of main, not pushed. Its archive was blocked by the auto-mode classifier
  and still needs doing.
- Archive pending for the coordinator session and native-parity, after their work is committed or parked.
- Main checkout has modified `docs/agents/core-card-backup.md`, `core-edit-model.md` and `tauri-app.md` from other
  sessions. Not committed by the coordinator; their owner session should commit or drop them.
