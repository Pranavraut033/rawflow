# rawflow v2 — Phase 4 plan (Library + workflow screens; Opus planner, lean run, 2026-12-09)

Scope: BLUEPRINT §5 row 4 and S11 §3.3 Phase 4 rows. `cases_dry_run_phase4` listed **64 unhomed** at start (S04 56,
S09-A41, S10 A6, A7, A9, A33, A49, A50, A52). S09-A1/A3 also start demanding the six `card_*` commands and the four card
job kinds once `exited_phase` is 4 (S09 §3.1 "v1 (Phase 4)"). Exit criteria: S04 cases pass; free-card refusal tests
still pass; a 300/1,000-photo folder scrolls smoothly (frame time recorded by the owner, S10-A41 → checklist Part C).
Builds use `CARGO_TARGET_DIR=/Volumes/ExtSSD/rawflow/target/p4-<cluster>`, `TMPDIR=/Volumes/ExtSSD/rawflow/tmp`.

## What already exists (built in Phases 1–3 as far as their cases needed)

`Library::add_folder` (no merge), `folders`, `scan`, `hash_pending` (one transaction per file), `ensure_hashed`,
`query`, `thumbnail` (base only), `set_rating`, `set_flag(s)`, `export_state`; failpoints `scan.after_row`,
`hash_pending.*`; app commands for all of these; `card_files` already reads the library reject flag (S01-A37). The
`p1_*` tests in `crates/core/tests/library.rs` cover much of S04 but carry no case ids. The Library view is the Phase 1
grid with Phase 3 states. Not built: `remove_folder`, the parent merge, schema migrations, `edited` thumbnails, the
2 GiB cap, `swap_key`, `library remove`, every `card_*` command, the Card screens.

## Hard calls (logged in STATE "Decided by default" 90 on)

- **90 Card screens wait for the owner's OK** on `design/wireframes/v2-card.html` (drawn 2026-12-09). The core and the
  six commands are built regardless; only U2's screens wait.
- **91 A card is a folder the person chooses** (dialog). No automatic card detection.
- **92 An imported shoot shows in Library**: the `card_import` job runs `shoot::import`, then `add_folder` on the shoot's
  working copy (`cache_dir()/<shoot>`) and `scan`. If that folder is inside an added folder, the enclosing folder is
  scanned instead.
- **93 v1 logic in the CLI moves to the core first**: `cull::suggest` (the parallel measure + decide + store loop),
  `shoot::default_name` (today `default_shoot_name` in the CLI), `backup::plan`, `freecard::only_copy` (the
  "only copy" remotes). The CLI calls them and prints the same JSON as before.
- **94 Back up plan**: `card_backup_plan` returns what would be copied (files, bytes, rejects and videos left out,
  already verified) and writes nothing; `card_backup_apply` takes the same arguments. Destination: a local folder or a
  typed rclone remote name. The remote list and cloud sign-in wait for sync (Phase 6).
- **95 Free card confirmation**: in the app the person's confirmation is the alert dialog (focus on Cancel, Enter
  never deletes), replacing v1's typed "yes" at a terminal. `card_free_apply(plan_id)` runs load → precheck → apply as
  the CLI; a changed card refuses and deletes nothing. The only-copy warning shows in the dialog every time.
- **96 Suggested rejects** (smart list and Cull review) = the last `card_cull` result of this run, in UI memory, keyed by
  BLAKE3 (= library hash). Confirm sets `reject` through `library_set_flag` per photo.
- **97 Which shoot**: the Card screen works on the shoot imported in this run, else the newest shoot.
- **98 Schema migrations**: the real schema stays at version 1. The runner (backup by `VACUUM INTO`, keep two newest,
  one transaction per step) is tested with test-only scripts through a `failpoints`-gated entry.
- **99 One selection**: Library and the Edit filmstrip share one app-wide selection (replaces entry 89's Edit-only set);
  Library's "Export…" exports the selection, else the photos shown (revises entry 77).
- **100 Filter chips carry no counts** (S10 §2.7.2 over the wireframe, which shows counts).
- **101 `swap_key`** is a core function (S04-A12/A46 tests) and the same rule in the app's selection state, tested with
  the same cases.
- **102 `edited` thumbnails**: `thumbnail(Hash, Edited)` renders on demand when the file is missing; the app asks for it
  in the background after `library_changed`. A RAW with no embedded preview gets its `base` from a half-size decode
  inside `thumbnail` (the UI shows the neutral tile while the call runs).
- **103 Card command tests** run in their own test binary with `RAWFLOW_DATA_DIR` and `RAWFLOW_CACHE_DIR` pointed at a
  temp dir before the first call, a fake card folder, and only a local destination or a fake rclone (`RAWFLOW_RCLONE`).

## Clusters

| Id | Tier | Owns (only these) | Cases | Depends |
|---|---|---|---|---|
| L1 library core | sonnet + reviewer | `crates/core/src/library.rs`, `failpoint.rs`, `tests/library.rs`, `tests/fp_library.rs` (new) | S04-A1–A57 (core) | — |
| C1 card core | sonnet + reviewer | `crates/core/src/{cull,shoot,backup,freecard}.rs`, `crates/cli/src/main.rs`, `crates/cli/tests/cli.rs`, `crates/core/tests/card_flow.rs` (new) | entries 92–95 core halves; v1 refusal tests keep passing | — |
| U1 Library view | sonnet | `app/src/views/Library.tsx`, `Library.test.tsx`, `app/src/views/library/**`, `app/src/state/app.tsx`, `app/src/state/selection.ts` (+test), `app/src/views/Edit.tsx` and `edit/Filmstrip.tsx` (selection wiring only), `app/src/views/Export.tsx` (selection scope only), `app/src/ipc/mock.ts`, `app/src/App.test.tsx`, `app/src/text/en.json` (`library.*` keys) | S10-A6, A7, A9, A33, A41 (component), A49, A50, A52 | — |
| A1 app commands | sonnet + reviewer | `app/src-tauri/**`, `app/src/bindings/**` | S09-A41, `library_remove_folder`, six `card_*`, four card job kinds, S09-A1/A3 at Phase 4 | L1, C1 |
| U2 Card screens | sonnet | `app/src/views/Card.tsx`, `app/src/views/card/**`, `Card.test.tsx`, `app/src/App.tsx`, folder-remove menu in `app/src/views/library/Folders.tsx`, `app/src/text/en.json` (`card.*`) | S10 §2.7.8 states | A1, U1, owner OK |
| O orchestrator | — | `library remove` CLI line, `cases.rs` rename, STATE, checklist, sheets | S04-A58 clause | L1, C1 |

At most 3 workers at once: L1, C1, U1 → A1 → U2. No new dependency planned; `Cargo.toml`, `Cargo.lock`,
`app/package.json` change only through the orchestrator. Library schema: unchanged (`schema_version` 1).

## Checks

Rust clusters: fmt; clippy default, `--no-default-features`, `-p rawflow-core --features failpoints,ts` (`-D warnings`);
the no-panic lints on touched v2 modules; the cluster's tests (failpoint tests with `--test-threads=1`).
App clusters: `cd app && npm run typecheck && npm run lint && npm test` (A1 also `bindings:check` and the
`rawflow-app` tests).

## Exit

`tools/phase-gates.sh 4` (logs `/Volumes/ExtSSD/rawflow/p4-gates/`), `cases_dry_run_phase4` = 0 unhomed, then SAFE POINT
steps (a)–(g). S10-A41's 1,000-photo scroll gate is an owner task (checklist Part C).
