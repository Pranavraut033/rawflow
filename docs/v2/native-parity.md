# Native parity checklist (2026-12-13)

What the SwiftUI app (`mac/`) needs to match the Tauri app (`app/src`). One row per Tauri view and its parts, in
build order. One view per commit. When every row is done and the owner agrees, the commit is tagged
`native-parity` (see `docs/TODO.md`). Delete this file then.

## Owner decisions (2026-12-13)

- Build order: Shell, Library, Edit, Card, Export, Presets, Settings, Start (the order of the sections below).
- The native Edit view becomes **look-first**, like Tauri `Edit.tsx`, replacing the compact layout.
- Library copies the built Tauri Library; no new wireframe.
- Library query building (`buildQuery`, `narrowed` in `state/app.tsx`) and the hash pump move to `crates/core`. The
  per-photo action queue (`photoOp`) is input sequencing and stays in Swift.
- Status text the app writes itself ("Read N photos.") may live in Swift. Core errors still show the core's message.

## How to read it

- **Commands**: rows of `crates/api/src/registry.rs`, as the Tauri files call them.
- **Serve**: `rawflow serve` answers every registry row (the Swift `Command` enum is generated from it, and serve
  forwards all events, `photo_hashed` and `preview_notice` included), with these exceptions:
  - `share_qr_png` is refused (`E_IPC_ARG`, `ponytail:` in `crates/api/src/serve/server.rs`);
  - `open_external` has no URL opener in serve.
  So "yes" below means served; the Swift side may still not call it.
- **Core/api work**: logic the Tauri app holds in TypeScript, which Swift may not copy (`CLAUDE.md`: Swift holds
  layout, drawing and input only). It moves to `crates/core`, then `crates/api`, then `mac/tools/gen.sh`, first.
- **Tauri-only helpers** have native stand-ins, not commands: `pickFolder` → `NSOpenPanel`, `assetUrl` → a file
  URL, the `menu` event → SwiftUI `CommandMenu`s.
- **Status**: done / partial / missing, checked against the Swift source on 2026-12-13.
- The Tauri app could not be run for reference (no `node_modules`), so layouts come from the TSX files and
  `design/`.

## 0. Shell (needed by every view)

| Part | Tauri | What the user can do | Commands | Serve | Core/api work | Swift | Status |
|---|---|---|---|---|---|---|---|
| View switching | `App.tsx`, `state/app.tsx` | Library / Edit / Card / Export / Presets / Settings; `G`, `E` keys | none | n/a | none | `Shell.swift` `ShellView`, `AppModel`, `Navigation` | done |
| Job tray | `App.tsx`, `components/Progress.tsx`, `ExportControl.tsx` | See running jobs, cancel one | `job_cancel`, events `job_progress/done/failed` | yes | none | `Shell.swift` `JobChip` | done (not yet seen with a live job: Library starts the first one) |
| Toasts, banners, help line | `components/Toast.tsx`, `Banner.tsx`, `HelpLine.tsx`, `state/help.tsx` | Read results and errors; learning-mode hints | `settings_get` | yes | none | `Shell.swift` footer and toast | done; the learning-mode hover hints come with Edit |
| Shortcut overlay | `components/ShortcutOverlay.tsx`, `keys.json` | `?` lists the keys | none | n/a | none | `ShortcutsSheet` in its own window (AppKit will not quit with a sheet open) | done |
| Library state | `state/app.tsx`, `state/selection.ts` | Folder, filter, selection kept across views; new photos read in the background | `library_query`, `library_folders`, `library_hash_pending`, `library_ensure_hashed`, `library_remove_folder` | yes | **yes**: the hash pump (`app.tsx:365-407`) becomes one core job. Selection helpers stay in Swift as view state | `AppModel` above `EditModel` | done (hash pump: one `library_hash_pending` job; visible-first order dropped) |

## 1. Library

| Part | Tauri | What the user can do | Commands | Serve | Core/api work | Swift | Status |
|---|---|---|---|---|---|---|---|
| Workspace | `Library.tsx` | Add a folder (picker), rescan, open the card flow | `library_add_folder`, `library_scan`, `local_set` | yes | none | `LibraryView.swift` | done |
| Sidebar | `library/Sidebar.tsx` | Folders, trips, smart lists (unedited, unexported, rejects), remove a folder | `library_trips`, `library_folders`, `library_remove_folder` | yes | none | `List` with sections | done |
| Trip actions | `library/TripActions.tsx` | Rename a trip, plan and merge two trips | `library_trip_rename`, `library_trip_merge_plan`, `library_trip_merge_apply` | yes | none | context menu + sheet | done (rename/merge not yet seen with a trip) |
| Filter bar | `library/FilterBar.tsx` | Kept / rejected / edited / exported / min rating chips, smart lists, sort | `library_query` | yes | **yes**: chips and smart lists to `Query` (`buildQuery`, `narrowed`) move to core. The rejects list is client-side (cull results) and waits for Card | toolbar chips | done |
| Grid | `library/Grid.tsx`, `library/thumb.ts` | Virtual thumbnail grid; click, ⇧/⌘ select; rate 0–5, flag P/X; Enter opens Edit | `library_thumbnail`, `library_set_rating`, `library_set_flag` | yes | none | `LazyVGrid` | done |
| Selection panel | `library/SelectionPanel.tsx` | Apply preset / Auto / paste to the selection, undo the batch | `preset_list`, `workflow_apply_preset_batch`, `workflow_auto_batch`, `workflow_paste_batch`, `library_undo_batch` | yes | none | right column | done |
| Info card | `library/InfoCard.tsx` | EXIF line, look, export state of the focused photo | `library_metadata`, `library_state` | yes | none | right column | done |

## 2. Edit (completeness)

Swift has the compact layout (`design/wireframes/v2-edit-compact.html`, approved for SwiftUI). Tauri's `Edit.tsx`
is look-first (owner OK 2026-12-12): a Look column (Auto, preset cards, strength) above a Fine-tune fold
(histogram, groups, history). The owner chose look-first (2026-12-13).

| Part | Tauri | What the user can do | Commands | Serve | Core/api work | Swift | Status |
|---|---|---|---|---|---|---|---|
| Canvas, split, before | `edit/Canvas.tsx`, `edit/ActionBar.tsx` | Photo, before/after split, undo/redo | `preview_open/render/close`, `edit_before_doc`, `library_undo/redo` | yes | none | `CanvasView`, `SplitPhoto` | done; `\` toggles instead of hold (N1-skipped) |
| Sliders, sections | `edit/panel/Panel.tsx`, `Row.tsx`, `Slider.tsx` | Adjust, reset a value, typed field | `edit_panel`, `library_commit`, `edit_reset_group`, `library_metadata` | yes | none | `PanelView`, `SliderRow` | done (Tauri has no group-reset button either) |
| Adaptive panel | `edit/panel/run.ts`, `layout.ts` | Panel shows the controls you use; pin/unpin, Customise, "show everything" / "reset layout" with undo notice | `edit_panel_state`, `edit_panel_change`, `edit_panel_used` | yes | done: `library/panel.rs` (`PanelRun`, run state in api `AppState`) | panel header, notice, row context menu | done (learning-mode tips and the explain "?" come with the explain slice) |
| Composites | `edit/panel/Composites.tsx` | Curve, HSL, split tone, WB picker, Auto | `preview_pick_white`, `workflow_auto`, `auto_reason_parts` | yes | check `Composites.tsx` for doc math before building | composite editors | done (owner OK 2026-12-14) |
| Crop, rotate | `edit/Crop.tsx`, `state/doc.ts` (`readGeometry`, `withGeometry`) | Crop box, aspect, straighten | `library_commit` | yes | **maybe**: geometry doc edits in `doc.ts`; Swift has `DocPath.swift` for paths, check it covers geometry | crop overlay | done (owner OK 2026-12-14; straighten preview applies on release) |
| Look panel | `edit/LookPanel.tsx`, `presets/photo.tsx` | Auto button, preset cards drawn on this photo, strength | `preset_list`, `preview_look_thumbs`, `workflow_auto`, `library_commit` | yes | `shelf_query`, single-photo apply moved to core (`preset_shelf_query`, `library_apply_preset`) | look column | done (owner OK 2026-12-14) |
| Explain popover | `edit/panel/ExplainPopover.tsx` | "What does this do" with a live example | `preview_explain` | yes | none | popover | done (owner OK 2026-12-14) |
| Photo notes (new, not in Tauri) | — (wireframe OK'd by the owner, via the photo-notes session) | "Photo notes" fold above Look: at most 4 rows, warn first, "Go to <control>" button, "Checking focus…"; ⚠ on Library tiles with notes in the help text | `photo_notes`, `photo_check` (job), `library_notes_summary` (branch `claude/photo-notes`) | yes | core `notes.rs` done on that branch; api pending | Edit column, Library tile | missing (after the Edit slices) |
| Hover preview | `edit/session.ts` | Hover a preset card to preview it | `preview_hover` | yes | none | hover lane | done (with the Look panel) |
| Histogram, info | `edit/Histogram.tsx`, `edit/Info.tsx` | Histogram, clipping switches, EXIF line | `preview_histogram`, `library_metadata` | yes | none | `HistogramView` | partial (no clipping switches, no EXIF line) |
| History | `edit/History.tsx` | List, restore a step, origin labels | `library_history`, `library_restore`, `edit_origin_label` | yes | none | `historyList` | done |
| Paste picker | `edit/PastePicker.tsx` | Copy settings, paste chosen groups to selection | `workflow_paste_batch`, `library_undo_batch` | yes | none | sheet | missing |
| Filmstrip | `edit/Filmstrip.tsx` | Thumbs, ← →, multi-select for batch | `library_thumbnail` | yes | none | `FilmstripView` | partial (no multi-select) |
| Tool strip, top bar | `edit/ToolStrip.tsx`, `edit/TopBar.tsx` | Tools; batch Auto with cancel; rating/flag keys | `workflow_auto_batch`, `job_cancel`, `library_set_rating/flag` | yes | none | rail, toolbar | partial (no batch Auto) |

## 3. Card (Import → Cull → Backup → Free)

| Part | Tauri | What the user can do | Commands | Serve | Core/api work | Swift | Status |
|---|---|---|---|---|---|---|---|
| Stepper | `Card.tsx`, `card/parts.tsx` | Four steps, next unfinished step, cancel a job | `job_cancel` | yes | none | `CardView.swift` | missing |
| Import | `card/Import.tsx` | Pick a card, see the trip plan, import into trips | `card_trips_plan`, `card_import_trips`, `library_trips` | yes | none | step view | missing |
| Cull | `card/Cull.tsx` | Run suggestions, keep/reject | `card_cull`, `library_set_flag` | yes | none | step view | missing |
| Backup | `card/Backup.tsx` | Pick a destination, plan, apply (hash-verified) | `card_backup_plan`, `card_backup_apply` | yes | none | step view | missing |
| Free | `card/Free.tsx` | Plan, **confirm**, free the card | `card_free_plan`, `card_free_apply` | yes | none (the app must ask first: `docs/TODO.md` Code) | step view + confirm dialog | missing |

## 4. Export

| Part | Tauri | What the user can do | Commands | Serve | Core/api work | Swift | Status |
|---|---|---|---|---|---|---|---|
| Export workspace | `Export.tsx`, `components/ExportControl.tsx` | Format, quality, resize, name, metadata, scope, destination; plan, run, cancel; remembers last settings | `export_plan`, `export_run`, `job_cancel`, `local_get/set` | yes | none | `ExportView.swift`; enable the toolbar Export button | missing |

## 5. Presets

| Part | Tauri | What the user can do | Commands | Serve | Core/api work | Swift | Status |
|---|---|---|---|---|---|---|---|
| Shelves, grid, detail | `Presets.tsx`, `presets/photo.tsx` | Browse presets on the selected photo, search, delete, see usage | `preset_list`, `preset_get`, `preset_delete`, `library_preset_usage`, `share_credit`, `preview_look_thumbs` | yes | none | `PresetsView.swift` | missing |
| Save | `presets/SaveDialog.tsx` | Save the current edit as a preset | `preset_from_edit`, `preset_get`, `preset_install` | yes | none | sheet | missing |
| Share | `presets/ShareDialog.tsx` | Share code, file, QR | `share_to_code`, `share_export_path`, `share_qr_png` | **no** for `share_qr_png` | **yes**: decide the serve form of `share_qr_png` (S14 §2.4) | sheet | missing |
| Import | `presets/ImportDialog.tsx` | Import from code or file, see credit | `share_from_code`, `share_import_path`, `share_credit`, `preset_install` | yes | none | sheet | missing |
| Credit | `presets/CreditCard.tsx` | Open the author's link | `open_external` | **no opener** | none: Swift opens the URL with `NSWorkspace` (UI, not logic) | card | missing |

## 6. Settings

| Part | Tauri | What the user can do | Commands | Serve | Core/api work | Swift | Status |
|---|---|---|---|---|---|---|---|
| Settings | `Settings.tsx` | Theme, learning mode, panel show/reset, paired JPEGs, credit name, paths, licences | `settings_get/set`, `app_paths`, `local_get/set` | yes | panel show/reset shares the adaptive-panel move (Edit row) | SwiftUI `Settings` scene | missing |

## 7. Start

| Part | Tauri | What the user can do | Commands | Serve | Core/api work | Swift | Status |
|---|---|---|---|---|---|---|---|
| First run | `Start.tsx` | Empty library: add a folder; migrate v1 shoots | `library_folders`, `library_migrate_v1` | yes | none | `StartView.swift` | partial (empty-library text only) |

## N1-skipped lines and where they land

| `docs/v2/N1-skipped.md` line | Row |
|---|---|
| `share_qr_png` not served | 5 Share |
| `open_external` no opener | 5 Credit |
| Empty Raw payload answers `E_INTERNAL` | not a view; stays in N1-skipped |
| Only the main lane is used | 2 Hover preview, Explain popover, Look panel |
| Frame copy on the ServeClient actor | not parity; stays in N1-skipped |
| Composite controls render nothing | 2 Composites, Crop |
| Library, Export, preset strip are placeholders | 1, 4, 2 Look panel |
| `\` toggles instead of hold | 2 Canvas |
| Focus order, accessibility pass | not parity; the later accessibility pass (owner, 2026-12-13) |
| Not checked in a running app | each view's real-window review covers its own part |
| Owner cases A21–A24, A38, A14 app half, CI drift check | not parity; stay owner tasks |
