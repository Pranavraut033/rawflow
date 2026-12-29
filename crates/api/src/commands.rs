// SPDX-License-Identifier: GPL-3.0-or-later
//! The Phase 1 commands of S09 §3.1 as plain functions: no window needed, so tests call them with a temp
//! library and a recording `Emit`. The `#[tauri::command]` wrappers (registry.rs) only forward to these.
//! A command passes its request to the core function and returns the result; it decides nothing, except
//! which `library_changed` to send (§3.5).
//!
//! Job commands take `&Arc<AppState>` and `&Arc<dyn Emit>` (not `&AppState`, `&dyn Emit`): the job thread
//! outlives the call and keeps both.

use crate::error::{ErrorCode, IpcError};
use crate::jobs::{
    spawn, Emit, Event, Job, JobId, JobResult, LibraryChanged, PhotoHashed, PreviewNotice,
    SettingsChanged,
};
use crate::jobs::{JobKind, JobTable};
use rawflow_core::auto::{AutoFix, AutoPartId, AutoReplaces, AutoScope};
use rawflow_core::details::{self, Details};
use rawflow_core::edit::{
    self, CropHandle, CropNudge, CropSwap, CurveChannel, CurveEdit, CurveOp, EditDoc, EditError,
    ExplainPlan, FineTune, Group, HslTab, Loaded, LocalEdit, LocalMask, LocalOp, PreferPair,
    QuickEdit,
};
use rawflow_core::exif;
use rawflow_core::export::{
    self, ExportPlan, ExportPresets, ExportSample, ExportSettings, SampleCache,
};
use rawflow_core::level::{GuideLine, Levelled};
use rawflow_core::library::{
    BatchReport, CopyPlan, CopyRestored, Counts, ExportState, Flag, Folder, FolderId, GridOptions,
    Hash, HistoryEntry, HistoryRow, Item, ItemKey, Library, LibraryCopy, Meta, Origin, PanelChange,
    PanelRun, PanelState, PhotoInfo, PhotoState, PhotoVersions, Progress, Query, Setting,
    ThumbKind,
};
use rawflow_core::local::Skip;
use rawflow_core::preset::{self, InstallOutcome};
use rawflow_core::presets::{self, PresetEntry, PresetShelves};
use rawflow_core::preview::{
    Backend, CropFrame, DocRequest, Engine, ExplainView, Frame, FrameKind, Histogram, LocalKind,
    LocalMarks, LocalPoints, RetouchMarks, RetouchPoint, RetouchSource, SessionId, View,
    FRAME_HEADER,
};
use rawflow_core::render::WbPreset;
use rawflow_core::share::{self, Credit, ExportKind};
use rawflow_core::workflow::{self, AutoDoc};
use rawflow_core::{auto, library, shoot};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub use crate::card::*;
pub use crate::models::*;
pub use rawflow_core::library::ClipboardEntry;
pub use rawflow_core::preview::FocusMap;

type Opener = Box<dyn Fn() -> Result<Library, EditError> + Send + Sync>;
/// Opens a URL in the browser; the app sets the opener plugin's, a test sets a recorder.
type UrlOpener = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// `AppState { library, engine, jobs }` (S09 §2 item 8). The library is "open, or the error it
/// failed to open with": a start without a library still runs, every library command answers that
/// error, and only `E_LIBRARY_BUSY` is tried again (by the next command).
pub struct AppState {
    library: Mutex<Result<Arc<Library>, IpcError>>,
    opener: Opener,
    url_opener: OnceLock<UrlOpener>,
    pub engine: Engine,
    pub jobs: JobTable,
    /// The adaptive panel's app run (S10 §2.4): one per serve process or app window.
    pub panel: Mutex<PanelRun>,
    /// The photo `export_sample` rendered last.
    pub sample: SampleCache,
}

impl AppState {
    pub fn new(library: Library, engine: Engine) -> Self {
        let (dir, cache) = (
            library.dir().to_path_buf(),
            library.cache_dir().to_path_buf(),
        );
        Self {
            library: Mutex::new(Ok(Arc::new(library))),
            opener: Box::new(move || Library::open_in(&dir, &cache)),
            url_opener: OnceLock::new(),
            engine,
            jobs: JobTable::default(),
            panel: Mutex::default(),
            sample: SampleCache::default(),
        }
    }

    /// Sets how `open_external` opens a URL, once; until then `open_external` answers an error.
    pub fn set_url_opener(
        &self,
        open: impl Fn(&str) -> Result<(), String> + Send + Sync + 'static,
    ) {
        let _ = self.url_opener.set(Box::new(open));
    }

    /// Opens with `open` now and again before a command whenever the last try ended `E_LIBRARY_BUSY`.
    pub fn with_opener(
        open: impl Fn() -> Result<Library, EditError> + Send + Sync + 'static,
        engine: Engine,
    ) -> Self {
        let first = open().map(Arc::new).map_err(IpcError::from);
        match &first {
            Ok(lib) => hide_folders(lib),
            Err(e) => crate::log::error("library_open", e),
        }
        Self {
            library: Mutex::new(first),
            opener: Box::new(open),
            url_opener: OnceLock::new(),
            engine,
            jobs: JobTable::default(),
            panel: Mutex::default(),
            sample: SampleCache::default(),
        }
    }

    /// The library at `<data_dir>/library` (S09 §2 item 8, steps 1 and 3).
    pub fn open_default() -> Self {
        Self::with_opener(Library::open_default, Engine::new(true))
    }

    /// The open library, or the error it failed to open with (a busy one is tried again first).
    pub fn library(&self) -> Result<Arc<Library>, IpcError> {
        let mut slot = self.library.lock().unwrap_or_else(|p| p.into_inner());
        let busy = matches!(&*slot, Err(e) if e.code == crate::error::ErrorCode::E_LIBRARY_BUSY);
        if busy {
            ::log::info!("library open: E_LIBRARY_BUSY before, trying again");
            *slot = (self.opener)().map(Arc::new).map_err(IpcError::from);
            match &*slot {
                Ok(lib) => {
                    hide_folders(lib);
                    ::log::info!("library open: retry succeeded");
                }
                Err(e) => ::log::info!("library open: retry failed with {}", e.code.as_str()),
            }
        }
        slot.clone()
    }

    fn library_dir(&self) -> PathBuf {
        library_dir(&self.library.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Goes back to the copy `id` (S04 item 38): closes the library, restores and opens it again. Commands wait
    /// meanwhile; one that still holds the library after `RESTORE_WAIT` makes this busy.
    fn restore_library(&self, id: &str) -> Result<CopyRestored, IpcError> {
        let mut slot = self.library.lock().unwrap_or_else(|p| p.into_inner());
        let dir = library_dir(&slot);
        // Until it is open again the slot is "busy", so that the next command opens it should this one panic.
        let closed = Err(IpcError::from(EditError::LibraryBusy));
        if let Ok(mut lib) = std::mem::replace(&mut *slot, closed) {
            let until = Instant::now() + RESTORE_WAIT;
            while let Err(held) = Arc::try_unwrap(lib).map(drop) {
                if Instant::now() >= until {
                    *slot = Ok(held);
                    return Err(IpcError::busy_elsewhere());
                }
                lib = held;
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let done = library::restore_copy(&dir, id);
        *slot = (self.opener)().map(Arc::new).map_err(IpcError::from);
        match &*slot {
            Ok(lib) => hide_folders(lib),
            Err(e) => crate::log::error("library_open", e),
        }
        *self.panel.lock().unwrap_or_else(|p| p.into_inner()) = PanelRun::default();
        Ok(done?)
    }
}

/// The folder of `library.db`, also when the library did not open.
fn library_dir(open: &Result<Arc<Library>, IpcError>) -> PathBuf {
    match open {
        Ok(lib) => lib.dir().to_path_buf(),
        Err(_) => shoot::data_dir().join("library"),
    }
}

/// How long a restore waits for commands that still use the library.
const RESTORE_WAIT: Duration = Duration::from_secs(5);

/// The log never holds the full path of an added folder (S09 §2 item 12).
fn hide_folders(lib: &Library) {
    for f in lib.folders().unwrap_or_default() {
        crate::log::add_root(&f.path);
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

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AddFolderReq {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ScanReq {
    pub folder: FolderId,
    pub show_paired_jpegs: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HashPendingReq {
    pub max_files: u32,
    pub visible: Vec<PathBuf>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EnsureHashedReq {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ThumbnailReq {
    pub key: ItemKey,
    pub kind: ThumbKind,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HashReq {
    pub hash: Hash,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CommitReq {
    pub hash: Hash,
    pub doc_json: String,
    pub origin: Origin,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SetRatingReq {
    pub hash: Hash,
    pub rating: u8,
}

/// Replaces the whole record (S04 item 32).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct InfoSetReq {
    pub hash: Hash,
    pub info: PhotoInfo,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct VersionAddReq {
    pub hash: Hash,
    /// Left out: "Version N".
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct VersionRenameReq {
    pub hash: Hash,
    pub slot: u32,
    pub name: String,
}

/// One version of a photo by its slot (`library_versions`).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct VersionReq {
    pub hash: Hash,
    pub slot: u32,
}

/// What a version command answers: the list as it is now, and the photo's state when its edit changed or another
/// version was opened (`None`: the open edit is as it was).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct VersionsReply {
    pub list: PhotoVersions,
    pub state: Option<PhotoState>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SetFlagReq {
    pub hash: Hash,
    pub flag: Flag,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExportPlanReq {
    pub keys: Vec<ItemKey>,
    pub settings: ExportSettings,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExportSampleReq {
    /// The photo to show.
    pub key: ItemKey,
    /// The photos the estimate is for.
    pub all: Vec<ItemKey>,
    pub settings: ExportSettings,
}

/// Request of `export_preset_use` and `export_preset_remove`; names are compared without case.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExportPresetReq {
    pub name: String,
}

/// Request of `export_preset_save`: `settings` as the page shows them, with the folder in `dest` (empty: the preset has
/// none).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExportPresetSaveReq {
    pub name: String,
    pub settings: ExportSettings,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExportRunReq {
    pub plan: ExportPlan,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PreviewOpenReq {
    pub path: PathBuf,
    // Not read: every decode is as shot and `wb_preset` acts in the render. Clients still send it.
    pub wb: WbPreset,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PreviewCloseReq {
    pub session: SessionId,
}

/// `DocRequest` (S03 §3) with its document as `doc_json`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PreviewRenderReq {
    pub session: SessionId,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub request_id: u64,
    pub doc_json: String,
    pub view: View,
    pub before: bool,
    pub clip_highlights: bool,
    pub clip_shadows: bool,
    pub dragging: bool,
    /// The whole turned picture on its bounding canvas, crop ignored (S03 §3.1).
    #[serde(default)]
    pub uncropped: bool,
    /// Tints what this mask of the document covers, its place in the list from 0 (S03 §2.27).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub show_mask: Option<u32>,
    /// Shows where this range of brightness is, 0..1 from and to: the rest is grey and darker.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub show_tones: Option<[f32; 2]>,
    /// That range is of what the photo's own curve starts from, not of the finished picture.
    #[serde(default)]
    pub tones_before_curve: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PreviewHoverReq {
    pub session: SessionId,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub request_id: u64,
    pub doc_json: String,
    /// The look to try on `doc_json`; absent = `doc_json` as it is (a History step).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub preset_id: Option<String>,
    /// Render this view (as the main frame) instead of the whole picture at long edge 320.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub view: Option<View>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PreviewLookThumbsReq {
    pub session: SessionId,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub request_id: u64,
    pub doc_json: String,
    pub preset_ids: Vec<String>,
    pub long_edge: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PreviewHistogramReq {
    pub session: SessionId,
    pub doc_json: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct JobCancelReq {
    pub job: JobId,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MetadataReq {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DetailsReq {
    pub path: PathBuf,
    /// The library's hash of the file, shown as a row when given.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub hash: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RestoreReq {
    pub hash: Hash,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HistoryNameReq {
    pub hash: Hash,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    /// 1 to 80 characters; null takes the name away.
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SnapshotReq {
    pub hash: Hash,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UndoBatchReq {
    #[cfg_attr(feature = "ts", ts(type = "Array<[string, number]>"))]
    pub done: Vec<(Hash, u64)>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct MigrateReq {
    pub dry_run: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PasteBatchReq {
    pub doc_json: String,
    /// The photo `doc_json` was copied from, so History can name it.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source: Option<Hash>,
    pub groups: Vec<Group>,
    pub targets: Vec<ItemKey>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ApplyPresetBatchReq {
    pub preset_id: String,
    pub targets: Vec<ItemKey>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AutoBatchReq {
    pub targets: Vec<ItemKey>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EditAutoReq {
    pub hash: Hash,
    pub scope: AutoScope,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EditAutoTakeBackReq {
    pub hash: Hash,
    /// The `id` of a part of the last Auto.
    pub part: AutoPartId,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EditAutoReplacesReq {
    /// One photo is measured and gives the exact values; several are counted from their history, without a decode.
    pub hashes: Vec<Hash>,
    /// The Auto button that carries the badge.
    pub scope: AutoScope,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EditAutoBatchReq {
    pub targets: Vec<ItemKey>,
    pub scope: AutoScope,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EditQuickBatchReq {
    pub targets: Vec<ItemKey>,
    /// Counted from the values at the start of the drag, not from the last call.
    pub edit: QuickEdit,
    /// The `changed` list of the last reply in the same drag, which this call takes the place of; empty for the first.
    #[cfg_attr(feature = "ts", ts(type = "Array<[string, number]>"))]
    pub replaces: Vec<(Hash, u64)>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EditPreferPairReq {
    /// The photo's edit, then the document of the side chosen last.
    pub doc_json: String,
    /// 0 at the start, then the last pair's `step` + 1.
    pub step: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ResetGroupReq {
    pub doc_json: String,
    pub group: Group,
    /// The Reset of that group's panel header: Colour then keeps white balance, which has a header of its own.
    #[serde(default)]
    pub section: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RotateReq {
    pub doc_json: String,
    /// Clockwise quarter turns; -1 left, 1 right.
    pub quarter_turns: i32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FlipReq {
    pub doc_json: String,
    /// True flips left-right (`geometry.flip_h`), false top-bottom (`geometry.flip_v`).
    pub horizontal: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CropNudgeReq {
    pub rect: [f64; 4],
    pub handle: CropHandle,
    pub dx: f64,
    pub dy: f64,
    /// Crop-fraction ratio w/h to keep (Lock); absent = unlocked.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CropSnapReq {
    pub rect: [f64; 4],
    pub handle: CropHandle,
    pub dx: f64,
    pub dy: f64,
    /// Pixel aspect (w/h) of the straightened picture (`CropFrame.aspect`).
    pub aspect: f64,
    /// Snap to a near ratio; false for keyboard nudges.
    pub snap: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CropFitReq {
    pub rect: [f64; 4],
    pub frac: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CropSwapReq {
    pub rect: [f64; 4],
    pub ratio: String,
    pub aspect: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CurveReq {
    pub doc_json: String,
    pub channel: CurveChannel,
    pub op: CurveOp,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LocalReq {
    pub doc_json: String,
    pub op: LocalOp,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BeforeDocReq {
    pub doc_json: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct OriginLabelReq {
    pub origin: String,
    pub label: Option<String>,
    pub preset_name: Option<String>,
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PreviewExplainReq {
    pub session: SessionId,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub request_id: u64,
    pub doc_json: String,
    pub view: ExplainView,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PreviewExplainPairReq {
    pub session: SessionId,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub request_id: u64,
    pub doc_json: String,
    /// A S10 §2.2 control id or `strength` (not `auto`).
    pub control: String,
    pub tab: HslTab,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PickWhiteReq {
    pub session: SessionId,
    pub doc_json: String,
    pub u: f32,
    pub v: f32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LevelLinesReq {
    pub session: SessionId,
    /// The edit the photo is shown with.
    pub doc_json: String,
    /// One line: straighten only (Draw a line). Two to four: straighten, vertical and horizontal (Guided).
    pub lines: Vec<GuideLine>,
    /// The lines were drawn on the whole turned photo of the crop tool, not on the cropped one.
    pub uncropped: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RetouchPointReq {
    pub session: SessionId,
    pub doc_json: String,
    /// 0..1 of the shown frame.
    pub u: f64,
    pub v: f64,
    /// As `PreviewRenderReq.uncropped` of the frame that was clicked.
    #[serde(default)]
    pub uncropped: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RetouchSourceReq {
    pub session: SessionId,
    pub doc_json: String,
    /// The spot's centre and radius, as `Spot` stores them.
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RetouchMarksReq {
    pub session: SessionId,
    pub doc_json: String,
    /// As `PreviewRenderReq.uncropped` of the frame the marks are drawn on.
    #[serde(default)]
    pub uncropped: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LocalNewReq {
    pub session: SessionId,
    pub doc_json: String,
    pub shape: LocalKind,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LocalPointsReq {
    pub session: SessionId,
    pub doc_json: String,
    /// `[u, v]` each, 0..1 of the shown frame; places beside it count too.
    pub at: Vec<[f64; 2]>,
    /// A brush radius to convert, as a fraction of the shown frame's width; 0 for none.
    #[serde(default)]
    pub r: f64,
    /// As `PreviewRenderReq.uncropped` of the frame the places are on.
    #[serde(default)]
    pub uncropped: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ReasonPartsReq {
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SettingsSetReq {
    pub key: String,
    pub value: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LocalGetReq {
    pub key: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LocalSetReq {
    pub key: String,
    pub value: Value,
}

/// A preset crosses IPC as its JSON text (`preset::parse` on the way in, `to_canonical_json` out).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PresetFromEditReq {
    pub source_preset_json: Option<String>,
    pub doc_json: String,
    pub name: String,
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PresetInstallReq {
    pub preset_json: String,
    pub lut: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PresetUpdateReq {
    pub id: String,
    pub preset_json: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PresetIdReq {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PresetJsonReq {
    pub preset_json: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SharePathReq {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ShareExportReq {
    pub id: String,
    pub path: PathBuf,
    pub kind: ExportKind,
    pub overwrite: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ShareCodeReq {
    pub code: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct QrPngReq {
    pub code: String,
    pub px: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct OpenExternalReq {
    pub credit: Credit,
    pub author: usize,
    pub link: usize,
}

/// `share::Imported` for the UI: the preset as JSON text, with its credit so no second call is needed.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ImportedReply {
    pub preset_json: String,
    pub lut: Option<Vec<u8>>,
    pub credit: Credit,
}

// ---------- library: quick ----------

pub fn library_add_folder(
    state: &AppState,
    events: &dyn Emit,
    req: AddFolderReq,
) -> Result<FolderId, IpcError> {
    // ponytail: sent even when the folder was already added; the core could return a wrote flag later.
    let id = state.library()?.add_folder(&req.path)?;
    crate::log::add_root(&req.path);
    changed(events, vec![], true);
    Ok(id)
}

/// A scan of the folder that is running is cancelled and waited for first (S09 §3.2), so no row of it
/// is written after the folder is gone.
pub fn library_remove_folder(
    state: &AppState,
    events: &dyn Emit,
    req: FolderId,
) -> Result<(), IpcError> {
    let lib = state.library()?;
    state.jobs.stop_scan(req)?;
    lib.remove_folder(req)?;
    changed(events, vec![], true);
    Ok(())
}

pub fn library_folders(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Vec<Folder>, IpcError> {
    Ok(state.library()?.folders()?)
}

pub fn library_query(
    state: &AppState,
    _events: &dyn Emit,
    req: Query,
) -> Result<Vec<Item>, IpcError> {
    Ok(state.library()?.query(&req)?)
}

/// Library's view of a folder (all folders when `folder` is None): its chips and smart list as a query.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GridQueryReq {
    pub folder: Option<FolderId>,
    pub options: GridOptions,
}

pub fn library_grid_query(
    state: &AppState,
    _events: &dyn Emit,
    req: GridQueryReq,
) -> Result<Vec<Item>, IpcError> {
    Ok(state.library()?.query(&req.options.query(req.folder))?)
}

pub fn library_thumbnail(
    state: &AppState,
    _events: &dyn Emit,
    req: ThumbnailReq,
) -> Result<PathBuf, IpcError> {
    Ok(state.library()?.thumbnail(&req.key, req.kind)?)
}

pub fn library_state(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<PhotoState, IpcError> {
    Ok(state.library()?.state(&req.hash)?)
}

pub fn library_commit(
    state: &AppState,
    events: &dyn Emit,
    req: CommitReq,
) -> Result<bool, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let wrote = state
        .library()?
        .commit(&req.hash, &doc, req.origin, req.reason.as_deref())?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(wrote)
}

pub fn library_undo(state: &AppState, events: &dyn Emit, req: HashReq) -> Result<bool, IpcError> {
    let wrote = state.library()?.undo(&req.hash)?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(wrote)
}

pub fn library_redo(state: &AppState, events: &dyn Emit, req: HashReq) -> Result<bool, IpcError> {
    let wrote = state.library()?.redo(&req.hash)?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(wrote)
}

pub fn library_reset(state: &AppState, events: &dyn Emit, req: HashReq) -> Result<bool, IpcError> {
    let wrote = state.library()?.reset(&req.hash)?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(wrote)
}

pub fn library_restore(
    state: &AppState,
    events: &dyn Emit,
    req: RestoreReq,
) -> Result<bool, IpcError> {
    let wrote = state.library()?.restore(&req.hash, req.seq)?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(wrote)
}

pub fn library_snapshot(
    state: &AppState,
    events: &dyn Emit,
    req: SnapshotReq,
) -> Result<(), IpcError> {
    state.library()?.snapshot(&req.hash, &req.label)?;
    changed(events, vec![req.hash], false);
    Ok(())
}

pub fn library_history(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<Vec<HistoryEntry>, IpcError> {
    Ok(state.library()?.history(&req.hash)?)
}

/// S15 §3.7: the History list, every label and value finished.
pub fn library_history_rows(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<Vec<HistoryRow>, IpcError> {
    Ok(state.library()?.history_rows(&req.hash)?)
}

pub fn library_history_go(
    state: &AppState,
    events: &dyn Emit,
    req: RestoreReq,
) -> Result<bool, IpcError> {
    let wrote = state.library()?.go_to_step(&req.hash, req.seq)?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(wrote)
}

pub fn library_history_name(
    state: &AppState,
    _events: &dyn Emit,
    req: HistoryNameReq,
) -> Result<(), IpcError> {
    Ok(state
        .library()?
        .name_step(&req.hash, req.seq, req.name.as_deref())?)
}

pub fn library_history_doc(
    state: &AppState,
    _events: &dyn Emit,
    req: RestoreReq,
) -> Result<EditDoc, IpcError> {
    Ok(state.library()?.step_doc(&req.hash, req.seq)?)
}

pub fn library_undo_batch(
    state: &AppState,
    events: &dyn Emit,
    req: UndoBatchReq,
) -> Result<BatchReport, IpcError> {
    let rep = state.library()?.undo_batch(&req.done)?;
    let hashes: Vec<Hash> = rep.changed.iter().map(|(h, _)| h.clone()).collect();
    if !hashes.is_empty() {
        changed(events, hashes, false);
    }
    Ok(rep)
}

pub fn library_metadata(
    _state: &AppState,
    _events: &dyn Emit,
    req: MetadataReq,
) -> Result<Meta, IpcError> {
    Ok(exif::read(&req.path)?)
}

pub fn library_details(
    _state: &AppState,
    _events: &dyn Emit,
    req: DetailsReq,
) -> Result<Details, IpcError> {
    Ok(details::details(&req.path, req.hash.as_deref())?)
}

pub fn library_info_get(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<PhotoInfo, IpcError> {
    Ok(state.library()?.info_get(&req.hash)?)
}

pub fn library_info_set(
    state: &AppState,
    events: &dyn Emit,
    req: InfoSetReq,
) -> Result<(), IpcError> {
    state.library()?.info_set(&req.hash, &req.info)?;
    changed(events, vec![req.hash], false);
    Ok(())
}

pub fn library_versions(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<PhotoVersions, IpcError> {
    Ok(state.library()?.versions(&req.hash)?)
}

fn versions_reply(
    lib: &Library,
    events: &dyn Emit,
    hash: Hash,
    edit: bool,
) -> Result<VersionsReply, IpcError> {
    changed(events, vec![hash.clone()], false);
    Ok(VersionsReply {
        list: lib.versions(&hash)?,
        state: edit.then(|| lib.state(&hash)).transpose()?,
    })
}

pub fn library_version_add(
    state: &AppState,
    events: &dyn Emit,
    req: VersionAddReq,
) -> Result<VersionsReply, IpcError> {
    let lib = state.library()?;
    lib.version_add(&req.hash, req.name.as_deref())?;
    let edit = true;
    versions_reply(&lib, events, req.hash, edit)
}

pub fn library_version_switch(
    state: &AppState,
    events: &dyn Emit,
    req: VersionReq,
) -> Result<VersionsReply, IpcError> {
    let lib = state.library()?;
    let edit = lib.version_switch(&req.hash, req.slot)?;
    versions_reply(&lib, events, req.hash, edit)
}

pub fn library_version_rename(
    state: &AppState,
    events: &dyn Emit,
    req: VersionRenameReq,
) -> Result<VersionsReply, IpcError> {
    let lib = state.library()?;
    lib.version_rename(&req.hash, req.slot, &req.name)?;
    let edit = false;
    versions_reply(&lib, events, req.hash, edit)
}

pub fn library_version_duplicate(
    state: &AppState,
    events: &dyn Emit,
    req: VersionReq,
) -> Result<VersionsReply, IpcError> {
    let lib = state.library()?;
    lib.version_duplicate(&req.hash, req.slot)?;
    let edit = true;
    versions_reply(&lib, events, req.hash, edit)
}

pub fn library_version_copy_from(
    state: &AppState,
    events: &dyn Emit,
    req: VersionReq,
) -> Result<VersionsReply, IpcError> {
    let lib = state.library()?;
    let edit = lib.version_copy_from(&req.hash, req.slot)?;
    versions_reply(&lib, events, req.hash, edit)
}

pub fn library_version_delete(
    state: &AppState,
    events: &dyn Emit,
    req: VersionReq,
) -> Result<VersionsReply, IpcError> {
    let lib = state.library()?;
    let edit = lib.version_delete(&req.hash, req.slot)?;
    versions_reply(&lib, events, req.hash, edit)
}

pub fn library_set_rating(
    state: &AppState,
    events: &dyn Emit,
    req: SetRatingReq,
) -> Result<(), IpcError> {
    // ponytail: sent even when the rating was unchanged; the core could return a wrote flag later.
    state.library()?.set_rating(&req.hash, req.rating)?;
    changed(events, vec![req.hash], false);
    Ok(())
}

pub fn library_set_flag(
    state: &AppState,
    events: &dyn Emit,
    req: SetFlagReq,
) -> Result<(), IpcError> {
    // ponytail: sent even when the flag was unchanged; the core could return a wrote flag later.
    state.library()?.set_flag(&req.hash, req.flag)?;
    changed(events, vec![req.hash], false);
    Ok(())
}

pub fn library_export_counts(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Counts, IpcError> {
    Ok(state.library()?.export_counts()?)
}

pub fn library_export_state(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<ExportState, IpcError> {
    Ok(state.library()?.export_state(&req.hash)?)
}

pub fn export_plan(
    state: &AppState,
    _events: &dyn Emit,
    req: ExportPlanReq,
) -> Result<ExportPlan, IpcError> {
    let lib = state.library()?;
    Ok(export::plan(&lib, &req.keys, &req.settings)?)
}

/// One photo as it would be exported, its true file size and an estimate for all.
pub fn export_sample(
    state: &AppState,
    _events: &dyn Emit,
    req: ExportSampleReq,
) -> Result<ExportSample, IpcError> {
    let lib = state.library()?;
    let (key, all) = (&req.key, &req.all);
    Ok(export::sample(
        &lib,
        &state.sample,
        key,
        all,
        &req.settings,
    )?)
}

pub fn export_presets(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<ExportPresets, IpcError> {
    Ok(export::export_presets(&*state.library()?)?)
}

pub fn export_preset_use(
    state: &AppState,
    events: &dyn Emit,
    req: ExportPresetReq,
) -> Result<ExportPresets, IpcError> {
    let lib = state.library()?;
    let keys = export::preset_use(&lib, &req.name)?;
    if !keys.is_empty() {
        events.emit(Event::SettingsChanged(SettingsChanged { keys }));
    }
    Ok(export::export_presets(&lib)?)
}

pub fn export_preset_save(
    state: &AppState,
    _events: &dyn Emit,
    req: ExportPresetSaveReq,
) -> Result<ExportPresets, IpcError> {
    let lib = state.library()?;
    export::preset_save(&lib, &req.name, &req.settings)?;
    Ok(export::export_presets(&lib)?)
}

pub fn export_preset_remove(
    state: &AppState,
    _events: &dyn Emit,
    req: ExportPresetReq,
) -> Result<ExportPresets, IpcError> {
    let lib = state.library()?;
    export::preset_remove(&lib, &req.name)?;
    Ok(export::export_presets(&lib)?)
}

// ---------- edit, auto, presets, settings: quick ----------

pub fn edit_reset_group(
    _state: &AppState,
    _events: &dyn Emit,
    req: ResetGroupReq,
) -> Result<EditDoc, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(if req.section {
        edit::reset_section(&doc, req.group)
    } else {
        edit::reset_group(&doc, req.group)
    })
}

pub fn edit_rotate(
    _state: &AppState,
    _events: &dyn Emit,
    req: RotateReq,
) -> Result<EditDoc, IpcError> {
    Ok(edit::rotate_by(
        &parse_doc(&req.doc_json)?,
        req.quarter_turns,
    ))
}

pub fn edit_flip(_state: &AppState, _events: &dyn Emit, req: FlipReq) -> Result<EditDoc, IpcError> {
    Ok(edit::flip_by(&parse_doc(&req.doc_json)?, req.horizontal))
}

pub fn edit_crop_nudge(
    _state: &AppState,
    _events: &dyn Emit,
    req: CropNudgeReq,
) -> Result<[f64; 4], IpcError> {
    Ok(match req.ratio {
        None => edit::crop_nudge(req.rect, req.handle, req.dx, req.dy)?,
        Some(frac) => edit::crop_nudge_lock(req.rect, req.handle, req.dx, req.dy, frac)?,
    })
}

pub fn edit_crop_snap(
    _state: &AppState,
    _events: &dyn Emit,
    req: CropSnapReq,
) -> Result<CropNudge, IpcError> {
    Ok(edit::crop_nudge_snap(
        req.rect, req.handle, req.dx, req.dy, req.aspect, req.snap,
    )?)
}

pub fn edit_crop_fit(
    _state: &AppState,
    _events: &dyn Emit,
    req: CropFitReq,
) -> Result<[f64; 4], IpcError> {
    Ok(edit::crop_fit(req.rect, req.frac)?)
}

pub fn edit_crop_swap(
    _state: &AppState,
    _events: &dyn Emit,
    req: CropSwapReq,
) -> Result<CropSwap, IpcError> {
    Ok(edit::crop_swap(req.rect, &req.ratio, req.aspect)?)
}

pub fn edit_curve(
    _state: &AppState,
    _events: &dyn Emit,
    req: CurveReq,
) -> Result<CurveEdit, IpcError> {
    Ok(edit::curve_edit(
        &parse_doc(&req.doc_json)?,
        req.channel,
        req.op,
    )?)
}

/// One change of the photo's masks; when it does not fit, an error and no document.
pub fn edit_local(
    _state: &AppState,
    _events: &dyn Emit,
    req: LocalReq,
) -> Result<LocalEdit, IpcError> {
    Ok(edit::local_edit(&parse_doc(&req.doc_json)?, req.op)?)
}

/// A newer or unreadable `doc_json` gives the implicit document's before, not an error (S05-A42).
pub fn edit_before_doc(
    _state: &AppState,
    _events: &dyn Emit,
    req: BeforeDocReq,
) -> Result<EditDoc, IpcError> {
    let doc = match EditDoc::parse(&req.doc_json) {
        Ok(Loaded::Current(d)) => d,
        _ => edit::implicit(),
    };
    Ok(edit::before_doc(&doc))
}

pub fn edit_origin_label(
    _state: &AppState,
    _events: &dyn Emit,
    req: OriginLabelReq,
) -> Result<String, IpcError> {
    Ok(edit::origin_label(
        &req.origin,
        req.label.as_deref(),
        req.preset_name.as_deref(),
        req.device_name.as_deref(),
    ))
}

/// S14 §2.11 item 4: the edit panel's control table, from core.
pub fn edit_panel(
    _state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<edit::Panel, IpcError> {
    Ok(edit::panel())
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PanelChangeReq {
    pub change: PanelChange,
    /// The control for `pin` and `unpin`.
    pub id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PanelUsedReq {
    /// Controls changed through the panel in one commit.
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClipboardAddReq {
    pub doc_json: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub label: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub photo_name: Option<String>,
    // Hash of the photo the edit was copied from.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source_hash: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClipboardIndexReq {
    pub index: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExplainPlanReq {
    pub doc_json: String,
    /// A S10 §2.2 control id or `strength` (not `auto`).
    pub control: String,
    pub tab: HslTab,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FineTuneReq {
    pub doc_json: String,
}

fn panel_emit(events: &dyn Emit, keys: Vec<String>) {
    if !keys.is_empty() {
        events.emit(Event::SettingsChanged(SettingsChanged { keys }));
    }
}

fn panel_run(state: &AppState) -> std::sync::MutexGuard<'_, PanelRun> {
    state.panel.lock().unwrap_or_else(|p| p.into_inner())
}

/// The adaptive panel's front and More lists; the first call starts the run (promotion, notice).
pub fn edit_panel_state(
    state: &AppState,
    events: &dyn Emit,
    _req: (),
) -> Result<PanelState, IpcError> {
    let lib = state.library()?;
    let (st, keys) = panel_run(state).state(&lib)?;
    panel_emit(events, keys);
    Ok(st)
}

pub fn edit_panel_change(
    state: &AppState,
    events: &dyn Emit,
    req: PanelChangeReq,
) -> Result<PanelState, IpcError> {
    let lib = state.library()?;
    let id = req.id.unwrap_or_default();
    let (st, keys) = panel_run(state).change(&lib, req.change, &id)?;
    panel_emit(events, keys);
    Ok(st)
}

pub fn edit_panel_used(
    state: &AppState,
    events: &dyn Emit,
    req: PanelUsedReq,
) -> Result<(), IpcError> {
    let lib = state.library()?;
    let keys = panel_run(state).used(&lib, &req.ids)?;
    panel_emit(events, keys);
    Ok(())
}

/// Whether the subject segmentation model is installed and available for Subject light.
pub fn subject_model_available(
    _state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<bool, IpcError> {
    Ok(rawflow_core::subject::available())
}

pub fn edit_explain_plan(
    _state: &AppState,
    _events: &dyn Emit,
    req: ExplainPlanReq,
) -> Result<ExplainPlan, IpcError> {
    Ok(edit::explain_plan(
        &parse_doc(&req.doc_json)?,
        &req.control,
        req.tab,
    )?)
}

/// The fine-tune values of a document over its own preset; a preset that is not installed is not an error.
pub fn edit_fine_tune(
    _state: &AppState,
    _events: &dyn Emit,
    req: FineTuneReq,
) -> Result<FineTune, IpcError> {
    Ok(edit::fine_tune(&parse_doc(&req.doc_json)?)?)
}

/// The auto-look of one photo; the UI commits it with `library_commit`, origin `auto`.
pub fn workflow_auto(
    state: &AppState,
    _events: &dyn Emit,
    req: HashReq,
) -> Result<AutoDoc, IpcError> {
    Ok(workflow::auto_one(&*state.library()?, &req.hash)?)
}

/// Auto light on one photo: computes the five Light ops from its rendered histogram and commits
/// with origin `auto`, returning the committed document.
pub fn edit_auto_light(
    state: &AppState,
    events: &dyn Emit,
    req: HashReq,
) -> Result<EditDoc, IpcError> {
    let (doc, wrote) = auto::apply_light(&*state.library()?, &state.engine, &req.hash)?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(doc)
}

/// Auto noise reduction on one photo: computes `detail.nr` ops from `render::nr_sigma` and commits
/// with origin `auto`, returning the committed document.
pub fn edit_auto_noise(
    state: &AppState,
    events: &dyn Emit,
    req: HashReq,
) -> Result<EditDoc, IpcError> {
    let (doc, wrote) = auto::apply_noise(&*state.library()?, &state.engine, &req.hash)?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(doc)
}

/// Auto for one photo at one of its sizes (S15 §3.4): one history step, one undo.
pub fn edit_auto(
    state: &AppState,
    events: &dyn Emit,
    req: EditAutoReq,
) -> Result<AutoFix, IpcError> {
    let done = auto::fix(&*state.library()?, &state.engine, &req.hash, req.scope)?;
    if done.wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(done)
}

/// One part of the last Auto taken back, with the value that was set by hand before it; the others stay.
pub fn edit_auto_take_back(
    state: &AppState,
    events: &dyn Emit,
    req: EditAutoTakeBackReq,
) -> Result<EditDoc, IpcError> {
    let (doc, wrote) = auto::take_back(&*state.library()?, &req.hash, req.part)?;
    if wrote {
        changed(events, vec![req.hash], false);
    }
    Ok(doc)
}

/// The badge of the Auto buttons: the values set by hand that Auto would replace.
pub fn edit_auto_replaces(
    state: &AppState,
    _events: &dyn Emit,
    req: EditAutoReplacesReq,
) -> Result<AutoReplaces, IpcError> {
    Ok(auto::auto_replaces(
        &*state.library()?,
        &state.engine,
        &req.hashes,
        req.scope,
    )?)
}

/// The quick sliders on the selected photos (S15 §2 L3).
pub fn edit_quick_batch(
    state: &AppState,
    events: &dyn Emit,
    req: EditQuickBatchReq,
) -> Result<BatchReport, IpcError> {
    let rep = workflow::quick_batch(&*state.library()?, &req.edit, &req.targets, &req.replaces)?;
    let mut ch = batch_changed(&rep, &req.targets).unwrap_or(LibraryChanged {
        hashes: vec![],
        folders: false,
    });
    // A drag back to its start leaves a photo as it was: not in `changed`, but its thumbnail differs from the last one.
    ch.hashes.extend(
        rep.unchanged
            .iter()
            .filter(|h| req.replaces.iter().any(|(r, _)| r == *h))
            .cloned(),
    );
    if ch.folders || !ch.hashes.is_empty() {
        changed(events, ch.hashes, ch.folders);
    }
    Ok(rep)
}

/// The next question of "Which do you prefer?" (S15 §4); null after the last. The UI commits the document chosen last.
pub fn edit_prefer_pair(
    _state: &AppState,
    _events: &dyn Emit,
    req: EditPreferPairReq,
) -> Result<Option<PreferPair>, IpcError> {
    Ok(edit::prefer_pair(&parse_doc(&req.doc_json)?, req.step)?)
}

pub fn auto_reason_parts(
    _state: &AppState,
    _events: &dyn Emit,
    req: ReasonPartsReq,
) -> Result<Vec<(String, Vec<String>)>, IpcError> {
    Ok(auto::reason_parts(&req.reason))
}

pub fn preset_list(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Vec<PresetEntry>, IpcError> {
    Ok(preset::list(&*state.library()?))
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ShelfQueryReq {
    pub shelf: String,
    pub query: String,
    pub doc_preset: Option<String>,
}

/// The string array at `key` of the settings; missing or another shape is empty.
fn setting_strings(settings: &Value, key: &str) -> Vec<String> {
    settings
        .get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// The Look panel's shelves, the presets to show and the active one.
pub fn preset_shelf_query(
    state: &AppState,
    _events: &dyn Emit,
    req: ShelfQueryReq,
) -> Result<PresetShelves, IpcError> {
    let lib = state.library()?;
    let settings = lib.settings()?;
    Ok(presets::shelf_query(
        &preset::list(&lib),
        &setting_strings(&settings, "favourite_presets"),
        &setting_strings(&settings, "hidden_presets"),
        &req.shelf,
        &req.query,
        req.doc_preset.as_deref(),
    ))
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ApplyPresetReq {
    pub hash: Hash,
    pub preset_id: String,
}

/// One preset on one photo; the photo's state after it. A photo the batch skipped is its code's error.
pub fn library_apply_preset(
    state: &AppState,
    events: &dyn Emit,
    req: ApplyPresetReq,
) -> Result<PhotoState, IpcError> {
    let lib = state.library()?;
    let targets = [ItemKey::Hash(req.hash.clone())];
    let rep = workflow::apply_preset_batch(
        &lib,
        &req.preset_id,
        &targets,
        &|_| {},
        &AtomicBool::new(false),
    )?;
    if let Some((_, code)) = rep.skipped.first() {
        return Err(IpcError {
            code: ErrorCode::from_code(code).unwrap_or(ErrorCode::E_INTERNAL),
            message: "That photo could not be changed.".to_string(),
            detail: None,
        });
    }
    if let Some(ch) = batch_changed(&rep, &targets) {
        events.emit(Event::LibraryChanged(ch));
    }
    Ok(lib.state(&req.hash)?)
}

/// A preset from the UI's JSON text: over the core's size limit is refused before parsing, with the
/// error the core gives an oversize file.
fn parse_preset(json: &str) -> Result<preset::Preset, IpcError> {
    if json.len() > preset::MAX_BYTES {
        return Err(preset::PresetError::Invalid {
            path: "$".to_string(),
            why: "over 64 KiB".to_string(),
        }
        .into());
    }
    Ok(preset::parse(json)?)
}

/// The installed or built-in preset `id` (or `id@version`) as JSON text, for its credit, its code and
/// "Save as preset" from it.
pub fn preset_get(
    _state: &AppState,
    _events: &dyn Emit,
    req: PresetIdReq,
) -> Result<String, IpcError> {
    let looks = rawflow_core::presets::cached();
    let look = rawflow_core::presets::find_in(&looks, &req.id)
        .map_err(|_| preset::PresetError::Unknown { id: req.id.clone() })?;
    Ok(preset::to_canonical_json(&look.preset))
}

/// The author of a new preset is the synced setting `author_name` (S06 §2.7).
pub fn preset_from_edit(
    state: &AppState,
    _events: &dyn Emit,
    req: PresetFromEditReq,
) -> Result<String, IpcError> {
    let source = req
        .source_preset_json
        .as_deref()
        .map(parse_preset)
        .transpose()?;
    let doc = parse_doc(&req.doc_json)?;
    let settings = state.library()?.settings()?;
    let author = settings
        .get("author_name")
        .and_then(Value::as_str)
        .unwrap_or("Me");
    let p = preset::from_edit(source.as_ref(), &doc, &req.name, &req.groups, author);
    Ok(preset::to_canonical_json(&p))
}

pub fn preset_install(
    state: &AppState,
    _events: &dyn Emit,
    req: PresetInstallReq,
) -> Result<InstallOutcome, IpcError> {
    let p = parse_preset(&req.preset_json)?;
    Ok(preset::install(&*state.library()?, p, req.lut)?)
}

pub fn preset_update(
    state: &AppState,
    _events: &dyn Emit,
    req: PresetUpdateReq,
) -> Result<(), IpcError> {
    let p = parse_preset(&req.preset_json)?;
    Ok(preset::update(&*state.library()?, &req.id, p)?)
}

pub fn preset_delete(
    state: &AppState,
    _events: &dyn Emit,
    req: PresetIdReq,
) -> Result<(), IpcError> {
    Ok(preset::delete(&*state.library()?, &req.id)?)
}

pub fn share_credit(
    _state: &AppState,
    _events: &dyn Emit,
    req: PresetJsonReq,
) -> Result<Credit, IpcError> {
    Ok(share::credit(&parse_preset(&req.preset_json)?))
}

pub fn library_preset_usage(
    state: &AppState,
    _events: &dyn Emit,
    req: PresetIdReq,
) -> Result<u64, IpcError> {
    Ok(state.library()?.preset_usage(&req.id)?)
}

/// Reads a preset file or a QR image; nothing is installed (the UI shows the credit, then calls `preset_install`).
pub fn share_import_path(
    _state: &AppState,
    _events: &dyn Emit,
    req: SharePathReq,
) -> Result<ImportedReply, IpcError> {
    let i = share::import_path(&req.path)?;
    Ok(ImportedReply {
        preset_json: preset::to_canonical_json(&i.preset),
        credit: share::credit(&i.preset),
        lut: i.lut,
    })
}

pub fn share_export_path(
    state: &AppState,
    _events: &dyn Emit,
    req: ShareExportReq,
) -> Result<(), IpcError> {
    Ok(share::export_path(
        &*state.library()?,
        &req.id,
        &req.path,
        req.kind,
        req.overwrite,
    )?)
}

pub fn share_to_code(
    _state: &AppState,
    _events: &dyn Emit,
    req: PresetJsonReq,
) -> Result<String, IpcError> {
    Ok(share::to_code(&parse_preset(&req.preset_json)?)?)
}

pub fn share_from_code(
    _state: &AppState,
    _events: &dyn Emit,
    req: ShareCodeReq,
) -> Result<String, IpcError> {
    Ok(preset::to_canonical_json(&share::from_code(&req.code)?))
}

pub fn share_qr_png(
    _state: &AppState,
    _events: &dyn Emit,
    req: QrPngReq,
) -> Result<Vec<u8>, IpcError> {
    Ok(share::to_qr_png(&req.code, req.px)?)
}

/// The link comes from a `Credit` the core built; `open_link` checks it is clickable again (S09 §3.8).
pub fn open_external(
    state: &AppState,
    _events: &dyn Emit,
    req: OpenExternalReq,
) -> Result<(), IpcError> {
    let mut opened: Result<(), String> = Err("no opener is set".to_string());
    share::open_link(&req.credit, req.author, req.link, |url| {
        if let Some(open) = state.url_opener.get() {
            opened = open(url);
        }
    })?;
    opened.map_err(|why| {
        crate::log::bug("E_INTERNAL", &format!("a link could not be opened: {why}"));
        IpcError {
            message: "The link could not be opened. Copy it and open it in your browser."
                .to_string(),
            ..IpcError::internal()
        }
    })
}

pub fn settings_get(state: &AppState, _events: &dyn Emit, _req: ()) -> Result<Value, IpcError> {
    Ok(state.library()?.settings()?)
}

pub fn settings_set(
    state: &AppState,
    events: &dyn Emit,
    req: SettingsSetReq,
) -> Result<(), IpcError> {
    let setting = Setting::from_json(&req.key, req.value)?;
    let keys = state.library()?.set_setting(setting)?;
    if !keys.is_empty() {
        events.emit(Event::SettingsChanged(SettingsChanged { keys }));
    }
    Ok(())
}

pub fn local_get(
    state: &AppState,
    _events: &dyn Emit,
    req: LocalGetReq,
) -> Result<Value, IpcError> {
    Ok(state
        .library()?
        .local_setting(&req.key)?
        .unwrap_or(Value::Null))
}

pub fn local_set(state: &AppState, _events: &dyn Emit, req: LocalSetReq) -> Result<(), IpcError> {
    Ok(state.library()?.set_local_setting(&req.key, &req.value)?)
}

pub fn clipboard_list(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Vec<ClipboardEntry>, IpcError> {
    Ok(state.library()?.clipboard_list()?)
}

pub fn clipboard_add(
    state: &AppState,
    _events: &dyn Emit,
    req: ClipboardAddReq,
) -> Result<Vec<ClipboardEntry>, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.library()?.clipboard_add(
        req.label.as_deref(),
        req.photo_name.as_deref(),
        req.source_hash.as_deref(),
        &doc,
    )?)
}

pub fn clipboard_pin(
    state: &AppState,
    _events: &dyn Emit,
    req: ClipboardIndexReq,
) -> Result<Vec<ClipboardEntry>, IpcError> {
    Ok(state.library()?.clipboard_pin(req.index)?)
}

pub fn clipboard_unpin(
    state: &AppState,
    _events: &dyn Emit,
    req: ClipboardIndexReq,
) -> Result<Vec<ClipboardEntry>, IpcError> {
    Ok(state.library()?.clipboard_unpin(req.index)?)
}

pub fn clipboard_remove(
    state: &AppState,
    _events: &dyn Emit,
    req: ClipboardIndexReq,
) -> Result<Vec<ClipboardEntry>, IpcError> {
    Ok(state.library()?.clipboard_remove(req.index)?)
}

// ---------- library, export and batches: jobs ----------

/// A copy of the library by its id (`library_copies`).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LibraryCopyReq {
    pub id: String,
}

/// The copies of the library, newest first; answers when the library itself does not open, too.
pub fn library_copies(
    state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Vec<LibraryCopy>, IpcError> {
    Ok(library::copies(&state.library_dir())?)
}

/// Today's copy of the library, when it needs one: a front end sends this once it is up.
pub fn library_copy_daily(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    _req: (),
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::LibraryCopyDaily, None, move |_| {
        Ok((JobResult::LibraryCopyDaily(lib.copy_daily()?), None))
    })
}

pub fn library_copy_plan(
    state: &AppState,
    _events: &dyn Emit,
    req: LibraryCopyReq,
) -> Result<CopyPlan, IpcError> {
    Ok(library::copy_plan(&state.library_dir(), &req.id)?)
}

/// Goes back to a copy; refused while any other job runs. Everything the front end shows is old after it.
pub fn library_copy_restore(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: LibraryCopyReq,
) -> Result<JobId, IpcError> {
    let kind = JobKind::LibraryCopyRestore;
    spawn(state, events, kind, None, move |job| {
        let done = job.state.restore_library(&req.id)?;
        let ch = LibraryChanged {
            hashes: vec![],
            folders: true,
        };
        Ok((JobResult::LibraryCopyRestore(done), Some(ch)))
    })
}

pub fn library_scan(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: ScanReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::Scan, Some(req.folder), move |job| {
        let rep = lib.scan(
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
    let lib = state.library()?;
    spawn(state, events, JobKind::HashPending, None, move |job| {
        let hashed: Mutex<Vec<Hash>> = Mutex::new(Vec::new());
        let rep = lib.hash_pending(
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

/// One photo of `library_set_flags`: by hash, and the file to hash first if the library does not know it yet.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FlagPhoto {
    pub hash: Hash,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SetFlagsReq {
    pub photos: Vec<FlagPhoto>,
    pub flag: Flag,
}

/// A photo `library_set_flags` could not flag: its file name and why.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FlagFailure {
    pub name: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SetFlagsResult {
    pub done: u32,
    pub failed: Vec<FlagFailure>,
}

/// `set_flag` on each photo, one at a time; a photo the library does not know (a just imported
/// working copy) is hashed from its path first, as `library_ensure_hashed` does.
pub fn library_set_flags(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: SetFlagsReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::SetFlags, None, move |_job| {
        let (mut done, mut failed, mut hashes) = (0, vec![], vec![]);
        for p in &req.photos {
            let set = match lib.set_flag(&p.hash, req.flag) {
                Err(EditError::PhotoUnknown { .. }) => lib
                    .ensure_hashed(&p.path)
                    .and_then(|h| lib.set_flag(&h, req.flag).map(|()| h)),
                other => other.map(|()| p.hash.clone()),
            };
            match set {
                Ok(h) => {
                    done += 1;
                    hashes.push(h);
                }
                Err(e) => failed.push(FlagFailure {
                    name: p
                        .path
                        .file_name()
                        .map_or_else(|| p.hash.clone(), |n| n.to_string_lossy().into_owned()),
                    error: IpcError::from(e).message,
                }),
            }
        }
        let ch = LibraryChanged {
            hashes,
            folders: false,
        };
        Ok((
            JobResult::SetFlags(SetFlagsResult { done, failed }),
            Some(ch),
        ))
    })
}

pub fn library_ensure_hashed(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: EnsureHashedReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::EnsureHashed, None, move |_job| {
        let hash = lib.ensure_hashed(&req.path)?;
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
    let lib = state.library()?;
    // A busy destination is this command's own error, with no job (S09-A12); any other destination
    // problem is the job's (S09-A11), so the run reports it.
    let lock = match export::lock_dest(&req.plan.settings.dest) {
        Ok(l) => Some(l),
        Err(e @ export::ExportError::Busy) => return Err(e.into()),
        Err(_) => None,
    };
    spawn(state, events, JobKind::ExportRun, None, move |job| {
        job.state.sample.clear();
        let rep = export::run_steps(
            &lib,
            &req.plan,
            lock,
            &|p| job.progress(p),
            &|step, done, total| job.file(step, done, total),
            &job.cancel,
        )?;
        let ch = (!rep.written.is_empty()).then(|| LibraryChanged {
            hashes: rep.written.clone(),
            folders: false,
        });
        Ok((JobResult::ExportRun(rep), ch))
    })
}

/// Two progress events, 0 of 1 and 1 of 1 (S09 §3.2). Not cancellable. The core names no photos it
/// changed, so a run that imported any sends `folders: true` with no hashes.
pub fn library_migrate_v1(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: MigrateReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::Migrate, None, move |job| {
        job.progress(Progress {
            done: 0,
            total: 1,
            current: None,
        });
        let rep = lib.migrate_v1(req.dry_run)?;
        job.progress(Progress {
            done: 1,
            total: 1,
            current: None,
        });
        let ch = (!req.dry_run && rep.photos > 0).then(|| LibraryChanged {
            hashes: vec![],
            folders: true,
        });
        Ok((JobResult::Migrate(rep), ch))
    })
}

/// Batch progress: the last step means only the commit transaction is left, so the job stops being
/// cancellable (S09 §3.2). The core offers no hook at the commit itself.
pub(crate) fn batch_progress(job: &Job, p: Progress) {
    if p.done >= p.total {
        job.commit_started();
    }
    job.progress(p);
}

fn has_pending(targets: &[ItemKey]) -> bool {
    targets.iter().any(|k| matches!(k, ItemKey::Pending(_)))
}

/// `library_changed` after a batch: the photos it changed; `folders` when pending files were hashed.
pub(crate) fn batch_changed(rep: &BatchReport, targets: &[ItemKey]) -> Option<LibraryChanged> {
    let hashes: Vec<Hash> = rep.changed.iter().map(|(h, _)| h.clone()).collect();
    let folders = has_pending(targets);
    (!hashes.is_empty() || folders).then_some(LibraryChanged { hashes, folders })
}

pub fn workflow_paste_batch(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: PasteBatchReq,
) -> Result<JobId, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let lib = state.library()?;
    let pending = has_pending(&req.targets);
    let id = spawn(state, events, JobKind::PasteBatch, None, move |job| {
        let rep = workflow::paste_batch(
            &lib,
            &doc,
            req.source.as_deref(),
            &req.groups,
            &req.targets,
            &|p| batch_progress(job, p),
            &job.cancel,
        )?;
        let ch = batch_changed(&rep, &req.targets);
        Ok((JobResult::PasteBatch(rep), ch))
    })?;
    if !pending {
        state.jobs.mark_commit(id); // nothing to hash: the commit is all there is
    }
    Ok(id)
}

pub fn workflow_apply_preset_batch(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: ApplyPresetBatchReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    let pending = has_pending(&req.targets);
    let id = spawn(state, events, JobKind::ApplyPresetBatch, None, move |job| {
        let rep = workflow::apply_preset_batch(
            &lib,
            &req.preset_id,
            &req.targets,
            &|p| batch_progress(job, p),
            &job.cancel,
        )?;
        let ch = batch_changed(&rep, &req.targets);
        Ok((JobResult::ApplyPresetBatch(rep), ch))
    })?;
    if !pending {
        state.jobs.mark_commit(id);
    }
    Ok(id)
}

pub fn workflow_auto_batch(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: AutoBatchReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::AutoBatch, None, move |job| {
        let rep =
            workflow::auto_batch(&lib, &req.targets, &|p| batch_progress(job, p), &job.cancel)?;
        let ch = batch_changed(&rep, &req.targets);
        Ok((JobResult::AutoBatch(rep), ch))
    })
}

/// Auto on several photos (S15 §4). The same job kind as the auto look, so the two never run together.
pub fn edit_auto_batch(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: EditAutoBatchReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::AutoBatch, None, move |job| {
        let rep = workflow::auto_fix_batch(
            &lib,
            req.scope,
            &req.targets,
            &|p| batch_progress(job, p),
            &job.cancel,
        )?;
        let ch = batch_changed(&rep, &req.targets);
        Ok((JobResult::AutoBatch(rep), ch))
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
    state.sample.clear(); // the person has left the Export page
    let library = state.library().ok();
    if library.is_some_and(|lib| lib.is_replaced(&req.path).unwrap_or(false)) {
        return Err(EditError::FileUnreadable {
            path: req.path.to_string_lossy().into_owned(),
            cause: "another file is there now, for example from another card; scan its folder in Library"
                .to_string(),
        }
        .into());
    }
    Ok(state.engine.open(&req.path)?)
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
pub fn frame_bytes(f: Frame) -> Vec<u8> {
    let mut v = Vec::with_capacity(FRAME_HEADER);
    v.extend(f.request_id.to_le_bytes());
    v.extend(f.session.0.to_le_bytes());
    v.extend(f.width.to_le_bytes());
    v.extend(f.height.to_le_bytes());
    v.push(match f.kind {
        FrameKind::Main => 0,
        FrameKind::Hover => 1,
        FrameKind::Explain => 2,
        FrameKind::Look => 3,
    });
    v.push(match f.backend {
        Backend::Gpu { .. } => 0,
        Backend::Cpu { .. } => 1,
    });
    let nobody = f.skipped_masks.iter().any(|s| s.why == Skip::NoPerson);
    v.push(u8::from(f.embedded) | u8::from(nobody) << 1);
    let bit = |i: usize| u32::try_from(i).ok().and_then(|i| 1u8.checked_shl(i));
    let skipped = f.skipped_masks.iter().filter_map(|s| bit(s.mask));
    v.push(skipped.fold(0, |all, b| all | b));
    v.extend(f.ms.to_le_bytes());
    // The pixels move up 32 B inside their own buffer, which the core allocates with
    // `FRAME_HEADER` bytes to spare; no second buffer.
    let mut px = f.rgba;
    px.splice(0..0, v);
    px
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
            uncropped: req.uncropped,
            show_mask: req.show_mask,
            show_tones: req.show_tones,
            tones_before_curve: req.tones_before_curve,
        },
    );
    notice(state, events);
    Ok(frame_bytes(r?))
}

pub fn preview_hover(
    state: &AppState,
    events: &dyn Emit,
    req: PreviewHoverReq,
) -> Result<Vec<u8>, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let preset = req.preset_id.as_deref();
    let r = state
        .engine
        .hover_doc(req.session, req.request_id, &doc, preset, req.view);
    notice(state, events);
    Ok(frame_bytes(r?))
}

/// The frames of one look-card batch, back to back; each is sized by its own header.
pub fn preview_look_thumbs(
    state: &AppState,
    events: &dyn Emit,
    req: PreviewLookThumbsReq,
) -> Result<Vec<u8>, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let r = state.engine.look_thumbs_doc(
        req.session,
        req.request_id,
        &doc,
        &req.preset_ids,
        req.long_edge,
    );
    notice(state, events);
    Ok(r?.into_iter().flat_map(frame_bytes).collect())
}

pub fn preview_histogram(
    state: &AppState,
    _events: &dyn Emit,
    req: PreviewHistogramReq,
) -> Result<Histogram, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.engine.histogram_doc(req.session, &doc)?)
}

pub fn preview_explain(
    state: &AppState,
    events: &dyn Emit,
    req: PreviewExplainReq,
) -> Result<Vec<u8>, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let r = state
        .engine
        .explain_doc(req.session, req.request_id, &doc, req.view);
    notice(state, events);
    Ok(frame_bytes(r?))
}

/// `[a, b]`, or `[a]` alone for "no visible change" (S12-A16); frames back to back as `preview_look_thumbs`.
pub fn preview_explain_pair(
    state: &AppState,
    events: &dyn Emit,
    req: PreviewExplainPairReq,
) -> Result<Vec<u8>, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let r = state
        .engine
        .explain_pair_doc(req.session, req.request_id, &doc, &req.control, req.tab);
    notice(state, events);
    Ok(r?.into_iter().flat_map(frame_bytes).collect())
}

pub fn preview_pick_white(
    state: &AppState,
    _events: &dyn Emit,
    req: PickWhiteReq,
) -> Result<[f32; 2], IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.engine.pick_white(req.session, &doc, req.u, req.v)?)
}

pub fn preview_crop_frame(
    state: &AppState,
    _events: &dyn Emit,
    req: PreviewHistogramReq,
) -> Result<CropFrame, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.engine.crop_frame(req.session, &doc)?)
}

/// The place on the decoded frame (what a `Spot` stores) under a click on the shown frame.
/// The edit straightened by drawn lines (S15 §3.5). Nothing is stored: the UI commits `doc`, which is one undo.
pub fn preview_level_lines(
    state: &AppState,
    _events: &dyn Emit,
    req: LevelLinesReq,
) -> Result<Levelled, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state
        .engine
        .level_lines(req.session, &doc, &req.lines, req.uncropped)?)
}

pub fn preview_retouch_point(
    state: &AppState,
    _events: &dyn Emit,
    req: RetouchPointReq,
) -> Result<RetouchPoint, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state
        .engine
        .retouch_point(req.session, &doc, req.u, req.v, req.uncropped)?)
}

/// Where a new heal or clone spot should copy from.
pub fn preview_retouch_source(
    state: &AppState,
    _events: &dyn Emit,
    req: RetouchSourceReq,
) -> Result<RetouchSource, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state
        .engine
        .retouch_source(req.session, &doc, req.x, req.y, req.r)?)
}

/// Where the document's spots lie on the shown frame.
pub fn preview_retouch_marks(
    state: &AppState,
    _events: &dyn Emit,
    req: RetouchMarksReq,
) -> Result<RetouchMarks, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state
        .engine
        .retouch_marks(req.session, &doc, req.uncropped)?)
}

/// The mask a button of the Masks tool adds, placed on the photo as it is shown (then `edit_local` `add_mask`).
pub fn preview_local_new(
    state: &AppState,
    _events: &dyn Emit,
    req: LocalNewReq,
) -> Result<LocalMask, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.engine.local_new(req.session, &doc, req.shape)?)
}

/// What a mask stores for places on the shown frame, and what a range reads there.
pub fn preview_local_points(
    state: &AppState,
    _events: &dyn Emit,
    req: LocalPointsReq,
) -> Result<LocalPoints, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state
        .engine
        .local_points(req.session, &doc, &req.at, req.r, req.uncropped)?)
}

/// Handles and outlines of the document's masks on the shown frame.
pub fn preview_local_marks(
    state: &AppState,
    _events: &dyn Emit,
    req: RetouchMarksReq,
) -> Result<LocalMarks, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.engine.local_marks(req.session, &doc, req.uncropped)?)
}

/// Face boxes of the photo as `doc` renders it, largest first, at most 12; empty without the
/// `clip` feature (S03 §3.1 `faces`).
pub fn preview_faces(
    state: &AppState,
    _events: &dyn Emit,
    req: PreviewHistogramReq,
) -> Result<Vec<[f64; 4]>, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.engine.faces(req.session, &doc)?)
}

/// Tile-by-tile sharpness grid (`16 × 12`, row-major) of the photo as `doc` renders it.
pub fn preview_focus_map(
    state: &AppState,
    _events: &dyn Emit,
    req: PreviewHistogramReq,
) -> Result<FocusMap, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    Ok(state.engine.focus_map_doc(req.session, &doc)?)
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

// ---------- photo notes ----------

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PhotoNotesReq {
    pub session: SessionId,
    pub doc_json: String,
    pub hash: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PhotoCheckReq {
    pub hash: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct LibraryNotesSummaryReq {
    pub hashes: Vec<String>,
}

/// `exposure` always; `focus` is `None` until the photo has been checked.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PhotoNotes {
    pub exposure: Vec<rawflow_core::notes::Note>,
    pub focus: Option<Vec<rawflow_core::notes::Note>>,
}

/// The photo's EXIF numbers from its first readable original; defaults when it is offline.
fn notes_meta(lib: &Library, hash: &str) -> Result<Meta, IpcError> {
    let st = lib.state(hash)?;
    Ok(st
        .original()
        .and_then(|p| exif::read(p).ok())
        .unwrap_or_default())
}

fn focus_notes_of(
    s: &rawflow_core::cull::Suggestion,
    meta: &Meta,
) -> Vec<rawflow_core::notes::Note> {
    rawflow_core::notes::focus_notes(
        s,
        meta.shutter_s.map(|x| x as f32),
        meta.focal_mm.map(|x| x as f32),
    )
}

pub fn photo_notes(
    state: &AppState,
    _events: &dyn Emit,
    req: PhotoNotesReq,
) -> Result<PhotoNotes, IpcError> {
    let doc = parse_doc(&req.doc_json)?;
    let lib = state.library()?;
    let meta = notes_meta(&lib, &req.hash)?;
    let (look, _) = edit::to_v1(&doc)?;
    let nr_luma = edit::resolve(&look.preset, &doc).nr_luma;
    let hist = state.engine.histogram_doc(req.session, &doc)?;
    Ok(PhotoNotes {
        exposure: rawflow_core::notes::exposure_notes(&hist, meta.iso, nr_luma),
        focus: lib
            .photo_check(&req.hash)?
            .map(|s| focus_notes_of(&s, &meta)),
    })
}

/// Measures one photo's focus (not cancellable: one photo) and answers with its focus notes.
pub fn photo_check(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: PhotoCheckReq,
) -> Result<JobId, IpcError> {
    let lib = state.library()?;
    spawn(state, events, JobKind::PhotoCheck, None, move |_job| {
        let s = lib.measure_photo(&req.hash)?;
        let notes = match s {
            Some(s) => {
                let meta = notes_meta(&lib, &req.hash)?;
                Some(focus_notes_of(&s, &meta))
            }
            None => None,
        };
        Ok((JobResult::PhotoCheck(notes), None))
    })
}

/// The worst note of each checked photo; reads the cache only, never measures.
pub fn library_notes_summary(
    state: &AppState,
    _events: &dyn Emit,
    req: LibraryNotesSummaryReq,
) -> Result<std::collections::BTreeMap<String, rawflow_core::notes::Severity>, IpcError> {
    let lib = state.library()?;
    let mut out = std::collections::BTreeMap::new();
    // No EXIF: the only EXIF note (slow shutter) is Info and comes with a soft Warn/Info note,
    // so it never changes the worst severity.
    for (hash, s) in lib.photo_checks(&req.hashes)? {
        if let Some(w) =
            rawflow_core::notes::worst(&rawflow_core::notes::focus_notes(&s, None, None))
        {
            out.insert(hash, w);
        }
    }
    Ok(out)
}
