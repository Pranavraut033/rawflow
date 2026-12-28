// SPDX-License-Identifier: GPL-3.0-or-later
//! The v1 card commands of S09 §3.1 (Phase 4): import, cull, back up, free the card. Same rule as
//! commands.rs: pass the request to the core function and return its result. A v1 function that fails
//! is `E_V1` with v1's text. The v1 reports only derive `Serialize`, so each has a mirror type here that
//! is filled by one serde round trip (`mirror`); `shoot: None` means the newest shoot (PLAN-phase4 entry 97).
//!
//! S13 (trips): `card_trips_plan`, `card_import_trips` and the `library_trip_*` commands. `card_cull`,
//! `card_backup_*` and `card_free_*` take `shoots` (several trips at once; empty = the old `shoot`).

use crate::commands::{batch_changed, batch_progress, AppState};
use crate::error::IpcError;
use crate::jobs::{spawn, spawn_trip, Emit, Event, JobId, JobKind, JobResult, LibraryChanged};
use rawflow_core::backup::{self, BackupParts, BackupPhoto, BackupRun, Dest, Opts, RestorePlan};
use rawflow_core::cloud::{self, CloudPlaces, Provider};
use rawflow_core::library::{FolderId, GridOptions, Hash, ItemKey, Library, Progress, Smart};
use rawflow_core::trips::{
    self, BackupRequest, CardPhoto, MergePlan, Problem, RowTag, Trip, TripPlan, TripRow, TripSel,
    TripStatus,
};
use rawflow_core::{cull, freecard, shoot, workflow};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ---------- requests ----------

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardImportReq {
    pub src: PathBuf,
    pub shoot: Option<String>,
}

/// `shoots` not empty: those trips, together (S13 §3.5); empty: `shoot` as before.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardCullReq {
    pub shoot: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub shoots: Vec<String>,
}

/// Where a backup goes: a local folder or an rclone remote.
pub type CardDest = Dest;

/// Request of `card_backup_plan` and `card_backup_apply`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardBackupReq {
    pub shoot: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub shoots: Vec<String>,
    pub dest: CardDest,
    pub rejects: bool,
    pub videos: bool,
    /// A library folder instead of trips; one that is no trip's backs up its exports only.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub folder: Option<FolderId>,
    /// Null: the RAW files only.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub parts: Option<BackupParts>,
    /// Null: beside the RAW files.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub exports_dest: Option<CardDest>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardFreePlanReq {
    pub shoot: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub shoots: Vec<String>,
    pub rejects_without_backup: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardFreeApplyReq {
    pub plan_id: String,
}

/// Request of `card_trips_plan` and `card_photos`: the card folder.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardTripsPlanReq {
    pub src: PathBuf,
}

/// Request of `card_trips_rows`: the rows as the person edited them.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardTripsRowsReq {
    pub rows: Vec<TripRow>,
}

/// Request of `card_trips_merge`: row `index` absorbs the next row.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardTripsMergeReq {
    pub rows: Vec<TripRow>,
    pub index: u32,
}

/// Result of `card_trips_rows` and `card_trips_merge`: `tags` has one entry per row, `selected` is
/// what "Import" sends, `problem` why it cannot be sent.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CardTripsRows {
    pub rows: Vec<TripRow>,
    pub tags: Vec<RowTag>,
    pub problem: Option<Problem>,
    pub selected: Vec<TripSel>,
}

/// Request of `card_import_trips`: the trips to copy (S13 §3.2) and the folder new trips go in.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CardImportTripsReq {
    pub src: PathBuf,
    pub root: PathBuf,
    pub trips: Vec<TripSel>,
    /// Run auto look on the scanned photos that have no edit yet, in the same job.
    #[serde(default)]
    pub auto: bool,
}

/// Request of `library_trip_status`: a trip, or a library folder (which is its trip when it has one); neither =
/// the newest trip.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TripStatusReq {
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub trip: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub folder: Option<FolderId>,
}

/// Request of `backup_check`: the runs to read again; empty = all.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BackupCheckReq {
    pub runs: Vec<i64>,
}

/// Request of `backup_photos`: a run of `backup_runs`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BackupPhotosReq {
    pub run: i64,
}

/// Request of `backup_restore_plan`: a run of `backup_runs` and the folder to copy it into.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BackupRestorePlanReq {
    pub run: i64,
    pub target: PathBuf,
}

/// Request of `backup_restore_apply`: the `id` of a `RestorePlan`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BackupRestoreApplyReq {
    pub plan_id: String,
}

/// Request of `cloud_connect`. `client_id` and `client_secret`: the person's own OAuth client, both or neither.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CloudConnectReq {
    pub provider: Provider,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

/// Request of `cloud_album`: the JPEGs of `photos` exported into `folder` go to `album` of a Google Photos account.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CloudAlbumReq {
    pub account: String,
    pub album: String,
    pub photos: Vec<Hash>,
    pub folder: PathBuf,
}

/// Request of `library_trip_rename`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TripRenameReq {
    pub from: String,
    pub to: String,
}

/// Request of `library_trip_merge_plan` and `library_trip_merge_apply`: merge trip `from` into `into`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TripMergeReq {
    pub from: String,
    pub into: String,
}

// ---------- responses (mirrors of the v1 reports) ----------

/// `shoot::ImportReport`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ImportReport {
    pub shoot: String,
    pub cache_dir: String,
    pub photos_found: u64,
    pub imported: u64,
    pub already_imported: u64,
    pub jpeg_pairs: u64,
    pub videos: u64,
    pub video_bytes: u64,
    pub bytes_copied: u64,
    pub conflicts: Vec<String>,
    pub cancelled: bool,
    /// Files not imported because their format is not supported, by extension.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub left_out: BTreeMap<String, u64>,
}

/// Result of `card_import`: the report, the shoot's name and the library folder that shows it
/// (none when the import was cancelled: nothing was added or scanned).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CardImportResult {
    pub report: ImportReport,
    pub shoot: String,
    pub folder: Option<FolderId>,
}

/// `trips::TripImport`: one trip of a `card_import_trips`; `complete` false when the import stopped
/// before or inside it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripImport {
    pub name: String,
    pub dir: PathBuf,
    pub report: ImportReport,
    pub complete: bool,
}

/// `trips::TripsReport`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripsReport {
    pub trips: Vec<TripImport>,
    pub cancelled: bool,
    /// Files on the card not imported because their format is not supported, by extension.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub left_out: BTreeMap<String, u64>,
}

/// A trip of a `card_import_trips` and the library folder that shows it (none when nothing of it was
/// copied or the import stopped before it was scanned).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripFolder {
    pub name: String,
    pub folder: Option<FolderId>,
}

/// What the auto look of a `card_import_trips` did: photos given a look, photos skipped.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AutoSummary {
    pub decided: u32,
    pub failed: u32,
}

/// Result of `card_import_trips`; `auto` is none when the request did not ask for it or nothing was
/// scanned.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TripsImportResult {
    pub report: TripsReport,
    pub trips: Vec<TripFolder>,
    pub auto: Option<AutoSummary>,
}

/// `cull::PhotoSuggestion`; `suggestion` is v1's `Suggestion` as JSON.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CullPhoto {
    pub id: String,
    pub blake3: String,
    pub path: String,
    pub suggestion: Value,
}

/// A photo the cull suggests rejecting, with the sentence for people.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CullSuggested {
    pub name: String,
    pub hash: String,
    pub path: String,
    pub reason: String,
}

/// `cull::SuggestReport`; `failed` rows and `tuning` stay JSON. `suggested` is added here: the
/// photos whose tag is not `ok` or `best_of_burst`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CullReport {
    pub measured: u64,
    pub failed: Vec<Value>,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub tags: BTreeMap<String, u64>,
    pub bursts: u64,
    pub animals_model: bool,
    pub tuning: Value,
    pub photos: Vec<CullPhoto>,
    pub cancelled: bool,
    /// Photos that are not RAW, which the cull does not measure.
    pub skipped: u64,
    #[serde(default)]
    pub suggested: Vec<CullSuggested>,
}

/// `mirror` plus the suggested list.
fn cull_report(rep: &cull::SuggestReport) -> Result<CullReport, IpcError> {
    let mut r: CullReport = mirror(rep)?;
    r.suggested = r
        .photos
        .iter()
        .filter_map(|p| {
            let tag = p.suggestion.get("tag")?.as_str()?;
            if tag == "ok" || tag == "best_of_burst" {
                return None;
            }
            let reason = p.suggestion.get("reason").and_then(Value::as_str);
            Some(CullSuggested {
                name: p.id.clone(),
                hash: p.blake3.clone(),
                path: p.path.clone(),
                reason: reason.unwrap_or(tag).to_string(),
            })
        })
        .collect();
    Ok(r)
}

/// `backup::PlanEntry`; `sub` is "", "rejects" or "videos".
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BackupPlanEntry {
    pub name: String,
    pub size: u64,
    pub sub: String,
}

/// `backup::BackupPlan`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BackupPlan {
    pub dest: String,
    pub selected: u64,
    pub bytes: u64,
    pub rejects_left_out: u64,
    pub videos_left_out: u64,
    pub already_verified: u64,
    pub files: Vec<BackupPlanEntry>,
    /// Photos whose edit would be backed up.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub edits: u64,
    /// Exported files, their bytes and where they would go.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub exports: u64,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub exports_bytes: u64,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub exports_dest: Option<String>,
}

/// `backup::Report`; `method` is `check` or `cryptcheck`, `layout` v1's `LayoutReport` as JSON.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BackupReport {
    pub dest: String,
    pub method: Option<String>,
    pub selected: u64,
    pub bytes: u64,
    pub verified: u64,
    pub already_verified: u64,
    pub failed: Vec<Value>,
    pub layout: Option<Value>,
    pub cancelled: bool,
    /// Edit files and exported files now in the backup, checked.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub edits: u64,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub exports: u64,
    /// The ids this backup has in `backup_runs`, one per trip.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub runs: Vec<i64>,
}

/// `freecard::Skip`: a card file and why it is left alone.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FreeSkip {
    pub card_path: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FreeFile {
    pub card_path: String,
    pub size: u64,
}

/// Answer of `card_free_plan`. `remotes`: every remote or `local:` folder holding a verified copy;
/// `only_copy`: the remotes that would hold the only copy (`freecard::only_copy`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CardFreePlan {
    pub plan_id: String,
    pub shoot: String,
    pub files: Vec<FreeFile>,
    pub bytes: u64,
    pub remotes: Vec<String>,
    pub only_copy: Vec<String>,
    pub skipped: Vec<FreeSkip>,
    /// `files` is empty because the card was freed already: done, not stuck.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub freed: bool,
}

/// Result of `card_free_apply`. `refused` not empty: the precheck found problems and nothing was deleted.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FreeResult {
    pub refused: Vec<FreeSkip>,
    pub deleted: Vec<String>,
    pub bytes: u64,
    pub errors: Vec<FreeSkip>,
    pub cancelled: bool,
}

// ---------- helpers ----------

fn v1<T, E: std::fmt::Display>(r: Result<T, E>) -> Result<T, IpcError> {
    r.map_err(IpcError::v1)
}

/// v1's report as the mirror type: same JSON, so one round trip; a mismatch is a bug (`E_INTERNAL`).
fn mirror<T: DeserializeOwned>(core: &impl Serialize) -> Result<T, IpcError> {
    let v = serde_json::to_value(core).map_err(|_| IpcError::internal())?;
    serde_json::from_value(v).map_err(|_| IpcError::internal())
}

/// `shoots`, else `shoot`, else the newest one (v1's error when there is none).
fn names(shoot: Option<String>, shoots: Vec<String>) -> Result<Vec<String>, IpcError> {
    match shoots.is_empty() {
        true => Ok(vec![v1(shoot::open_shoot(shoot.as_deref()))?.0]),
        false => Ok(shoots),
    }
}

fn check_backup(req: &CardBackupReq) -> Result<(), IpcError> {
    check_shoots(req.shoot.as_deref(), &req.shoots)?;
    check_dest(&req.dest)?;
    req.exports_dest.as_ref().map_or(Ok(()), check_dest)
}

fn backup_request(req: CardBackupReq) -> Result<BackupRequest, IpcError> {
    Ok(BackupRequest {
        shoots: match req.folder {
            Some(_) => req.shoots,
            None => names(req.shoot, req.shoots)?,
        },
        folder: req.folder,
        dest: req.dest,
        exports_dest: req.exports_dest,
        parts: req.parts.unwrap_or(BackupParts {
            raws: true,
            edits: false,
            exports: false,
        }),
        opts: Opts {
            rejects: req.rejects,
            videos: req.videos,
        },
    })
}

fn skips(v: &[freecard::Skip]) -> Vec<FreeSkip> {
    v.iter()
        .map(|s| FreeSkip {
            card_path: s.card_path.clone(),
            why: s.why.clone(),
        })
        .collect()
}

fn refused(problems: &[freecard::Skip]) -> FreeResult {
    FreeResult {
        refused: skips(problems),
        deleted: vec![],
        bytes: 0,
        errors: vec![],
        cancelled: false,
    }
}

/// A shoot is one name, never a path: the boundary check of S09 §3.3 (`E_IPC_ARG`).
fn check_shoot(shoot: Option<&str>) -> Result<(), IpcError> {
    match shoot {
        Some(s) if s.is_empty() || s.starts_with('.') || s.contains(['/', '\\', '\0']) => {
            Err(IpcError::ipc_arg(format!("bad shoot name {s:?}")))
        }
        _ => Ok(()),
    }
}

/// Each of `shoots` is one name (S13 §3.5), the same check as `shoot`.
fn check_shoots(shoot: Option<&str>, shoots: &[String]) -> Result<(), IpcError> {
    check_shoot(shoot)?;
    shoots.iter().try_for_each(|s| check_shoot(Some(s)))
}

/// A remote name is never empty and never an option for rclone.
fn check_dest(dest: &CardDest) -> Result<(), IpcError> {
    match dest {
        CardDest::Remote(r) if r.is_empty() || r.starts_with('-') => {
            Err(IpcError::ipc_arg(format!("bad remote name {r:?}")))
        }
        _ => Ok(()),
    }
}

/// The added folder that holds `dir` (`E_FOLDER_NESTED` names it as `parent`).
fn enclosing(lib: &Library, parent: &str) -> Result<FolderId, IpcError> {
    let parent = PathBuf::from(parent);
    lib.folders()?
        .into_iter()
        .find(|f| f.path == parent)
        .map(|f| f.id)
        .ok_or_else(IpcError::internal)
}

/// `dir` as a library folder: added, or the added folder that holds it (`E_FOLDER_NESTED`).
fn add_or_enclosing(lib: &Library, dir: &Path) -> Result<FolderId, IpcError> {
    match lib.add_folder(dir) {
        Ok(id) => Ok(id),
        Err(rawflow_core::edit::EditError::FolderNested { parent, .. }) => enclosing(lib, &parent),
        Err(e) => Err(e.into()),
    }
}

/// The library folders a trip's files are in: the one that is its folder and any that holds it.
fn trip_folders(lib: &Library, name: &str) -> Result<Vec<FolderId>, IpcError> {
    trips::check_name(name)?;
    let dir = trips::dir_of(name);
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    Ok(lib
        .folders()?
        .into_iter()
        .filter(|f| dir.starts_with(&f.path))
        .map(|f| f.id)
        .collect())
}

fn folders_changed(events: &dyn Emit) {
    events.emit(Event::LibraryChanged(LibraryChanged {
        hashes: vec![],
        folders: true,
    }));
}

// ---------- commands ----------

/// Import, then show the shoot's working copy as a library folder and scan it (PLAN-phase4 entry 92):
/// progress is the import's, then the scan's. A working copy inside an added folder scans that folder.
pub fn card_import(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: CardImportReq,
) -> Result<JobId, IpcError> {
    check_shoot(req.shoot.as_deref())?;
    let lib = state.library()?;
    spawn(state, events, JobKind::CardImport, None, move |job| {
        let name = req.shoot.unwrap_or_else(|| shoot::default_name(&req.src));
        let rep = v1(shoot::import_steps(
            &req.src,
            &name,
            &|p| job.progress(p),
            &|step, done, total| job.file(step, done, total),
            &job.cancel,
        ))?;
        if rep.cancelled {
            // what was copied stays; no folder is added, nothing is scanned
            let res = CardImportResult {
                report: mirror(&rep)?,
                shoot: name,
                folder: None,
            };
            return Ok((JobResult::CardImport(res), None));
        }
        let dir = trips::dir_of(&name); // the trip's own folder, else the cache copy
        let folder = add_or_enclosing(&lib, &dir)?;
        let paired = lib.settings()?["show_paired_jpegs"]
            .as_bool()
            .unwrap_or(false);
        job.scanning(folder);
        lib.scan(folder, paired, &|p| job.progress(p), &job.cancel)?;
        let res = CardImportResult {
            report: mirror(&rep)?,
            shoot: name,
            folder: Some(folder),
        };
        let ch = LibraryChanged {
            hashes: vec![],
            folders: true,
        };
        Ok((JobResult::CardImport(res), Some(ch)))
    })
}

/// `cull::suggest` over every photo of the shoot, on as many threads as the machine has.
pub fn card_cull(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: CardCullReq,
) -> Result<JobId, IpcError> {
    check_shoots(req.shoot.as_deref(), &req.shoots)?;
    let lib = state.library();
    // The v1 index already holds the result; a failed library cache write is reported in
    // `failed`, not as a failed cull.
    let cache = move |rep: &mut cull::SuggestReport| {
        let rows: Vec<_> = rep
            .photos
            .iter()
            .map(|p| (p.blake3.as_str(), &p.suggestion))
            .collect();
        let res = match &lib {
            Ok(lib) => lib.put_photo_checks(&rows).map_err(|e| e.to_string()),
            Err(e) => Err(e.message.clone()),
        };
        if let Err(e) = res {
            rep.failed.push(serde_json::json!({
                "id": null,
                "error": format!("the photo notes cache was not updated: {e}"),
            }));
        }
    };
    spawn(state, events, JobKind::CardCull, None, move |job| {
        let jobs = std::thread::available_parallelism().map_or(1, |n| n.get());
        if !req.shoots.is_empty() {
            let mut rep = trips::cull_all(&req.shoots, jobs, &|p| job.progress(p), &job.cancel)?;
            cache(&mut rep);
            return Ok((JobResult::CardCull(cull_report(&rep)?), None));
        }
        let (_, ix) = v1(shoot::open_shoot(req.shoot.as_deref()))?;
        let mut rep = v1(cull::suggest(
            &ix,
            &[],
            jobs,
            &|p| job.progress(p),
            &job.cancel,
        ))?;
        cache(&mut rep);
        Ok((JobResult::CardCull(cull_report(&rep)?), None))
    })
}

/// What a back up would copy. Writes nothing.
pub fn card_backup_plan(
    state: &AppState,
    _events: &dyn Emit,
    req: CardBackupReq,
) -> Result<BackupPlan, IpcError> {
    check_backup(&req)?;
    let req = backup_request(req)?;
    mirror(&trips::backup_trips_plan(&*state.library()?, &req)?)
}

pub fn card_backup_apply(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: CardBackupReq,
) -> Result<JobId, IpcError> {
    check_backup(&req)?;
    let lib = state.library()?;
    spawn(state, events, JobKind::CardBackup, None, move |job| {
        let req = backup_request(req)?;
        let rep = trips::backup_trips(&lib, &req, &|p| job.progress(p), &job.cancel)?;
        Ok((JobResult::CardBackup(mirror(&rep)?), None))
    })
}

/// The accounts rclone knows and this Mac's iCloud Drive.
pub fn cloud_places(
    _state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<CloudPlaces, IpcError> {
    Ok(cloud::places())
}

/// Opens the provider's sign-in page in the browser and waits for it; cancel closes the wait.
pub fn cloud_connect(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: CloudConnectReq,
) -> Result<JobId, IpcError> {
    spawn(state, events, JobKind::CloudConnect, None, move |job| {
        let client = req.client_id.as_deref().zip(req.client_secret.as_deref());
        let account = v1(cloud::connect(req.provider, client, &job.cancel))?;
        Ok((JobResult::CloudConnect(account), None))
    })
}

/// Adds exported JPEGs to a Google Photos album. Its own job: a failed upload leaves the export done.
pub fn cloud_album(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: CloudAlbumReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::CloudAlbum, None, move |job| {
        let files = v1(cloud::album_files(&lib, &req.photos, &req.folder))?;
        let rep = v1(cloud::upload_album(
            &req.account,
            &req.album,
            &files,
            &|p| job.progress(p),
            &job.cancel,
        ))?;
        Ok((JobResult::CloudAlbum(rep), None))
    })
}

/// Every past backup, newest first.
pub fn backup_runs(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Vec<BackupRun>, IpcError> {
    v1(backup::runs(&*state.library()?))
}

/// Reads the runs' copies again and compares hashes; a drive that is not there is a state, not an error.
pub fn backup_check(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: BackupCheckReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::BackupCheck, None, move |job| {
        let runs = v1(backup::check(
            &lib,
            &req.runs,
            &|p| job.progress(p),
            &job.cancel,
        ))?;
        Ok((JobResult::BackupCheck(runs), None))
    })
}

/// The photos of a backup with the state of their copies, as the last check left them. Reads no copy.
pub fn backup_photos(
    state: &AppState,
    _events: &dyn Emit,
    req: BackupPhotosReq,
) -> Result<Vec<BackupPhoto>, IpcError> {
    v1(backup::photos(&*state.library()?, req.run))
}

/// What a restore would copy where; the plan is also written for `backup_restore_apply` to load.
pub fn backup_restore_plan(
    state: &AppState,
    _events: &dyn Emit,
    req: BackupRestorePlanReq,
) -> Result<RestorePlan, IpcError> {
    v1(backup::restore_plan(
        &*state.library()?,
        req.run,
        &req.target,
    ))
}

pub fn backup_restore_apply(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: BackupRestoreApplyReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::BackupRestore, None, move |job| {
        let rep = v1(backup::restore_apply(
            &lib,
            &req.plan_id,
            &|p| job.progress(p),
            &job.cancel,
        ))?;
        crate::log::add_root(&rep.dir);
        let ch = LibraryChanged {
            hashes: vec![],
            folders: true,
        };
        Ok((JobResult::BackupRestore(rep), Some(ch)))
    })
}

/// What may be deleted from the card now; the plan is also written for `card_free_apply` to load.
pub fn card_free_plan(
    _state: &AppState,
    _events: &dyn Emit,
    req: CardFreePlanReq,
) -> Result<CardFreePlan, IpcError> {
    check_shoots(req.shoot.as_deref(), &req.shoots)?;
    let shoots = names(req.shoot, req.shoots)?;
    // one saved plan per trip; `plan_id` lists them (S13 §3.5)
    let plan = trips::free_plan_all(&shoots, req.rejects_without_backup)?;
    let remotes: std::collections::BTreeSet<&str> = plan
        .files
        .iter()
        .flat_map(|f| f.copies.iter().map(|c| c.remote.as_str()))
        .collect();
    Ok(CardFreePlan {
        plan_id: plan.id.clone(),
        shoot: plan.shoot.clone(),
        files: plan
            .files
            .iter()
            .map(|f| FreeFile {
                card_path: f.card_path.clone(),
                size: f.size,
            })
            .collect(),
        bytes: plan.bytes,
        remotes: remotes.into_iter().map(str::to_string).collect(),
        only_copy: freecard::only_copy(&plan),
        skipped: skips(&plan.skipped),
        freed: trips::freed(&shoots, &plan)?,
    })
}

/// The one place the card is written to: `load`, then `apply_with`, which runs `precheck` itself and
/// returns its problems without deleting anything. The person's confirmation is the UI's alert dialog
/// (PLAN-phase4 entry 95). Any problem refuses all.
pub fn card_free_apply(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: CardFreeApplyReq,
) -> Result<JobId, IpcError> {
    spawn(state, events, JobKind::CardFree, None, move |job| {
        let outcome = if req.plan_id.contains(trips::PLAN_ID_SEP) {
            // a plan over several trips (S13 §3.5): each trip's plan, precheck inside each
            trips::free_apply_all(&req.plan_id, &|p| job.progress(p), &job.cancel)?
        } else {
            let plan = v1(freecard::load(&req.plan_id))?;
            let (_, ix) = v1(shoot::open_shoot(Some(&plan.shoot)))?;
            v1(freecard::apply_with(
                &ix,
                &plan,
                &|p| job.progress(p),
                &job.cancel,
            ))?
        };
        let res = match outcome {
            Ok(o) => FreeResult {
                refused: vec![],
                deleted: o.deleted,
                bytes: o.bytes,
                errors: skips(&o.errors),
                cancelled: o.cancelled,
            },
            Err(problems) => refused(&problems),
        };
        Ok((JobResult::CardFree(res), None))
    })
}

// ---------- trips (S13 §3.6) ----------

/// The trips the card holds, read only (S13 §3.2 item 1). `default_root` is the folder chosen last time
/// (local `import_root`) while it is there.
pub fn card_trips_plan(
    state: &AppState,
    _events: &dyn Emit,
    req: CardTripsPlanReq,
) -> Result<TripPlan, IpcError> {
    let mut plan = trips::plan(&req.src)?;
    let chosen = state
        .library()
        .ok()
        .and_then(|lib| lib.local_setting("import_root").ok().flatten())
        .and_then(|v| v.as_str().map(PathBuf::from));
    if let Some(root) = chosen.filter(|p| p.is_dir()) {
        plan.default_root = root;
    }
    Ok(plan)
}

/// The photos on the card with their days, read only. `library_thumbnail` with a pending key gives the camera's own
/// small picture of any of them.
pub fn card_photos(
    _state: &AppState,
    _events: &dyn Emit,
    req: CardTripsPlanReq,
) -> Result<Vec<CardPhoto>, IpcError> {
    Ok(trips::card_photos(&req.src)?)
}

/// Tags, problem and selection of the rows. The library's trip names are the existing ones; no
/// library (or no list) means none exist.
fn trip_rows(state: &AppState, rows: Vec<TripRow>) -> CardTripsRows {
    let existing: Vec<String> = state
        .library()
        .ok()
        .and_then(|lib| trips::list(&lib).ok())
        .map(|ts| ts.into_iter().map(|t| t.name).collect())
        .unwrap_or_default();
    CardTripsRows {
        tags: rows.iter().map(|r| trips::row_tag(r, &existing)).collect(),
        problem: trips::selection_problem(&rows),
        selected: trips::selection(&rows),
        rows,
    }
}

pub fn card_trips_rows(
    state: &AppState,
    _events: &dyn Emit,
    req: CardTripsRowsReq,
) -> Result<CardTripsRows, IpcError> {
    Ok(trip_rows(state, req.rows))
}

/// Row `index` and the next become one; out of range changes nothing.
pub fn card_trips_merge(
    state: &AppState,
    _events: &dyn Emit,
    mut req: CardTripsMergeReq,
) -> Result<CardTripsRows, IpcError> {
    trips::merge_next(&mut req.rows, req.index as usize);
    Ok(trip_rows(state, req.rows))
}

/// `trips::import`, then each trip folder that now holds files is added and scanned, as `card_import`
/// does (the enclosing added folder on `E_FOLDER_NESTED`, each folder once). A trip the import did not
/// finish adds nothing; a stop during the scans leaves the remaining trips unscanned.
pub fn card_import_trips(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: CardImportTripsReq,
) -> Result<JobId, IpcError> {
    for t in &req.trips {
        trips::check_name(&t.name)?;
    }
    let lib = state.library()?;
    spawn(state, events, JobKind::CardImportTrips, None, move |job| {
        let rep = trips::import_steps(
            &req.src,
            &req.root,
            &req.trips,
            &|p| job.progress(p),
            &|step, done, total| job.file(step, done, total),
            &job.cancel,
        )?;
        let paired = lib.settings()?["show_paired_jpegs"]
            .as_bool()
            .unwrap_or(false);
        let mut scanned: Vec<FolderId> = vec![];
        let mut out = vec![];
        for t in &rep.trips {
            let stopped = job.cancel.load(std::sync::atomic::Ordering::SeqCst);
            let folder = if t.complete && !stopped && t.dir.is_dir() {
                let id = add_or_enclosing(&lib, &t.dir)?;
                crate::log::add_root(&t.dir);
                if !scanned.contains(&id) {
                    job.scanning(id);
                    lib.scan(id, paired, &|p| job.progress(p), &job.cancel)?;
                    scanned.push(id);
                }
                Some(id)
            } else {
                None
            };
            out.push(TripFolder {
                name: t.name.clone(),
                folder,
            });
        }
        let mut auto = None;
        let mut ch = (!scanned.is_empty()).then(|| LibraryChanged {
            hashes: vec![],
            folders: true,
        });
        if req.auto && !scanned.is_empty() && !job.cancel.load(std::sync::atomic::Ordering::SeqCst)
        {
            let opts = GridOptions {
                smart: Some(Smart::Unedited),
                ..Default::default()
            };
            // Only this import's trip folders: a scanned folder may be an older enclosing root.
            // Resolved like the library's own paths (`/var` is `/private/var` on macOS).
            let dirs: Vec<PathBuf> = rep
                .trips
                .iter()
                .filter(|t| t.complete)
                .map(|t| t.dir.canonicalize().unwrap_or_else(|_| t.dir.clone()))
                .collect();
            let mut targets: Vec<ItemKey> = vec![];
            for id in &scanned {
                targets.extend(
                    lib.query(&opts.query(Some(*id)))?
                        .into_iter()
                        .filter(|i| {
                            i.path
                                .as_ref()
                                .is_some_and(|p| dirs.iter().any(|d| p.starts_with(d)))
                        })
                        .map(|i| i.key),
                );
            }
            // No photo may be left without an edit, and a card may hold more than one batch takes: the copies are in
            // either way, so neither may fail the import.
            let mut sum = AutoSummary {
                decided: 0,
                failed: 0,
            };
            for part in targets.chunks(workflow::MAX_TARGETS) {
                if job.cancel.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let b = workflow::auto_batch(&lib, part, &|p| batch_progress(job, p), &job.cancel)?;
                sum.decided += b.changed.len() as u32;
                sum.failed += b.skipped.len() as u32;
                if let (Some(c), Some(bc)) = (ch.as_mut(), batch_changed(&b, part)) {
                    c.hashes.extend(bc.hashes);
                }
            }
            auto = (!targets.is_empty()).then_some(sum);
        }
        let res = TripsImportResult {
            report: mirror(&rep)?,
            trips: out,
            auto,
        };
        Ok((JobResult::CardImportTrips(res), ch))
    })
}

/// Every trip, with the library folder that is exactly its folder and its status.
pub fn library_trips(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Vec<Trip>, IpcError> {
    let lib = state.library()?;
    Ok(trips::list_status(&lib)?)
}

/// Where a trip stands and its next step (S13 §3.8).
pub fn library_trip_status(
    state: &AppState,
    _events: &dyn Emit,
    req: TripStatusReq,
) -> Result<TripStatus, IpcError> {
    check_shoot(req.trip.as_deref())?;
    let lib = state.library()?;
    Ok(trips::status(&lib, req.trip.as_deref(), req.folder)?)
}

/// `trips::rename`: refused (`E_JOB_BUSY`) while a card job, another trip operation or a scan of the
/// trip's folders runs, and holds the table so none starts until it is done.
pub fn library_trip_rename(
    state: &AppState,
    events: &dyn Emit,
    req: TripRenameReq,
) -> Result<Trip, IpcError> {
    let lib = state.library()?;
    let folders = trip_folders(&lib, &req.from)?;
    let _hold = state.jobs.hold_trip(&folders)?;
    let trip = trips::rename(&lib, &req.from, &req.to)?;
    crate::log::add_root(&trip.dir);
    folders_changed(events);
    Ok(trip)
}

/// What a merge would move. Writes nothing; shared names are `E_TRIP_COLLISION`.
pub fn library_trip_merge_plan(
    _state: &AppState,
    _events: &dyn Emit,
    req: TripMergeReq,
) -> Result<MergePlan, IpcError> {
    Ok(trips::merge_plan(&req.from, &req.into)?)
}

/// `trips::merge_apply` as a job (not cancellable; a re-run finishes a stopped one). Refused while a
/// card job, another trip operation or a scan of either trip's folders runs. Progress: 0 of 1, 1 of 1.
pub fn library_trip_merge_apply(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: TripMergeReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    let mut folders = trip_folders(&lib, &req.from)?;
    folders.extend(trip_folders(&lib, &req.into)?);
    folders.sort_unstable();
    folders.dedup();
    spawn_trip(state, events, JobKind::TripMerge, &folders, move |job| {
        let step = |done| {
            job.progress(Progress {
                done,
                total: 1,
                current: None,
            })
        };
        step(0);
        let rep = trips::merge_apply(&lib, &req.from, &req.into)?;
        crate::log::add_root(&rep.dir);
        step(1);
        let ch = LibraryChanged {
            hashes: vec![],
            folders: true,
        };
        Ok((JobResult::TripMerge(rep), Some(ch)))
    })
}
