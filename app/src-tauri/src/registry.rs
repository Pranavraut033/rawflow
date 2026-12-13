// SPDX-License-Identifier: GPL-3.0-or-later
//! The one command table. The `registry!` list below expands to (1) the `#[tauri::command]` wrappers, (2) the
//! `invoke_handler` registration and (3) `commands()`, which the TypeScript generator and the S09-A1 registry
//! test read; so what is registered and what is generated cannot drift.
//!
//! Every wrapper takes one argument, `req` (a JSON value): a request that does not deserialise is
//! `E_IPC_ARG` before the core is called, and a panic is `E_INTERNAL` (error.rs `guard`). Quick and raw
//! commands run on the blocking pool (error.rs `blocking`), never on the main thread or an async worker.

use crate::bindings::ts_name;
use crate::commands::{self, *};
use crate::error::{blocking, guard, IpcError};
use crate::jobs::{Emit, Event, JobId};
use rawflow_core::edit::EditDoc;
use rawflow_core::export::ExportPlan;
use rawflow_core::library::{
    BatchReport, Counts, ExportState, Folder, FolderId, HistoryEntry, Item, Meta, PhotoState, Query,
};
use rawflow_core::preset::InstallOutcome;
use rawflow_core::presets::PresetEntry;
use rawflow_core::preview::{Backend, Histogram, SessionId};
use rawflow_core::share::Credit;
use rawflow_core::trips::{MergePlan, Trip, TripPlan};
use rawflow_core::workflow::AutoDoc;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Emitter;
use ts_rs::TS;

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
    pub req: Option<String>,
    /// TypeScript name of the answer.
    pub res: String,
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

fn ts_req<T: TS>() -> Option<String> {
    let n = ts_name::<T>();
    (n != "null").then_some(n)
}

pub struct TauriEmit(pub tauri::AppHandle);

impl Emit for TauriEmit {
    fn emit(&self, e: Event) {
        match e.payload() {
            Ok(payload) => {
                if let Err(err) = self.0.emit(e.name(), payload) {
                    crate::log::bug("E_INTERNAL", &format!("event {} not sent: {err}", e.name()));
                }
            }
            // Nothing is sent: a `null` payload would break the UI's typed listener.
            Err(err) => crate::log::bug(
                "E_INTERNAL",
                &format!("event {} payload not serialised: {err}", e.name()),
            ),
        }
    }
}

macro_rules! registry {
    (@wrap Quick, $name:ident, $req:ty, $res:ty) => {
        #[tauri::command]
        pub async fn $name(
            app: tauri::AppHandle,
            state: tauri::State<'_, Arc<AppState>>,
            req: Value,
        ) -> Result<$res, IpcError> {
            let events: Arc<dyn Emit> = Arc::new(TauriEmit(app));
            let state = Arc::clone(&state);
            blocking(move || {
                logged(
                    stringify!($name),
                    guard(|| commands::$name(&state, &events, parse::<$req>(req)?)),
                )
            })
            .await
        }
    };
    (@wrap Job, $name:ident, $req:ty, $res:ty) => {
        registry!(@wrap Quick, $name, $req, $res);
    };
    (@wrap Raw, $name:ident, $req:ty, $res:ty) => {
        #[tauri::command]
        pub async fn $name(
            app: tauri::AppHandle,
            state: tauri::State<'_, Arc<AppState>>,
            req: Value,
        ) -> Result<tauri::ipc::Response, IpcError> {
            let events: Arc<dyn Emit> = Arc::new(TauriEmit(app));
            let state = Arc::clone(&state);
            blocking(move || {
                logged(
                    stringify!($name),
                    guard(|| commands::$name(&state, &events, parse::<$req>(req)?)),
                )
            })
            .await
            .map(tauri::ipc::Response::new)
        }
    };
    (@res Raw, $res:ty) => {
        "ArrayBuffer".to_string()
    };
    (@res $kind:ident, $res:ty) => {
        ts_name::<$res>()
    };
    ($($name:ident ($req:ty => $res:ty) $kind:ident;)*) => {
        mod glue {
            use super::*;
            $( registry!(@wrap $kind, $name, $req, $res); )*
        }

        /// The registered commands, in registration order.
        pub fn commands() -> Vec<CommandInfo> {
            vec![$(CommandInfo {
                name: stringify!($name),
                kind: Kind::$kind,
                req: ts_req::<$req>(),
                res: registry!(@res $kind, $res),
            }),*]
        }

        /// A Tauri builder with exactly the commands of `commands()` registered.
        pub fn builder() -> tauri::Builder<tauri::Wry> {
            tauri::Builder::default().invoke_handler(tauri::generate_handler![$(glue::$name),*])
        }
    };
}

// Phases 1, 3 and 4 (S09 §3.1), and S13's trips. Later phases add their rows here; `exited_phase` in the S09-A1 test follows.
registry! {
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
    library_undo_batch (UndoBatchReq => BatchReport) Quick;
    library_migrate_v1 (MigrateReq => JobId) Job;
    library_metadata (MetadataReq => Meta) Quick;
    library_set_rating (SetRatingReq => ()) Quick;
    library_set_flag (SetFlagReq => ()) Quick;
    library_export_counts (() => Counts) Quick;
    library_export_state (HashReq => ExportState) Quick;
    export_plan (ExportPlanReq => ExportPlan) Quick;
    export_run (ExportRunReq => JobId) Job;
    workflow_paste_batch (PasteBatchReq => JobId) Job;
    workflow_apply_preset_batch (ApplyPresetBatchReq => JobId) Job;
    workflow_auto_batch (AutoBatchReq => JobId) Job;
    workflow_auto (HashReq => AutoDoc) Quick;
    edit_reset_group (ResetGroupReq => EditDoc) Quick;
    edit_before_doc (BeforeDocReq => EditDoc) Quick;
    edit_origin_label (OriginLabelReq => String) Quick;
    preview_backend (() => Backend) Quick;
    preview_open (PreviewOpenReq => SessionId) Quick;
    preview_close (PreviewCloseReq => ()) Quick;
    preview_render (PreviewRenderReq => Vec<u8>) Raw;
    preview_hover (PreviewHoverReq => Vec<u8>) Raw;
    preview_look_thumbs (PreviewLookThumbsReq => Vec<u8>) Raw;
    preview_histogram (PreviewHistogramReq => Histogram) Quick;
    preview_explain (PreviewExplainReq => Vec<u8>) Raw;
    preview_pick_white (PickWhiteReq => [f32; 2]) Quick;
    auto_reason_parts (ReasonPartsReq => Vec<(String, Vec<String>)>) Quick;
    preset_list (() => Vec<PresetEntry>) Quick;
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
    card_import_trips (CardImportTripsReq => JobId) Job;
    library_trips (() => Vec<Trip>) Quick;
    library_trip_rename (TripRenameReq => Trip) Quick;
    library_trip_merge_plan (TripMergeReq => MergePlan) Quick;
    library_trip_merge_apply (TripMergeReq => JobId) Job;
}
