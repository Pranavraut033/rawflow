# Native Mac front end (`mac/`, `rawflow serve`) and spikes

**Status: on `main` since Phase N1 (2026-12-13), spec `docs/v2/specs/S14-native-shell.md`.** A SwiftUI
app on macOS talks to the Rust core through a long-running `rawflow serve` child process. Tauri stays for
Windows and Linux ([tauri-app.md](tauri-app.md)). Direction is **native first**: the Mac app reached the Tauri app
at tag `native-parity`; new features land here first and Tauri catches up from `git log native-parity..main` (`docs/TODO.md`).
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
- Views that Tauri also has follow its layout, except Edit, which follows S15 §3.1. Close-ups, Photo notes and Details
  are Mac only so far. The owner judges each view in the real window, never an agent.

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
| `mac/Sources/Rawflow/AppModel.swift`, `Shell.swift` | State above every view (serve client, its one event loop, start-up, job tray) and the window around them |
| `mac/Sources/Rawflow/AppModel+<View>.swift`, `<View>View.swift` | One pair per view: state and serve calls, then layout (Library, Card, Export, Presets, Settings) |
| `mac/Sources/Rawflow/EditModel.swift`, `EditModel+*.swift`, `EditView.swift` | The Edit view. `EditModel.swift` holds the state and load, render and commit; each topic is an extension file. The view's parts are their own files (`CanvasView`, `FilmstripView`, `ToolColumn`, `EditBar` (Edit's part of the toolbar), `PanelView`, `SectionView`, `PanelRows`, `PanelKeys`, `HistogramPanel`, `HistoryPanel`, `LookPanel`, `Composites`, `CurveEditor`, `CropOverlay`, `RetouchTool`, `MasksTool`, `LevelJoystick`, `CloseUps`, `PhotoNotes`, `DetailsPanel`, `PasteSheet`) |
| `mac/Sources/Rawflow/AppModel+Cloud.swift`, `CloudViews.swift` | Cloud accounts and the Google Photos upload after an export (`CloudModel`), shown in Settings, Back up and Export |
| `mac/Sources/Rawflow/AppModel+Extras.swift`, `ExtrasViews.swift` | Settings › Extras: the optional model downloads (`ExtrasModel`, kept by `AppModel` so a download outlives the view) |
| `mac/Sources/Rawflow/Chrome.swift` | The one file where glass and material appear (S14 §2.12) |
| `mac/Sources/RawflowKit/` | View-free state machines and input maths, so tests run them without a window: `KeyRouter`, `Selection`, `Schedule`, `NudgeQueue`, `UndoStack`, `EditEpoch`, `FineInput`, `ViewMath`, `CropLayout`, `RetouchLayout`, `MaskLayout`, `VersionTabs` |
| `mac/schema/rawflow.schema.json` | Generated schema, committed |
| `mac/tools/gen.sh` | Schema → Swift types (runs `rawflow serve --schema`, then quicktype via `mac/tools/`) |
| `mac/scripts/bundle.sh` | Builds `Rawflow.app` with the serve binary inside |
| `mac/scripts/run-temp.sh [data-dir]` | Runs that build from a temp copy, with the presets beside it, so macOS stops asking for Documents access after each rebuild |
| `mac/Tests/Fixtures/` | JSON the Rust side also checks (`crates/api/tests/mac_fixtures.rs`), so both decode the same bytes |

## Gotchas

- **`DocPath.get(doc, "geometry")` is always nil.** A path without a dot reads the document's top level (`strength`,
  `preset`); ops live in the `ops` array, so name a field: `geometry.rotate`. A cache key built from the bare op name
  never changes, so its value is fetched once and goes stale without an error. For the crop space use `DocPath.geometryKey`.
- **Save before undo, redo, reset or restore.** A slider move waits before it is stored, and the core only sees stored
  edits. `EditModel.history(step:said:)` runs `flush()` first; new whole-edit commands must too.
- **A restored library starts every model anew** (`AppModel.forgetLibrary`, then `openUp`). New state in `AppModel` that comes from the
  library must be cleared there; a view that keeps an `EditModel` outside the shell must read `app.edit` in its body.
- **Check the photo again after an `await`.** The owner may have moved on: compare `self.hash` with the hash you started
  with before applying a reply.
- **The app needs the macOS 26 SDK (Xcode 26) to build**, though it runs on macOS 15: `Chrome.swift` uses
  `ToolbarSpacer` and the glass button styles behind `#available(macOS 26, *)`, and Xcode 16 fails with "cannot find in scope". In CI
  that means the `macos-26` runner (`release.yml`).
- **Never pipe `bundle.sh` (`| tail`) before `run-temp.sh`.** The pipe hides a failed build and the old app opens as if it
  were new. Chain them with `&&`.
- **A merge does not update the app.** `mac/build/Rawflow.app` is ignored by git and stays as old as its last `bundle.sh`. After
  merging Mac work into `main`, run `mac/scripts/bundle.sh` there before saying the feature is in the app. A new tool "missing" from
  the app: check the date of `Contents/MacOS/RawflowApp` first.
- **`run-temp.sh` isolates the library, not the photos.** Edits go to the temp data folder, but Import still copies to the real folder
  shown beside "Into:" (`~/Pictures/rawflow` by default). `mac/build/Rawflow.app` opened directly uses the real library.
- **A single `Window` scene gets no File menu.** `CommandGroup`s aimed at it never show, and their shortcuts are dead.
  `CommandMenu("File")` in `RawflowApp.swift` supplies it (it sits after View).
- **Defaults are in the schema.** Changing a `Default` or `#[serde(default)]` value in the core needs `mac/tools/gen.sh` too, not only a new field.

## A trip's flow

`FlowModel` (`AppModel+Flow.swift`) keeps the last `library_trip_status` per trip and opens a step; `TripFlow.swift` (kit) turns a
status into marks and button words; `TripBar` (`KitFlow.swift`) shows it in Library, Card and Back up.

- **A request with neither folder nor trip means the newest trip**, so with "All folders" open there is no bar.
- **`flow.changed()` after anything that moves a trip on**, `changedSoon()` for bursts (a status reads the whole trip). Every
  job's end does it already. `runJob` marks it stale before the result shows, so `flow.fresh` never offers the step just done.
- **The chips in the folder list** come from `AppModel.trips` (`library_trips` with each status), the bar from `library_trip_status`. The
  sidebar reads the list again when `flow.turn` moved on (`tripsTurn`); set it only through `loadTrips()`, which drops late answers.
- **Backups reads its list on `flow.turn` too**, so it follows every job and window focus.
- **`edited` counts auto looks**, so the bar shows no count on Edit until the core is past it.
- **Backing up and clearing the card are hidden by default** (setting `show_backup`). Ask `app.backingUpShown`, which is also true while one of
  them runs; `flow.status` and `flow.fresh` then already skip those steps (`TripStatus.withoutBackingUp`). `AppModel.trips` holds the core's own status: pass it through `app.seen`.
- **The import film** (`ImportReel`, `ImportFilm`) is `card_photos` plus `JobProgress.files`. Only `.checked` and `.already` are drawn clear; `CardPhoto.already` is an estimate. The job's
  result can arrive before its last news, so nothing is settled at the end.
- **Card, Free card and Back up act on one trip** (`CardModel.trip`, `BackUpModel.trip`); neither changes it while a job runs. A change of trip clears every choice that deletes (`freeRejects`) and drops a free plan still on its way.

## Crop tool

`EditModel+Crop.swift` holds the state and serve calls, `CropOverlay.swift` draws it. Behaviour: S10 §2.7.3.

- **It has its own undo.** `cropSteps` is an `UndoStack` (kit; also behind Library's undo of ratings and flags) of `CropStep`s; `undo()`
  and `redo()` go there while `cropping`, never to the library. `noteCropStep()` closes a step, so call it before a new change.
- **`cropEntry` is the document as the library has it.** Closing the tool commits once if the result differs. Any other edit
  that lands under the open tool is saved at once, without the crop (`savedDoc`).
- **Commits go one after the other** through `commitTask`. Send another command's own commit with `inTurn`.

## Retouch tool

`RetouchTool.swift` draws the rings and the panel, `EditModel` ("MARK: Retouch") holds the state and serve calls, and
`RetouchLayout.swift` has the maths. Behaviour: S10 §2.7.3.

- **It commits as it goes, Crop does not.** `sendCommit` leaves the crop out while the tool is open. So Retouch's Cancel writes the `retouch`
  op from when the tool opened as one more step, and Undo after Cancel brings the spots back.
- **Two widths.** `Spot.r` is a fraction of the decoded width, `RetouchMark.r` of the shown one. `fetchMarks` adds a probe
  spot to its request to learn the ratio, which sizes the brush.
- **A drag asks `preview_retouch_point` for each place** (one request at a time, the newest waits), because a move on
  screen is not the same move in the file once the photo is turned. The rings move at once.
- **Below Fit the canvas draws the photo at Fit size** (`scaledToFit` on a smaller frame), so `RetouchMap` does too.

## Masks tool

`MasksTool.swift` draws the handles, the brush and the panel, `EditModel+Masks.swift` holds the state and serve calls, and
`MaskLayout.swift` has the maths and words. Behaviour: S10 §2.7.3; rules: S05 item 19.

- **One ask at a time (`askMask`).** An ask is a closure that makes its `LocalOp` when its turn comes, from the document as it
  is then. A named ask (a drag or a slider) replaces a waiting one of the same name; one without a name is a step of its own.
  Of the answer only the `local` op and a higher `v` are taken (the core allows a v2 text just 64 KiB); if the op changed
  meanwhile the ask goes again.
- **Letting go does not end the gesture at once.** `maskReleased` waits for the last answer, or the commit would miss it.
  `flush`, `open` and `versionStep` wait in `masksEnded`, about 10 s at most. `resetTools` drops what is still pending, so
  wait before it.
- **Adding People without the model must stay blocked.** A photo with a mask that cannot be drawn cannot be exported.
- **A lasso mask can only be listed.** The CLI makes it; `MaskLayout.Kind.lasso` has no Add button and no handles.
- **`skippedMasks` covers only the masks the core looked at**: those that change something or are shown.

## Auto, quick edit and "Which do you prefer?"

`EditModel+Auto.swift` holds the state, `AutoResults.swift` the buttons, badge and list, `QuickEdit.swift` Library's sliders with
their model, `PreferSheet.swift` the questions. Behaviour: S15 §3.4, §4 and §2 L3.

- **`autoFix(scope)` corrects, `auto()` picks a look.** Key A (`edit.auto`) is the first; `edit.suggest_look` has no key, so no row in `keys.json`.
- **The list after Auto is tied to the edits it is true for** (`AutoList.steps`): an undo or redo finds its step, any other change
  ends it (`autoDocChanged`, on every `docStamp`). It takes the histogram's place, so no slider moves under the pointer.
- **`rereadPhoto` stays out while `autoEditing` is set.** Auto's own `library_changed` would otherwise look like a change made meanwhile, and Auto would run twice.
- **Quick edit sends one call at a time** with `replaces`, always counted from the start of the drag; a skipped photo leaves the drag.
  What must see it saved waits for `quick.settle()`.

## Version menu

`EditBar.swift` draws it (also Photo › Version), `EditModel+Versions.swift` holds the state and calls, `VersionTabs.swift` the
words and the place of ⌃1 to ⌃5. Behaviour: S15 §3.1; rules: S05 item 18.

- **`library_commit` writes into whichever version is open.** So `versionStep` ends every gesture, flushes, and stops if the
  save failed (`uncommitted`) before the command goes; edits are off meanwhile (`waiting`). A new command that changes the
  whole document outside a batch counts itself in `wholeEdits`, so no version command runs among it.
- **A slot is not a place.** Slots have gaps after a delete: requests carry the slot; keys use the index.
- **Undo and redo can open another version**, so state and list are taken together (`take(_:_:)`), which closes an open tool
  without writing when the version changed. An answer asked of one version must check `openVersion?.slot` before it writes.
- **⌃ keys** are routed only when `keys.json` has them, from any focus but a text field. The Tauri app skips them.

## Commands

```bash
cd mac && swift build -c release && swift test
mac/tools/gen.sh && git diff --exit-code mac/          # Swift types match the schema
cargo test -p rawflow-cli --features schema             # schema drift
cargo test -p rawflow-cli --test serve                  # serve end to end
cargo test -p rawflow-api --features serve,failpoints --test fp_serve -- --test-threads=1
```

`gen.sh` runs quicktype with `--no-install`, so run `npm install --prefix mac/tools` once first. A sibling worktree (`../rawflow-*`) has no `mac/tools/node_modules`: install it there, or symlink the main checkout's, and delete it before removing the worktree.

## Spikes

`spikes/` is a separate throwaway crate (own `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`), **not** a
workspace member. Binaries in `spikes/src/bin/` (such as `k1`, `k7_serve`, `nr_probe`, `dehaze_probe`, `lens_probe`), the K7/K7b
Swift spikes in `spikes/k7-mac/`, results in `docs/spikes.md`. Don't import spike code into the product;
rewrite it in the core.
