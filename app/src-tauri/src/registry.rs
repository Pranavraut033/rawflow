// SPDX-License-Identifier: GPL-3.0-or-later
//! The one command table. The `registry!` list below expands to (1) the `#[tauri::command]` wrappers, (2) the
//! `invoke_handler` registration and (3) `commands()`, which the TypeScript generator and the S09-A1 registry
//! test read; so what is registered and what is generated cannot drift.
//!
//! Every wrapper takes one argument, `req` (a JSON value): a request that does not deserialise is
//! `E_IPC_ARG` before the core is called, and a panic is `E_INTERNAL` (error.rs `guard`). Quick commands
//! are `#[tauri::command(async)]` so they never run on the main thread.

use crate::bindings::ts_name;
use crate::commands::{self, *};
use crate::error::{guard, IpcError};
use crate::jobs::{Emit, Event, JobId};
use rawflow_core::export::ExportPlan;
use rawflow_core::library::{Counts, ExportState, Folder, FolderId, Item, PhotoState, Query};
use rawflow_core::preview::{Backend, Histogram, SessionId};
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

fn ts_req<T: TS>() -> Option<String> {
    let n = ts_name::<T>();
    (n != "null").then_some(n)
}

struct TauriEmit(tauri::AppHandle);

impl Emit for TauriEmit {
    fn emit(&self, e: Event) {
        let _ = self.0.emit(e.name(), e.payload());
    }
}

macro_rules! registry {
    (@wrap Quick, $name:ident, $req:ty, $res:ty) => {
        #[tauri::command(async)]
        pub fn $name(
            app: tauri::AppHandle,
            state: tauri::State<'_, Arc<AppState>>,
            req: Value,
        ) -> Result<$res, IpcError> {
            let events: Arc<dyn Emit> = Arc::new(TauriEmit(app));
            let state: &Arc<AppState> = &state;
            guard(|| commands::$name(state, &events, parse::<$req>(req)?))
        }
    };
    (@wrap Job, $name:ident, $req:ty, $res:ty) => {
        registry!(@wrap Quick, $name, $req, $res);
    };
    (@wrap Raw, $name:ident, $req:ty, $res:ty) => {
        #[tauri::command(async)]
        pub fn $name(
            app: tauri::AppHandle,
            state: tauri::State<'_, Arc<AppState>>,
            req: Value,
        ) -> Result<tauri::ipc::Response, IpcError> {
            let events: Arc<dyn Emit> = Arc::new(TauriEmit(app));
            let state: &Arc<AppState> = &state;
            guard(|| commands::$name(state, &events, parse::<$req>(req)?))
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

// Phase 1 (S09 §3.1). Later phases add their rows here; `exited_phase` in the S09-A1 test follows.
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
    library_set_rating (SetRatingReq => ()) Quick;
    library_set_flag (SetFlagReq => ()) Quick;
    library_export_counts (() => Counts) Quick;
    library_export_state (HashReq => ExportState) Quick;
    export_plan (ExportPlanReq => ExportPlan) Quick;
    export_run (ExportRunReq => JobId) Job;
    preview_backend (() => Backend) Quick;
    preview_open (PreviewOpenReq => SessionId) Quick;
    preview_close (PreviewCloseReq => ()) Quick;
    preview_render (PreviewRenderReq => Vec<u8>) Raw;
    preview_hover (PreviewHoverReq => Vec<u8>) Raw;
    preview_histogram (PreviewHistogramReq => Histogram) Quick;
    job_cancel (JobCancelReq => bool) Quick;
    app_paths (() => AppPaths) Quick;
}
