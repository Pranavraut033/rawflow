# TODO

Small leftovers and known issues. Owner tasks (manual checks, real-window reviews) live in
`docs/v2/STATE.md` § "Owner tasks the run cannot do", not here. Remove an item when it is done.

## Direction: native first (2026-12-13)

1. The SwiftUI app (`mac/`) reached the Tauri app on tag `native-parity`. New features go into the native app only.
2. Tauri catches up later from `git log native-parity..main`. No separate change list.
3. Not yet seen in a running app: crop corners, ratio lock, level joystick, Card, Export, Settings, Presets,
   Close-ups, photo notes, Cloud accounts (Settings), cloud places in Back up, the Google Photos album in Export, the Details tab, straighten's kept frame, Reset and the Edit gaps (paste picker, batch Auto, `\` hold). One real-window pass covers them.

## Left from the calmer app (S15, 2026-12-28)

- Import: a photo whose picture was not loaded before the card came out shows a dark frame. The import's file steps need the copy's path.
- Back up: the large photo is the 512 px thumbnail, holding one curled pair copies every missing file, and pairs change only when the backup ends.
- Past backups do not keep the names of the files that failed, so later those pairs say "Not checked yet".
- Auto's badges ask the engine five times after each saved edit; one `edit_auto_replaces` for all scopes would do.
- `show_backup` and `import_style` changed from the CLI show in an open app only after a restart.
- The plain lasso is in the core and the CLI (`edit local <photo> lasso`). The Mac app lists such a mask but has no tool to draw one.

## Ideas for later

- Expand image (owner, 2026-12-15): make the canvas bigger than the photo and fill the new area, for example the
  corners a straighten cuts off. Open: how to fill (plain, mirrored edge, or an AI model whose licence we can ship).

## Cloud accounts (2026-12-25), waiting on the owner

- Google is retiring the OAuth client rclone shares (its docs: during 2026). Make our own (Desktop app; `drive.file` and the
  Photos Library API) and build with `RAWFLOW_GOOGLE_CLIENT_ID` and `RAWFLOW_GOOGLE_CLIENT_SECRET`.
- No provider has been signed in to for real: tests use a fake rclone. Try each once, OneDrive with spike K4.

## Tests

- The Tauri screen tests (`npx vitest run` in `app/`) fail at random, most often `Card.test.tsx` and `Presets.test.tsx`
  ("Unable to find role=heading"): a different 0 to 3 of 267 each run, seen 2026-12-29 and also before the S15 merge.
- The cli `s06_a50` reads a QR image under the app's 5 s `QR_DEADLINE`, so it can fail with `E_QR_NOT_FOUND`
  when the machine is loaded.
- A 108 MP photo needs a 1.3 GB decode, but the preview budget (3/32 of RAM, at least 1 GiB; `mem::limits_for`)
  is smaller than that below about 13 GiB of RAM, so an 8 GB Mac refuses to preview it (`E_PREVIEW_MEMORY`).

## Code

- Library's "Suggested rejects" list (trip rows, cull list and batch reject moved to core 2026-12-18;
  the Tauri app still computes them in TS: switch it to `card_trips_rows`/`card_trips_merge`/`library_set_flags`).
- Crop: `canSwap` and the lock ratio are guessed in Swift; have the core return them with the crop frame.
- Tauri's flip (`app/src/views/edit/session.ts`) sets the flag but doesn't mirror the crop. Call the core's `edit_flip`, as
  the Mac app does.
- Close-ups share the main preview lane (gated). A separate view lane in serve would stop a superseded render.
- No unit tests for the crop lock in `mac/`.
- Paste with Masks ticked does not turn the shapes: a sky or gradient copied from a landscape photo comes in from the side on a
  portrait one (EXIF 6 or 8). `workflow::paste_batch` gets no orientation of the copied photo; retouch spots have the same.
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

- The old Svelte desktop shell is kept as tag `archive/desktop-shell` (its native menu and window-state ideas).

## Waiting on the owner (coordination, logged 2026-12-20)

- Archive pending for the coordinator session and native-parity, after their work is committed or parked.
