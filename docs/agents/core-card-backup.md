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
- On the CLI only `free-card` has `--plan`/`--apply`. `backup::plan` exists as a core function (the app
  shows it before a backup), but backup only copies (`rclone copy`) and never deletes, and
  `card restore` only adds. Keep them additive.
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
- Every backup also writes `<remote>/<shoot>/layout/` (`manifest.tsv` + `files/`) so `card restore` can
  rebuild a card the camera can read.
- A photo the v2 library knows is a reject when the library says so; otherwise the v1 `cull` column
  holds (`backup.rs` `is_reject`).

## Files

| Path | Purpose |
|---|---|
| `crates/core/src/backup.rs` | `plan` and `run`: rclone backup, hash-verified per file |
| `crates/core/src/freecard.rs` | Free the card: `plan`, `load`, `apply` |
| `crates/core/src/card.rs` | `restore`: rebuild a card's layout from a backup |
| `crates/core/src/trips.rs` | Card import trip by trip ([core-library.md](core-library.md)) |
| `crates/api/src/card.rs` | Card commands of both front ends; forwards to these functions |

CLI: `rawflow backup`, `rawflow free-card`, `rawflow card restore`; flags and exit codes in `docs/cli.md`
(exit 4 = refused as unsafe).

## Tests

`cargo test` needs `rclone` on `PATH`. Without it the backup tests skip locally, but on CI (`CI` set) a
missing rclone panics.

```bash
cargo test -p rawflow-core --test backup
cargo test -p rawflow-core --test card
cargo test -p rawflow-core --test card_flow
cargo test -p rawflow-app --test card     # app card commands, fake card in a temp folder
```

`scripts/restore-card.sh` is the shell prototype of `card restore` (SPEC §3c).
