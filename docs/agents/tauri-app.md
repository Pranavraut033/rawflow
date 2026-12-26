# Tauri app (`app/`)

The desktop app: a Tauri 2 shell (`app/src-tauri`, crate `rawflow-app`) around the shared command layer
`crates/api` (`rawflow-api`, which `rawflow serve` also uses), and a React + TypeScript web UI (`app/src`, Vite, Tailwind). Specs: S09 (app shell), S10 (views), S12 (guidance
text). App rules: `docs/ENGINEERING.md` §3. UI tokens and accessibility: `design/HANDOVER.md`.

On macOS the native SwiftUI app is the primary front end (native first, see [native-mac.md](native-mac.md));
Tauri stays for Windows and Linux and catches up from `git log native-parity..main`.
**Windows does not build today:** `crates/api` (serve's shared-memory ring) uses `std::os::unix` and
`DirBuilder::mode`, so `rawflow-api`, and with it the CLI and this app, fail to compile on
`x86_64-pc-windows-msvc` (release dry run 2026-12-20). Gate that code on `cfg(unix)` before claiming Windows.

## Never do

- **No logic in the shell or the UI.** A command passes its request to a core function and returns the
  result; it decides nothing except which `library_changed` event to send. The UI holds view state only
  and re-reads after each command.
- **No `invoke` and no command-name string in `app/src` outside `app/src/bindings/`.** `npm run lint`
  enforces it (`app/scripts/check-commands.mjs`, S09-A3). Views call the typed wrappers.
- **Never hand-edit `app/src/bindings/`.** It is generated from the Rust types by `ts-rs`.
- No blocking work on the main thread or an async worker: every command runs inside `blocking(...)`
  (`app/src-tauri/src/registry.rs`, on Tauri's blocking pool); long work is a job with progress and cancel.
- **`crates/api` stays Tauri-free** (`rawflow serve` links it). Anything that needs `tauri::` lives in
  `app/src-tauri`.
- Colours only from `design/themes.json` tokens. No view is built without the owner's OK on a wireframe,
  and visual results are judged by the owner, never by an agent.

## How a command is wired

1. Core function in `crates/core` (with its test).
2. Plain function in `crates/api/src/commands.rs` (or `crates/api/src/card.rs` for the v1 card commands).
   Plain functions take no window, so tests call them with a temp library and a recording `Emit`.
3. One entry in the command table in `crates/api/src/registry.rs`. That one table feeds the
   `#[tauri::command]` wrappers and `invoke_handler` (`app/src-tauri/src/registry.rs`), the TypeScript
   generator, `rawflow serve`'s dispatch and the JSON Schema for the Mac app, so they cannot drift.
   After adding one, also run `mac/tools/gen.sh` ([native-mac.md](native-mac.md)). Every wrapper takes one `req` JSON argument: a request that
   does not deserialise is `E_IPC_ARG`; a panic is `E_INTERNAL`.
4. Regenerate bindings: `npm run bindings`. `npm run bindings:check` fails if they are stale.
   A new field on an existing request, even `#[serde(default)]`, still breaks Rust struct literals in
   `app/src-tauri/tests/` and the TS literals in `app/src/**/*.test.tsx`; grep for the type name and fix them.
5. Call the generated wrapper from the view through `app/src/ipc/client.ts`.
6. Tests that list every command or job fail until you add the new one:
   - `crates/api/tests/fixtures/registry.json`, in the same order as the table (S14-A15);
   - `BUILT` in `app/src-tauri/tests/commands.rs`, and `want_jobs` for a job;
   - for a new `JobKind`, the `JobKind::ALL.len()` count in `s09_a3_…`;
   - a row in the S09 §3.1 table, which a test reads;
   - the imports of any new return type in both `registry.rs` files.

Core types that cross IPC derive `ts_rs::TS` behind `#[cfg_attr(feature = "ts", ...)]`; the app turns `ts`
on, the CLI never does.

## Files

| Path | Purpose |
|---|---|
| `crates/api/src/commands.rs` | Plain command functions and `AppState` |
| `crates/api/src/card.rs` | v1 card commands (import, cull, backup, free card, trips) |
| `crates/api/src/models.rs` | The optional model downloads (list, fetch job, remove) |
| `crates/api/src/registry.rs` | The one command table (`commands()`, `dispatch`) |
| `crates/api/src/jobs.rs` | `JobTable`, single-flight jobs, pool slots, throttled progress, `Emit` |
| `crates/api/src/error.rs` | `IpcError`, error-code registry, panic boundary |
| `crates/api/src/log.rs` | Rotating log in `<data_dir>/logs/`; every line scrubbed of paths |
| `app/src-tauri/src/lib.rs` | App setup, window, asset protocol (serves only `<cache_dir>/thumbs/`); re-exports `api` modules |
| `app/src-tauri/src/registry.rs` | Tauri wrappers over the api table, and `blocking` |
| `app/src-tauri/src/bindings.rs` | TypeScript generation into `app/src/bindings/` |
| `app/src-tauri/src/menu.rs` | Native menu built from `app/src/keys.json` |
| `app/src-tauri/capabilities/default.json` | Tauri permissions |
| `app/src/bindings/` | Generated types, `commands.ts`, `runtime.ts` (do not edit) |
| `app/src/ipc/client.ts` | What views talk to: typed commands, events |
| `app/src/ipc/frame.ts` | Raw preview frame: 32-byte LE header + RGBA8; drops stale frames |
| `app/src/ipc/previewOpen.ts` | One preview open in flight per view, latest wins |
| `app/src/ipc/mock.ts` | Typed mock of the bindings for Vitest |
| `app/src/state/` | App state (`app.tsx`), edit doc helpers, jobs, selection, help line |
| `app/src/views/` | `Start`, `Library`, `Edit`, `Presets`, `Export`, `Card`, `Settings` and their parts |
| `app/src/text/en.json` | All UI text (S12); core's `auto.*` keys must match (`crates/core/tests/guidance_text.rs`) |
| `app/src/keys.json` | Keyboard shortcuts and menu rows |
| `app/src/theme.css` | Theme tokens in CSS |

## Commands

Run from `app/`:

```bash
npm run tauri dev        # the app, with Vite on localhost:5173
npm test                 # vitest
npm run typecheck
npm run lint             # check-commands + eslint
npm run bindings         # regenerate app/src/bindings/
npm run bindings:check
```

From the repo root:

```bash
cargo test -p rawflow-app
cargo test -p rawflow-api
cargo test -p rawflow-app --features failpoints --test fp_commands -- --test-threads=1
python3 design/check_contrast.py   # theme contrast gate
```

CI (`.github/workflows/ci.yml`) runs `cargo test` for the workspace, which includes `rawflow-app`, but
does not run `npm test`, `npm run lint` or the contrast check: run them yourself.
