# S09 — App shell and IPC

> Status: accepted (2026-12-07) after review and three fix-up rounds. Types, functions and codes are S01–S08's (and S12's `UpscaleError`, registered in §3.3–3.4), except
> what this sheet adds: the settings tables and functions (§3.7), `share::open_link` use (§3.8) and the shell codes `E_IPC_ARG`, `E_INTERNAL`, `E_JOB_BUSY` and `E_V1` (§3.3).
>
> **Second front end (owner, 2026-12-12; blueprint §2, Phase N1).** On macOS the shipped app is native SwiftUI over
> `rawflow serve`, fixed in `docs/v2/specs/S14-native-shell.md`. It uses this sheet's command table (§3.1), with the
> same names, through the shared `crates/api`, and this sheet's `IpcError` registry (§3.3–3.4) and log rules (§2.12)
> unchanged. S14 restates natively: the typed contract and generated types (§2.3, §3.9: JSON Schema and Swift in place
> of `ts-rs`), jobs and quick-command threads (§2.5, §3.2), events (§2.6, §3.5), preview frames (§2.7, §3.6: a
> shared-memory ring in place of the raw IPC response), quit (§2.10) and testing (§2.13). Everything here
> still holds for the Tauri app, which stays buildable and tested; where the two differ on macOS, S14 governs the native app.

## 1. Purpose

Fix how the desktop app wraps the core: the Tauri 2 shell, one command per core function, the typed contract, jobs,
events, preview frames, start-up, settings, security and logging. The shell adds no logic: every rule it shows lives in
a core function (ENGINEERING §2.2). View layout, menus and shortcuts are S10.

## 2. Behaviour

1. **Code layout** (built in Phase 1). `app/src-tauri/`: crate `rawflow-app`, a workspace member depending on
   `rawflow-core`, holding only command wrappers, event forwarding, app state and window setup. `app/src/`: the web UI.
   Stack, default applied 2026-12-07, owner may overturn (blueprint §7): React + TypeScript + Vite + Tailwind CSS v4,
   tests with Vitest and Testing Library; no state-management library until a view needs one; colours only from
   `design/themes.json` tokens. Licence lines for the stack, `ts-rs` and each Tauri plugin are written in the Phase 1
   report when each is added, read at the source (ENGINEERING §2.10). (`S09-A1`)
2. **One command per core function** the UI needs, named `<module>_<function>` in snake_case (§3.1). It passes the
   request to the core function and returns its result; it adds and decides nothing. (`S09-A1`)
3. **Typed contract** (§3.9). Requests and responses are the core's Rust types; `ts-rs` generates TypeScript into
   `app/src/bindings/` by `cargo test -p rawflow-app export_bindings`; CI fails when they differ from the committed
   files. The UI calls commands only through the generated wrappers. The one sanctioned string payload is an edit
   document: a JSON string passed to `EditDoc::parse`, so S01's parser and codes are the boundary. (`S09-A2`, `S09-A3`, `S09-A5`, `S09-A49`)
4. **Errors.** Every command returns `Result<T, IpcError>` (§3.3); the UI shows `message` on its §3.4 surface and never
   writes its own text for a core error. A panic in a command or job is caught at its boundary (`E_INTERNAL`); the
   `Library` mutex poisoned by it is cleared (the transaction rolled back), so later commands work. (`S09-A4`–`S09-A7`)
5. **Jobs** (§3.2) return a `JobId` at once; progress, result and failure arrive as events carrying `kind` and `job`;
   `job_cancel` sets the core's cancel flag. One running job per kind (per folder for `library_scan`); a second start
   gets `E_JOB_BUSY`. A busy code is the command's own error and creates no job. Jobs run on `max(2, cores − 2)`
   threads; 2 more threads are reserved for quick commands, so `preview_render` and `library_state` never wait behind a
   job. Quick and raw command bodies run on the async runtime's blocking pool (`spawn_blocking`), never on an async
   worker, so a slow call (a thumbnail waiting for a decode permit) holds no worker another command needs; a join
   error is `E_INTERNAL`. (`S09-A8`–`S09-A13`, `S09-A39`–`S09-A43`, `S09-A46`)
6. **Events** (§3.5). The UI registers one listener for all events at start, before any command, and buffers job events
   for an id it does not hold yet until the command's answer gives it. `library_changed` follows any change of library
   state, before `job_done` of the same job; views read again (ENGINEERING §3.1). The UI also re-reads the open view
   when the window gains focus and when a command that returned `E_LIBRARY_BUSY` later succeeds (the CLI may have
   written). On `photo_hashed` the UI swaps `Pending(path)` for `Hash` in its selection (view state). (`S09-A14`–`S09-A16`)
7. **Preview frames** from `preview_render`, `preview_hover`, `preview_explain` and `preview_explain_pair` are a raw response (§3.6), the route K2 measured. The UI
   never builds `Params`: preview commands take the document. Per `(session, kind)` the UI drops a frame whose
   `request_id` is not higher than the newest drawn for that pair, and drops every frame whose session is not the
   active photo's. The frames of one multi-frame response (`preview_look_thumbs`, `preview_explain_pair`) share one
   `request_id` and are accepted or dropped as a unit; `preview_explain_pair` sends one frame instead of two when the
   two renders show no visible change (S12-A16). (`S09-A17`, `S09-A18`, `S09-A36`)
8. **Start-up.** `AppState { library: Library, engine: preview::Engine, jobs: JobTable }`, created once. (1)
   `Library::open`; `E_LIBRARY_NEWER` or `E_LIBRARY_IO` → start screen with S01's text and Quit; `E_LIBRARY_BUSY` →
   the same with Retry and Quit. (2) `migrate_v1` as a job with a progress screen, then S01's summary line; if it ends
   with `job_failed`, the start screen shows its error with Retry and Quit, and no workspace opens on an unmigrated
   library. (3) `preview::Engine::new`. (4) The Library workspace on the local setting `last_folder`; when that
   folder's path no longer exists, on "All folders" with the folder shown offline; when `last_folder` names no `folders` row, on "All folders". "Nothing written" in this sheet
   means nothing in `library.db` and the photo folders; the log is excepted. (`S09-A19`–`S09-A22`, `S09-A44`)
9. **Settings** (§3.7), two stores in `library.db`: synced (what S07 syncs as `settings/ui.json`) through
   `settings_get`, `settings_set`; local-only through `local_get`, `local_set`, never synced or sent. An unreadable
   `ui_settings` row is replaced by the defaults, the old text kept in the log. (`S09-A23`, `S09-A24`, `S09-A45`)
10. **Window and process.** One main window, minimum 1100 × 700 logical pixels; Library, Edit and Export/Sync are routes
    in it (S10). A second launch focuses the running window. Coordination with the CLI is the core's busy codes only:
    `E_LIBRARY_BUSY`, `E_SYNC_BUSY`, `E_EXPORT_BUSY`. Quit with jobs running sets every cancel flag, waits up to 10 s
    (each core function stops between items), then exits; a job still running is abandoned and its next run resumes
    (S04, S07, S08 runs are resumable). (`S09-A25`, `S09-A26`, `S09-A42`)
11. **Security** (§3.8): only the bundled UI loads; the UI has no file-system, shell or HTTP capability; the
    app makes no network request that the person did not ask for. There are two kinds, both made by the core: rclone, and
    the download of an optional model after a click (`models.rs`: scene recognition, finding people, finding animals).
    A download is written to `<name>.part`, checked against the pinned size and BLAKE3, then renamed; a stopped or broken
    one leaves no file, and one model is downloaded once at a time, also between the app and the CLI. A removal is refused
    while the model is downloaded and while an export that needs it runs (S08 item 22). (`S09-A27`–`S09-A31`,
    `S09-A37`, `S09-A47`, `S09-A48`)
12. **Logging.** `<data_dir>/logs/rawflow.log`, rotated at 2 MiB, 5 files kept; errors with code and context; no photo
    content, no file name beyond the last path component, no tokens. (`S09-A32`, `S09-A33`)
13. **Testing.** Command wrappers are tested in Rust by calling the command functions with a temp library, no window; UI
    components against a mocked typed wrapper layer; the thin slice (open folder → edit → export) through the command
    layer plus component tests (§7 Q12). (`S09-A1`, `S09-A34`)
14. **Packaging** (Phase 7): rclone bundled as a sidecar binary; the `.dmg` signed and notarised by the owner, never by
    an agent; distributed outside the Mac App Store. (`S09-A35`)

## 3. Data and API contract

### 3.1 Commands (Q = quick, answers directly; J = job, §3.2)

Request fields are the core function's arguments by name, with the owning sheet's types; `doc_json` is a `String`.

| Sheet | Command | Core function | Request | Response | Kind |
|---|---|---|---|---|---|
| S01 | `library_state` | `Library::state` | `hash` | `PhotoState` | Q |
| S01 | `library_commit` | `Library::commit` | `hash`, `doc_json`, `origin`, `reason` | `bool` | Q |
| S01 | `library_undo`, `library_redo`, `library_reset` | `Library::undo`, `redo`, `reset` | `hash` | `bool` | Q |
| S01 | `library_restore`, `library_snapshot`, `library_set_rating`, `library_set_flag` | `Library::restore`, `snapshot`, `set_rating`, `set_flag` | `hash` + `seq`; `label`; `rating: u8`; `flag: Flag` | as S01 §3.5 | Q |
| S01 | `library_export_counts`; `library_migrate_v1` | `Library::export_counts`; `migrate_v1` | —; `dry_run` | `Counts`; `MigrationReport` | Q; J |
| S03 | `preview_backend`, `preview_open`, `preview_close` | `preview::Engine::backend`, `open`, `close` | —; `path`, `wb: WbPreset` (not read since 2026-12-26: the decode is always as shot); `session` | `Backend`; `SessionId`; `()` | Q |
| S03 | `preview_render` | `preview::Engine::render_doc` | `session`, `DocRequest` (S03 §3; its document as `doc_json`; `uncropped` defaults to false, `show_mask` to none) | raw bytes, §3.6 | Q |
| S03 | `preview_hover` | `preview::Engine::hover_doc` | `session`, `request_id`, `doc_json`, `preset_id` (absent = `doc_json` as it is, for a History step), `view: Option<View>` (when set, the frame is that view as a main render would draw it, so a zoomed hover lines up with the main frame; absent: the whole picture at long edge 320) | raw bytes, §3.6 | Q |
| S03 | `preview_look_thumbs` | `preview::Engine::look_thumbs_doc` | `session`, `request_id`, `doc_json`, `preset_ids`, `long_edge` | raw bytes, §3.6 frames back to back, `kind` 3 | Q |
| S03 | `preview_histogram` | `preview::Engine::histogram_doc` | `session` and S03 §3's arguments, document as `doc_json` | `Histogram` | Q |
| S03 | `preview_explain` | `preview::Engine::explain_doc` | `session`, `request_id`, `doc_json`, `view: ExplainView` | raw bytes, §3.6 | Q |
| S12 | `preview_explain_pair` | `preview::Engine::explain_pair_doc` | `session`, `request_id`, `doc_json`, `control`, `tab: HslTab` | raw bytes §3.6: 2 frames, or 1 for "no visible change" | Q |
| S03 | `preview_pick_white` | `preview::Engine::pick_white` | `session`, `doc_json`, `u`, `v` | `[f32; 2]` | Q |
| S03 | `preview_crop_frame` | `preview::Engine::crop_frame` | `session`, `doc_json` | `CropFrame` | Q |
| S03 | `preview_retouch_point` | `preview::Engine::retouch_point` | `session`, `doc_json`, `u`, `v`, `uncropped` (default false) | `RetouchPoint` | Q |
| S03 | `preview_retouch_source` | `preview::Engine::retouch_source` | `session`, `doc_json`, `x`, `y`, `r` | `RetouchSource` | Q |
| S03 | `preview_retouch_marks` | `preview::Engine::retouch_marks` | `session`, `doc_json`, `uncropped` (default false) | `RetouchMarks` | Q |
| S03 | `preview_local_new` | `preview::Engine::local_new` | `session`, `doc_json`, `shape: LocalKind` | `LocalMask` | Q |
| S03 | `preview_local_points` | `preview::Engine::local_points` | `session`, `doc_json`, `at: Vec<[f64; 2]>`, `r` (default 0), `uncropped` (default false) | `LocalPoints` | Q |
| S03 | `preview_local_marks` | `preview::Engine::local_marks` | `session`, `doc_json`, `uncropped` (default false) | `LocalMarks` | Q |
| S03 | `preview_faces` | `preview::Engine::faces` | `session`, `doc_json` | `Vec<[f64; 4]>` | Q |
| S04 | `library_add_folder`; `library_remove_folder`; `library_folders` | `Library::add_folder`; `remove_folder`; `folders` | `path`; `FolderId`; — | `FolderId`; `()`; `Vec<Folder>` | Q |
| S04 | `library_scan`; `library_hash_pending` | `Library::scan`; `hash_pending` | `FolderId`, `show_paired_jpegs`; `max_files`, `visible: Vec<PathBuf>` | `ScanReport`; `HashReport` | J |
| S04 | `library_ensure_hashed` | `Library::ensure_hashed` | `path` | `Hash` (an already hashed file: `job_done` at once) | J |
| S04 | `library_export_state`; `library_query` | `Library::export_state`; `query` | `hash`; `Query` | `ExportState`; `Vec<Item>` | Q |
| S04 | `library_thumbnail` | `Library::thumbnail` | `key: ItemKey`, `kind` | `PathBuf`, loaded through the asset protocol (§3.8) | Q |
| S15 | `library_history_rows`, `library_history_doc` | `Library::history_rows`; the step's document | `hash`; `hash` + `seq` | `Vec<HistoryRow>`; `EditDoc` | Q |
| S15 | `library_history_go`, `library_history_name` | moves the marker without a new step; names or un-names a step | `hash` + `seq`; `hash`, `seq`, `name?` | `bool`; none | Q |
| S05 | `library_history`; `library_undo_batch` | `Library::history`; `undo_batch` | `hash`; `done: Vec<(Hash, u64)>` | `Vec<HistoryEntry>`; `BatchReport` | Q |
| S05 | `workflow_paste_batch` | `workflow::paste_batch` | `doc_json` (the clipboard document), `groups: Vec<Group>`, `targets: Vec<ItemKey>` | `BatchReport` | J |
| S05 | `workflow_apply_preset_batch`; `workflow_auto_batch` | `workflow::apply_preset_batch`; `auto_batch` | `preset_id`, `targets`; `targets` | `BatchReport` | J |
| S05 | `workflow_auto` | `workflow::auto_one(&Library, hash) -> Result<AutoDoc, AutoError>` (`AutoDoc { doc, reason, expect_cursor }`; a scene-model error falls back to rules only) | `hash` | `AutoDoc` (the UI commits it with origin `auto`) | Q |
| S05 | `edit_reset_group`, `edit_before_doc` | `edit::reset_group`, `before_doc` | `doc_json` (+ `group: Group`, `section: bool` = false: the panel header's reset, `edit::reset_section`) | `EditDoc` | Q |
| S10 | `edit_rotate`; `edit_crop_nudge` | `edit::rotate_by`; `edit::crop_nudge`, or `edit::crop_nudge_lock` with `ratio` | `doc_json`, `quarter_turns`; `rect`, `handle: CropHandle`, `dx`, `dy`, `ratio: Option<f64>` | `EditDoc`; `[f64; 4]` | Q |
| S10 | `edit_flip` | `edit::flip_by` (toggles `geometry.flip_h` or `flip_v`; the crop mirrors with the picture) | `doc_json`, `horizontal: bool` | `EditDoc` | Q |
| S10 | `edit_crop_snap` | `edit::crop_nudge_snap` (a drag within 2% of a menu ratio snaps to it, far edge kept; `snap: false` is `crop_nudge`) | `rect`, `handle: CropHandle`, `dx`, `dy`, `aspect`, `snap: bool` | `CropNudge { rect, ratio: Option<String> }` (`ratio` = the snapped or matching menu id, `edit::crop_ratio_of`) | Q |
| S10 | `edit_crop_fit` | `edit::crop_fit` | `rect`, `frac` | `[f64; 4]` | Q |
| S10 | `edit_crop_swap` | `edit::crop_swap` | `rect`, `ratio`, `aspect` | `CropSwap` | Q |
| S10 | `edit_curve` | `edit::curve_edit` | `doc_json`, `channel: CurveChannel`, `op: CurveOp` | `CurveEdit` | Q |
| S05 | `edit_local` | `edit::local_edit` | `doc_json`, `op: LocalOp` | `LocalEdit` | Q |
| S05 | `edit_origin_label` | `edit::origin_label` | `origin`, `label`, `preset_name`, `device_name` | `String` | Q |
| S14 | `edit_panel` | `edit::panel` | — | `Panel` (S14 §3.4) | Q |
| S10 §2.4 | `edit_panel_state`; `edit_panel_change`; `edit_panel_used` | `PanelRun::state`; `change`; `used` (run in `AppState`) | —; `change`, `id`; `ids` | `PanelState`; `PanelState`; — | Q |
| S12 | `edit_explain_plan` | `edit::explain_plan` | `doc_json`, `control`, `tab: HslTab` | `ExplainPlan` | Q |
| S10 §2.2a | `edit_fine_tune` | `edit::fine_tune` | `doc_json` | `FineTune` (a preset that is not installed is `preset_missing`, not an error) | Q |
| S06 | `preset_from_edit` | `preset::from_edit` | `source_preset: Option<Preset>`, `doc_json`, `name`, `groups` | `Preset` | Q |
| S06 | `preset_install`, `preset_update`, `preset_delete` | `preset::install`, `update`, `delete` | `preset` + `lut`; `id` + `preset`; `id` | `InstallOutcome`; `()`; `()` | Q |
| S06 | `preset_list`, `share_credit`, `library_preset_usage` | `preset::list`, `share::credit`, `Library::preset_usage` | —; `Preset`; `id` | `Vec<PresetEntry>`; `Credit`; `u64` | Q |
| S06 | `preset_get` | `presets::find_in` over `presets::cached()` (unknown id: `E_PRESET_UNKNOWN`) | `id` (bare or `id@version`) | the preset's canonical JSON text | Q |
| S06 | `share_import_path`, `share_export_path` | `share::import_path`, `export_path` | `path`; `id`, `path`, `kind: ExportKind`, `overwrite: bool` | `Imported`; `()` | Q |
| S06 | `share_to_code`, `share_from_code` | `share::to_code`, `from_code` | `Preset`; `code: String` | `String`; `Preset` | Q |
| S06 | `open_external` | `share::open_link` | `credit: Credit`, `author: usize`, `link: usize` (§3.8) | `()` | Q |
| S07 | `sync_setup` | `sync::setup` | `SetupRequest` | `()` | J |
| S07 | `sync_plan`, `sync_status` | `sync::plan`, `status` | — | `SyncPlan`; `SyncStatus` | Q |
| S07 | `sync_answer`, `sync_keep_in_cloud` | `sync::answer`, `keep_in_cloud` | `kind` + `key` + `Answer`; `hashes` | `()` | Q |
| S07 | `sync_remove_from_cloud_plan`, `sync_empty_trash_plan` | `sync::remove_from_cloud_plan`, `empty_trash_plan` | `hashes`; — | `PlanId` | Q |
| S07 | `sync_remove_from_cloud_apply`, `sync_empty_trash_apply` | `sync::remove_from_cloud_apply`, `empty_trash_apply` | `PlanId` | `ApplyReport` | J |
| S07 | `sync_run`; `sync_download_original` | `sync::run`; `download_original` | —; `hash` | `SyncReport`; `PathBuf` | J |
| S07 | `sync_set_folder_originals`, `sync_set_mode` | `sync::set_folder_originals`, `set_mode` | `folder`, `on: bool`; `mode` | `()` | Q |
| S07 | `sync_list` | `sync::list` | `kind` (`Proposals` \| `CloudOnly` \| `Trash` \| `Conflicts`) | `Vec<SyncListItem>` | Q |
| S08 | `export_plan`; `export_run` | `export::plan`; `export::run_locked` | `keys: Vec<ItemKey>`, `settings: ExportSettings`; `plan: ExportPlan` | `ExportPlan`; `ExportReport` | Q; J |
| S08 | `export_sample` | `export::sample` (S15 §5.2): one photo as an export would write it; not a job, a new photo or size takes as long as its export, a new quality only the encoding | `key: ItemKey`, `all: Vec<ItemKey>`, `settings: ExportSettings` | `ExportSample { picture: Option<{ path, width, height, bytes, estimated_bytes }>, problem: Option<String>, files }` | Q |
| S08 | `export_presets`; `export_preset_use`, `export_preset_remove`; `export_preset_save` | `export::export_presets`; `preset_use` (sends `settings_changed`), `preset_remove`; `preset_save` (S15 §5.2) | —; `name`; `name`, `settings: ExportSettings` | `ExportPresets { presets: Vec<ExportPreset>, current, changed_from: Option<String>, settings, recent_dests: Vec<PathBuf> }` (all) | Q |
| S04 | `library_metadata` | `exif::read` (S04 item 30) | `path` | `Meta` | Q |
| S04 | `library_details` | `details::details` (the Edit view's Details tab: `important` rows in a fixed order, `all` = the rest of rawler's EXIF fields for a RAW, sorted by label, `missing` = the standard labels the file does not record, S04 item 34) | `path`, `hash: Option<String>` | `Details { important: Vec<Detail>, all: Vec<Detail>, missing: Vec<String> }`, `Detail { label, value }` | Q |
| S04 | `library_info_get`; `library_info_set` | `Library::info_get`; `info_set` (S04 items 31–32; set replaces the whole record and sends `library_changed`) | `hash`; `hash`, `info: PhotoInfo` | `PhotoInfo { title, caption, keywords, creator, copyright }`; `()` | Q |
| S05 | `library_versions` | `Library::versions` (S05 item 18) | `hash` | `PhotoVersions { open, versions: [{ slot, name }] }` | Q |
| S05 | `library_version_add`; `library_version_rename`; `library_version_switch`, `library_version_duplicate`, `library_version_copy_from`, `library_version_delete` | the `Library::version_*` function of the same name; each sends `library_changed` | `hash`, `name: Option<String>`; `hash`, `slot`, `name`; `hash`, `slot` | `VersionsReply { list: PhotoVersions, state: Option<PhotoState> }`; `state` is null when the open edit is as it was | Q |
| S06 | `share_qr_png` | `share::to_qr_png` | `code: String`, `px` | raw response: PNG bytes (no header) | Q |
| S09 | `app_paths` | `shoot::data_dir`, `cache_dir` | — | `{ data_dir, cache_dir, log_dir }` (shown in Settings, opened only through the dialog plugin) | Q |
| v1 (Phase 4) | `card_import`; `card_cull`; `card_backup_plan`, `card_backup_apply`; `card_free_plan`, `card_free_apply` | `shoot::import_with` then `add_folder` + `scan` of the shoot's working copy (the enclosing added folder on `E_FOLDER_NESTED`; a cancelled import adds nothing); `cull::suggest`; `backup::plan` / `backup::run` (`Dest` = local folder or rclone remote); `freecard::plan` + `only_copy`; `freecard::apply_with` (precheck inside; problems → `refused`, nothing deleted) | every request carries `shoot: Option<String>` (None = newest shoot; a name is one path component, else `E_IPC_ARG`); `card_free_apply` takes `plan_id` | v1's reports; errors → `E_V1` | J (the two `_plan` commands: Q) |
| S13 | `card_cull`; `card_backup_plan`, `card_backup_apply`; `card_free_plan`, `card_free_apply` over several trips | `trips::cull_all`; `backup_plan_all` / `backup_all`; `free_plan_all` / `free_apply_all` (S13 §3.5) | the v1 requests gain `shoots: Vec<String>` (`#[serde(default)]`; not empty: these trips together, each name checked like `shoot`; empty: `shoot` as before); `card_free_apply` routes a `plan_id` holding `+` (`trips::PLAN_ID_SEP`) to `free_apply_all` | the v1 reports, summed and concatenated; errors → `E_V1` or S13 §4 | as above |
| S13 | `card_trips_plan`; `card_import_trips` | `trips::plan`; `trips::import`, then `add_folder` + `scan` of each trip folder that holds files (the enclosing added folder on `E_FOLDER_NESTED`, each folder scanned once; a trip the import did not finish adds nothing) | `src`; `src`, `root`, `trips: Vec<TripSel>` | `TripPlan`; `TripsImportResult { report: TripsReport, trips: [{ name, folder: Option<FolderId> }] }` | Q; J |
| S13 | `card_photos` | `trips::card_photos` (S15 §5.2) | `src` | `Vec<CardPhoto>` (`{ path, name, day, bytes, already }`, by day, no videos) | Q |
| notes | `photo_notes`; `photo_check`; `library_notes_summary` | `notes::exposure_notes` (histogram, ISO, luminance noise reduction) and `notes::focus_notes` over `library::checks` `photo_check`; `Library::measure_photo` (a stored check is returned as is, so a cull's burst result is never replaced; else `cull::measure` + `cull::decide` on the one frame, stored in `photo_checks` with `CHECK_VERSION`; a row of another version reads as unchecked); `card_cull` also stores its results there in one transaction, a failed write adds a `failed` row; several `photo_check` jobs may run at once (not single-flight); `notes::worst` over `photo_checks` (never measures) | `session`, `doc_json`, `hash`; `hash`; `hashes: Vec<String>` | `PhotoNotes { exposure: Vec<Note>, focus: Option<Vec<Note>> }` (`focus` None until checked); `JobId` (the job's result is `Option<Vec<Note>>`, None without the `clip` feature); `{ hash: Severity }` for hashes that have notes | Q; J; Q |
| S13 | `library_trips`; `library_trip_rename` | `trips::list_status`; `trips::rename` | —; `from`, `to` | `Vec<Trip>` (`{ name, dir, folder: Option<FolderId>, status: Option<TripStatus> }`); `Trip` (no `status`) | Q (rename sends `library_changed` with `folders`) |
| S13 | `library_trip_status` | `trips::status` (S13 §3.8) | `trip: Option<String>`, `folder: Option<FolderId>` (neither: the newest trip) | `TripStatus` | Q |
| S13 | `card_backup_plan`, `card_backup_apply` with parts | `trips::backup_trips_plan`; `trips::backup_trips` (S13 §3.9) | the requests gain `folder`, `parts: Option<BackupParts>` (None: RAW files only), `exports_dest: Option<CardDest>` (None: beside the RAW files) | `BackupPlan` gains `edits`, `exports`, `exports_bytes`, `exports_dest`; `BackupReport` gains `edits`, `exports`, `runs` | Q; J |
| S13 | `backup_runs`; `backup_check` | `backup::runs`; `backup::check` (S13 §3.10) | —; `runs: Vec<i64>` (empty: all) | `Vec<BackupRun>` (both) | Q; J |
| S13 | `backup_photos` | `backup::photos` (S15 §5.2): what the backup or its last check found; reads no copy | `run` | `Vec<BackupPhoto>` (`{ photo, name, state, files, bad: [{ path, state }] }`) | Q |
| S13 | `backup_restore_plan`; `backup_restore_apply` | `backup::restore_plan`; `backup::restore_apply` (S13 §3.11) | `run`, `target`; `plan_id` | `RestorePlan`; `RestoreReport` | Q; J (sends `library_changed` with `folders`) |
| S13 | `library_trip_merge_plan`; `library_trip_merge_apply` | `trips::merge_plan`; `trips::merge_apply` | `from`, `into` | `MergePlan`; `MergeReport` | Q; J (not cancellable; progress 0 of 1, 1 of 1) |
| S04 | `library_copies`; `library_copy_plan` | `library::copies`; `library::copy_plan` (S04 items 36–37); both answer when the library does not open | —; `id` | `Vec<LibraryCopy>`; `CopyPlan` | Q |
| S04 | `library_copy_daily`; `library_copy_restore` | `Library::copy_daily`; `library::restore_copy` between closing and opening the library (S04 item 38) | —; `id` | `Option<LibraryCopy>`; `CopyRestored` | J, not cancellable (restore sends `library_changed` with `folders`) |
| S10 | `library_grid_query` | `GridOptions::query`, `Library::query` | `folder`, `options` | `Vec<Item>` | Q |
| S06 | `preset_shelf_query` | `presets::shelf_query` (favourites and hidden from `settings`) | `shelf`, `query`, `doc_preset` | `PresetShelves` | Q |
| S06 | `library_apply_preset` | `workflow::apply_preset_batch` for one photo, then `Library::state` (sends `library_changed` when it wrote) | `hash`, `preset_id` | `PhotoState` | Q |
| S12 (Phase 7) | `upscale_models`; `upscale_fetch`; `upscale_run`; `upscale_output_size` | S12 §3 | S12 §3 | S12 §3 | Q; J; J; Q |
| S12 | `auto_reason_parts` | `auto::reason_parts` | `reason: String` | `Vec<(String, Vec<String>)>` | Q |
| S09 | `models_status`; `model_fetch`; `model_remove` | `models::status`; `models::fetch`; `models::remove` (item 11) | —; `id`; `id` (`clip`, `subject`, `animals`; another one → `E_ARG`) | `Vec<ModelInfo>`; `ModelInfo`; `ModelInfo` (`{ id, name, purpose, bytes, license, source, state }`, `state`: `not_installed`, `downloading`, `installed`, `unavailable` in a build without `clip`) | Q; J; Q |
| S09 | `job_cancel` | sets the job's cancel flag | `job: JobId` | `bool` (§3.2) | Q |
| S09 | `settings_get`, `settings_set`, `local_get`, `local_set` | `Library::settings`, `set_setting`, `local_setting`, `set_local_setting` (§3.7) | —; `Setting`; `key`; `key`, `value` | JSON object; `()`; JSON value or null; `()` | Q |
| — | no command | `EditDoc::parse`, `set`, `to_canonical_json`, `validate`; `Library::open` and `preview::Engine::new` (start only), `mark_exported`, `record_export`, `delete_export`, `commit_batch`, `sidecar`, `apply_remote`, `apply_remote_settings`; `workflow::resolve_keys`, `paste`; `render::decode`, `develop`, `develop_region`, `render`, `frame`, `quantize8`, `quantize16`, `exact_math`, `pick_white`, `cct_to_xy`, `wb_preset_coeffs`; `geometry::view_to_source`, `output_to_source`; `preview::Engine::render`, `histogram`, `hover`, `stats`; `lens::max_shift`; `preset::parse`, `validate`, `same`, `fingerprint`, `slug`; `share::to_file`, `from_file`, `from_qr_image`; `upscale::enlarge` (S12; called by export and `upscale_run`); S07 merge functions | — | — | — |

Every command that takes a document passes `doc_json` to `EditDoc::parse`, so `E_DOC_PARSE`, `E_DOC_INVALID`,
`E_DOC_RANGE` and `E_DOC_NEWER` apply as in S01. The job runner supplies every `progress` and `cancel` argument.

### 3.2 Jobs

| Item | Contract |
|---|---|
| Job commands (`JobKind`) | `library_scan` (scan), `library_hash_pending` (hash_pending), `library_migrate_v1` (migrate), `library_ensure_hashed` (ensure_hashed), `workflow_paste_batch` (paste_batch), `workflow_apply_preset_batch` (apply_preset_batch), `workflow_auto_batch` (auto_batch), `export_run` (export_run), `sync_run` (sync_run), `sync_setup` (sync_setup), `sync_download_original` (download_original), `sync_remove_from_cloud_apply` (remove_from_cloud), `sync_empty_trash_apply` (empty_trash), `card_import` (card_import), `card_cull` (card_cull), `card_backup_apply` (card_backup), `card_free_apply` (card_free), `card_import_trips` (card_import_trips), `library_trip_merge_apply` (trip_merge), `backup_check` (backup_check), `backup_restore_apply` (backup_restore), `upscale_fetch` (upscale_fetch), `upscale_run` (upscale_run), `photo_check` (photo_check), `model_fetch` (model_fetch), `library_copy_daily` (library_copy_daily), `library_copy_restore` (library_copy_restore) |
| Answer | a `JobId` at once; `JobTable` holds each running job's kind, folder (scan) and cancel flag |
| Pool | `max(2, cores − 2)` threads for jobs; 2 threads reserved for quick commands |
| Progress | core `Progress { done, total, current }` (S04 §3.2) → `job_progress`, at most 10 per second per job. Paste and apply-preset batches report the hashing step of `resolve_keys`; the auto batch reports that step, then one step per photo whose auto-look is computed (total = pending keys hashed + photos). Migrate, ensure_hashed, sync_setup, download_original, remove_from_cloud and empty_trash send two: 0 of 1 at start, 1 of 1 at the end. `model_fetch` counts bytes. The four card_* jobs report the core's progress per file (Phase 4 run, STATE entry 105). `export_run`, `card_import` and `card_import_trips` also send `files: Vec<FileStep>`: every photo copied, checked, written or failed since the last event (S15-E9, E10); a throttled event's `files` go with the next, and the rest is sent before the job ends |
| End | `Ok(result)` → `job_done { kind, job, result }`; `Err(e)` or a caught panic → `job_failed { kind, job, error }` (panic: `E_INTERNAL`); a job that changed library state sends `library_changed` first; the job then leaves `JobTable` |
| Cancel | `job_cancel(job)` sets the cancel flag and returns true; the result says so (the `cancelled` field of `ScanReport`, `HashReport`, `BatchReport`, `ExportReport`, `SyncReport`; `RunOutcome::Cancelled` for S12; `model_fetch` answers the model as `not_installed`). Paste, apply-preset and auto batches can be cancelled only before their commit transaction (one transaction: after it nothing is undone). `sync_setup`: the core kills the rclone OAuth process; nothing written. Returns false for a job that is unknown, ended or not cancellable (migrate, ensure_hashed, download_original, remove_from_cloud, empty_trash, a batch in its commit). The card jobs stop between files; what was copied, checked or deleted stays and a re-run does only the rest (entry 105) |
| Single-flight | a second job of a running kind, or a second `library_scan` of a folder being scanned → `E_JOB_BUSY`, nothing started. `library_remove_folder` during that folder's scan cancels the scan, waits for it to stop, then removes. S13: `library_trip_rename` and `library_trip_merge_apply` → `E_JOB_BUSY` while a card job (card_import, card_import_trips, card_cull, card_backup, card_free, backup_check, backup_restore), another trip rename or merge, or a scan of a library folder that is or holds either trip's folder runs; while one runs, card jobs and scans of those folders → `E_JOB_BUSY`. S04: `library_copy_restore` runs alone: `E_JOB_BUSY` while any job or trip rename runs, and every other job and trip rename is refused while it does |
| Busy (core) | `library_migrate_v1` while the CLI holds the lock → `E_LIBRARY_BUSY`; `sync_run` → `E_SYNC_BUSY`; `export_run` to a `dest` in use → `E_EXPORT_BUSY`; `model_fetch` of a model the CLI downloads, and `model_remove` while one of the two downloads it or an export that needs it runs → `E_JOB_BUSY`; `upscale_run` to a `dest_dir` whose export lock is held → `E_EXPORT_BUSY`, and while another process holds the library → `E_LIBRARY_BUSY`. Busy codes are the command's own error: no job, no job event (`model_fetch` against the CLI: `job_failed`) |

### 3.3 `IpcError`

`IpcError { code: ErrorCode, message: String, detail: Option<JSON> }`. `code` is the stable `E_*` code of the core error
(`EditError`, `RenderError`, `PreviewError`, `PresetError`, `SyncError`, `ExportError`, `ModelError`, and S12's `UpscaleError`) or a shell code below.
`message` is the one sentence the owning sheet defines, with its named data filled in; it may depend on the error's own
data (`E_PREVIEW_MEMORY` has `context: open | level`, with S03's two texts). A code never shown has `message = ""`.
`detail` is a JSON object of the named data, keyed by the owning sheet's names (`E_DOC_RANGE` → `{path, value, lo, hi}`).

| Code | When | Logged | The user sees |
|---|---|---|---|
| `E_IPC_ARG` | the non-document parts of a request do not deserialise into the request type | yes, as a bug | toast "Something went wrong. Please try again." |
| `E_INTERNAL` | a panic caught in a command or at a job's boundary | yes, with a backtrace | the same toast; the app stays open |
| `E_JOB_BUSY` | single-flight refusal (§3.2); a model that is being downloaded or used (item 11), with the core's sentence | no | toast "This is already running."; for a model S10 §2.7 |
| `E_V1` | a v1 card command (§3.1, v1 row) fails; `message` is v1's error text, `detail` absent (v1 errors carry no code) | yes | the Card step's error area |

### 3.4 Error registry (codes are unique across sheets; surface = where the UI shows `message`; S10 may move one)

| Owner (enum) | Codes | Surface |
|---|---|---|
| S01 (`EditError`) | `E_LIBRARY_NEWER`, `E_LIBRARY_IO`, `E_LIBRARY_BUSY` | start screen at start (S01); later: dialog |
| S01 | `E_DOC_NEWER`, `E_DOC_PARSE`, `E_PRESET_MISSING` | banner on the photo (S01 badge); copy: help line (S05); batch or export: "show details" dialog |
| S01 | `E_DOC_INVALID`, `E_DOC_RANGE`, `E_ARG` | inline by the control |
| S01 | `E_HISTORY_UNKNOWN`, `E_PHOTO_UNKNOWN` | toast; in a batch the "show details" dialog (S05) |
| S01 | `E_MIGRATE_ROW` | migration screen summary line (S01); details in a dialog |
| S02 (`RenderError`) | `E_DECODE_UNSUPPORTED`, `E_DECODE_CORRUPT`, `E_LUT_MISSING`, `E_RENDER_IO`, `E_RENDER_ENCODE`; `E_PICK_UNUSABLE` | banner on the photo, in export the "show details" dialog; help line |
| S03 (`PreviewError`) | `E_PREVIEW_GPU_LOST` (notice, `preview_notice`); `E_PREVIEW_MEMORY` | help line, once; banner on the photo (text by `context`) |
| S03 | `E_PREVIEW_SESSION`; `E_PREVIEW_SUPERSEDED` | not shown (`message` ""): the UI opens the photo again (logged); the answer is dropped |
| S04 (`EditError`) | `E_FOLDER_MISSING`, `E_FOLDER_DENIED`, `E_FOLDER_NESTED` | dialog |
| S04 | `E_FILE_UNREADABLE`; `E_FORMAT_UNSUPPORTED` | grid: S04's "cannot open" tile, Edit: banner on the photo, batch: "show details" dialog; toast |
| S05 (`EditError`) | `E_BATCH_STALE` | "show details" dialog (S05) |
| S04 (`EditError`) | `E_LIBRARY_COPY` | beside the list of copies |
| S05 (`EditError`) | `E_VERSION_LIMIT`, `E_VERSION_LAST`, `E_MASK_LIMIT` | help line |
| S06 (`PresetError`) | `E_PRESET_INVALID`, `E_PRESET_NEWER`, `E_SHARE_CORRUPT`, `E_SHARE_NEWER`, `E_SHARE_TOO_LARGE`, `E_SHARE_ARCHIVE`, `E_QR_NOT_FOUND` | import dialog |
| S06 | `E_SHARE_QR_TOO_LONG`, `E_SHARE_LUT`; `E_PRESET_RESERVED_ID` | share dialog (S06-A41); "Presets with problems" list (S06) in a dialog |
| S06 | `E_PRESET_BUILTIN`, `E_PRESET_UNKNOWN`, `E_PRESET_IO` | toast (`E_PRESET_IO` with `why: "exists"`: the UI asks to replace, §3.8) |
| S07 (`SyncError`) | `E_SYNC_OFFLINE`; `E_SYNC_BUSY` | help line (S07 status); not shown (`message` ""): the button shows the running sync |
| S07 | `E_SYNC_AUTH`, `E_SYNC_QUOTA`, `E_SYNC_RCLONE`, `E_SYNC_NEWER` | dialog (`E_SYNC_AUTH` with its sign-in button) |
| S07 | `E_SYNC_SIDECAR_INVALID`, `E_SYNC_VERIFY`, `E_SYNC_ORIGINAL_MISMATCH` | "Could not sync (n)" list (S07) in a dialog |
| S07 | `E_SYNC_DOWNLOAD`; `E_SYNC_PLAN`; `E_SYNC_LAST_COPY` | toast; the plan's confirm dialog; the apply job's result dialog (per skipped hash) |
| S08 (`ExportError`) | `E_EXPORT_SETTING`, `E_EXPORT_NAME`, `E_EXPORT_DEST`; `E_EXPORT_DISK_FULL`, `E_EXPORT_BUSY` | inline by the control; dialog |
| S08 | `E_EXPORT_WOULD_OVERWRITE`, `E_EXPORT_OFFLINE`, `E_EXPORT_PLAN` | "show details" dialog after the run (S08 §3.2) |
| S12 (`UpscaleError`) | `E_UPSCALE_NO_MODEL`, `E_UPSCALE_DOWNLOAD`, `E_UPSCALE_HASH`, `E_UPSCALE_MEMORY`, `E_UPSCALE_TOO_LARGE` | per S12 §4 (inline by the method or size control; toast; dialog; export: "show details" / plan `skipped`) |
| S13 (`TripError`) | `E_TRIP_EXISTS`, `E_TRIP_UNKNOWN`; `E_TRIP_COLLISION` (`detail.names`) | inline by the trip name field (Import step, rail rename); the merge dialog (names listed, Merge disabled). A trip `E_IPC_ARG` carries the core's sentence as `message` |
| S09 (`ModelError`) | `E_MODEL_OFFLINE`, `E_MODEL_DOWNLOAD`, `E_MODEL_HASH`, `E_MODEL_DISK`; `E_MODEL_MISSING` | in the model's row in Settings, a toast elsewhere; the plan's `skipped` and the report's `failed` (S08 item 22) |
| S09 | `E_IPC_ARG`, `E_INTERNAL`, `E_JOB_BUSY`; `E_V1` | toast; the Card step's error area (S10 §2.7.8) |

S08 cites S01's text for `E_DOC_PARSE` and `E_PRESET_MISSING` and S04's for `E_FILE_UNREADABLE`. The code grep over
S01–S08 also prints `E_DIR` and `E_VERSION`: not codes, but tails of `RAWFLOW_DATA_DIR`, `RAWFLOW_CACHE_DIR`, `PIPELINE_VERSION`.

### 3.5 Events (core → UI)

| Event | Payload | Sent when |
|---|---|---|
| `job_progress`, `job_done`, `job_failed` | `{ kind, job, done, total, current, files }` (`files` absent when empty); `{ kind, job, result: JobResult }`; `{ kind, job, error: IpcError }` | §3.2 |
| `library_changed` | `{ hashes: [Hash], folders: bool }` | after any command or job that changes library state, before that job's `job_done`; `folders` true when folders, pending files or pairs changed (`hashes` may then be empty); not after a call that wrote nothing |
| `photo_hashed` | `{ path, hash }` | each `on_hashed` call of `hash_pending` (S04 item 15) |
| `settings_changed` | `{ keys: [String] }` | after `set_setting`, and after `apply_remote_settings` returns true; `keys` = the keys whose value changed |
| `sync_status` | `{ status: SyncStatus }` | the command layer calls `sync::status()` and sends it: after `sync_setup`; when a sync job starts; while it runs, each time it differs from the last one sent; when it ends |
| `preview_notice` | `{ code, text }` | S03's one-time slower-preview notice (`code` = `E_PREVIEW_GPU_LOST`) |

### 3.6 Preview frame (raw response of `preview_render`, `preview_hover`, `preview_explain` and `preview_explain_pair`; all little-endian)

| Bytes | Content |
|---|---|
| 0–7; 8–15; 16–19; 20–23 | `request_id` u64; `session` u64; `width` u32; `height` u32 |
| 24; 25; 26; 27; 28–31 | `kind` u8 (0 main, 1 hover, 2 explain); `backend` u8 (0 GPU, 1 CPU); bit 0 of a u8: `embedded`, bit 1: nobody was found in the photo; u8 with bit `i` set when mask `i` of the document is not in the picture (S03 `Frame.skipped_masks`), because nobody was found when the mask looks for people and bit 1 is set, else because its model is missing; `ms` f32 (S03 `Frame.ms`) |
| 32 to 32 + `width` × `height` × 4 − 1 | RGBA, 8 bits per channel (S03 `Frame.rgba`) |

K2 (`docs/spikes.md`, 1600×1067 RGBA8 buffer, 6.8 MB, 100 frames): raw IPC response fetch min / median / p95 / max
2 / 3 / 3 / 11 ms; fetch + draw + next animation frame 12 / 16 / 17 / 18 ms (±1 ms, the webview rounds to whole ms).

### 3.7 Settings (added to `library.db` and `Library` by this sheet; additive to `schema_version` 1, as S04 does)

| Item | Contract |
|---|---|
| Table `ui_settings` | `id` INTEGER PK (always 1), `value` TEXT (JSON object ≤ 64 KiB; what S07 syncs as `settings/ui.json`), `rev` INTEGER (0), `device` TEXT, `vv` TEXT (JSON version vector, S07 §3.2; `{}`). Created with the defaults below when absent; an unreadable `value` is replaced by the defaults (logged with the old text) |
| Table `local_settings` | `key` TEXT PK, `value` TEXT (JSON); never synced, never sent anywhere |
| `Library::settings() -> Result<JSON, EditError>` | the `ui_settings` object, absent keys filled with defaults |
| `Library::set_setting(Setting) -> Result<Vec<String>, ExportError>` | one transaction; validates the key; returns the keys whose value changed (the command sends `settings_changed` with them); an unchanged value writes nothing and keeps `rev`; otherwise `rev = rev + 1`, `device` = this device, `vv[this device] = rev`. `Setting::from_json(key, value)` is the boundary for untyped input (unknown key or wrong type → `E_ARG`); `settings()` gives the default for a stored known key whose value is invalid. `apply_remote_settings` breaks an equal `(rev, device)` by the higher BLAKE3 of the canonical JSON (S07 `pick`) and refuses `rev > i64::MAX`, a `vv` over 64 entries, a device that is not 32 hex digits or a `vv` value < 1 (`E_ARG`) |
| `Library::apply_remote_settings(value, rev, device, vv) -> Result<bool, ExportError>` | called by S07; validates every known key; unknown keys are kept in the stored `value` untouched (as S07 keeps a sidecar's `doc`) and ignored by `settings()`; replaces `value`, `rev` and `device` only when `(rev, device)` wins (S07 `pick`); in every case stores `vv` as the entry-wise maximum of both (capped as S07 §3.5); true = `value` replaced |
| `Library::local_setting(key)`, `set_local_setting(key, value)` | read and write one `local_settings` row |
| Errors | unknown key, wrong JSON type or a limit below → `E_ARG` (S01); a `settings_set` whose resulting `value` would exceed 64 KiB → `E_ARG`; `export_settings` out of S08's ranges → `E_EXPORT_SETTING`; nothing written (`E_ARG`, `E_LIBRARY_*` arrive as `ExportError::Library(EditError)` and keep their inner code, S08 §4) |

| Store | Key (owner) | JSON type and limits | Default |
|---|---|---|---|
| synced | `paste_groups` (S05) | array of `Group` id strings, ≤ 11 | the six "yes" groups |
| synced | `show_paired_jpegs` (S04) | boolean | false |
| synced | `favourite_presets`, `hidden_presets` (S06) | array of preset id strings, ≤ 300 each | `[]` |
| synced | `author_name` (S06) | string, 1–80 characters, no control or bidirectional characters (S06 rules) | "Me" |
| synced | `export_settings` (S08) | object `ExportSettings` without `dest` (S08 §3.1: `format`, `quality`, `resize`, `enlarge`, `name`, `metadata`, `scope`, `jobs`) | S08's defaults |
| synced | `theme` (S10) | `"system"` \| `"light"` \| `"dark"` \| `"high-contrast"` | `"system"` |
| synced | `learning_mode` (S10/S12, blueprint §3.2a) | boolean | true |
| synced | `panel_layout` (S10 §2.4) | `{ pinned, hidden, promoted, reset_gen }`: three arrays of strings, each an S10 control id or an id this version does not know (accepted and kept, S10 §2.4), ≤ 200 each and an integer ≥ 0 | arrays empty, `reset_gen` 0 |
| synced | `show_backup` (S15 §5.2) | boolean: backing up and clearing the card are shown | false |
| synced | `import_style` (S15 §5.2) | `"cupboard"` \| `"light_table"` | `"cupboard"` |
| local | `control_usage` (blueprint §3.2a; S10 §2.4: runs in which the control was changed) | object: control id → integer ≥ 0 | `{}` |
| local | `control_usage_gen` (S10 §2.4) | integer ≥ 0 | 0 |
| local | `tips_dismissed` (S12 §2.1) | array of tip id strings, ≤ 100 | `[]` |
| local | `export_dest` (S08) | absolute path string | unset |
| local | `export_presets` (S15 §5.2) | array of the person's own `ExportPreset`s, ≤ 50; written by `export_preset_save` and `_remove`, not by the UI | unset |
| local | `export_preset` (S15 §5.2) | the name of the export preset used last; null: none | unset |
| local | `import_root` (S13 §3.7) | absolute path string: the folder card imports go into, as last chosen | unset |
| local | `google_photos` | the Google Photos account whose album gets every JPEG export; null: off | unset |
| local | `backup_dest_exports` (S13 §3.9) | the exports backup destination last chosen, same form as the RAW one | unset |
| local | `window` (S09); `last_folder` (S09) | object `{x, y, w, h}` of integers; integer `FolderId` | unset |
| local | `closeups_open`; `loupe_on` (S14, Edit Close-ups fold and its loupe); `prefer_offer_done` (S15 §4, the offer of "Which do you prefer?" was used or closed) | boolean | unset |

### 3.8 Security and paths

| Item | Rule |
|---|---|
| Content; CSP | only the bundled UI; `default-src 'self'; connect-src ipc: http://ipc.localhost; img-src 'self' asset: http://asset.localhost blob: data:; style-src 'self' 'unsafe-inline'` (the `connect-src` entry is what lets large preview frames use Tauri's fast message channel; Phase 1) |
| Capabilities | no file-system, shell or HTTP permission for the UI; the dialog plugin; the opener plugin with an `http`/`https` scope only, and no other opener permission |
| Asset protocol | scoped to `<cache_dir>/thumbs/` only |
| Read paths | `library_add_folder`, `preview_open`, `share_import_path` take any path the user chose in the dialog plugin |
| Write paths | only `share_export_path` writes to a user path here; export (S08), `sync_download_original` (S07 §3.5, into `sync_remote.download_dir`) and upscale (next row) follow their own sheets' rules. An existing target → `E_PRESET_IO`, `why: "exists"`; after the user confirms, the UI retries with `overwrite: true`, which the core accepts only when the target is not a known original (S01 `paths`) and not inside `<data_dir>` (else `E_PRESET_IO`, `why: "protected"`) |
| Upscale output | `upscale_run` writes only into a `dest_dir` the user chose in the dialog plugin (default: the local `export_dest`); a `dest_dir` inside `<data_dir>` → `E_ARG`; it never replaces a file (S12 §2.3) |
| External links | `open_external(credit, author, link)` → `share::open_link`: the link `credit.authors[author].links[link]` is taken from a `Credit` the core built, never as a URL from the UI; the core re-checks `clickable` (else `E_ARG`) and opens it through the opener plugin. The confirm dialog with the full URL is the UI's |
| Text | preset text, file names and sync text are rendered as text, never as HTML |
| Network | no telemetry, no update check. Only the core reaches the network: rclone during sync, backup and albums, and a model the person asked for (`model_fetch`, from the address pinned in the core) |

### 3.9 Generated types

`ts-rs` derives live in the core behind the cargo feature `ts` (off by default; `rawflow-app` enables it), so the CLI
build carries no extra dependency. Besides each request and response type the generator emits: `Setting` (a union, one
variant per §3.7 key with its typed value), `ErrorCode` (a string-literal union of every §3.3–3.4 code), `JobKind` (the
19 kinds of §3.2) and `JobResult` (a union tagged by `kind`, each variant holding that job's response type).

## 4. Failure modes

| Failure | The user sees | State left |
|---|---|---|
| Core error from a quick command or ending a job | `message` on its §3.4 surface | as the owning sheet's §4 says; an ended job leaves `JobTable` |
| `E_IPC_ARG` | toast "Something went wrong. Please try again." | core not called; nothing written; log line |
| `E_INTERNAL` (command or job) | the same toast; the window stays open and later commands answer | transaction rolled back; `Library` mutex cleared; log line with backtrace |
| Start: `E_LIBRARY_NEWER` / `E_LIBRARY_IO`; `E_LIBRARY_BUSY`; migrate `job_failed` | start screen with the error and Quit; also Retry for the last two | nothing written; no workspace opens |
| `E_JOB_BUSY` or a core busy code on a job command | its §3.4 surface | the running job continues; nothing started |
| Job cancelled | `job_done` whose result says cancelled | committed work stays (S04 item 7, S08 item 11); a batch cancelled before its commit changes no photo |
| Quit with jobs running | the window closes within 10 s | stopped between items; an abandoned job resumes on its next run |
| Old or foreign frame; `E_PREVIEW_SUPERSEDED`; `E_PREVIEW_SESSION` | nothing (frame or answer dropped; the photo reopened) | the drawn frame stays; logged |
| Settings key unknown or value invalid | `E_ARG` or `E_EXPORT_SETTING` inline | nothing written; `rev` unchanged |
| Unreadable `ui_settings` row | default settings | row replaced by defaults; old text in the log |
| Link not clickable or another scheme; remote script or inline handler | nothing opens; nothing runs (CSP) | nothing |
| Network off at start; log reaches 2 MiB | normal start; nothing | nothing; log rotated, 5 files kept |

## 5. Acceptance cases

| Id | Case |
|---|---|
| S09-A1 | Every §3.1 command has a Rust test named after it that calls the command function with a temp library and no window and gets what the core function returns for the same input; a test fails when a registered command is not in §3.1 or a §3.1 command is not registered. It checks the commands built up to `exited_phase` (card at Phase 4, upscale at Phase 7). |
| S09-A2 | Adding a field to a request type (in the core, or in `crates/api` after the S14 extraction) without re-running `cargo test -p rawflow-app export_bindings` fails the CI bindings step; after re-running and committing `app/src/bindings/` it passes. `cargo tree -p rawflow-cli -e normal` lists no `ts-rs` (the `ts` derives sit behind the `ts` feature of `rawflow-core` and `rawflow-api`, which the CLI never enables; S14-A13). |
| S09-A3 | A lint step finds no call of Tauri's `invoke` and no command-name string in `app/src/` outside `app/src/bindings/`; the generated `ErrorCode` union holds every code of §3.4 and `JobKind` the 19 kinds of §3.2 (those built up to `exited_phase`: card at Phase 4, upscale at Phase 7). |
| S09-A4 | `library_set_rating` with rating 6 returns `{ code: "E_ARG", message: S01's sentence with name and why, detail: {name, why} }`; the component shows that `message` inline. |
| S09-A5 | `library_commit` with `doc_json` `{"v":2,"ops":[{"basic":{"exposure_ev":99}}]}` returns `E_DOC_RANGE` with `detail` `{path, value: 99, lo: -3, hi: 3}`; `{"v":2,"bogus":1}` returns `E_DOC_INVALID`; `not json` returns `E_DOC_PARSE`; nothing is written. |
| S09-A6 | A command made to panic returns `E_INTERNAL` with a backtrace in the log; a `library_scan` job made to panic ends with `job_failed` `E_INTERNAL`; after each, `library_state` succeeds and the window stays open. |
| S09-A7 | `library_state` with `hash: 5` returns `E_IPC_ARG` and the UI shows "Something went wrong. Please try again."; a test over every variant of the eight error enums (`ModelError` among them; S12 adds `UpscaleError`) finds each code in §3.4, with `message` "" exactly for `E_PREVIEW_SESSION`, `E_PREVIEW_SUPERSEDED`, `E_SYNC_BUSY`. |
| S09-A8 | `library_scan` on a folder of 1,000 files returns a `JobId` before the first `job_progress`; `job_done` carries `kind` `scan` and the `ScanReport`. |
| S09-A9 | A job whose core function reports progress 1,000 times within 1 s sends at most 10 `job_progress` events in any 1 s window; `library_migrate_v1` sends exactly two: 0 of 1, then 1 of 1. |
| S09-A10 | `job_cancel` during `library_scan` returns true and gives `ScanReport.cancelled` true; during `export_run`, `ExportReport.cancelled` true and no `.rawflow-tmp` left; on a running `sync_download_original`, an ended job or an unknown id it returns false. |
| S09-A11 | `export_run` whose `dest` was removed after the plan ends with `job_failed` carrying `E_EXPORT_DEST`. |
| S09-A12 | With another process running sync, `sync_run` returns `E_SYNC_BUSY`; with another process exporting to `/d`, `export_run` to `/d` returns `E_EXPORT_BUSY`; with the CLI holding the library lock, `library_migrate_v1` returns `E_LIBRARY_BUSY`; with another process holding the export lock of `/d`, `upscale_run` to `/d` returns `E_EXPORT_BUSY`; each with no `JobId` and no job event. |
| S09-A13 | On a 4-core machine the job pool has 2 threads; with a `library_scan` and an `export_run` occupying both, `preview_render` and `library_state` each answer before any job ends. |
| S09-A14 | A `library_commit` that changes the document sends one `library_changed` with that hash and `folders` false; the same commit again sends none; `library_add_folder` sends `folders` true; a `workflow_paste_batch` job sends `library_changed` before its `job_done`. |
| S09-A15 | `library_hash_pending` over 3 pending files sends 3 `photo_hashed` events whose `hash` is each file's BLAKE3; the selection component, given those events, passes the same cases as S04's `swap_key` case. |
| S09-A16 | `sync_setup` ending sends one `sync_status`; a sync job sends one at start, one per status change while running and one at the end; no two consecutive events while running carry the same status. |
| S09-A17 | A `preview_render` answer for request 7, session 3, at 1600×1067 is 32 + 6,828,800 bytes; the header decodes as 7, 3, 1600, 1067, `kind` 0, `backend` 0 or 1, `embedded` 0 or 1, byte 27 zero, `ms` ≥ 0; a `preview_hover` answer has `kind` 1; `preview_histogram` answers JSON of S03's `Histogram`. |
| S09-A18 | The canvas, given main frames of session A with ids 5 then 4, draws only 5. After switching to photo B: A's frame 40 arriving late is dropped and B's frame 1 is drawn. With main frame 40 drawn, hover frame 3 is drawn (its own pair); a hover frame 2 after it is dropped. |
| S09-A19 | A library with `schema_version` 2 gives the start screen with S01's `E_LIBRARY_NEWER` text and Quit only; `library.db` has the same BLAKE3 afterwards. |
| S09-A20 | Another process holding the library lock gives the start screen with S01's `E_LIBRARY_BUSY` text, Retry and Quit; Retry after the lock is released opens the workspace. A `library.db` of random bytes gives S01's `E_LIBRARY_IO` text; nothing written in either case. |
| S09-A21 | With one v1 index present, start runs `library_migrate_v1` as a job, shows the progress screen, then "Imported edits from N shoots (M photos). K skipped — show details." With a failpoint making `migrate_v1` fail with `E_LIBRARY_IO`, the start screen shows that text with Retry and Quit and no workspace opens. |
| S09-A22 | With `last_folder` set to an added folder, start shows that folder; with it unset, the Library workspace's empty state; with its path unplugged, "All folders" with that folder shown offline; with it naming a removed folder, "All folders". |
| S09-A23 | `settings_set` of an unknown key, `show_paired_jpegs` = `"yes"`, 301 `favourite_presets`, a value that would make `ui_settings.value` exceed 64 KiB, 12 `paste_groups`, `author_name` "" or 81 characters or holding U+202E, and `local_set("window", 5)` each return `E_ARG`; `export_settings` with `quality` 0 returns `E_EXPORT_SETTING`; none writes. `settings_set` of `author_name` "Ana" raises `rev` by 1, sets `device` to this device and sends `settings_changed { keys: ["author_name"] }`. |
| S09-A24 | After `local_set` of `control_usage` and `window`, neither appears in `settings_get()` nor in the uploaded `settings/ui.json`. |
| S09-A25 | A second launch focuses the first window; one process and one window remain; the window cannot be resized below 1100 × 700 logical pixels. |
| S09-A26 | While the CLI holds the library lock, `library_commit` returns `E_LIBRARY_BUSY` and the UI shows S01's text; when the next command succeeds, the open view is read again. Focusing the window reads the open view again. |
| S09-A27 | A test page in the bundled webview with `<script src="https://example.com/x.js">` and `<img src="x" onerror="...">` runs neither; both are reported as CSP violations. |
| S09-A28 | The capability file lists the dialog plugin and exactly one opener permission scoped to `http://*` and `https://*`, and no `fs`, `shell` or `http` permission. `open_external` with a clickable index opens after the UI's confirm dialog shows the full URL; with a non-clickable index (a `file:` or `javascript:` link) it returns `E_ARG` and opens nothing. |
| S09-A29 | A thumbnail under `<cache_dir>/thumbs/` loads through the asset protocol; an original's path through it is refused. |
| S09-A30 | A preset and a file named `<img src=x onerror=alert(1)>` show as literal text; no element is created. |
| S09-A31 | With the network off the app starts to the Library workspace; with sync off, open folder → edit → export opens no network socket. |
| S09-A32 | Writing 11 MiB of log lines leaves `rawflow.log` plus at most 4 rotated files, each at most 2 MiB. |
| S09-A33 | After errors on `/Users/a/Photos/Trip/IMG_1.ARW` the log holds `IMG_1.ARW` and the code, and not `/Users/a/Photos`. |
| S09-A34 | Thin slice through the command layer: `library_add_folder` → `library_scan` → `library_hash_pending` → `library_commit` → `export_plan` → `export_run` writes one JPEG; `library_export_counts` shows it exported. |
| S09-A35 | Phase 7: the built app bundle holds the rclone sidecar binary. |
| S09-A36 | `preview_pick_white` on a grey patch returns gains each within 0.25..4; on a clipped white patch `E_PICK_UNUSABLE`; the GPU-loss notice arrives as `preview_notice { code: "E_PREVIEW_GPU_LOST", text }`; `E_PREVIEW_MEMORY` with `context` `open` and `level` carries S03's two texts. |
| S09-A37 | `share_import_path` on a preset file and on a PNG holding a preset QR code each return `Imported` and install nothing; `share_export_path` onto a new path writes it; onto an existing file returns `E_PRESET_IO` `why: "exists"`, and with `overwrite: true` replaces it; onto a known original, or a file inside `<data_dir>`, is refused even with `overwrite: true`. |
| S09-A38 | `library_folders` after adding two folders returns both in path order with `photos` and `pending` counts; after unplugging one, it is `offline`. |
| S09-A39 | The UI listener, given `job_progress` and `job_done` for job 9 before the `library_scan` answer returns id 9 (an empty folder), applies them when the id arrives and closes the progress screen. |
| S09-A40 | A second `library_scan` of folder 1 while folder 1 is scanned returns `E_JOB_BUSY` "This is already running." and starts nothing; a scan of folder 2 at the same time starts; a second `export_run` while one runs returns `E_JOB_BUSY`. |
| S09-A41 | `library_remove_folder(1)` during folder 1's scan ends that scan with `ScanReport.cancelled` true, then removes the folder; no `pending_files` row of folder 1 remains. |
| S09-A42 | Quit during `export_run` of 100 photos closes within 10 s and leaves no `.rawflow-tmp`; the next `export_plan` with `scope` `Pending` holds only the photos not written. |
| S09-A43 | `job_cancel` on `workflow_paste_batch` over 50 pending files during hashing returns true and no photo's document changes; once its commit has started it returns false and all 50 change. `job_cancel` on `sync_setup` waiting for OAuth returns true, no rclone process remains, and `sync_remote` is not written. |
| S09-A44 | A library created without `ui_settings` and `local_settings` gets both on open, `settings_get()` returns every §3.7 default (`theme` `"system"`, `learning_mode` true, `panel_layout` arrays empty and `reset_gen` 0), and `schema_version` stays 1. |
| S09-A45 | A `ui_settings.value` of `not json` is replaced by the defaults on open and the log holds the old text; `apply_remote_settings` with a higher `(rev, device)` and an extra key `zzz` applies the known keys, keeps `zzz` in `ui_settings.value`, `settings_get()` does not return it, returns true and sends `settings_changed`, and the next run transfers nothing; with a lower pair it returns false, leaves `value`, `rev` and `device` unchanged, sends no `settings_changed`, and stores the entry-wise maximum `vv`. |
| S09-A46 | With 4 × cores `library_thumbnail` calls parked on the decode gate (its one background permit held), each spawned on the async runtime as the registry's wrappers spawn it, all of them start and `preview_backend` answers in under 50 ms. |
| S09-A47 | Model download (core `models::fetch`) against a server on this computer: the right file is checked and renamed, progress ends at its size, and a second call asks nothing of the network. Other bytes, too many, too few, a connection that breaks and a 404 each fail, leave neither the model nor its `.part`, and the next try works; so does a try over a `.part` left by a crash. Nobody listening is "You're offline, …". A cancel ends a download whose server says nothing; while it ran the state was `downloading` and a second download or a removal was refused with `E_JOB_BUSY`. While an export holds the model a removal is refused with the same code and the model stays `installed`. |
| S09-A48 | The `model_fetch` job: cancelled, it ends with `job_done` and the model `not_installed`; with a wrong file, with `job_failed`, `E_MODEL_HASH` and the core's words. A second one meanwhile is `E_JOB_BUSY`. |
| S09-A49 | `edit_local` and the three `preview_local_*` commands answer what the core does; a ninth mask is `E_MASK_LIMIT`. `show_mask` changes a frame whose masks have every slider at 0; a sky mask second in the list gives byte 27 = 2; nobody found for mask 0 and no model for mask 7 give byte 26 = 2 and byte 27 = 129. |

## 6. Non-goals

- Auto-update; multiple windows; plugins or scripting; Windows and Linux builds (the code stays portable); a mobile app.
- The direct-surface preview route (S03). Menus, shortcuts and view layout (S10).
- Any rule, pixel maths, file rule or sync rule in `rawflow-app` or `app/src/` (ENGINEERING §2.2).

## 7. Open questions

| # | Question | Owner | Proposed here |
|---|---|---|---|
| Q12 | Does a real-window end-to-end driver exist for Tauri 2 on macOS? | orchestrator, Phase 1 | S09-A34 plus component tests |
