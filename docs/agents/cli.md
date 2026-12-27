# CLI (`crates/cli`)

The `rawflow` binary. The user-facing reference (JSON shape, exit codes, global options, where files live,
every command) is `docs/cli.md`; read that, this file does not repeat it.

## Invariants

- **Thin wrapper.** `crates/cli/src/main.rs` parses arguments (clap), calls a `rawflow_core` function and
  prints the result. No rule, check or calculation lives here that the core lacks. A new operation is a
  core function first, then a CLI command, then an app command.
- **`--json` prints exactly one JSON object on stdout**: `{"schema":1,"command":…,"ok":…}`. Logs and
  progress go to stderr, never stdout.
- Within `schema: 1` fields are only added. Renaming or removing a field bumps `schema`.
- Exit codes are part of the contract: 0 ok, 1 error, 2 bad usage, 3 partial failure, 4 refused as unsafe.
  Map a new error to one of these; don't invent a new code without updating `docs/cli.md`.
- `free-card --apply` asks a person at a terminal. Never add a flag that skips that or skips
  verification ([core-card-backup.md](core-card-backup.md)).
- The CLI never turns on the `ts` feature (that is the app's), and builds with or without `clip`.
- **`rawflow serve` is the exception to the JSON rule**: it owns stdin/stdout for the S14 protocol and
  runs before the normal dispatch. All its rules live in `crates/api/src/serve/`; `serve.rs` is only the
  front door ([native-mac.md](native-mac.md)). Feature `schema` adds `serve --schema <path>`.
- `edit retouch <id> add|remove|clear|list` edits the spot list; `edit set` does not take it. `add --kind heal` without a source
  decodes the photo to pick one (`Engine::retouch_source_path`), so it needs the file on disk.
- `edit local <id> …` is one `edit::local_edit` per command (`set`: per key); `add` decodes the photo to place the shape (`Engine::local_new_path`).
- `backup` runs a backup by itself and has the subcommands `runs`, `check`, `restore` (clap `args_conflicts_with_subcommands`): a flag
  added to the plain form must not become required for them.
- `versions …` takes slots (the numbers `versions list` prints), not names; each command is one `Library::version_*` call.

## Files

| Path | Purpose |
|---|---|
| `crates/cli/src/main.rs` | Every command: clap types (`Cmd` and one `*Cmd` enum per group), handlers, JSON output |
| `crates/cli/src/serve.rs` | `rawflow serve`: log, `AppState`, `api::serve::run`, exit code |
| `crates/cli/src/review.html` | Page used by `rawflow review` |
| `crates/cli/tests/cli.rs` | Runs the built binary against a temp `RAWFLOW_DATA_DIR`, `RAWFLOW_CACHE_DIR` and `HOME`, and compares with direct core calls |
| `crates/cli/tests/serve.rs`, `schema.rs`, `deps.rs` | Serve end to end, schema drift, no generator pulled into a default build |
| `docs/cli.md` | User reference |

Top-level commands (from `Cmd` in `main.rs`): `import`, `status`, `edit`, `render`, `export`, `photo`, `info`, `versions`,
`library`, `look`, `presets`, `review`, `cull`, `backup`, `free-card`, `card`, `config`, `models`, `trips`,
`serve`.

## Commands

```bash
cargo run -q -p rawflow-cli -- --help
cargo run -q -p rawflow-cli -- presets validate presets   # CI gate
cargo test -p rawflow-cli
```

When adding a command: add the core function and its test first, then the clap variant and handler,
then a case in `crates/cli/tests/cli.rs`, then document it in `docs/cli.md`.
