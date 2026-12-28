# Core: card, backup, free card

The only code that can lose a photo. Read `docs/SPEC.md` §3c (free-card rule) before touching it.
Plans and measured traps: `docs/p4-plan.md`, `docs/p4-exit-check.md`.

## Never do

- **Never add a `--force`, `--yes` or any switch that skips verification.** There is no force switch,
  by design (SPEC §3c).
- **Never count size-only as verified.** Verification is by hash, per file.
- Never delete in one step. `rawflow free-card --plan` prints a plan id; `--apply <id>` re-checks
  everything and deletes only after a human confirmation. Non-interactive runs (agents, scripts) refuse
  unless the user turned on `free_card.allow_noninteractive` (`rawflow config`) themselves (SPEC §3c #4).
- **The core does not ask for confirmation; each surface does.** `freecard::apply` takes a plan and
  re-checks it, but has no "confirmed" argument. The CLI asks on the terminal (`confirm_typed` in
  `crates/cli/src/main.rs`, never true without a TTY); the app shows an alert dialog before
  `card_free_apply` (`crates/api/src/card.rs`). `rawflow serve` passes the call through, so the Mac app
  must show its own confirmation before calling it.
- `free-card` and `backup restore` have a plan and an apply step on the CLI; `backup` itself has none there (the app shows
  `trips::backup_trips_plan` first). Backup only copies and never deletes or overwrites, `card restore` and
  `backup restore` only add. Keep them additive, and keep a restore read-only towards the backup.
- `backup::rclone()` looks for `RAWFLOW_RCLONE`, then `rclone` on `PATH`, then `/opt/homebrew/bin` and
  `/usr/local/bin`. An app opened from Finder gets a PATH without Homebrew, so never rely on `PATH` alone.
- Never run backup tests against a real remote; tests back up to a local temp folder and point
  `RCLONE_CONFIG` at an empty file.

## Invariants

- `freecard.rs` is the **only operation that deletes**. `plan` lists exactly the card files that are
  backed up and verified. `apply` re-hashes each card file and re-verifies each remote copy, and deletes
  only if nothing changed since the plan.
- Backup goes to any rclone remote or a local folder; layout is flat `<dest>/<shoot>/<file>`, rejects in
  `rejects/`, videos in `videos/`. It is resumable: rclone skips existing files and verification decides.
- **rclone crypt trap** (measured, rclone 1.73.1): plain `rclone check` against a crypt remote prints
  "N hashes could not be checked" and still exits 0. So remotes without a hash use `cryptcheck`, and any
  "could not be checked" count fails the whole batch. Keep that check.
- A remote with no hash that is not crypt (Google Photos, rclone's iCloud, Mega) is refused by `pick_method` before
  anything is uploaded. iCloud Drive is its folder on the Mac (`Dest::Local`); macOS can move those files to the cloud only,
  so `freecard::only_copy` counts it as a cloud copy.
- `cloud.rs` signs in with `rclone config create` under a name that was free, and deletes only that name when it fails. Its stdout
  holds the token: never log or return it, and list accounts with `listremotes`, never `config dump`.
- `cloud::upload_album` (Google Photos) writes no `backups` or `backup_runs` row. An upload there is never a backup.
- Every backup of RAWs also writes `<dest>/<shoot>/layout/` (`manifest.tsv` + `files/`), to a folder too, so `card restore`
  can rebuild a card the camera can read. A folder destination never needs rclone. `card_root` is only a path, and another card
  can be mounted there: the layout is written only when a trip file on it has its import hash (`is_trips_card`), and in a folder a differing
  layout file is kept. An unreadable manifest is a failure, never rewritten.
- A destination that resolves to the source file is refused (`is_source`): the trip folder is in the photo folder, so backing up into the
  photo folder would call the only copy a backup.
- Edits and exports (S13 §3.9) go through `put_files`: a taken name with other content gets `-<8 hex>`, never an overwrite.
- The run log (`backup_runs` in `library.db`) is history; what may be freed is decided only by the trip index's `backups` rows.
  `backup::check` turns a damaged RAW's row back to unverified. It also marks every other run that lists the damaged copy, and never clears `damaged` while the destination is away. Unreachable is not damaged: `check` asks the destination again before
  it calls anything damaged.
- `RunFile.bad` notes what the last check found of one copy; absent = nothing, and a run without notes keeps its bytes. A damaged run
  without any note is from before them: `backup::photos` says `unknown`, never `matches`.
- An import says `Checked` for a photo only after its copy and its camera JPEG's were read back; `Already` means this run read nothing.
- `freecard::apply` writes `meta freed:<card path>`; `freecard::freed` reads it. Never infer "freed" from a missing file: the
  card may just be out.
- A photo the v2 library knows is a reject when the library says so; otherwise the v1 `cull` column
  holds (`backup.rs` `is_reject`).

- `Kind::Arw` is a photo's own file, whatever its format. The word is stored in saved plans: never rename it, add variants beside it.
- A photo imported under another name (its stem was taken) has that name in a backup too (`CardFile.name`). `freecard::precheck` then
  verifies the remote copy through the trip's copy, only when that has the plan's hash. `restore` finds a flat copy by the card file's name, so `backup_layout` also saves in `layout/files/`
  such a photo, and another trip's photo with the name of a copy of this trip (`tracked_on_card`).
- `backups` rows are keyed by card path. A path must stand for one file: `shoot::import_into` moves the old rows away
  (`Index::move_card_path`) before it adds another card's file at a known path; `note_video` does it for videos.
- A video has no copy in the trip: `CardFile.local` is the card file. When its name is taken in a backup it is stored as `hashed_name`, so read
  `backups.remote_path`, never rebuild it from `CardFile.name`. rclone copies and compares files of one name, so `backup::linked` gives
  it a folder with a link of the right name (`:local,copy_links=true:`, which follows links on the source side only: with `-L` a
  "copy" that is a link to the original would verify).
- A backup never replaces a file with other content, except the damaged copy of the same photo: only a file that was put there has a
  `backups` row, so do not write a row for a failed upload.
- `card::is_housekeeping` is what the import ignores in silence. Everything else it cannot import is counted in `left_out`. Never match a
  whole folder there: photos in it would be hidden, and the user formats the card.

## Files

| Path | Purpose |
|---|---|
| `crates/core/src/backup.rs` | `plan` and `run`: rclone backup, hash-verified per file |
| `crates/core/src/backup/runs.rs` | `put_files`, `runs`, `check`, `restore_plan`, `restore_apply` |
| `crates/core/src/trips/flow.rs` | `backup_trips` (RAWs, edits, exports, one run row per trip) and `status` |
| `crates/core/src/cloud.rs` | Cloud accounts, sign-in, iCloud Drive's folder, Google Photos albums |
| `crates/core/src/freecard.rs` | Free the card: `plan`, `load`, `apply`, `freed` |
| `crates/core/src/card.rs` | `restore`: rebuild a card's layout from a backup; `is_housekeeping` |
| `crates/core/src/trips.rs` | Card import trip by trip ([core-library.md](core-library.md)) |
| `crates/api/src/card.rs` | Card commands of both front ends; forwards to these functions |

CLI: `rawflow backup [runs|check|restore]`, `rawflow free-card`, `rawflow card restore`; flags and exit codes in `docs/cli.md`
(exit 4 = refused as unsafe).

## Tests

`cargo test` needs `rclone` on `PATH`. Without it the backup tests skip locally, but on CI (`CI` set) a
missing rclone panics.

```bash
cargo test -p rawflow-core --test backup
cargo test -p rawflow-core --test card
cargo test -p rawflow-core --test cloud    # a fake rclone, no network
cargo test -p rawflow-core --test card_flow
cargo test -p rawflow-core --features failpoints --test trip_flow   # status, parts, run log, restore
cargo test -p rawflow-app --test card     # app card commands, fake card in a temp folder
```

`scripts/restore-card.sh` is the shell prototype of `card restore` (SPEC §3c).
