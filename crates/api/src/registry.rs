// SPDX-License-Identifier: GPL-3.0-or-later
//! The one command table (S09 §3.1, S14 §2.1 item 2). [`for_each_command!`](crate::for_each_command)
//! holds the rows and hands them to a callback macro, so every expansion reads the same list:
//!
//! - here, [`commands()`], the list the TypeScript generator and the registry tests read,
//!   [`dispatch`], a `match` on the name that `rawflow serve` calls, and (feature `schema`)
//!   `schema_table()`, which the JSON Schema export reads (S14 §2.10 item 2);
//! - in `app/src-tauri`, the `#[tauri::command(async)]` wrappers and the invoke handler, so the
//!   Tauri crate keeps every `tauri` item.
//!
//! Every front door runs a command through [`call`]: a request that does not deserialise is
//! `E_IPC_ARG` before the core is called, a panic is `E_INTERNAL` (`error::guard`), and an error
//! the command returned is logged with its code (S09 §2 item 12).

use crate::commands::*;
use crate::error::{guard, IpcError};
use crate::jobs::{Emit, JobId};
use rawflow_core::auto::{AutoFix, AutoReplaces};
use rawflow_core::backup::{BackupPhoto, BackupRun, RestorePlan};
use rawflow_core::cloud::CloudPlaces;
use rawflow_core::details::Details;
use rawflow_core::edit::{
    CropNudge, CropSwap, CurveEdit, EditDoc, ExplainPlan, FineTune, LocalEdit, LocalMask, Panel,
    PreferPair,
};
use rawflow_core::export::{ExportPlan, ExportPresets, ExportSample};
use rawflow_core::level::Levelled;
use rawflow_core::library::{
    BatchReport, CopyPlan, Counts, ExportState, Folder, FolderId, HistoryEntry, HistoryRow, Item,
    LibraryCopy, Meta, PanelState, PhotoInfo, PhotoState, PhotoVersions, Query,
};
use rawflow_core::models::ModelInfo;
use rawflow_core::notes::Severity;
use rawflow_core::preset::InstallOutcome;
use rawflow_core::presets::{PresetEntry, PresetShelves};
use rawflow_core::preview::{
    Backend, CropFrame, Histogram, LocalMarks, LocalPoints, RetouchMarks, RetouchPoint,
    RetouchSource, SessionId,
};
use rawflow_core::share::Credit;
use rawflow_core::trips::{CardPhoto, MergePlan, Trip, TripPlan, TripStatus};
use rawflow_core::workflow::AutoDoc;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// The rows of the command table: `name (Request => Response) Kind;`, in registration order.
/// `$cb` is a macro that receives them all; the request and response type names resolve where
/// `$cb` expands, so its module imports them (as this one and the Tauri `registry.rs` do).
// Phases 1, 3 and 4 (S09 §3.1), and S13's trips. Later phases add their rows here; `exited_phase` in the S09-A1 test follows.
#[macro_export]
macro_rules! for_each_command {
    ($cb:ident) => {
        $cb! {
            library_add_folder (AddFolderReq => FolderId) Quick;
            library_folders (() => Vec<Folder>) Quick;
            library_scan (ScanReq => JobId) Job;
            library_hash_pending (HashPendingReq => JobId) Job;
            library_ensure_hashed (EnsureHashedReq => JobId) Job;
            library_query (Query => Vec<Item>) Quick;
            library_thumbnail (ThumbnailReq => PathBuf) Quick;
            library_state (HashReq => PhotoState) Quick;
            library_commit (CommitReq => bool) Quick;
            library_undo (HashReq => bool) Quick;
            library_redo (HashReq => bool) Quick;
            library_reset (HashReq => bool) Quick;
            library_restore (RestoreReq => bool) Quick;
            library_snapshot (SnapshotReq => ()) Quick;
            library_history (HashReq => Vec<HistoryEntry>) Quick;
            library_history_rows (HashReq => Vec<HistoryRow>) Quick;
            library_history_go (RestoreReq => bool) Quick;
            library_history_name (HistoryNameReq => ()) Quick;
            library_history_doc (RestoreReq => EditDoc) Quick;
            library_undo_batch (UndoBatchReq => BatchReport) Quick;
            library_migrate_v1 (MigrateReq => JobId) Job;
            library_metadata (MetadataReq => Meta) Quick;
            library_details (DetailsReq => Details) Quick;
            library_info_get (HashReq => PhotoInfo) Quick;
            library_info_set (InfoSetReq => ()) Quick;
            library_versions (HashReq => PhotoVersions) Quick;
            library_version_add (VersionAddReq => VersionsReply) Quick;
            library_version_switch (VersionReq => VersionsReply) Quick;
            library_version_rename (VersionRenameReq => VersionsReply) Quick;
            library_version_duplicate (VersionReq => VersionsReply) Quick;
            library_version_copy_from (VersionReq => VersionsReply) Quick;
            library_version_delete (VersionReq => VersionsReply) Quick;
            library_set_rating (SetRatingReq => ()) Quick;
            library_set_flag (SetFlagReq => ()) Quick;
            library_set_flags (SetFlagsReq => JobId) Job;
            library_export_counts (() => Counts) Quick;
            library_export_state (HashReq => ExportState) Quick;
            export_plan (ExportPlanReq => ExportPlan) Quick;
            export_run (ExportRunReq => JobId) Job;
            export_sample (ExportSampleReq => ExportSample) Quick;
            export_presets (() => ExportPresets) Quick;
            export_preset_use (ExportPresetReq => ExportPresets) Quick;
            export_preset_save (ExportPresetSaveReq => ExportPresets) Quick;
            export_preset_remove (ExportPresetReq => ExportPresets) Quick;
            workflow_paste_batch (PasteBatchReq => JobId) Job;
            workflow_apply_preset_batch (ApplyPresetBatchReq => JobId) Job;
            workflow_auto_batch (AutoBatchReq => JobId) Job;
            workflow_auto (HashReq => AutoDoc) Quick;
            edit_reset_group (ResetGroupReq => EditDoc) Quick;
            edit_rotate (RotateReq => EditDoc) Quick;
            edit_flip (FlipReq => EditDoc) Quick;
            edit_crop_nudge (CropNudgeReq => [f64; 4]) Quick;
            edit_crop_snap (CropSnapReq => CropNudge) Quick;
            edit_crop_fit (CropFitReq => [f64; 4]) Quick;
            edit_crop_swap (CropSwapReq => CropSwap) Quick;
            edit_curve (CurveReq => CurveEdit) Quick;
            edit_local (LocalReq => LocalEdit) Quick;
            edit_before_doc (BeforeDocReq => EditDoc) Quick;
            edit_origin_label (OriginLabelReq => String) Quick;
            edit_panel (() => Panel) Quick;
            edit_panel_state (() => PanelState) Quick;
            edit_panel_change (PanelChangeReq => PanelState) Quick;
            edit_panel_used (PanelUsedReq => ()) Quick;
            edit_explain_plan (ExplainPlanReq => ExplainPlan) Quick;
            edit_fine_tune (FineTuneReq => FineTune) Quick;
            preview_backend (() => Backend) Quick;
            preview_open (PreviewOpenReq => SessionId) Quick;
            preview_close (PreviewCloseReq => ()) Quick;
            preview_render (PreviewRenderReq => Vec<u8>) Raw;
            preview_hover (PreviewHoverReq => Vec<u8>) Raw;
            preview_look_thumbs (PreviewLookThumbsReq => Vec<u8>) Raw;
            preview_histogram (PreviewHistogramReq => Histogram) Quick;
            preview_explain (PreviewExplainReq => Vec<u8>) Raw;
            preview_explain_pair (PreviewExplainPairReq => Vec<u8>) Raw;
            preview_pick_white (PickWhiteReq => [f32; 2]) Quick;
            preview_crop_frame (PreviewHistogramReq => CropFrame) Quick;
            preview_level_lines (LevelLinesReq => Levelled) Quick;
            preview_retouch_point (RetouchPointReq => RetouchPoint) Quick;
            preview_retouch_source (RetouchSourceReq => RetouchSource) Quick;
            preview_retouch_marks (RetouchMarksReq => RetouchMarks) Quick;
            preview_local_new (LocalNewReq => LocalMask) Quick;
            preview_local_points (LocalPointsReq => LocalPoints) Quick;
            preview_local_marks (RetouchMarksReq => LocalMarks) Quick;
            preview_faces (PreviewHistogramReq => Vec<[f64; 4]>) Quick;
            preview_focus_map (PreviewHistogramReq => FocusMap) Quick;
            auto_reason_parts (ReasonPartsReq => Vec<(String, Vec<String>)>) Quick;
            preset_list (() => Vec<PresetEntry>) Quick;
            preset_shelf_query (ShelfQueryReq => PresetShelves) Quick;
            preset_get (PresetIdReq => String) Quick;
            preset_from_edit (PresetFromEditReq => String) Quick;
            preset_install (PresetInstallReq => InstallOutcome) Quick;
            preset_update (PresetUpdateReq => ()) Quick;
            preset_delete (PresetIdReq => ()) Quick;
            share_credit (PresetJsonReq => Credit) Quick;
            library_preset_usage (PresetIdReq => u64) Quick;
            share_import_path (SharePathReq => ImportedReply) Quick;
            share_export_path (ShareExportReq => ()) Quick;
            share_to_code (PresetJsonReq => String) Quick;
            share_from_code (ShareCodeReq => String) Quick;
            share_qr_png (QrPngReq => Vec<u8>) Raw;
            open_external (OpenExternalReq => ()) Quick;
            settings_get (() => Value) Quick;
            settings_set (SettingsSetReq => ()) Quick;
            local_get (LocalGetReq => Value) Quick;
            local_set (LocalSetReq => ()) Quick;
            job_cancel (JobCancelReq => bool) Quick;
            app_paths (() => AppPaths) Quick;
            library_remove_folder (FolderId => ()) Quick;
            card_import (CardImportReq => JobId) Job;
            card_cull (CardCullReq => JobId) Job;
            card_backup_plan (CardBackupReq => BackupPlan) Quick;
            card_backup_apply (CardBackupReq => JobId) Job;
            card_free_plan (CardFreePlanReq => CardFreePlan) Quick;
            card_free_apply (CardFreeApplyReq => JobId) Job;
            card_trips_plan (CardTripsPlanReq => TripPlan) Quick;
            card_photos (CardTripsPlanReq => Vec<CardPhoto>) Quick;
            card_trips_rows (CardTripsRowsReq => CardTripsRows) Quick;
            card_trips_merge (CardTripsMergeReq => CardTripsRows) Quick;
            card_import_trips (CardImportTripsReq => JobId) Job;
            library_trips (() => Vec<Trip>) Quick;
            library_trip_status (TripStatusReq => TripStatus) Quick;
            backup_runs (() => Vec<BackupRun>) Quick;
            backup_check (BackupCheckReq => JobId) Job;
            backup_photos (BackupPhotosReq => Vec<BackupPhoto>) Quick;
            backup_restore_plan (BackupRestorePlanReq => RestorePlan) Quick;
            backup_restore_apply (BackupRestoreApplyReq => JobId) Job;
            library_trip_rename (TripRenameReq => Trip) Quick;
            library_trip_merge_plan (TripMergeReq => MergePlan) Quick;
            library_trip_merge_apply (TripMergeReq => JobId) Job;
            library_grid_query (GridQueryReq => Vec<Item>) Quick;
            library_apply_preset (ApplyPresetReq => PhotoState) Quick;
            photo_notes (PhotoNotesReq => PhotoNotes) Quick;
            photo_check (PhotoCheckReq => JobId) Job;
            library_notes_summary (LibraryNotesSummaryReq => BTreeMap<String, Severity>) Quick;
            edit_auto_light (HashReq => EditDoc) Quick;
            edit_auto_noise (HashReq => EditDoc) Quick;
            edit_auto (EditAutoReq => AutoFix) Quick;
            edit_auto_take_back (EditAutoTakeBackReq => EditDoc) Quick;
            edit_auto_replaces (EditAutoReplacesReq => AutoReplaces) Quick;
            edit_auto_batch (EditAutoBatchReq => JobId) Job;
            edit_quick_batch (EditQuickBatchReq => BatchReport) Quick;
            edit_prefer_pair (EditPreferPairReq => Option<PreferPair>) Quick;
            subject_model_available (() => bool) Quick;
            clipboard_list (() => Vec<ClipboardEntry>) Quick;
            clipboard_add (ClipboardAddReq => Vec<ClipboardEntry>) Quick;
            clipboard_pin (ClipboardIndexReq => Vec<ClipboardEntry>) Quick;
            clipboard_unpin (ClipboardIndexReq => Vec<ClipboardEntry>) Quick;
            clipboard_remove (ClipboardIndexReq => Vec<ClipboardEntry>) Quick;
            cloud_places (() => CloudPlaces) Quick;
            cloud_connect (CloudConnectReq => JobId) Job;
            cloud_album (CloudAlbumReq => JobId) Job;
            library_copies (() => Vec<LibraryCopy>) Quick;
            library_copy_daily (() => JobId) Job;
            library_copy_plan (LibraryCopyReq => CopyPlan) Quick;
            library_copy_restore (LibraryCopyReq => JobId) Job;
            models_status (() => Vec<ModelInfo>) Quick;
            model_fetch (ModelReq => JobId) Job;
            model_remove (ModelReq => ModelInfo) Quick;
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Answers directly.
    Quick,
    /// Returns a `JobId`; progress and result arrive as events.
    Job,
    /// Answers with raw bytes (preview frames, §3.6); TypeScript gets an `ArrayBuffer`.
    Raw,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInfo {
    pub name: &'static str,
    pub kind: Kind,
    /// TypeScript name of the request; `None` for a command without one.
    #[cfg(feature = "ts")]
    pub req: Option<String>,
    /// TypeScript name of the answer.
    #[cfg(feature = "ts")]
    pub res: String,
}

/// One row of `schema_table()`: a command's request and response schemas (S14 §2.1 item 2), each a
/// `$ref` into the generator's definitions or an inline schema built from them.
#[cfg(feature = "schema")]
#[derive(Debug, Clone)]
pub struct SchemaRow {
    pub name: &'static str,
    pub kind: Kind,
    /// `None` for a command without a request (`()`).
    pub req: Option<schemars::schema::Schema>,
    /// `None` for a Raw row: it answers bytes, not JSON.
    pub res: Option<schemars::schema::Schema>,
}

/// What [`dispatch`] answers, in process (S14 §2.1 item 2); serve turns it into a reply line.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// A Quick row's response, or a Job row's `JobId`, as JSON.
    Json(Value),
    /// A Raw row's bytes (preview frames, the QR PNG).
    Bytes(Vec<u8>),
    Err(IpcError),
}

/// The request of a command: anything that does not deserialise is `E_IPC_ARG`, the core is not called.
pub fn parse<T: DeserializeOwned>(v: Value) -> Result<T, IpcError> {
    serde_json::from_value(v).map_err(IpcError::ipc_arg)
}

/// Logs an error a command returned: its code and context (S09 §2 item 12). `E_JOB_BUSY` is not logged
/// (§3.3); `E_IPC_ARG` and `E_INTERNAL` already were, where they arose, with their cause.
fn logged<T>(command: &str, r: Result<T, IpcError>) -> Result<T, IpcError> {
    use crate::error::ErrorCode::{E_INTERNAL, E_IPC_ARG, E_JOB_BUSY};
    if let Err(e) = &r {
        if !matches!(e.code, E_JOB_BUSY | E_IPC_ARG | E_INTERNAL) {
            crate::log::error(command, e);
        }
    }
    r
}

/// One command call, the same for every front door: parse the request, run `f` inside the panic
/// boundary, log what it returned.
pub fn call<Q: DeserializeOwned, R>(
    command: &str,
    req: Value,
    f: impl FnOnce(Q) -> Result<R, IpcError>,
) -> Result<R, IpcError> {
    logged(
        command,
        guard(|| {
            let req = parse::<Q>(req)?;
            // S14 §3.6: inside the panic boundary, before the command body.
            rawflow_core::failpoint!("dispatch.before_call");
            f(req)
        }),
    )
}

/// A Quick or Job row's answer as JSON. A response that does not serialise is a bug: `E_INTERNAL`.
fn json<T: Serialize>(command: &str, r: Result<T, IpcError>) -> Reply {
    match r.map(|v| serde_json::to_value(v)) {
        Ok(Ok(v)) => Reply::Json(v),
        Ok(Err(e)) => {
            crate::log::bug(
                "E_INTERNAL",
                &format!("the answer of {command} did not serialise: {e}"),
            );
            Reply::Err(IpcError::internal())
        }
        Err(e) => Reply::Err(e),
    }
}

/// TypeScript spelling of `T`, as it appears in a signature.
#[cfg(feature = "ts")]
pub fn ts_name<T: ts_rs::TS>() -> String {
    T::name(&ts_rs::Config::default())
}

#[cfg(feature = "ts")]
fn ts_req<T: ts_rs::TS + 'static>() -> Option<String> {
    use std::any::TypeId;
    let cfg = ts_rs::Config::default();
    let tid = TypeId::of::<T>();
    if tid == TypeId::of::<ClipboardAddReq>() || tid == TypeId::of::<ClipboardIndexReq>() {
        return Some(T::inline(&cfg));
    }
    let n = ts_name::<T>();
    (n != "null").then_some(n)
}

#[cfg(feature = "ts")]
fn ts_res<T: ts_rs::TS + 'static>() -> String {
    use std::any::TypeId;
    let cfg = ts_rs::Config::default();
    if TypeId::of::<T>() == TypeId::of::<FocusMap>() {
        T::inline(&cfg)
    } else if TypeId::of::<T>() == TypeId::of::<Vec<ClipboardEntry>>() {
        format!("Array<{}>", <ClipboardEntry as ts_rs::TS>::inline(&cfg))
    } else {
        ts_name::<T>()
    }
}

/// The schema of a request type; `None` for `()`, a command without a request.
#[cfg(feature = "schema")]
fn schema_req<T: schemars::JsonSchema + 'static>(
    g: &mut schemars::gen::SchemaGenerator,
) -> Option<schemars::schema::Schema> {
    use std::any::TypeId;
    (TypeId::of::<T>() != TypeId::of::<()>()).then(|| g.subschema_for::<T>())
}

macro_rules! api_table {
    (@reply Raw, $command:expr, $r:expr) => {
        match $r {
            Ok(bytes) => Reply::Bytes(bytes),
            Err(e) => Reply::Err(e),
        }
    };
    (@reply $kind:ident, $command:expr, $r:expr) => {
        json($command, $r)
    };
    (@res Raw, $res:ty) => {
        "ArrayBuffer".to_string()
    };
    (@res $kind:ident, $res:ty) => {
        ts_res::<$res>()
    };
    (@schema_res Raw, $res:ty, $g:expr) => {
        None
    };
    (@schema_res $kind:ident, $res:ty, $g:expr) => {
        Some($g.subschema_for::<$res>())
    };
    ($($name:ident ($req:ty => $res:ty) $kind:ident;)*) => {
        /// The registered commands, in registration order.
        pub fn commands() -> Vec<CommandInfo> {
            vec![$(CommandInfo {
                name: stringify!($name),
                kind: Kind::$kind,
                #[cfg(feature = "ts")]
                req: ts_req::<$req>(),
                #[cfg(feature = "ts")]
                res: api_table!(@res $kind, $res),
            }),*]
        }

        /// Every command with its request and response schemas, in registration order; the types
        /// land in `g`'s definitions (S14 §2.10 item 2).
        #[cfg(feature = "schema")]
        pub fn schema_table(g: &mut schemars::gen::SchemaGenerator) -> Vec<SchemaRow> {
            vec![$(SchemaRow {
                name: stringify!($name),
                kind: Kind::$kind,
                req: schema_req::<$req>(g),
                res: api_table!(@schema_res $kind, $res, g),
            }),*]
        }

        /// Runs the command `name` with the JSON request `req`, as the Tauri wrapper of the same
        /// row does. An unknown name, like a `req` that does not deserialise, is `E_IPC_ARG`.
        pub fn dispatch(state: &Arc<AppState>, emit: &Arc<dyn Emit>, name: &str, req: Value) -> Reply {
            match name {
                $(stringify!($name) => api_table!(
                    @reply $kind,
                    stringify!($name),
                    call(stringify!($name), req, |r: $req| -> Result<$res, IpcError> {
                        crate::commands::$name(state, emit, r)
                    })
                ),)*
                _ => Reply::Err(IpcError::ipc_arg(format_args!("unknown command {name:?}"))),
            }
        }
    };
}

crate::for_each_command!(api_table);
