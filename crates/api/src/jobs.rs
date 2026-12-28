// SPDX-License-Identifier: GPL-3.0-or-later
//! Jobs (S09 §3.2) and events (§3.5): `JobTable`, single-flight, throttled progress, `Emit`.

use crate::card::{BackupReport, CardImportResult, CullReport, FreeResult, TripsImportResult};
use crate::commands::{AppState, SetFlagsResult};
use crate::error::{guard, ErrorCode, IpcError};
use rawflow_core::backup::{BackupRun, RestoreReport};
use rawflow_core::cloud::{Account, AlbumReport};
use rawflow_core::export::ExportReport;
use rawflow_core::library::{
    BatchReport, CopyRestored, FileState, FileStep, FolderId, Hash, HashReport, LibraryCopy,
    Progress, ScanReport,
};
use rawflow_core::migrate::MigrationReport;
use rawflow_core::models::ModelInfo;
use rawflow_core::trips::MergeReport;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobId(#[cfg_attr(feature = "ts", ts(type = "number"))] pub u64);

/// The job kinds built so far. S09 §3.2 lists 23; the other 7 come with their phases:
/// SyncRun, SyncSetup, DownloadOriginal, RemoveFromCloud, EmptyTrash (Phase 5/6), UpscaleFetch,
/// UpscaleRun (Phase 7). `CardImportTrips` and `TripMerge` are S13's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Scan,
    HashPending,
    EnsureHashed,
    ExportRun,
    Migrate,
    PasteBatch,
    ApplyPresetBatch,
    AutoBatch,
    CardImport,
    CardCull,
    CardBackup,
    CardFree,
    CardImportTrips,
    TripMerge,
    PhotoCheck,
    SetFlags,
    BackupCheck,
    BackupRestore,
    CloudConnect,
    CloudAlbum,
    LibraryCopyDaily,
    LibraryCopyRestore,
    ModelFetch,
}

impl JobKind {
    pub const ALL: &'static [JobKind] = &[
        JobKind::Scan,
        JobKind::HashPending,
        JobKind::EnsureHashed,
        JobKind::ExportRun,
        JobKind::Migrate,
        JobKind::PasteBatch,
        JobKind::ApplyPresetBatch,
        JobKind::AutoBatch,
        JobKind::CardImport,
        JobKind::CardCull,
        JobKind::CardBackup,
        JobKind::CardFree,
        JobKind::CardImportTrips,
        JobKind::TripMerge,
        JobKind::PhotoCheck,
        JobKind::SetFlags,
        JobKind::BackupCheck,
        JobKind::BackupRestore,
        JobKind::CloudConnect,
        JobKind::CloudAlbum,
        JobKind::LibraryCopyDaily,
        JobKind::LibraryCopyRestore,
        JobKind::ModelFetch,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::HashPending => "hash_pending",
            Self::EnsureHashed => "ensure_hashed",
            Self::ExportRun => "export_run",
            Self::Migrate => "migrate",
            Self::PasteBatch => "paste_batch",
            Self::ApplyPresetBatch => "apply_preset_batch",
            Self::AutoBatch => "auto_batch",
            Self::CardImport => "card_import",
            Self::CardCull => "card_cull",
            Self::CardBackup => "card_backup",
            Self::CardFree => "card_free",
            Self::CardImportTrips => "card_import_trips",
            Self::TripMerge => "trip_merge",
            Self::PhotoCheck => "photo_check",
            Self::SetFlags => "set_flags",
            Self::BackupCheck => "backup_check",
            Self::BackupRestore => "backup_restore",
            Self::CloudConnect => "cloud_connect",
            Self::CloudAlbum => "cloud_album",
            Self::LibraryCopyDaily => "library_copy_daily",
            Self::LibraryCopyRestore => "library_copy_restore",
            Self::ModelFetch => "model_fetch",
        }
    }

    /// `job_cancel` returns false for a job that is not cancellable (§3.2). The card jobs are
    /// cancellable (STATE entry 105, over §3.2); a trip merge is not (S13 §3.4: a re-run finishes it).
    fn cancellable(self) -> bool {
        !matches!(
            self,
            Self::EnsureHashed
                | Self::Migrate
                | Self::TripMerge
                | Self::SetFlags
                | Self::LibraryCopyDaily
                | Self::LibraryCopyRestore
        )
    }

    /// The jobs that read or write a shoot's files and index (S13 §3.6: no trip rename or merge then).
    fn card(self) -> bool {
        matches!(
            self,
            Self::CardImport
                | Self::CardImportTrips
                | Self::CardCull
                | Self::CardBackup
                | Self::CardFree
                | Self::BackupCheck
                | Self::BackupRestore
        )
    }
}

/// What `job_done` carries, tagged by the job's kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum JobResult {
    Scan(ScanReport),
    HashPending(HashReport),
    EnsureHashed(Hash),
    ExportRun(ExportReport),
    Migrate(MigrationReport),
    PasteBatch(BatchReport),
    ApplyPresetBatch(BatchReport),
    AutoBatch(BatchReport),
    CardImport(CardImportResult),
    CardCull(CullReport),
    CardBackup(BackupReport),
    CardFree(FreeResult),
    CardImportTrips(TripsImportResult),
    TripMerge(MergeReport),
    PhotoCheck(Option<Vec<rawflow_core::notes::Note>>),
    SetFlags(SetFlagsResult),
    BackupCheck(Vec<BackupRun>),
    BackupRestore(RestoreReport),
    CloudConnect(Account),
    CloudAlbum(AlbumReport),
    /// The copy made; null when none was needed.
    LibraryCopyDaily(Option<LibraryCopy>),
    LibraryCopyRestore(CopyRestored),
    /// The model as it is after the download, or after its cancel.
    ModelFetch(ModelInfo),
}

// ---------- event payloads (§3.5) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobProgress {
    pub kind: JobKind,
    pub job: JobId,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub done: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u64,
    pub current: Option<PathBuf>,
    /// The photos something happened to since the last event of this job, in order; nothing is left out. Only an
    /// export and an import send them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub files: Vec<FileStep>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobDone {
    pub kind: JobKind,
    pub job: JobId,
    pub result: JobResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct JobFailed {
    pub kind: JobKind,
    pub job: JobId,
    pub error: IpcError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LibraryChanged {
    pub hashes: Vec<Hash>,
    pub folders: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PhotoHashed {
    pub path: PathBuf,
    pub hash: Hash,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PreviewNotice {
    pub code: ErrorCode,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SettingsChanged {
    pub keys: Vec<String>,
}

/// A native menu item was clicked (S10 §2.5): `action` is the `keys.json` row's action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MenuAction {
    pub action: String,
}

/// Event name → payload type, for the generated `listen` helpers. `sync_status` arrives with its phase.
pub const EVENTS: &[(&str, &str)] = &[
    ("job_progress", "JobProgress"),
    ("job_done", "JobDone"),
    ("job_failed", "JobFailed"),
    ("library_changed", "LibraryChanged"),
    ("photo_hashed", "PhotoHashed"),
    ("preview_notice", "PreviewNotice"),
    ("settings_changed", "SettingsChanged"),
    ("menu", "MenuAction"),
];

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    JobProgress(JobProgress),
    JobDone(JobDone),
    JobFailed(JobFailed),
    LibraryChanged(LibraryChanged),
    PhotoHashed(PhotoHashed),
    PreviewNotice(PreviewNotice),
    SettingsChanged(SettingsChanged),
    Menu(MenuAction),
}

impl Event {
    pub fn name(&self) -> &'static str {
        match self {
            Self::JobProgress(_) => "job_progress",
            Self::JobDone(_) => "job_done",
            Self::JobFailed(_) => "job_failed",
            Self::LibraryChanged(_) => "library_changed",
            Self::PhotoHashed(_) => "photo_hashed",
            Self::PreviewNotice(_) => "preview_notice",
            Self::SettingsChanged(_) => "settings_changed",
            Self::Menu(_) => "menu",
        }
    }

    /// The JSON payload; a payload that cannot be serialised is an error, never `null`.
    pub fn payload(&self) -> Result<Value, serde_json::Error> {
        match self {
            Self::JobProgress(p) => serde_json::to_value(p),
            Self::JobDone(p) => serde_json::to_value(p),
            Self::JobFailed(p) => serde_json::to_value(p),
            Self::LibraryChanged(p) => serde_json::to_value(p),
            Self::PhotoHashed(p) => serde_json::to_value(p),
            Self::PreviewNotice(p) => serde_json::to_value(p),
            Self::SettingsChanged(p) => serde_json::to_value(p),
            Self::Menu(p) => serde_json::to_value(p),
        }
    }
}

/// Where events go: the Tauri window in the app, a recorder in tests.
pub trait Emit: Send + Sync {
    fn emit(&self, event: Event);
}

/// So a job command's `&Arc<dyn Emit>` also serves where a quick command wants `&dyn Emit`.
impl<T: Emit + ?Sized> Emit for Arc<T> {
    fn emit(&self, event: Event) {
        (**self).emit(event);
    }
}

// ---------- the table ----------

struct Running {
    id: JobId,
    kind: JobKind,
    folder: Option<FolderId>,
    cancel: Arc<AtomicBool>,
    /// Set when only the commit transaction is left: the job can no longer be cancelled.
    commit_started: bool,
    /// The folder a `card_import` is scanning, once known: seen by single-flight and `stop_scan`.
    scanning: Option<FolderId>,
    /// Set when the job holds a pool slot and runs its body.
    started: bool,
}

/// A trip rename or merge in progress (S13 §3.6) and the library folders it touches.
struct TripHold {
    id: u64,
    folders: Vec<FolderId>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    running: Vec<Running>,
    trips: Vec<TripHold>,
}

impl Inner {
    /// A trip rename or merge may start: no card job, no other trip operation, no scan of `folders`.
    fn trip_free(&self, folders: &[FolderId]) -> bool {
        self.trips.is_empty()
            && !self.running.iter().any(|r| {
                r.kind.card()
                    || matches!(r.kind, JobKind::TripMerge | JobKind::LibraryCopyRestore)
                    || (r.kind == JobKind::Scan && r.folder.is_some_and(|f| folders.contains(&f)))
                    || r.scanning.is_some_and(|f| folders.contains(&f))
            })
    }
}

/// A quick trip operation's place in the table; it leaves on drop (`JobTable::hold_trip`).
pub struct TripGuard<'a> {
    table: &'a JobTable,
    id: u64,
}

impl Drop for TripGuard<'_> {
    fn drop(&mut self) {
        self.table.lock().trips.retain(|h| h.id != self.id);
    }
}

/// Running jobs: kind, folder (scan) and cancel flag. One job per kind, one scan per folder (§3.2).
/// Jobs run on `max(2, cores − 2)` pool slots; quick commands never take one (S09 §2 item 5).
pub struct JobTable {
    inner: Mutex<Inner>,
    slots: Mutex<usize>,
    slot_free: Condvar,
    threads: usize,
    quitting: AtomicBool,
}

impl Default for JobTable {
    fn default() -> Self {
        Self::with_cores(std::thread::available_parallelism().map_or(2, |n| n.get()))
    }
}

/// One pool slot; freed on drop.
struct Slot<'a>(&'a JobTable);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.slots.lock().unwrap_or_else(|p| p.into_inner()) += 1;
        self.0.slot_free.notify_one();
    }
}

impl JobTable {
    /// A table for a machine with `cores` cores: `max(2, cores − 2)` job slots.
    pub fn with_cores(cores: usize) -> Self {
        let threads = cores.saturating_sub(2).max(2);
        Self {
            inner: Mutex::new(Inner::default()),
            slots: Mutex::new(threads),
            slot_free: Condvar::new(),
            quitting: AtomicBool::new(false),
            threads,
        }
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    fn take_slot(&self) -> Slot<'_> {
        let mut free = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        while *free == 0 {
            free = self.slot_free.wait(free).unwrap_or_else(|p| p.into_inner());
        }
        *free -= 1;
        Slot(self)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// From here `cancel` answers false for the job (a batch with nothing to hash is all commit).
    pub fn mark_commit(&self, id: JobId) {
        if let Some(r) = self.lock().running.iter_mut().find(|r| r.id == id) {
            r.commit_started = true;
        }
    }

    /// Marks the table as quitting: from here no job starts. True for the first call only.
    pub fn start_quit(&self) -> bool {
        !self.quitting.swap(true, Ordering::SeqCst)
    }

    /// Sets every cancel flag and refuses new jobs (quit, S09 §2 item 10).
    pub fn cancel_all(&self) {
        self.start_quit();
        for r in &self.lock().running {
            r.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Waits until no job runs, at most `limit`. True when none is left.
    pub fn wait_idle(&self, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        while self.running() > 0 {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    /// Holds the table for a quick trip rename (S13 §3.6): `E_JOB_BUSY` while a card job, another trip
    /// operation or a scan of `folders` runs; until the guard drops, card jobs and scans of `folders`
    /// are `E_JOB_BUSY`.
    pub fn hold_trip(&self, folders: &[FolderId]) -> Result<TripGuard<'_>, IpcError> {
        let mut t = self.lock();
        if self.quitting.load(Ordering::SeqCst) || !t.trip_free(folders) {
            return Err(IpcError::job_busy());
        }
        t.next += 1;
        let id = t.next;
        t.trips.push(TripHold {
            id,
            folders: folders.to_vec(),
        });
        Ok(TripGuard { table: self, id })
    }

    /// `trip`: the folders of a trip operation (`hold_trip`'s check, held until the job ends).
    fn begin(
        &self,
        kind: JobKind,
        folder: Option<FolderId>,
        trip: Option<&[FolderId]>,
    ) -> Result<(JobId, Arc<AtomicBool>), IpcError> {
        let mut t = self.lock();
        if self.quitting.load(Ordering::SeqCst) {
            return Err(IpcError::job_busy());
        }
        // a restore replaces what every job works on: it runs alone (S04 item 38)
        let restore = JobKind::LibraryCopyRestore;
        if (kind == restore && !(t.running.is_empty() && t.trips.is_empty()))
            || t.running.iter().any(|r| r.kind == restore)
        {
            return Err(IpcError::busy_elsewhere());
        }
        if t.running.iter().any(|r| {
            // photo_check: one per photo opened, several may run (S09 §3.1)
            (r.kind == kind && r.folder == folder && kind != JobKind::PhotoCheck)
                || (kind == JobKind::Scan && folder.is_some() && r.scanning == folder)
        }) {
            return Err(IpcError::job_busy());
        }
        // a trip rename or merge runs: no card job, no scan of its folders
        if (kind.card() && !t.trips.is_empty())
            || (kind == JobKind::Scan
                && t.trips
                    .iter()
                    .any(|h| folder.is_some_and(|f| h.folders.contains(&f))))
        {
            return Err(IpcError::job_busy());
        }
        if let Some(fs) = trip {
            if !t.trip_free(fs) {
                return Err(IpcError::job_busy());
            }
        }
        t.next += 1;
        let id = JobId(t.next);
        if let Some(fs) = trip {
            t.trips.push(TripHold {
                id: id.0,
                folders: fs.to_vec(),
            });
        }
        let cancel = Arc::new(AtomicBool::new(false));
        t.running.push(Running {
            id,
            kind,
            folder,
            cancel: cancel.clone(),
            commit_started: false,
            scanning: None,
            started: false,
        });
        Ok((id, cancel))
    }

    fn mark_started(&self, id: JobId) {
        if let Some(r) = self.lock().running.iter_mut().find(|r| r.id == id) {
            r.started = true;
        }
    }

    fn mark_scanning(&self, id: JobId, folder: FolderId) {
        if let Some(r) = self.lock().running.iter_mut().find(|r| r.id == id) {
            r.scanning = Some(folder);
        }
    }

    fn end(&self, id: JobId) {
        let mut t = self.lock();
        t.running.retain(|r| r.id != id);
        t.trips.retain(|h| h.id != id.0);
    }

    /// Sets the job's cancel flag. False for an unknown or ended job, one that cannot be cancelled and
    /// a batch whose commit has started.
    pub fn cancel(&self, id: JobId) -> bool {
        match self.lock().running.iter().find(|r| r.id == id) {
            Some(r) if r.kind.cancellable() && !r.commit_started => {
                r.cancel.store(true, Ordering::SeqCst);
                true
            }
            _ => false,
        }
    }

    pub fn running(&self) -> usize {
        self.lock().running.len()
    }

    /// Sets the cancel flag of every running scan of `folder` (a `library_scan` or a `card_import`
    /// scanning it) and waits until each has stopped (S09 §3.2: `library_remove_folder` during that
    /// folder's scan). A job that never got a pool slot counts as stopped. Gives up with `E_JOB_BUSY`
    /// after `STOP_WAIT` or when the app is quitting; the folder is then left in place.
    // ponytail: polls every 10 ms; a scan stops between rows, so the wait is short.
    pub fn stop_scan(&self, folder: FolderId) -> Result<(), IpcError> {
        let ids: Vec<JobId> = self
            .lock()
            .running
            .iter()
            .filter(|r| {
                (r.kind == JobKind::Scan && r.folder == Some(folder)) || r.scanning == Some(folder)
            })
            .map(|r| {
                r.cancel.store(true, Ordering::SeqCst);
                r.id
            })
            .collect();
        let until = Instant::now() + STOP_WAIT;
        while self
            .lock()
            .running
            .iter()
            .any(|r| ids.contains(&r.id) && r.started)
        {
            if Instant::now() >= until || self.quitting.load(Ordering::SeqCst) {
                return Err(IpcError::job_busy());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}

// ---------- running a job ----------

/// How long `stop_scan` waits for a scan to stop.
const STOP_WAIT: Duration = Duration::from_secs(30);

/// At most 10 `job_progress` per second per job: events at least this far apart (at most 9 in any
/// second), so the last step, always sent, still keeps a second's window at 10 or fewer.
const PROGRESS_GAP: Duration = Duration::from_millis(120);

/// What a job body sees: the cancel flag, the throttled progress sink, the event sink.
pub struct Job {
    pub state: Arc<AppState>,
    pub cancel: Arc<AtomicBool>,
    events: Arc<dyn Emit>,
    id: JobId,
    kind: JobKind,
    sent: Mutex<Sent>,
}

/// When the last `job_progress` went out and what waits for the next one.
#[derive(Default)]
struct Sent {
    at: Option<Instant>,
    done: u64,
    total: u64,
    files: Vec<FileStep>,
}

impl Job {
    pub fn emit(&self, e: Event) {
        self.events.emit(e);
    }

    /// Only the commit transaction is left: from here `job_cancel` answers false (§3.2).
    pub fn commit_started(&self) {
        self.state.jobs.mark_commit(self.id);
    }

    /// This job is now scanning `folder`: another scan of it is `E_JOB_BUSY`, `stop_scan` stops it.
    pub fn scanning(&self, folder: FolderId) {
        self.state.jobs.mark_scanning(self.id, folder);
    }

    pub fn progress(&self, p: Progress) {
        // the last step (done >= total) is always sent
        let finished = p.done >= p.total;
        self.send(p, finished);
    }

    /// One photo's news. It goes out with the next event; that a photo is copied is an event of its own, since the
    /// check that follows takes a while.
    pub fn file(&self, step: FileStep, done: u64, total: u64) {
        let current = (step.state == FileState::Copied).then(|| step.path.clone());
        let mut sent = self.sent();
        sent.files.push(step);
        (sent.done, sent.total) = (done, total);
        drop(sent);
        if current.is_some() {
            let p = Progress {
                done,
                total,
                current,
            };
            self.send(p, false);
        }
    }

    /// Sends the news still waiting when the body ends, also after a cancel or a failure.
    fn flush(&self) {
        let sent = self.sent();
        if sent.files.is_empty() {
            return;
        }
        let p = Progress {
            done: sent.done,
            total: sent.total,
            current: None,
        };
        drop(sent);
        self.send(p, true);
    }

    fn sent(&self) -> MutexGuard<'_, Sent> {
        self.sent.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn send(&self, p: Progress, at_once: bool) {
        let mut sent = self.sent();
        let now = Instant::now();
        (sent.done, sent.total) = (p.done, p.total);
        if !at_once
            && sent
                .at
                .is_some_and(|t| now.duration_since(t) < PROGRESS_GAP)
        {
            return;
        }
        sent.at = Some(now);
        let files = std::mem::take(&mut sent.files);
        drop(sent);
        self.emit(Event::JobProgress(JobProgress {
            kind: self.kind,
            job: self.id,
            done: p.done,
            total: p.total,
            current: p.current,
            files,
        }));
    }
}

/// What a body returns: the result and, when it changed library state, the `library_changed` to send first.
pub type JobOutput = (JobResult, Option<LibraryChanged>);

/// Registers the job (single-flight; `E_JOB_BUSY` starts nothing), runs `body` on its own thread and returns
/// the `JobId` at once. The entry leaves the table before `job_done` / `job_failed` is sent.
// ponytail: one std thread per job, parked until one of the `max(2, cores - 2)` slots is free; the 2
// threads kept for quick commands are the ones Tauri runs `#[command(async)]` on, outside these slots.
pub fn spawn(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    kind: JobKind,
    folder: Option<FolderId>,
    body: impl FnOnce(&Job) -> Result<JobOutput, IpcError> + Send + 'static,
) -> Result<JobId, IpcError> {
    start(state, events, kind, folder, None, body)
}

/// `spawn` for a trip merge (S13 §3.6): refused while a card job, another trip operation or a scan
/// of `folders` runs; while it runs, card jobs and scans of `folders` are refused.
pub fn spawn_trip(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    kind: JobKind,
    folders: &[FolderId],
    body: impl FnOnce(&Job) -> Result<JobOutput, IpcError> + Send + 'static,
) -> Result<JobId, IpcError> {
    start(state, events, kind, None, Some(folders), body)
}

fn start(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    kind: JobKind,
    folder: Option<FolderId>,
    trip: Option<&[FolderId]>,
    body: impl FnOnce(&Job) -> Result<JobOutput, IpcError> + Send + 'static,
) -> Result<JobId, IpcError> {
    let (id, cancel) = state.jobs.begin(kind, folder, trip)?;
    let job = Job {
        state: state.clone(),
        cancel,
        events: events.clone(),
        id,
        kind,
        sent: Mutex::default(),
    };
    let spawned = std::thread::Builder::new()
        .name(format!("job-{}", kind.as_str()))
        .spawn(move || {
            let r = {
                let _slot = job.state.jobs.take_slot();
                job.state.jobs.mark_started(id);
                guard(|| body(&job))
            };
            job.flush();
            job.state.jobs.end(id);
            if let Err(e) = &r {
                crate::log::error(kind.as_str(), e);
            }
            match r {
                Ok((result, changed)) => {
                    if let Some(c) = changed {
                        job.emit(Event::LibraryChanged(c));
                    }
                    job.emit(Event::JobDone(JobDone {
                        kind,
                        job: id,
                        result,
                    }));
                }
                Err(error) => job.emit(Event::JobFailed(JobFailed {
                    kind,
                    job: id,
                    error,
                })),
            }
        });
    if spawned.is_err() {
        state.jobs.end(id);
        return Err(IpcError::internal());
    }
    Ok(id)
}
