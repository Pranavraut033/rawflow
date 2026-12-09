// SPDX-License-Identifier: GPL-3.0-or-later
//! The v1 card commands of S09 §3.1 (Phase 4): import, cull, back up, free the card. Same rule as
//! commands.rs: pass the request to the core function and return its result. A v1 function that fails
//! is `E_V1` with v1's text. The v1 reports only derive `Serialize`, so each has a mirror type here that
//! is filled by one serde round trip (`mirror`); `shoot: None` means the newest shoot (PLAN-phase4 entry 97).

use crate::commands::AppState;
use crate::error::IpcError;
use crate::jobs::{spawn, Emit, JobId, JobKind, JobResult, LibraryChanged};
use rawflow_core::backup::{self, Dest, Opts};
use rawflow_core::library::{FolderId, Library};
use rawflow_core::{cull, freecard, shoot};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use ts_rs::TS;

// ---------- requests ----------

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct CardImportReq {
    pub src: PathBuf,
    pub shoot: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct CardCullReq {
    pub shoot: Option<String>,
}

/// Where a backup goes (v1 `backup::Dest`): a local folder or an rclone remote.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum CardDest {
    Local(PathBuf),
    Remote(String),
}

/// Request of `card_backup_plan` and `card_backup_apply`.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct CardBackupReq {
    pub shoot: Option<String>,
    pub dest: CardDest,
    pub rejects: bool,
    pub videos: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct CardFreePlanReq {
    pub shoot: Option<String>,
    pub rejects_without_backup: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct CardFreeApplyReq {
    pub plan_id: String,
}

// ---------- responses (mirrors of the v1 reports) ----------

/// `shoot::ImportReport`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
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
}

/// Result of `card_import`: the report, the shoot's name and the library folder that shows it
/// (none when the import was cancelled: nothing was added or scanned).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
pub struct CardImportResult {
    pub report: ImportReport,
    pub shoot: String,
    pub folder: Option<FolderId>,
}

/// `cull::PhotoSuggestion`; `suggestion` is v1's `Suggestion` as JSON.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
pub struct CullPhoto {
    pub id: String,
    pub blake3: String,
    pub path: String,
    pub suggestion: Value,
}

/// `cull::SuggestReport`; `failed` rows and `tuning` stay JSON.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
pub struct CullReport {
    pub measured: u64,
    pub failed: Vec<Value>,
    #[ts(type = "Record<string, number>")]
    pub tags: BTreeMap<String, u64>,
    pub bursts: u64,
    pub animals_model: bool,
    pub tuning: Value,
    pub photos: Vec<CullPhoto>,
    pub cancelled: bool,
}

/// `backup::PlanEntry`; `sub` is "", "rejects" or "videos".
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
pub struct BackupPlanEntry {
    pub name: String,
    pub size: u64,
    pub sub: String,
}

/// `backup::BackupPlan`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
pub struct BackupPlan {
    pub dest: String,
    pub selected: u64,
    pub bytes: u64,
    pub rejects_left_out: u64,
    pub videos_left_out: u64,
    pub already_verified: u64,
    pub files: Vec<BackupPlanEntry>,
}

/// `backup::Report`; `method` is `check` or `cryptcheck`, `layout` v1's `LayoutReport` as JSON.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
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
}

/// `freecard::Skip`: a card file and why it is left alone.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
pub struct FreeSkip {
    pub card_path: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
pub struct FreeFile {
    pub card_path: String,
    pub size: u64,
}

/// Answer of `card_free_plan`. `remotes`: every remote or `local:` folder holding a verified copy;
/// `only_copy`: the remotes that would hold the only copy (`freecard::only_copy`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
pub struct CardFreePlan {
    pub plan_id: String,
    pub shoot: String,
    pub files: Vec<FreeFile>,
    pub bytes: u64,
    pub remotes: Vec<String>,
    pub only_copy: Vec<String>,
    pub skipped: Vec<FreeSkip>,
}

/// Result of `card_free_apply`. `refused` not empty: the precheck found problems and nothing was deleted.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, TS)]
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

impl From<CardDest> for Dest {
    fn from(d: CardDest) -> Self {
        match d {
            CardDest::Local(p) => Dest::Local(p),
            CardDest::Remote(r) => Dest::Remote(r),
        }
    }
}

fn opts(req: &CardBackupReq) -> Opts {
    Opts {
        rejects: req.rejects,
        videos: req.videos,
    }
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
        let rep = v1(shoot::import_with(
            &req.src,
            &name,
            &|p| job.progress(p),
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
        let dir = shoot::cache_dir().join(&name);
        let folder = match lib.add_folder(&dir) {
            Ok(id) => id,
            Err(rawflow_core::edit::EditError::FolderNested { parent, .. }) => {
                enclosing(&lib, &parent)?
            }
            Err(e) => return Err(e.into()),
        };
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
    check_shoot(req.shoot.as_deref())?;
    spawn(state, events, JobKind::CardCull, None, move |job| {
        let (_, ix) = v1(shoot::open_shoot(req.shoot.as_deref()))?;
        let jobs = std::thread::available_parallelism().map_or(1, |n| n.get());
        let rep = v1(cull::suggest(
            &ix,
            &[],
            jobs,
            &|p| job.progress(p),
            &job.cancel,
        ))?;
        Ok((JobResult::CardCull(mirror(&rep)?), None))
    })
}

/// What a back up would copy. Writes nothing.
pub fn card_backup_plan(
    _state: &AppState,
    _events: &dyn Emit,
    req: CardBackupReq,
) -> Result<BackupPlan, IpcError> {
    check_shoot(req.shoot.as_deref())?;
    check_dest(&req.dest)?;
    let (name, ix) = v1(shoot::open_shoot(req.shoot.as_deref()))?;
    let plan = v1(backup::plan(
        &ix,
        &name,
        &req.dest.clone().into(),
        &opts(&req),
    ))?;
    mirror(&plan)
}

pub fn card_backup_apply(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: CardBackupReq,
) -> Result<JobId, IpcError> {
    check_shoot(req.shoot.as_deref())?;
    check_dest(&req.dest)?;
    spawn(state, events, JobKind::CardBackup, None, move |job| {
        let (name, ix) = v1(shoot::open_shoot(req.shoot.as_deref()))?;
        let rep = v1(backup::run(
            &ix,
            &name,
            &req.dest.clone().into(),
            &opts(&req),
            &|p| job.progress(p),
            &job.cancel,
        ))?;
        Ok((JobResult::CardBackup(mirror(&rep)?), None))
    })
}

/// What may be deleted from the card now; the plan is also written for `card_free_apply` to load.
pub fn card_free_plan(
    _state: &AppState,
    _events: &dyn Emit,
    req: CardFreePlanReq,
) -> Result<CardFreePlan, IpcError> {
    check_shoot(req.shoot.as_deref())?;
    let (name, ix) = v1(shoot::open_shoot(req.shoot.as_deref()))?;
    let plan = v1(freecard::plan(&ix, &name, req.rejects_without_backup))?;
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
        let plan = v1(freecard::load(&req.plan_id))?;
        let (_, ix) = v1(shoot::open_shoot(Some(&plan.shoot)))?;
        let res = match v1(freecard::apply_with(
            &ix,
            &plan,
            &|p| job.progress(p),
            &job.cancel,
        ))? {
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
