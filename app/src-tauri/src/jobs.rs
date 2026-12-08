// SPDX-License-Identifier: GPL-3.0-or-later
//! Jobs (S09 §3.2) and events (§3.5): `JobTable`, single-flight, throttled progress, `Emit`.

use crate::commands::AppState;
use crate::error::{guard, ErrorCode, IpcError};
use rawflow_core::export::ExportReport;
use rawflow_core::library::{FolderId, Hash, HashReport, Progress, ScanReport};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub struct JobId(#[ts(type = "number")] pub u64);

/// The job kinds built so far. S09 §3.2 lists 19; the other 15 come with their phases:
/// Migrate (Phase 2), PasteBatch, ApplyPresetBatch, AutoBatch (Phase 2), SyncRun, SyncSetup,
/// DownloadOriginal, RemoveFromCloud, EmptyTrash (Phase 5), CardImport, CardCull, CardBackup,
/// CardFree (Phase 4), UpscaleFetch, UpscaleRun (Phase 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Scan,
    HashPending,
    EnsureHashed,
    ExportRun,
}

impl JobKind {
    pub const ALL: &'static [JobKind] = &[
        JobKind::Scan,
        JobKind::HashPending,
        JobKind::EnsureHashed,
        JobKind::ExportRun,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::HashPending => "hash_pending",
            Self::EnsureHashed => "ensure_hashed",
            Self::ExportRun => "export_run",
        }
    }

    /// `job_cancel` returns false for a job that is not cancellable (§3.2).
    fn cancellable(self) -> bool {
        self != Self::EnsureHashed
    }
}

/// What `job_done` carries, tagged by the job's kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum JobResult {
    Scan(ScanReport),
    HashPending(HashReport),
    EnsureHashed(Hash),
    ExportRun(ExportReport),
}

// ---------- event payloads (§3.5) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct JobProgress {
    pub kind: JobKind,
    pub job: JobId,
    #[ts(type = "number")]
    pub done: u64,
    #[ts(type = "number")]
    pub total: u64,
    pub current: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct JobDone {
    pub kind: JobKind,
    pub job: JobId,
    pub result: JobResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct JobFailed {
    pub kind: JobKind,
    pub job: JobId,
    pub error: IpcError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct LibraryChanged {
    pub hashes: Vec<Hash>,
    pub folders: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PhotoHashed {
    pub path: PathBuf,
    pub hash: Hash,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PreviewNotice {
    pub code: ErrorCode,
    pub text: String,
}

/// Event name → payload type, for the generated `listen` helpers. `settings_changed` and `sync_status`
/// arrive with their phases.
pub const EVENTS: &[(&str, &str)] = &[
    ("job_progress", "JobProgress"),
    ("job_done", "JobDone"),
    ("job_failed", "JobFailed"),
    ("library_changed", "LibraryChanged"),
    ("photo_hashed", "PhotoHashed"),
    ("preview_notice", "PreviewNotice"),
];

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    JobProgress(JobProgress),
    JobDone(JobDone),
    JobFailed(JobFailed),
    LibraryChanged(LibraryChanged),
    PhotoHashed(PhotoHashed),
    PreviewNotice(PreviewNotice),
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
        }
    }

    pub fn payload(&self) -> Value {
        let v = match self {
            Self::JobProgress(p) => serde_json::to_value(p),
            Self::JobDone(p) => serde_json::to_value(p),
            Self::JobFailed(p) => serde_json::to_value(p),
            Self::LibraryChanged(p) => serde_json::to_value(p),
            Self::PhotoHashed(p) => serde_json::to_value(p),
            Self::PreviewNotice(p) => serde_json::to_value(p),
        };
        v.unwrap_or(Value::Null)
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
}

#[derive(Default)]
struct Inner {
    next: u64,
    running: Vec<Running>,
}

/// Running jobs: kind, folder (scan) and cancel flag. One job per kind, one scan per folder (§3.2).
#[derive(Default)]
pub struct JobTable {
    inner: Mutex<Inner>,
}

impl JobTable {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn begin(
        &self,
        kind: JobKind,
        folder: Option<FolderId>,
    ) -> Result<(JobId, Arc<AtomicBool>), IpcError> {
        let mut t = self.lock();
        if t.running
            .iter()
            .any(|r| r.kind == kind && r.folder == folder)
        {
            return Err(IpcError::job_busy());
        }
        t.next += 1;
        let id = JobId(t.next);
        let cancel = Arc::new(AtomicBool::new(false));
        t.running.push(Running {
            id,
            kind,
            folder,
            cancel: cancel.clone(),
        });
        Ok((id, cancel))
    }

    fn end(&self, id: JobId) {
        self.lock().running.retain(|r| r.id != id);
    }

    /// Sets the job's cancel flag. False for an unknown or ended job and for one that cannot be cancelled.
    pub fn cancel(&self, id: JobId) -> bool {
        match self.lock().running.iter().find(|r| r.id == id) {
            Some(r) if r.kind.cancellable() => {
                r.cancel.store(true, Ordering::SeqCst);
                true
            }
            _ => false,
        }
    }

    pub fn running(&self) -> usize {
        self.lock().running.len()
    }
}

// ---------- running a job ----------

/// At most 10 `job_progress` per second per job: events at least this far apart.
const PROGRESS_GAP: Duration = Duration::from_millis(110);

/// What a job body sees: the cancel flag, the throttled progress sink, the event sink.
pub struct Job {
    pub state: Arc<AppState>,
    pub cancel: Arc<AtomicBool>,
    events: Arc<dyn Emit>,
    id: JobId,
    kind: JobKind,
    last: Mutex<Option<Instant>>,
}

impl Job {
    pub fn emit(&self, e: Event) {
        self.events.emit(e);
    }

    pub fn progress(&self, p: Progress) {
        let mut last = self.last.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        // the last step (done >= total) is always sent
        let finished = p.done >= p.total;
        if !finished && last.is_some_and(|t| now.duration_since(t) < PROGRESS_GAP) {
            return;
        }
        *last = Some(now);
        drop(last);
        self.emit(Event::JobProgress(JobProgress {
            kind: self.kind,
            job: self.id,
            done: p.done,
            total: p.total,
            current: p.current,
        }));
    }
}

/// What a body returns: the result and, when it changed library state, the `library_changed` to send first.
pub type JobOutput = (JobResult, Option<LibraryChanged>);

/// Registers the job (single-flight; `E_JOB_BUSY` starts nothing), runs `body` on its own thread and returns
/// the `JobId` at once. The entry leaves the table before `job_done` / `job_failed` is sent.
// ponytail: one std thread per job; the `max(2, cores - 2)` pool with 2 threads kept for quick commands
// (S09 §2 item 5) comes when concurrency matters.
pub fn spawn(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    kind: JobKind,
    folder: Option<FolderId>,
    body: impl FnOnce(&Job) -> Result<JobOutput, IpcError> + Send + 'static,
) -> Result<JobId, IpcError> {
    let (id, cancel) = state.jobs.begin(kind, folder)?;
    let job = Job {
        state: state.clone(),
        cancel,
        events: events.clone(),
        id,
        kind,
        last: Mutex::new(None),
    };
    let spawned = std::thread::Builder::new()
        .name(format!("job-{}", kind.as_str()))
        .spawn(move || {
            let r = guard(|| body(&job));
            job.state.jobs.end(id);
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
