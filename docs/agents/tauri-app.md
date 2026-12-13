# Tauri app (`app/`)

The desktop app: a Tauri 2 shell (`app/src-tauri`, crate `rawflow-app`) around `rawflow-core`, and a
React + TypeScript web UI (`app/src`, Vite, Tailwind). Specs: S09 (app shell), S10 (views), S12 (guidance
text). App rules: `docs/ENGINEERING.md` §3. UI tokens and accessibility: `design/HANDOVER.md`.

On macOS a native SwiftUI front end is being explored; see [native-mac.md](native-mac.md). Tauri stays
for Windows and Linux.

## Never do

- **No logic in the shell or the UI.** A command passes its request to a core function and returns the
  result; it decides nothing except which `library_changed` event to send. The UI holds view state only
  and re-reads after each command.
- **No `invoke` and no command-name string in `app/src` outside `app/src/bindings/`.** `npm run lint`
  enforces it (`app/scripts/check-commands.mjs`, S09-A3). Views call the typed wrappers.
- **Never hand-edit `app/src/bindings/`.** It is generated from the Rust types by `ts-rs`.
- No blocking work on the main thread: quick commands are `#[tauri::command(async)]`, long work is a job
  with progress and cancel.
- Colours only from `design/themes.json` tokens. No view is built without the owner's OK on a wireframe,
  and visual results are judged by the owner, never by an agent.

## How a command is wired

1. Core function in `crates/core` (with its test).
2. Plain function in `app/src-tauri/src/commands.rs` (or `card.rs` for the v1 card commands). Plain
   functions take no window, so tests call them with a temp library and a recording `Emit`.
3. One line in the `registry!` list in `app/src-tauri/src/registry.rs`. That one table expands to the
   `#[tauri::command]` wrappers, the `invoke_handler` and the list the TypeScript generator reads, so
   registration and bindings cannot drift. Every wrapper takes one `req` JSON argument: a request that
   does not deserialise is `E_IPC_ARG`; a panic is `E_INTERNAL`.
4. Regenerate bindings: `npm run bindings`. `npm run bindings:check` fails if they are stale.
5. Call the generated wrapper from the view through `app/src/ipc/client.ts`.

Core types that cross IPC derive `ts_rs::TS` behind `#[cfg_attr(feature = "ts", ...)]`; the app turns `ts`
on, the CLI never does.

## Files

| Path | Purpose |
|---|---|
| `app/src-tauri/src/lib.rs` | App setup, window, asset protocol (serves only `<cache_dir>/thumbs/`) |
| `app/src-tauri/src/commands.rs` | Plain command functions and `AppState` |
| `app/src-tauri/src/card.rs` | v1 card commands (import, cull, backup, free card, trips) |
| `app/src-tauri/src/registry.rs` | The one command table (`registry!`) |
| `app/src-tauri/src/jobs.rs` | `JobTable`, single-flight jobs, throttled progress, `Emit` |
| `app/src-tauri/src/error.rs` | `IpcError`, error-code registry, panic boundary |
| `app/src-tauri/src/bindings.rs` | TypeScript generation into `app/src/bindings/` |
| `app/src-tauri/src/menu.rs` | Native menu built from `app/src/keys.json` |
| `app/src-tauri/src/log.rs` | Rotating log in `<data_dir>/logs/`; every line scrubbed of paths |
| `app/src-tauri/capabilities/default.json` | Tauri permissions |
| `app/src/bindings/` | Generated types, `commands.ts`, `runtime.ts` (do not edit) |
| `app/src/ipc/client.ts` | What views talk to: typed commands, events |
| `app/src/ipc/frame.ts` | Raw preview frame: 32-byte LE header + RGBA8; drops stale frames |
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
cargo test -p rawflow-app --features failpoints --test fp_commands -- --test-threads=1
python3 design/check_contrast.py   # theme contrast gate
```

CI (`.github/workflows/ci.yml`) runs `cargo test` for the workspace, which includes `rawflow-app`, but
does not run `npm test`, `npm run lint` or the contrast check: run them yourself.
