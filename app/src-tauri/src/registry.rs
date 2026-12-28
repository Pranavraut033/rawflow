// SPDX-License-Identifier: GPL-3.0-or-later
//! The Tauri expansion of the one command table (S14 §2.1 item 2). The rows live in `rawflow-api`
//! (`api::for_each_command!`); here they expand to (1) the `#[tauri::command]` wrappers and (2) the
//! `invoke_handler` registration. `commands()`, which the TypeScript generator and the S09-A1 registry
//! test read, is the api's list of the same rows; so what is registered and what is generated cannot drift.
//!
//! Every wrapper takes one argument, `req` (a JSON value), and runs through `api::registry::call`: a
//! request that does not deserialise is `E_IPC_ARG` before the core is called, and a panic is
//! `E_INTERNAL` (error.rs `guard`). Quick and raw commands run on the blocking pool (`blocking` below),
//! never on the main thread or an async worker.

pub use api::registry::{commands, parse, CommandInfo, Kind};

use crate::commands::{AppState, *};
use crate::error::IpcError;
use crate::jobs::{Emit, Event, JobId};
use api::registry::call;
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
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Emitter;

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

/// Runs a command body on the blocking pool (S09 §2 item 5), so a slow call (a thumbnail decode)
/// never holds an async runtime worker that other commands wait on. A join error (the task was
/// cancelled; a panic is already caught by `guard` inside `f`) is `E_INTERNAL`. It lives here, not in
/// `crates/api`, because it needs Tauri's runtime (S14 §2.1: the api crate is Tauri-free).
pub async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, IpcError> + Send + 'static,
) -> Result<T, IpcError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| {
            crate::log::bug("E_INTERNAL", &format!("blocking task not joined: {e}"));
            Err(IpcError::internal())
        })
}

macro_rules! tauri_table {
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
                call(stringify!($name), req, |r: $req| {
                    api::commands::$name(&state, &events, r)
                })
            })
            .await
        }
    };
    (@wrap Job, $name:ident, $req:ty, $res:ty) => {
        tauri_table!(@wrap Quick, $name, $req, $res);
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
                call(stringify!($name), req, |r: $req| -> Result<$res, IpcError> {
                    api::commands::$name(&state, &events, r)
                })
            })
            .await
            .map(tauri::ipc::Response::new)
        }
    };
    ($($name:ident ($req:ty => $res:ty) $kind:ident;)*) => {
        mod glue {
            use super::*;
            $( tauri_table!(@wrap $kind, $name, $req, $res); )*
        }

        /// A Tauri builder with exactly the commands of `commands()` registered.
        pub fn builder() -> tauri::Builder<tauri::Wry> {
            tauri::Builder::default().invoke_handler(tauri::generate_handler![$(glue::$name),*])
        }
    };
}

api::for_each_command!(tauri_table);
