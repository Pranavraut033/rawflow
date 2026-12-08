// SPDX-License-Identifier: GPL-3.0-or-later
//! The Phase 1 commands of S09 §3.1 as plain functions: no window needed, so tests call them with a temp
//! library and a recording `Emit`. The `#[tauri::command]` wrappers (registry.rs) only forward to these.
//! A command passes its request to the core function and returns the result; it decides nothing, except
//! which `library_changed` to send (§3.5).
//!
//! Job commands take `&Arc<AppState>` and `&Arc<dyn Emit>` (not `&AppState`, `&dyn Emit`): the job thread
//! outlives the call and keeps both.

use crate::error::IpcError;
use crate::jobs::{
    spawn, Emit, Event, JobId, JobResult, LibraryChanged, PhotoHashed, PreviewNotice,
};
use crate::jobs::{JobKind, JobTable};
use rawflow_core::edit::{EditDoc, EditError, Loaded};
use rawflow_core::export::{self, ExportPlan, ExportSettings};
use rawflow_core::library::{
    Counts, ExportState, Flag, Folder, FolderId, Hash, Item, ItemKey, Library, Origin, PhotoState,
    Query, ThumbKind,
};
use rawflow_core::preview::{
    Backend, DocRequest, Engine, Frame, FrameKind, Histogram, SessionId, View,
};
use rawflow_core::render::WbPreset;
use rawflow_core::shoot;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use ts_rs::TS;

pub struct AppState {
    pub library: Library,
    pub engine: Engine,
    pub jobs: JobTable,
}

impl AppState {
    pub fn new(library: Library, engine: Engine) -> Self {
        Self {
            library,
            engine,
            jobs: JobTable::default(),
        }
    }

    /// The library at `<data_dir>/library` (S09 §2 item 8, steps 1 and 3).
    pub fn open_default() -> Result<Self, IpcError> {
        Ok(Self::new(Library::open_default()?, Engine::new(true)))
    }
}

fn changed(events: &dyn Emit, hashes: Vec<Hash>, folders: bool) {
    events.emit(Event::LibraryChanged(LibraryChanged { hashes, folders }));
}

/// `doc_json` is the one sanctioned string payload: it goes through `EditDoc::parse` (S09 §2 item 3).
fn parse_doc(doc_json: &str) -> Result<EditDoc, IpcError> {
    match EditDoc::parse(doc_json)? {
        Loaded::Current(d) => Ok(d),
        Loaded::Newer { v, .. } => Err(EditError::DocNewer { v }.into()),
    }
}

// ---------- requests ----------

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct AddFolderReq {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct ScanReq {
    pub folder: FolderId,
    pub show_paired_jpegs: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct HashPendingReq {
    pub max_files: u32,
    pub visible: Vec<PathBuf>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct EnsureHashedReq {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct ThumbnailReq {
    pub key: ItemKey,
    pub kind: ThumbKind,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct HashReq {
    pub hash: Hash,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct CommitReq {
    pub hash: Hash,
    pub doc_json: String,
    pub origin: Origin,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct SetRatingReq {
    pub hash: Hash,
    pub rating: u8,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct SetFlagReq {
    pub hash: Hash,
    pub flag: Flag,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct ExportPlanReq {
    pub keys: Vec<ItemKey>,
    pub settings: ExportSettings,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct ExportRunReq {
    pub plan: ExportPlan,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct PreviewOpenReq {
    pub path: PathBuf,
    pub wb: WbPreset,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct PreviewCloseReq {
    pub session: SessionId,
}

/// `DocRequest` (S03 §3) with its document as `doc_json`.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct PreviewRenderReq {
    pub session: SessionId,
    #[ts(type = "number")]
    pub request_id: u64,
    pub doc_json: String,
    pub view: View,
    pub before: bool,
    pub clip_highlights: bool,
    pub clip_shadows: bool,
    pub dragging: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct PreviewHoverReq {
    pub session: SessionId,
    #[ts(type = "number")]
    pub request_id: u64,
    pub doc_json: String,
    pub preset_id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct PreviewHistogramReq {
    pub session: SessionId,
    pub doc_json: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct JobCancelReq {
    pub job: JobId,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
}

// ---------- library: quick ----------

pub fn library_add_folder(
    state: &AppState,
    events: &dyn Emit,
    req: AddFolderReq,
) -> Result<FolderId, IpcError> {
    // ponytail: sent even when the folder was already added; the core could return a wrote flag later.
    let id = state.library.add_folder(&req.path)?;
    changed(events, vec![], true);
    Ok(id)
}

pub fn library_folders(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Vec<Folder>, IpcError> {
    Ok(state.library.folders()?)
}

pub fn library_query(
    state: &AppState,
    _events: &dyn Emit,
    req: Query,
) -> Result<Vec<Item>, IpcError> {
    Ok(state.library.query(&req)?)
}

pub fn library_thumbnail(
    state: &AppState,
    _events: &dyn Emit,
    req: ThumbnailReq,
) -> Result<PathBuf, IpcError> {
    Ok(state.library.thumbnail(&req.key, req.kind)?)
}

pub fn library_state(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<PhotoState, IpcError> {
    Ok(state.library.state(&req.hash)?)
}

pub fn library_commit(
    state: &AppState,
    events: &dyn Emit,
    req: CommitReq,
) -> Result<bool, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let wrote = state
        .library
        .commit(&req.hash, &doc, req.origin, req.reason.as_deref())?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(wrote)
}

pub fn library_set_rating(
    state: &AppState,
    events: &dyn Emit,
    req: SetRatingReq,
) -> Result<(), IpcError> {
    // ponytail: sent even when the rating was unchanged; the core could return a wrote flag later.
    state.library.set_rating(&req.hash, req.rating)?;
    changed(events, vec![req.hash], false);
    Ok(())
}

pub fn library_set_flag(
    state: &AppState,
    events: &dyn Emit,
    req: SetFlagReq,
) -> Result<(), IpcError> {
    // ponytail: sent even when the flag was unchanged; the core could return a wrote flag later.
    state.library.set_flag(&req.hash, req.flag)?;
    changed(events, vec![req.hash], false);
    Ok(())
}

pub fn library_export_counts(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Counts, IpcError> {
    Ok(state.library.export_counts()?)
}

pub fn library_export_state(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<ExportState, IpcError> {
    Ok(state.library.export_state(&req.hash)?)
}

pub fn export_plan(
    state: &AppState,
    _events: &dyn Emit,
    req: ExportPlanReq,
) -> Result<ExportPlan, IpcError> {
    Ok(export::plan(&state.library, &req.keys, &req.settings)?)
}

// ---------- library and export: jobs ----------

pub fn library_scan(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: ScanReq,
) -> Result<JobId, IpcError> {
    spawn(state, events, JobKind::Scan, Some(req.folder), move |job| {
        let rep = job.state.library.scan(
            req.folder,
            req.show_paired_jpegs,
            &|p| job.progress(p),
            &job.cancel,
        )?;
        let ch = (rep.new_pending > 0 || rep.vanished > 0).then(|| LibraryChanged {
            hashes: vec![],
            folders: true,
        });
        Ok((JobResult::Scan(rep), ch))
    })
}

pub fn library_hash_pending(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: HashPendingReq,
) -> Result<JobId, IpcError> {
    spawn(state, events, JobKind::HashPending, None, move |job| {
        let hashed: Mutex<Vec<Hash>> = Mutex::new(Vec::new());
        let rep = job.state.library.hash_pending(
            req.max_files as usize,
            &req.visible,
            &|path, hash| {
                hashed
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(hash.clone());
                job.emit(Event::PhotoHashed(PhotoHashed {
                    path: path.to_path_buf(),
                    hash: hash.clone(),
                }));
            },
            &|p| job.progress(p),
            &job.cancel,
        )?;
        let hashes = hashed.into_inner().unwrap_or_else(|p| p.into_inner());
        let ch = (!hashes.is_empty()).then_some(LibraryChanged {
            hashes,
            folders: true,
        });
        Ok((JobResult::HashPending(rep), ch))
    })
}

pub fn library_ensure_hashed(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: EnsureHashedReq,
) -> Result<JobId, IpcError> {
    spawn(state, events, JobKind::EnsureHashed, None, move |job| {
        let hash = job.state.library.ensure_hashed(&req.path)?;
        // ponytail: the core cannot say whether the file was new; an already hashed file also sends this.
        let ch = LibraryChanged {
            hashes: vec![hash.clone()],
            folders: false,
        };
        Ok((JobResult::EnsureHashed(hash), Some(ch)))
    })
}

pub fn export_run(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: ExportRunReq,
) -> Result<JobId, IpcError> {
    spawn(state, events, JobKind::ExportRun, None, move |job| {
        let rep = export::run(
            &job.state.library,
            &req.plan,
            &|p| job.progress(p),
            &job.cancel,
        )?;
        let ch = (!rep.written.is_empty()).then(|| LibraryChanged {
            hashes: rep.written.clone(),
            folders: false,
        });
        Ok((JobResult::ExportRun(rep), ch))
    })
}

// ---------- preview ----------

pub fn preview_backend(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Backend, IpcError> {
    Ok(state.engine.backend())
}

pub fn preview_open(
    state: &AppState,
    _events: &dyn Emit,
    req: PreviewOpenReq,
) -> Result<SessionId, IpcError> {
    Ok(state.engine.open(&req.path, req.wb)?)
}

pub fn preview_close(
    state: &AppState,
    _events: &dyn Emit,
    req: PreviewCloseReq,
) -> Result<(), IpcError> {
    state.engine.close(req.session);
    Ok(())
}

/// S09 §3.6: the 32-byte little-endian header, then the frame's RGBA8.
pub fn frame_bytes(f: &Frame) -> Vec<u8> {
    let mut v = Vec::with_capacity(32 + f.rgba.len());
    v.extend(f.request_id.to_le_bytes());
    v.extend(f.session.0.to_le_bytes());
    v.extend(f.width.to_le_bytes());
    v.extend(f.height.to_le_bytes());
    v.push(match f.kind {
        FrameKind::Main => 0,
        FrameKind::Hover => 1,
        FrameKind::Explain => 2,
    });
    v.push(match f.backend {
        Backend::Gpu { .. } => 0,
        Backend::Cpu { .. } => 1,
    });
    v.push(u8::from(f.embedded));
    v.push(0);
    v.extend(f.ms.to_le_bytes());
    // ponytail: one copy of the pixels (~7 MB at 1600x1067, ~1 ms); build the header in the Vec the renderer fills if it shows.
    v.extend_from_slice(&f.rgba);
    v
}

/// S03 §2.4: the one-time slower-preview notice, sent after the call that found the GPU lost.
fn notice(state: &AppState, events: &dyn Emit) {
    if let Some((code, text)) = state.engine.take_notice() {
        if let Some(code) = crate::error::ErrorCode::from_code(code) {
            events.emit(Event::PreviewNotice(PreviewNotice {
                code,
                text: text.to_string(),
            }));
        }
    }
}

pub fn preview_render(
    state: &AppState,
    events: &dyn Emit,
    req: PreviewRenderReq,
) -> Result<Vec<u8>, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let r = state.engine.render_doc(
        req.session,
        &DocRequest {
            request_id: req.request_id,
            doc,
            view: req.view,
            before: req.before,
            clip_highlights: req.clip_highlights,
            clip_shadows: req.clip_shadows,
            dragging: req.dragging,
        },
    );
    notice(state, events);
    Ok(frame_bytes(&r?))
}

pub fn preview_hover(
    state: &AppState,
    events: &dyn Emit,
    req: PreviewHoverReq,
) -> Result<Vec<u8>, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let r = state
        .engine
        .hover_doc(req.session, req.request_id, &doc, &req.preset_id);
    notice(state, events);
    Ok(frame_bytes(&r?))
}

pub fn preview_histogram(
    state: &AppState,
    _events: &dyn Emit,
    req: PreviewHistogramReq,
) -> Result<Histogram, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.engine.histogram_doc(req.session, &doc)?)
}

// ---------- shell ----------

pub fn job_cancel(
    state: &AppState,
    _events: &dyn Emit,
    req: JobCancelReq,
) -> Result<bool, IpcError> {
    Ok(state.jobs.cancel(req.job))
}

pub fn app_paths(_state: &AppState, _events: &dyn Emit, _req: ()) -> Result<AppPaths, IpcError> {
    let data_dir = shoot::data_dir();
    Ok(AppPaths {
        log_dir: data_dir.join("logs"),
        cache_dir: shoot::cache_dir(),
        data_dir,
    })
}
