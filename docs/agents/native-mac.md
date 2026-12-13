# Native Mac front end (`mac/`, `rawflow serve`) and spikes

**Status: on `main` since Phase N1 (2026-12-13), spec `docs/v2/specs/S14-native-shell.md`.** A SwiftUI
app on macOS talks to the Rust core through a long-running `rawflow serve` child process. Tauri stays for
Windows and Linux ([tauri-app.md](tauri-app.md)). Direction is **native first**: the Mac app is brought up
to the Tauri app view by view (checklist `docs/v2/native-parity.md`, tag `native-parity` when done), then
new features land here first and Tauri catches up from `git log native-parity..main` (`docs/TODO.md`).
What N1 left out is listed in `docs/v2/N1-skipped.md`.

## Never do

- **No logic in Swift.** Swift holds layout, drawing and input only. A missing operation is a core
  function first, then a command in `crates/api` (which both front ends share), then Swift.
  `SourceRulesTests.swift` checks the sources for this.
- **Never hand-write a protocol type in Swift.** `mac/Sources/RawflowProtocol/Generated.swift` and
  `Commands.swift` are generated from the core's JSON Schema; a redeclared type or command name fails
  `s14_a12_no_redeclared_types_or_command_names` (`GeneratedTests.swift`).
- **Nothing else prints to stdout in serve.** Serve owns stdout for its protocol (see `Cmd::Serve` in
  `crates/cli/src/main.rs`); logs go to the log file.
- **The core never asks before freeing a card**: the Mac app must show its own confirmation
  ([core-card-backup.md](core-card-backup.md)).
- Copy the existing Tauri layouts; the owner judges each view in the real window, never an agent.

## How it fits together

| Path | Purpose |
|---|---|
| `crates/api/src/registry.rs` | The one command table both front ends dispatch through (`commands()`, `dispatch`) |
| `crates/api/src/serve/protocol.rs` | Wire types: JSON lines in on stdin, JSON lines out on stdout (feature `serve`) |
| `crates/api/src/serve/ring.rs` | Shared-memory frame ring for preview pixels (memmap2), so frames don't go over the pipe |
| `crates/api/src/serve/server.rs` | The serve loop: requests, events, jobs |
| `crates/api/src/serve/schema.rs` | JSON Schema of every wire type (feature `schema`) |
| `crates/cli/src/serve.rs` | `rawflow serve`: front door only (log, `AppState`, `api::serve::run`, exit code) |
| `crates/core/src/edit.rs` `panel()` | The edit panel's sections and controls, described by core so Swift doesn't decide them |
| `mac/Package.swift` | Targets `Rawflow` (app), `RawflowKit`, `RawflowProtocol`, `RawflowAtomic`; tests `RawflowKitTests` |
| `mac/Sources/RawflowKit/ServeClient.swift`, `ServeTransport.swift` | Starts and restarts serve, matches replies to requests |
| `mac/Sources/RawflowKit/FrameRing.swift` | Reads frames from the shared ring (atomics in `RawflowAtomic`) |
| `mac/Sources/Rawflow/` | The app: today only the Edit view (`EditView.swift`, `EditModel.swift`) plus chrome and focus |
| `mac/schema/rawflow.schema.json` | Generated schema, committed |
| `mac/tools/gen.sh` | Schema → Swift types (runs `rawflow serve --schema`, then quicktype via `mac/tools/`) |
| `mac/scripts/bundle.sh` | Builds `Rawflow.app` with the serve binary inside |
| `mac/scripts/run-temp.sh [data-dir]` | Runs that build from a temp copy, with the presets beside it, so macOS stops asking for Documents access after each rebuild |
| `mac/Tests/Fixtures/` | JSON the Rust side also checks (`crates/api/tests/mac_fixtures.rs`), so both decode the same bytes |

## Commands

```bash
cd mac && swift build -c release && swift test
mac/tools/gen.sh && git diff --exit-code mac/          # Swift types match the schema
cargo test -p rawflow-cli --features schema             # schema drift
cargo test -p rawflow-cli --test serve                  # serve end to end
cargo test -p rawflow-api --features serve,failpoints --test fp_serve -- --test-threads=1
```

`gen.sh` runs quicktype with `--no-install`, so run `npm install --prefix mac/tools` once first.

## Spikes

`spikes/` is a separate throwaway crate (own `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`), **not** a
workspace member. Binaries in `spikes/src/bin/` (`k1`, `k3`, `k6`, `k7_serve`, `clip`, `libraw`), the K7/K7b
Swift spikes in `spikes/k7-mac/`, results in `docs/spikes.md`. Don't import spike code into the product;
rewrite it in the core.
