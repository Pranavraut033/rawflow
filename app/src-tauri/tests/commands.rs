// SPDX-License-Identifier: GPL-3.0-or-later
//! S09 acceptance cases A1, A2, A3 (Rust half), A4, A5, A6, A7, A8, A17, A34 for the Phase 1 command layer.
//! The plain command functions are called with a temp library and a recording `Emit`: no window.
//! Temp dirs live under `std::env::temp_dir()`; data and cache dirs are passed to `Library::open_in`.

#[path = "../../../crates/core/tests/common/temp.rs"]
mod temp;

use rawflow_app::commands::*;
use rawflow_app::error::{guard, ErrorCode, IpcError};
use rawflow_app::jobs::*;
use rawflow_app::registry::{self, Kind};
use rawflow_core::edit::{EditDoc, EditError, Loaded};
use rawflow_core::export::{self, ExportError, ExportPlan, ExportSettings, Resize};
use rawflow_core::library::*;
use rawflow_core::models::ModelError;
use rawflow_core::preset::InstallOutcome;
use rawflow_core::preview::{DocRequest, Engine, PreviewError, View, Zoom};
use rawflow_core::render::{Linear, RenderError, WbPreset};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

// ---------- helpers ----------

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("rawflow-app-{}-{n}-{tag}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    temp::remove_at_end(&p);
    p.canonicalize().unwrap()
}

/// `SKIP samples: ...` on stderr; the caller returns.
fn skip(reason: &str) {
    eprintln!("SKIP samples: {reason}");
}

fn first_sample_arw() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("RAWFLOW_SAMPLES")?);
    let mut raws: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("arw")))
        .collect();
    raws.sort();
    raws.into_iter().next()
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)] // a short test log
enum Entry {
    Returned,
    Ev(Event),
}

/// Records every event; `emit` takes the log's lock, so a test that holds it holds back the job threads.
#[derive(Default)]
struct Rec {
    log: Mutex<Vec<Entry>>,
    cv: Condvar,
}

impl Emit for Rec {
    fn emit(&self, e: Event) {
        self.log.lock().unwrap().push(Entry::Ev(e));
        self.cv.notify_all();
    }
}

impl Rec {
    fn lock(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.log.lock().unwrap()
    }

    fn events(&self) -> Vec<Event> {
        self.lock()
            .iter()
            .filter_map(|e| match e {
                Entry::Ev(e) => Some(e.clone()),
                Entry::Returned => None,
            })
            .collect()
    }

    /// The end of job `id`: `Ok(job_done)` or `Err(job_failed)`; no end within 60 s fails the test.
    fn end(&self, id: JobId) -> Result<JobDone, JobFailed> {
        // A debug-build 24 MP decode + export takes ~30 s alone and over 60 s under a parallel `cargo test`.
        let until = Instant::now() + Duration::from_secs(300);
        let mut g = self.lock();
        loop {
            for e in g.iter() {
                match e {
                    Entry::Ev(Event::JobDone(d)) if d.job == id => return Ok(d.clone()),
                    Entry::Ev(Event::JobFailed(f)) if f.job == id => return Err(f.clone()),
                    _ => {}
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "job {id:?} did not end");
            g = self.cv.wait_timeout(g, left).unwrap().0;
        }
    }

    fn done(&self, id: JobId) -> JobDone {
        self.end(id).unwrap_or_else(|f| panic!("job failed: {f:?}"))
    }

    fn failed(&self, id: JobId) -> JobFailed {
        self.end(id).expect_err("the job was expected to fail")
    }
}

static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_VARS: [&str; 5] = [
    "RAWFLOW_DATA_DIR",
    "RAWFLOW_CACHE_DIR",
    "RAWFLOW_PHOTO_DIR",
    "RAWFLOW_PRESETS_DIR",
    "RCLONE_CONFIG",
];

/// Holds the process-wide lock and points the data dir, cache dir, photo dir, presets dir and `RCLONE_CONFIG` at
/// `root` (the bundled presets for the presets dir); the earlier values come back on drop.
struct Env {
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    _lock: MutexGuard<'static, ()>,
}

impl Env {
    fn set(root: &Path) -> Env {
        let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved = ENV_VARS.iter().map(|k| (*k, std::env::var_os(k))).collect();
        std::fs::write(root.join("empty.conf"), b"").unwrap();
        // SAFETY: every test that reaches these variables goes through `Fx::new`, which holds ENV_LOCK
        // from before this call until after the old values are restored. Nothing else in this binary
        // sets them; threads that only read them (a job thread of a finished test) are the residual risk.
        unsafe {
            std::env::set_var("RCLONE_CONFIG", root.join("empty.conf"));
            std::env::set_var("RAWFLOW_DATA_DIR", root.join("pdata"));
            std::env::set_var("RAWFLOW_CACHE_DIR", root.join("pcache"));
            std::env::set_var("RAWFLOW_PHOTO_DIR", root.join("pphotos"));
            std::env::set_var(
                "RAWFLOW_PRESETS_DIR",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"),
            );
        }
        Env { saved, _lock: lock }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        for (k, v) in &self.saved {
            // SAFETY: the lock is still held (`_lock` drops after this body).
            unsafe {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
    }
}

struct Fx {
    state: Arc<AppState>,
    rec: Arc<Rec>,
    ev: Arc<dyn Emit>,
    root: PathBuf,
    /// Last field: dropped last, so the environment is restored after the state is gone.
    _env: Env,
}

impl Fx {
    fn new(tag: &str) -> Fx {
        Self::with_cores(tag, None)
    }

    /// `cores`: the machine's core count for the job pool (`None`: this machine's).
    fn with_cores(tag: &str, cores: Option<usize>) -> Fx {
        let root = tmp(tag);
        let env = Env::set(&root);
        let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
        let rec = Arc::new(Rec::default());
        let mut state = AppState::new(lib, Engine::new(false));
        if let Some(n) = cores {
            state.jobs = JobTable::with_cores(n);
        }
        Fx {
            state: Arc::new(state),
            ev: rec.clone(),
            rec,
            root,
            _env: env,
        }
    }

    fn dir(&self, name: &str) -> PathBuf {
        let d = self.root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A second library on its own dirs, to call the core directly for the same input.
    fn core(&self) -> Library {
        Library::open_in(&self.root.join("data2"), &self.root.join("cache2")).unwrap()
    }

    fn add_folder(&self, p: &Path) -> Result<FolderId, IpcError> {
        let path = p.to_path_buf();
        library_add_folder(&self.state, &*self.ev, AddFolderReq { path })
    }

    fn scan(&self, folder: FolderId) -> Result<JobId, IpcError> {
        let req = ScanReq {
            folder,
            show_paired_jpegs: false,
        };
        library_scan(&self.state, &self.ev, req)
    }

    fn hash_pending(&self, max_files: u32) -> JobId {
        let req = HashPendingReq {
            max_files,
            visible: vec![],
        };
        library_hash_pending(&self.state, &self.ev, req).unwrap()
    }

    fn commit(&self, hash: &str, doc_json: &str) -> Result<bool, IpcError> {
        let req = CommitReq {
            hash: hash.to_string(),
            doc_json: doc_json.to_string(),
            origin: Origin::Edit,
            reason: None,
        };
        library_commit(&self.state, &*self.ev, req)
    }

    fn rating(&self, hash: &str, rating: u8) -> Result<(), IpcError> {
        let hash = hash.to_string();
        let req = SetRatingReq { hash, rating };
        library_set_rating(&self.state, &*self.ev, req)
    }

    fn state_of(&self, hash: &str) -> Result<PhotoState, IpcError> {
        let hash = hash.to_string();
        library_state(&self.state, &*self.ev, HashReq { hash })
    }

    /// One photo file in a new folder `name`, added and hashed through the core. Returns its hash.
    fn photo(&self, name: &str) -> Hash {
        self.photo_seed(name, 1)
    }

    /// As `photo`, with `seed` as the file's content, so another seed is another photo.
    fn photo_seed(&self, name: &str, seed: u8) -> Hash {
        let dir = self.dir(name);
        std::fs::write(dir.join("a.ARW"), [seed; 64]).unwrap();
        self.lib().add_folder(&dir).unwrap();
        self.lib().ensure_hashed(&dir.join("a.ARW")).unwrap()
    }

    fn lib(&self) -> Arc<Library> {
        self.state.library().unwrap()
    }
}

fn fake_raw(p: &Path, seed: u8) {
    std::fs::write(p, [seed; 64]).unwrap();
}

fn crc32(d: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in d {
        c ^= b as u32;
        for _ in 0..8 {
            let shifted = c >> 1;
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ shifted
            } else {
                shifted
            };
        }
    }
    !c
}

fn png_chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let body: Vec<u8> = ty.iter().chain(data).copied().collect();
    out.extend(&body);
    out.extend(crc32(&body).to_be_bytes());
}

/// A small valid RGBA PNG (one stored deflate block, so under 64 KiB of pixels), written by hand.
fn write_png(p: &Path, w: u32, h: u32) {
    let mut raw = vec![];
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            raw.extend([(x * 255 / w) as u8, (y * 255 / h) as u8, 128, 255]);
        }
    }
    assert!(raw.len() < 65536);
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let n = raw.len() as u16;
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend(n.to_le_bytes());
    z.extend((!n).to_le_bytes());
    z.extend(raw);
    z.extend(((b << 16) | a).to_be_bytes());
    let mut ihdr = vec![];
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    png_chunk(&mut png, b"IHDR", &ihdr);
    png_chunk(&mut png, b"IDAT", &z);
    png_chunk(&mut png, b"IEND", &[]);
    std::fs::write(p, png).unwrap();
}

const DOC_EMPTY: &str = r#"{"v":2}"#;

// ---------- S09-A1: one test per command, plus the registry ----------

/// The built set of S09 §3.1 at Phase 5: not yet S07 sync and upscale (Phase 7). Card commands live in `tests/card.rs`.
const BUILT: &[&str] = &[
    "library_add_folder",
    "library_folders",
    "library_scan",
    "library_hash_pending",
    "library_ensure_hashed",
    "library_query",
    "library_thumbnail",
    "library_state",
    "library_commit",
    "library_undo",
    "library_redo",
    "library_reset",
    "library_restore",
    "library_snapshot",
    "library_history",
    "library_history_rows",
    "library_history_go",
    "library_history_name",
    "library_history_doc",
    "library_undo_batch",
    "library_migrate_v1",
    "library_metadata",
    "library_details",
    "library_info_get",
    "library_info_set",
    "library_versions",
    "library_version_add",
    "library_version_switch",
    "library_version_rename",
    "library_version_duplicate",
    "library_version_copy_from",
    "library_version_delete",
    "library_set_rating",
    "library_set_flag",
    "library_export_counts",
    "library_export_state",
    "export_plan",
    "export_run",
    "export_sample",
    "export_presets",
    "export_preset_use",
    "export_preset_save",
    "export_preset_remove",
    "workflow_paste_batch",
    "workflow_apply_preset_batch",
    "workflow_auto_batch",
    "workflow_auto",
    "edit_reset_group",
    "edit_rotate",
    "edit_flip",
    "edit_crop_nudge",
    "edit_crop_snap",
    "edit_crop_fit",
    "edit_crop_swap",
    "edit_curve",
    "edit_local",
    "edit_before_doc",
    "edit_origin_label",
    "edit_panel",
    "preview_backend",
    "preview_open",
    "preview_close",
    "preview_render",
    "preview_hover",
    "preview_histogram",
    "preview_explain",
    "preview_explain_pair",
    "preview_pick_white",
    "preview_crop_frame",
    "preview_level_lines",
    "preview_retouch_point",
    "preview_retouch_source",
    "preview_retouch_marks",
    "preview_local_new",
    "preview_local_points",
    "preview_local_marks",
    "preview_faces",
    "preview_look_thumbs",
    "auto_reason_parts",
    "preset_list",
    "preset_from_edit",
    "preset_install",
    "preset_update",
    "preset_delete",
    "share_credit",
    "library_preset_usage",
    "share_import_path",
    "preset_get",
    "share_export_path",
    "share_to_code",
    "share_from_code",
    "share_qr_png",
    "open_external",
    "settings_get",
    "settings_set",
    "local_get",
    "local_set",
    "job_cancel",
    "app_paths",
    "library_remove_folder",
    "card_import",
    "card_cull",
    "card_backup_plan",
    "card_backup_apply",
    "card_free_plan",
    "card_free_apply",
    "card_trips_plan",
    "card_photos",
    "card_import_trips",
    "library_trips",
    "library_trip_status",
    "backup_runs",
    "backup_check",
    "backup_photos",
    "backup_restore_plan",
    "backup_restore_apply",
    "library_trip_rename",
    "library_trip_merge_plan",
    "library_trip_merge_apply",
    "library_copies",
    "library_copy_daily",
    "library_copy_plan",
    "library_copy_restore",
    "library_grid_query",
    "photo_notes",
    "photo_check",
    "library_notes_summary",
    "edit_panel_state",
    "edit_panel_change",
    "edit_panel_used",
    "edit_explain_plan",
    "edit_fine_tune",
    "preset_shelf_query",
    "library_apply_preset",
    // Native-first commands (macOS app); S09 §3.1 lists them when the Tauri app catches up (docs/TODO.md).
    "card_trips_merge",
    "card_trips_rows",
    "clipboard_add",
    "clipboard_list",
    "clipboard_pin",
    "clipboard_remove",
    "clipboard_unpin",
    "cloud_album",
    "cloud_connect",
    "cloud_places",
    "edit_auto_light",
    "edit_auto_noise",
    "edit_auto",
    "edit_auto_take_back",
    "edit_auto_replaces",
    "edit_auto_batch",
    "edit_quick_batch",
    "edit_prefer_pair",
    "library_set_flags",
    "model_fetch",
    "model_remove",
    "models_status",
    "preview_focus_map",
    "subject_model_available",
];

/// The native-first tail of `BUILT`, not yet in S09 §3.1.
const NATIVE_FIRST: &[&str] = &[
    "card_trips_merge",
    "card_trips_rows",
    "clipboard_add",
    "clipboard_list",
    "clipboard_pin",
    "clipboard_remove",
    "clipboard_unpin",
    "cloud_album",
    "cloud_connect",
    "cloud_places",
    "edit_auto_light",
    "edit_auto_noise",
    "edit_auto",
    "edit_auto_take_back",
    "edit_auto_replaces",
    "edit_auto_batch",
    "edit_quick_batch",
    "preview_level_lines",
    "edit_prefer_pair",
    "library_set_flags",
    "preview_focus_map",
    "subject_model_available",
];

/// Every §3.1 command name the sheet lists for the built phases, read from the sheet itself, must be
/// registered; a registered command the sheet does not list fails too.
#[test]
fn s09_a1_registry_equals_built_list() {
    let mut got: Vec<&str> = registry::commands().iter().map(|c| c.name).collect();
    let mut want = BUILT.to_vec();
    got.sort_unstable();
    want.sort_unstable();
    assert_eq!(got, want);
    let jobs: Vec<&str> = registry::commands()
        .iter()
        .filter(|c| c.kind == Kind::Job)
        .map(|c| c.name)
        .collect();
    let want_jobs = [
        "library_scan",
        "library_hash_pending",
        "library_ensure_hashed",
        "library_migrate_v1",
        "library_set_flags",
        "export_run",
        "workflow_paste_batch",
        "workflow_apply_preset_batch",
        "workflow_auto_batch",
        "card_import",
        "card_cull",
        "card_backup_apply",
        "card_free_apply",
        "card_import_trips",
        "backup_check",
        "backup_restore_apply",
        "library_trip_merge_apply",
        "photo_check",
        "edit_auto_batch",
        "cloud_connect",
        "cloud_album",
        "library_copy_daily",
        "library_copy_restore",
        "model_fetch",
    ];
    assert_eq!(jobs, want_jobs);
    let spec = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/v2/specs/S09-app-shell.md"),
    )
    .unwrap();
    let table = spec.split("### 3.1").nth(1).unwrap();
    let table = table.split("### 3.2").next().unwrap();
    // `workflow_auto` is the orchestrator's decision for Phase 3 (the sheet's table does not list it yet).
    for name in BUILT
        .iter()
        .filter(|n| **n != "workflow_auto" && !NATIVE_FIRST.contains(n))
    {
        assert!(
            table.contains(&format!("`{name}`")),
            "{name} is not in §3.1"
        );
    }
}

#[test]
fn s09_a1_library_add_folder() {
    let f = Fx::new("a1-add");
    let photos = f.dir("photos");
    let id = f.add_folder(&photos).unwrap();
    assert_eq!(id, f.core().add_folder(&photos).unwrap());
    // sent on every call, also for a folder that was already added
    f.add_folder(&photos).unwrap();
    let want = Event::LibraryChanged(LibraryChanged {
        hashes: vec![],
        folders: true,
    });
    assert_eq!(f.rec.events(), vec![want.clone(), want]);
    let e = f.add_folder(&f.root.join("nope")).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_FOLDER_MISSING);
}

#[test]
fn s09_a1_library_folders() {
    let f = Fx::new("a1-folders");
    let (a, b) = (f.dir("a"), f.dir("b"));
    f.lib().add_folder(&b).unwrap();
    f.lib().add_folder(&a).unwrap();
    let got = library_folders(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(got, f.lib().folders().unwrap());
    assert_eq!(got.len(), 2);
}

#[test]
fn s09_a1_library_remove_folder() {
    let f = Fx::new("a1-remove");
    let photos = f.dir("photos");
    fake_raw(&photos.join("A.ARW"), 1);
    let id = f.add_folder(&photos).unwrap();
    f.rec.done(f.scan(id).unwrap());
    assert_eq!(f.lib().folders().unwrap()[0].pending, 1);
    let before = f.rec.events().len();
    library_remove_folder(&f.state, &*f.ev, id).unwrap();
    assert!(f.lib().folders().unwrap().is_empty());
    assert!(library_query(&f.state, &*f.ev, Query::default())
        .unwrap()
        .is_empty());
    let want = Event::LibraryChanged(LibraryChanged {
        hashes: vec![],
        folders: true,
    });
    assert_eq!(f.rec.events()[before..], [want]);
    // an unknown folder is the core's E_ARG, and sends nothing
    let e = library_remove_folder(&f.state, &*f.ev, id).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_ARG);
    assert_eq!(f.rec.events().len(), before + 1);
}

/// The scan is held after its first batch of 500 rows by a gate on the event sink; the removal cancels it,
/// waits for it to stop, then removes the folder. The scan's result says `cancelled`, no row of the folder is left.
#[test]
fn s09_a41_remove_folder_during_scan_cancels_it() {
    let f = Fx::with_cores("a41", Some(16));
    let photos = f.dir("photos");
    for i in 0..1200u32 {
        fake_raw(&photos.join(format!("IMG_{i:04}.ARW")), 7);
    }
    let id = f.add_folder(&photos).unwrap();
    let (reached_tx, reached) = std::sync::mpsc::channel::<()>();
    let (release, release_rx) = std::sync::mpsc::channel::<()>();
    let gate: Arc<dyn Emit> = Arc::new(Gate {
        inner: f.rec.clone(),
        at: 500,
        reached: Mutex::new(reached_tx),
        release: Mutex::new(release_rx),
    });
    let req = ScanReq {
        folder: id,
        show_paired_jpegs: false,
    };
    let job = library_scan(&f.state, &gate, req).unwrap();
    reached.recv().unwrap();
    assert_eq!(f.lib().folders().unwrap()[0].pending, 500);
    let (state, ev) = (f.state.clone(), f.ev.clone());
    let remover = std::thread::spawn(move || library_remove_folder(&state, &*ev, id));
    // ponytail: a pause, not a signal, lets the remover set the cancel flag before the scan goes on.
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !remover.is_finished(),
        "the removal did not wait for the scan"
    );
    assert!(f.lib().folders().unwrap().len() == 1);
    release.send(()).unwrap();
    remover.join().unwrap().unwrap();
    let JobResult::Scan(rep) = f.rec.done(job).result else {
        panic!("not a scan result")
    };
    assert!(rep.cancelled, "{rep:?}");
    assert!(f.lib().folders().unwrap().is_empty());
    let items = library_query(&f.state, &*f.ev, Query::default()).unwrap();
    assert!(items.is_empty(), "pending rows of folder {id} remain");
    assert_eq!(f.state.jobs.running(), 0);
}

#[test]
fn s09_a1_library_scan_hash_pending_ensure_hashed() {
    let f = Fx::new("a1-scan");
    let photos = f.dir("photos");
    for i in 0..3u8 {
        fake_raw(&photos.join(format!("IMG_{i}.ARW")), i + 1);
    }
    let id = f.add_folder(&photos).unwrap();
    // the same input through the core on a second library
    let core = f.core();
    let cid = core.add_folder(&photos).unwrap();
    let never = |_: Progress| {};
    let no_cancel = AtomicBool::new(false);
    let want_scan = core.scan(cid, false, &never, &no_cancel).unwrap();

    let job = f.scan(id).unwrap();
    let done = f.rec.done(job);
    assert_eq!(done.kind, JobKind::Scan);
    assert_eq!(done.result, JobResult::Scan(want_scan));
    assert_eq!(f.state.jobs.running(), 0, "the job left the table");

    let want_hash = core
        .hash_pending(10, &[], &|_, _| {}, &never, &no_cancel)
        .unwrap();
    let done = f.rec.done(f.hash_pending(10));
    assert_eq!(done.result, JobResult::HashPending(want_hash));
    let hashed = f
        .rec
        .events()
        .into_iter()
        .filter(|e| matches!(e, Event::PhotoHashed(_)))
        .count();
    assert_eq!(hashed, 3, "one photo_hashed per hashed file");
    // library_changed comes before job_done of the same job
    let names: Vec<&str> = f.rec.events().iter().map(Event::name).collect();
    let pos = |n: &str| names.iter().rposition(|x| *x == n).unwrap();
    assert!(pos("library_changed") < pos("job_done"));

    // ensure_hashed of an already hashed file
    let path = photos.join("IMG_0.ARW");
    let want = core.ensure_hashed(&path).unwrap();
    let req = EnsureHashedReq { path };
    let job = library_ensure_hashed(&f.state, &f.ev, req).unwrap();
    assert_eq!(f.rec.done(job).result, JobResult::EnsureHashed(want));
}

#[test]
fn s09_a1_library_query() {
    let f = Fx::new("a1-query");
    f.photo("photos");
    let q = Query::default();
    let got = library_query(&f.state, &*f.ev, q.clone()).unwrap();
    assert_eq!(got, f.lib().query(&q).unwrap());
    assert_eq!(got.len(), 1);
}

#[test]
fn s09_a1_library_thumbnail() {
    let f = Fx::new("a1-thumb");
    let png = f.dir("photos").join("t.png");
    write_png(&png, 32, 24);
    let key = ItemKey::Pending(png);
    let req = ThumbnailReq {
        key: key.clone(),
        kind: ThumbKind::Base,
    };
    let got = library_thumbnail(&f.state, &*f.ev, req).unwrap();
    let want = f.lib().thumbnail(&key, ThumbKind::Base).unwrap();
    assert_eq!(got, want);
    assert!(got.starts_with(f.root.join("cache").join("thumbs")));
}

#[test]
fn s09_a1_library_state_a7_ipc_arg() {
    let f = Fx::new("a1-state");
    let h = f.photo("photos");
    let got = f.state_of(&h).unwrap();
    assert_eq!(got, f.lib().state(&h).unwrap());
    assert_eq!(
        f.state_of("0").unwrap_err().code,
        ErrorCode::E_PHOTO_UNKNOWN
    );
    // S09-A7: `hash: 5` does not deserialise; the core is not called
    let e = registry::parse::<HashReq>(json!({ "hash": 5 })).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_IPC_ARG);
    assert_eq!(e.message, "Something went wrong. Please try again.");
}

#[test]
fn s09_a1_a5_library_commit_doc_errors() {
    let f = Fx::new("a1-commit");
    let h = f.photo("photos");
    let doc = r#"{"v":2,"ops":[{"basic":{"exposure_ev":0.5}}]}"#;
    assert!(f.commit(&h, doc).unwrap());
    let want = Event::LibraryChanged(LibraryChanged {
        hashes: vec![h.clone()],
        folders: false,
    });
    assert_eq!(f.rec.events(), vec![want]);
    let Loaded::Current(want) = EditDoc::parse(doc).unwrap() else {
        panic!("not a current document")
    };
    let state = f.lib().state(&h).unwrap();
    assert_eq!(state.document, StateDoc::Current(want));
    // the same document again: false, no second event
    assert!(!f.commit(&h, doc).unwrap());
    assert_eq!(f.rec.events().len(), 1);

    // S09-A5: the parser's codes are the boundary; nothing is written
    let e = f
        .commit(&h, r#"{"v":2,"ops":[{"basic":{"exposure_ev":99}}]}"#)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_RANGE);
    let d = e.detail.unwrap();
    let num = |k: &str| d[k].as_f64();
    assert_eq!(
        (num("value"), num("lo"), num("hi")),
        (Some(99.0), Some(-3.0), Some(3.0))
    );
    assert!(d["path"].is_string());
    let code = |doc: &str| f.commit(&h, doc).unwrap_err().code;
    assert_eq!(code(r#"{"v":2,"bogus":1}"#), ErrorCode::E_DOC_INVALID);
    assert_eq!(code("not json"), ErrorCode::E_DOC_PARSE);
    assert_eq!(code(r#"{"v":99}"#), ErrorCode::E_DOC_NEWER);
    assert_eq!(f.lib().state(&h).unwrap(), state, "nothing written");
    assert_eq!(f.rec.events().len(), 1);
}

#[test]
fn s09_a1_a4_library_set_rating_set_flag_inline() {
    let f = Fx::new("a1-rating");
    let h = f.photo("photos");
    f.rating(&h, 4).unwrap();
    assert_eq!(f.lib().state(&h).unwrap().rating, 4);
    assert_eq!(f.rec.events().len(), 1);
    // sent on every call, also when the rating did not change
    f.rating(&h, 4).unwrap();
    assert_eq!(f.rec.events().len(), 2);
    let req = SetFlagReq {
        hash: h.clone(),
        flag: Flag::Pick,
    };
    library_set_flag(&f.state, &*f.ev, req).unwrap();
    assert_eq!(f.lib().state(&h).unwrap().flag, Flag::Pick);
    assert_eq!(f.rec.events().len(), 3);
    // S09-A4: the core's sentence and data
    let e = f.rating(&h, 6).unwrap_err();
    let core = EditError::Arg {
        name: "rating".into(),
        why: "must be 0 to 5".into(),
    };
    assert_eq!(e.code, ErrorCode::E_ARG);
    assert_eq!(e.message, core.to_string());
    assert_eq!(e.detail, Some(core.detail()));
}

#[test]
fn s09_a1_library_export_counts_and_export_state() {
    let f = Fx::new("a1-counts");
    let h = f.photo("photos");
    let got = library_export_counts(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(got, f.lib().export_counts().unwrap());
    assert_eq!((got.total, got.left), (1, 1));
    let req = HashReq { hash: h.clone() };
    let got = library_export_state(&f.state, &*f.ev, req).unwrap();
    assert_eq!(got, f.lib().export_state(&h).unwrap());
}

#[test]
fn s09_a1_a11_export_plan_and_export_run() {
    let f = Fx::new("a1-export");
    let dest = f.dir("dest");
    let keys = vec![ItemKey::Hash(f.photo("photos"))];
    let settings = ExportSettings {
        dest: dest.clone(),
        ..ExportSettings::default()
    };
    let req = ExportPlanReq {
        keys: keys.clone(),
        settings: settings.clone(),
    };
    let got = export_plan(&f.state, &*f.ev, req).unwrap();
    assert_eq!(got, export::plan(&f.lib(), &keys, &settings).unwrap());
    assert_eq!(got.items.len(), 1);
    // a bad setting keeps the core's code
    let bad = ExportSettings {
        quality: 0,
        ..settings.clone()
    };
    let req = ExportPlanReq {
        keys,
        settings: bad,
    };
    let e = export_plan(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_EXPORT_SETTING);
    // export_run: an empty plan runs and reports what the core reports (the render path is A34's)
    let empty = ExportPlan {
        settings,
        items: vec![],
        skipped: vec![],
    };
    let no_cancel = AtomicBool::new(false);
    let want = export::run(&f.lib(), &empty, &|_| {}, &no_cancel).unwrap();
    let req = ExportRunReq {
        plan: empty.clone(),
    };
    let done = f.rec.done(export_run(&f.state, &f.ev, req).unwrap());
    assert_eq!(done.kind, JobKind::ExportRun);
    assert_eq!(done.result, JobResult::ExportRun(want));

    // S09-A11: a destination that is not there ends the job with E_EXPORT_DEST
    let mut gone = empty;
    gone.settings.dest = f.root.join("never-made");
    let req = ExportRunReq { plan: gone };
    let job = export_run(&f.state, &f.ev, req).unwrap();
    assert_eq!(f.rec.failed(job).error.code, ErrorCode::E_EXPORT_DEST);
}

#[test]
fn s09_a1_preview_backend_open_close() {
    let f = Fx::new("a1-preview");
    let want = Engine::new(false).backend();
    assert_eq!(preview_backend(&f.state, &*f.ev, ()).unwrap(), want);
    let png = f.dir("p").join("t.png");
    write_png(&png, 40, 30);
    let req = PreviewOpenReq {
        path: png.clone(),
        wb: WbPreset::AsShot,
    };
    let session = preview_open(&f.state, &*f.ev, req).unwrap();
    assert_eq!(session, Engine::new(false).open(&png).unwrap());
    preview_close(&f.state, &*f.ev, PreviewCloseReq { session }).unwrap();
    let req = PreviewHistogramReq {
        session,
        doc_json: DOC_EMPTY.into(),
    };
    let e = preview_histogram(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(
        (e.code, e.message.as_str()),
        (ErrorCode::E_PREVIEW_SESSION, "")
    );
}

fn synth(w: usize, h: usize) -> Linear {
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            px.push([x as f32 / w as f32, y as f32 / h as f32, 0.25]);
        }
    }
    Linear {
        px,
        w,
        h,
        orientation: 1,
        raw: true,
        knots: None,
        cam: None,
    }
}

struct Header {
    request_id: u64,
    session: u64,
    width: u32,
    height: u32,
    kind: u8,
    backend: u8,
    embedded: u8,
    pad: u8,
    ms: f32,
}

fn header(b: &[u8]) -> Header {
    Header {
        request_id: u64::from_le_bytes(b[0..8].try_into().unwrap()),
        session: u64::from_le_bytes(b[8..16].try_into().unwrap()),
        width: u32::from_le_bytes(b[16..20].try_into().unwrap()),
        height: u32::from_le_bytes(b[20..24].try_into().unwrap()),
        kind: b[24],
        backend: b[25],
        embedded: b[26],
        pad: b[27],
        ms: f32::from_le_bytes(b[28..32].try_into().unwrap()),
    }
}

/// S09-A17 (and the A1 tests of `preview_render`, `preview_hover`, `preview_histogram`).
#[test]
fn s09_a17_frame_header_render_hover_histogram() {
    let f = Fx::new("a17");
    let session = f.state.engine.open_linear(synth(1600, 1067)).unwrap();
    let view = View {
        zoom: Zoom::Fit,
        center: (0.5, 0.5),
        viewport: (1600, 1067),
    };
    let req = PreviewRenderReq {
        session,
        request_id: 7,
        doc_json: DOC_EMPTY.into(),
        view,
        before: false,
        clip_highlights: false,
        clip_shadows: false,
        dragging: false,
        uncropped: false,
        show_mask: None,
        show_tones: None,
        tones_before_curve: false,
    };
    let bytes = preview_render(&f.state, &*f.ev, req).unwrap();
    assert_eq!(bytes.len(), 32 + 6_828_800);
    let h = header(&bytes);
    assert_eq!((h.request_id, h.session), (7, session.0));
    assert_eq!((h.width, h.height, h.kind), (1600, 1067, 0));
    assert!(h.backend <= 1 && h.embedded <= 1);
    assert_eq!(h.pad, 0);
    assert!(h.ms >= 0.0);
    assert_eq!(h.backend, 1, "the test engine is CPU");
    assert_eq!(bytes[32 + 3], 255, "RGBA: alpha of the first pixel");

    // histogram: S03's Histogram
    let req = PreviewHistogramReq {
        session,
        doc_json: DOC_EMPTY.into(),
    };
    let hist = preview_histogram(&f.state, &*f.ev, req).unwrap();
    assert_eq!((hist.r.len(), hist.luma.len()), (256, 256));
    let want = f.state.engine.histogram_doc(session, &EditDoc::default());
    assert_eq!(hist, want.unwrap());

    // hover with a bundled preset (`id@version`)
    let preset = rawflow_core::presets::load_all()
        .values()
        .next()
        .map(|l| format!("{}@{}", l.preset.id, l.preset.version))
        .expect("a bundled preset");
    let req = PreviewHoverReq {
        session,
        request_id: 3,
        doc_json: DOC_EMPTY.into(),
        preset_id: Some(preset),
        view: None,
    };
    let bytes = preview_hover(&f.state, &*f.ev, req).unwrap();
    let h = header(&bytes);
    assert_eq!((h.request_id, h.session, h.kind), (3, session.0, 1));
    assert_eq!(bytes.len(), 32 + (h.width * h.height * 4) as usize);
    assert_eq!(h.width.max(h.height), 320);
}

#[test]
fn s09_a1_a10_job_cancel_and_app_paths() {
    let f = Fx::new("a1-cancel");
    let cancel = |job| job_cancel(&f.state, &*f.ev, JobCancelReq { job }).unwrap();
    assert!(!cancel(JobId(999)));
    // A scan job whose body waits until the test has cancelled it, so nothing depends on timing.
    let photos = f.dir("photos");
    for i in 0..50u8 {
        fake_raw(&photos.join(format!("IMG_{i}.ARW")), i);
    }
    let id = f.add_folder(&photos).unwrap();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let lib = f.lib();
    let job = spawn(&f.state, &f.ev, JobKind::Scan, Some(id), move |job| {
        wait.recv().unwrap();
        let no_progress = |_: Progress| {};
        let rep = lib.scan(id, false, &no_progress, &job.cancel)?;
        Ok((JobResult::Scan(rep), None))
    })
    .unwrap();
    // the same folder again while it runs: single-flight
    let e = f.scan(id).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_JOB_BUSY);
    assert_eq!(e.message, "This is already running.");
    assert!(cancel(job));
    go.send(()).unwrap();
    let JobResult::Scan(rep) = f.rec.done(job).result else {
        panic!("not a scan result")
    };
    assert!(rep.cancelled, "the cancel took effect: {rep:?}");
    assert!(!cancel(job), "an ended job");

    let p = app_paths(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(p.data_dir, rawflow_core::shoot::data_dir());
    assert_eq!(p.cache_dir, rawflow_core::shoot::cache_dir());
    assert_eq!(p.log_dir, p.data_dir.join("logs"));
}

// ---------- S09-A2 ----------

#[test]
fn s09_a2_cli_has_no_ts_rs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = std::process::Command::new(cargo)
        .args(["tree", "-p", "rawflow-cli"])
        .current_dir(root)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("rawflow-core"), "{text}");
    assert!(
        !text.contains("ts-rs"),
        "ts-rs is in the CLI build:\n{text}"
    );
}

/// The writer: regenerates `app/src/bindings/` (S09 §3.9). Only `npm run bindings` runs it
/// (`cargo test -p rawflow-app export_bindings -- --ignored`).
#[test]
#[ignore = "writes app/src/bindings; run by `npm run bindings`"]
fn export_bindings() {
    rawflow_app::bindings::export_all(&rawflow_app::bindings::default_dir()).unwrap();
}

/// Every file under `dir` (relative path, bytes), sorted.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_path_buf();
                out.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    let mut out = vec![];
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// The check: generated output equals the committed `app/src/bindings/` (missing, stale or differing
/// files all fail). Run by `npm run bindings:check`.
#[test]
fn bindings_are_current() {
    let fresh = tmp("bindings");
    rawflow_app::bindings::export_all(&fresh).unwrap();
    let want = tree(&fresh);
    let have = tree(&rawflow_app::bindings::default_dir());
    let names = |t: &[(PathBuf, Vec<u8>)]| t.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>();
    assert_eq!(
        names(&have),
        names(&want),
        "file set differs; run `npm run bindings`"
    );
    for ((p, a), (_, b)) in have.iter().zip(&want) {
        assert!(a == b, "{} differs; run `npm run bindings`", p.display());
    }
}

/// A job body that panics ends with `job_failed` E_INTERNAL, leaves the table, and later commands answer.
#[test]
fn s09_a6_job_panic_is_job_failed() {
    let f = Fx::new("a6-job");
    let h = f.photo("photos");
    let job = spawn(&f.state, &f.ev, JobKind::Scan, None, |_| panic!("boom")).unwrap();
    let failed = f.rec.failed(job);
    assert_eq!(failed.kind, JobKind::Scan);
    assert_eq!(failed.error.code, ErrorCode::E_INTERNAL);
    assert_eq!(f.state.jobs.running(), 0);
    assert!(f.state_of(&h).is_ok());
}

// ---------- S09-A3 (Rust half): the ErrorCode union holds every §3.4 code ----------

/// Every backticked `E_*` of the §3.4 table rows.
fn spec_codes() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/v2/specs/S09-app-shell.md");
    let spec = std::fs::read_to_string(path).unwrap();
    let section = spec.split("### 3.4").nth(1).unwrap();
    let section = section.split("### 3.5").next().unwrap();
    let mut codes = vec![];
    for line in section.lines().filter(|l| l.starts_with('|')) {
        let mut rest = line;
        while let Some(i) = rest.find("`E_") {
            let tail = &rest[i + 1..];
            let end = tail.find('`').unwrap();
            codes.push(tail[..end].to_string());
            rest = &tail[end + 1..];
        }
    }
    codes.sort();
    codes.dedup();
    codes
}

#[test]
fn s09_a3_error_code_holds_every_section_3_4_code() {
    let mut ours: Vec<String> = ErrorCode::ALL
        .iter()
        .map(|c| c.as_str().to_string())
        .collect();
    ours.sort();
    let before = ours.len();
    ours.dedup();
    assert_eq!(before, ours.len(), "a code twice");
    assert_eq!(ours, spec_codes());
    assert_eq!(
        JobKind::ALL.len(),
        23,
        "the Phase 4 job kinds, S13's four, photo_check, set_flags, the two cloud jobs, the two library copy jobs and model_fetch"
    );
    for k in [
        "card_import",
        "card_cull",
        "card_backup",
        "card_free",
        "card_import_trips",
        "trip_merge",
        "photo_check",
    ] {
        assert!(JobKind::ALL.iter().any(|j| j.as_str() == k), "{k}");
    }
}

// ---------- S09-A6 / A7 ----------

#[test]
fn s09_a6_panic_is_internal() {
    let e = guard::<()>(|| panic!("boom")).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_INTERNAL);
    assert_eq!(e.message, "Something went wrong. Please try again.");
    assert_eq!(guard(|| Ok(5)).unwrap(), 5);
}

fn edit_errors() -> Vec<EditError> {
    let s = |x: &str| x.to_string();
    vec![
        EditError::LibraryNewer { version: 2 },
        EditError::LibraryIo { cause: s("c") },
        EditError::LibraryBusy,
        EditError::DocNewer { v: 3 },
        EditError::DocParse,
        EditError::PresetMissing { r#ref: s("r") },
        EditError::DocInvalid {
            path: s("p"),
            why: s("w"),
        },
        EditError::DocRange {
            path: s("p"),
            value: 1.0,
            lo: 0.0,
            hi: 0.5,
        },
        EditError::Arg {
            name: s("n"),
            why: s("w"),
        },
        EditError::HistoryUnknown { seq: 1 },
        EditError::PhotoUnknown { hash: s("h") },
        EditError::MigrateRow {
            source: s("s"),
            id: s("i"),
            why: s("w"),
        },
        EditError::FolderMissing { path: s("p") },
        EditError::FolderDenied { path: s("p") },
        EditError::FolderNested {
            path: s("p"),
            parent: s("q"),
        },
        EditError::FileUnreadable {
            path: s("p"),
            cause: s("c"),
        },
        EditError::FormatUnsupported { path: s("p") },
        EditError::LibraryCopy { why: s("w") },
        EditError::BatchStale,
    ]
}

fn export_errors() -> Vec<ExportError> {
    let s = |x: &str| x.to_string();
    vec![
        ExportError::Dest { dest: s("d") },
        ExportError::DiskFull,
        ExportError::WouldOverwrite { path: s("p") },
        ExportError::Offline,
        ExportError::Name { why: s("w") },
        ExportError::Plan,
        ExportError::Setting {
            name: s("n"),
            why: s("w"),
        },
        ExportError::Busy,
    ]
}

#[test]
fn s09_a7_every_core_variant_has_a_registered_code() {
    let render = vec![
        RenderError::DecodeUnsupported,
        RenderError::DecodeCorrupt,
        RenderError::LutMissing("l".into()),
        RenderError::Io("i".into()),
        RenderError::Encode,
    ];
    let mut all: Vec<(IpcError, &str)> = vec![];
    for e in edit_errors() {
        all.push((PreviewError::Edit(e.clone()).into(), e.code()));
        all.push((ExportError::Library(e.clone()).into(), e.code()));
        all.push((e.clone().into(), e.code()));
    }
    for e in render {
        all.push((PreviewError::Render(e.clone()).into(), e.code()));
        all.push((e.clone().into(), e.code()));
    }
    let preview = [
        PreviewError::Memory { context: "open" },
        PreviewError::Memory { context: "level" },
        PreviewError::Session,
        PreviewError::Superseded,
    ];
    for e in preview {
        all.push((e.clone().into(), e.code()));
    }
    for e in export_errors() {
        all.push((e.clone().into(), e.code()));
    }
    let model = [
        ModelError::Unknown("m".into()),
        ModelError::Unavailable,
        ModelError::Busy,
        ModelError::InUse,
        ModelError::Offline,
        ModelError::Broken("b".into()),
        ModelError::Mismatch,
        ModelError::Disk("d".into()),
    ];
    for e in model {
        all.push((e.clone().into(), e.code()));
    }
    for (ipc, code) in all {
        assert_eq!(ipc.code.as_str(), code, "{ipc:?}");
        let silent = ["E_PREVIEW_SESSION", "E_PREVIEW_SUPERSEDED", "E_SYNC_BUSY"].contains(&code);
        assert_eq!(ipc.message.is_empty(), silent, "{code}");
        let detail = ipc.detail.as_ref();
        assert!(detail.is_some_and(serde_json::Value::is_object), "{code}");
    }
    assert!(ErrorCode::from_code("E_NOPE").is_none());
}

// ---------- S09-A8 ----------

#[test]
fn s09_a8_scan_returns_a_job_id_before_the_first_progress() {
    let f = Fx::new("a8");
    let photos = f.dir("photos");
    for i in 0..1000u32 {
        fake_raw(&photos.join(format!("IMG_{i:04}.ARW")), (i % 250) as u8);
    }
    let id = f.add_folder(&photos).unwrap();
    // The recorder's lock is held across the call, so no event of the job can be recorded before "returned".
    let job = {
        let mut g = f.rec.lock();
        let job = f.scan(id).unwrap();
        g.push(Entry::Returned);
        job
    };
    let done = f.rec.done(job);
    let log = f.rec.lock().clone();
    let returned = log.iter().position(|e| matches!(e, Entry::Returned));
    let first_progress = log
        .iter()
        .position(|e| matches!(e, Entry::Ev(Event::JobProgress(_))))
        .expect("a scan of 1,000 files reports progress");
    assert!(returned.unwrap() < first_progress);
    let JobResult::Scan(rep) = done.result else {
        panic!("not a scan result")
    };
    assert_eq!(done.kind, JobKind::Scan);
    assert_eq!(
        (rep.listed, rep.new_pending, rep.cancelled),
        (1000, 1000, false)
    );
}

// ---------- S09-A34 ----------

/// add_folder -> scan -> hash_pending -> commit -> export_plan -> export_run writes one JPEG; export_counts shows it.
fn thin_slice(f: &Fx, src: &Path) {
    let photos = f.dir("photos");
    let dest = f.dir("dest");
    std::fs::copy(src, photos.join(src.file_name().unwrap())).unwrap();
    let id = f.add_folder(&photos).unwrap();
    let JobResult::Scan(rep) = f.rec.done(f.scan(id).unwrap()).result else {
        panic!("not a scan result")
    };
    assert_eq!(rep.new_pending, 1);
    let JobResult::HashPending(rep) = f.rec.done(f.hash_pending(10)).result else {
        panic!("not a hash result")
    };
    assert_eq!((rep.hashed, rep.failed.len()), (1, 0), "{rep:?}");
    let hash = f
        .rec
        .events()
        .into_iter()
        .find_map(|e| match e {
            Event::PhotoHashed(p) => Some(p.hash),
            _ => None,
        })
        .unwrap();
    let doc = r#"{"v":2,"ops":[{"basic":{"exposure_ev":0.5}}]}"#;
    assert!(f.commit(&hash, doc).unwrap());
    let settings = ExportSettings {
        dest: dest.clone(),
        resize: Resize::LongEdge(256),
        ..ExportSettings::default()
    };
    let req = ExportPlanReq {
        keys: vec![ItemKey::Hash(hash.clone())],
        settings,
    };
    let plan = export_plan(&f.state, &*f.ev, req).unwrap();
    assert_eq!(plan.items.len(), 1);
    let target = plan.items[0].target_path.clone();
    let job = export_run(&f.state, &f.ev, ExportRunReq { plan }).unwrap();
    let JobResult::ExportRun(rep) = f.rec.done(job).result else {
        panic!("not an export result")
    };
    assert_eq!(rep.written, vec![hash], "{rep:?}");
    assert!(rep.failed.is_empty() && !rep.cancelled, "{rep:?}");
    assert!(rep.stopped.is_none(), "{rep:?}");
    let bytes = std::fs::read(&target).unwrap();
    assert_eq!(&bytes[..3], [0xFF, 0xD8, 0xFF], "a JPEG");
    assert_eq!(
        std::fs::read_dir(&dest).unwrap().count(),
        1,
        "no tmp file left"
    );
    let c = library_export_counts(&f.state, &*f.ev, ()).unwrap();
    assert_eq!((c.total, c.exported, c.left, c.changed), (1, 1, 0, 0));
    // library_changed reached the UI for the folder, the scan, the hashing, the commit and the export
    let events = f.rec.events();
    let changed = events.iter().filter(|e| e.name() == "library_changed");
    assert_eq!(changed.count(), 5);
}

#[test]
fn s09_a34_thin_slice_sample_arw() {
    let Some(src) = first_sample_arw() else {
        return skip("RAWFLOW_SAMPLES not set or holds no ARW");
    };
    thin_slice(&Fx::new("a34-arw"), &src);
}

// ---------- S09-A1: the commands the combined tests above do not name ----------

/// A folder of three fake RAWs, added and scanned; returns the folder id.
fn scanned(f: &Fx) -> FolderId {
    let photos = f.dir("photos");
    for i in 0..3u8 {
        fake_raw(&photos.join(format!("IMG_{i}.ARW")), i + 1);
    }
    let id = f.add_folder(&photos).unwrap();
    f.rec.done(f.scan(id).unwrap());
    id
}

#[test]
fn s09_a1_library_hash_pending() {
    let f = Fx::new("a1-hp");
    scanned(&f);
    let core = f.core();
    core.add_folder(&f.dir("photos")).unwrap();
    let no = AtomicBool::new(false);
    core.scan(1, false, &|_| {}, &no).unwrap();
    let want = core
        .hash_pending(10, &[], &|_, _| {}, &|_| {}, &no)
        .unwrap();
    let done = f.rec.done(f.hash_pending(10));
    assert_eq!(done.kind, JobKind::HashPending);
    assert_eq!(done.result, JobResult::HashPending(want));
}

#[test]
fn s09_a1_library_ensure_hashed() {
    let f = Fx::new("a1-eh");
    let photos = f.dir("photos");
    fake_raw(&photos.join("a.ARW"), 9);
    let path = photos.join("a.ARW");
    f.add_folder(&photos).unwrap();
    let core = f.core();
    core.add_folder(&photos).unwrap();
    let want = core.ensure_hashed(&path).unwrap();
    let job = library_ensure_hashed(&f.state, &f.ev, EnsureHashedReq { path }).unwrap();
    let done = f.rec.done(job);
    assert_eq!(done.kind, JobKind::EnsureHashed);
    assert_eq!(done.result, JobResult::EnsureHashed(want));
}

#[test]
fn s09_a1_library_set_flag() {
    let f = Fx::new("a1-flag");
    let h = f.photo("photos");
    let req = SetFlagReq {
        hash: h.clone(),
        flag: Flag::Pick,
    };
    library_set_flag(&f.state, &*f.ev, req).unwrap();
    assert_eq!(f.lib().state(&h).unwrap().flag, Flag::Pick);
    assert_eq!(f.rec.events().len(), 1);
}

#[test]
fn s09_a1_library_export_state() {
    let f = Fx::new("a1-es");
    let h = f.photo("photos");
    let got = library_export_state(&f.state, &*f.ev, HashReq { hash: h.clone() }).unwrap();
    assert_eq!(got, f.lib().export_state(&h).unwrap());
}

#[test]
fn s09_a1_export_run() {
    let f = Fx::new("a1-er");
    let settings = ExportSettings {
        dest: f.dir("dest"),
        ..ExportSettings::default()
    };
    let plan = ExportPlan {
        settings,
        items: vec![],
        skipped: vec![],
    };
    let job = export_run(&f.state, &f.ev, ExportRunReq { plan }).unwrap();
    let JobResult::ExportRun(rep) = f.rec.done(job).result else {
        panic!("not an export result")
    };
    assert_eq!(rep, rawflow_core::export::ExportReport::default());
}

#[test]
fn s09_a1_preview_open() {
    let f = Fx::new("a1-open");
    let png = f.dir("p").join("t.png");
    write_png(&png, 40, 30);
    let req = PreviewOpenReq {
        path: png.clone(),
        wb: WbPreset::AsShot,
    };
    let got = preview_open(&f.state, &*f.ev, req).unwrap();
    assert_eq!(got, Engine::new(false).open(&png).unwrap());
    let missing = PreviewOpenReq {
        path: f.root.join("none.png"),
        wb: WbPreset::AsShot,
    };
    assert!(preview_open(&f.state, &*f.ev, missing).is_err());
}

#[test]
fn s09_a1_preview_close() {
    let f = Fx::new("a1-close");
    let session = f.state.engine.open_linear(synth(8, 8)).unwrap();
    preview_close(&f.state, &*f.ev, PreviewCloseReq { session }).unwrap();
    assert_eq!(
        f.state.engine.histogram_doc(session, &EditDoc::default()),
        Err(PreviewError::Session)
    );
}

fn view_64() -> View {
    View {
        zoom: Zoom::Fit,
        center: (0.5, 0.5),
        viewport: (64, 48),
    }
}

#[test]
fn s09_a1_preview_render() {
    let f = Fx::new("a1-render");
    let session = f.state.engine.open_linear(synth(64, 48)).unwrap();
    let req = PreviewRenderReq {
        session,
        request_id: 5,
        doc_json: DOC_EMPTY.into(),
        view: view_64(),
        before: false,
        clip_highlights: false,
        clip_shadows: false,
        dragging: false,
        uncropped: false,
        show_mask: None,
        show_tones: None,
        tones_before_curve: false,
    };
    let bytes = preview_render(&f.state, &*f.ev, req).unwrap();
    let core = Engine::new(false);
    let s2 = core.open_linear(synth(64, 48)).unwrap();
    let want = core
        .render_doc(
            s2,
            &DocRequest {
                request_id: 5,
                doc: EditDoc::default(),
                view: view_64(),
                before: false,
                clip_highlights: false,
                clip_shadows: false,
                dragging: false,
                uncropped: false,
                show_mask: None,
                show_tones: None,
                tones_before_curve: false,
            },
        )
        .unwrap();
    assert_eq!(bytes[32..], want.rgba[..]);
    assert_eq!(header(&bytes).kind, 0);
    // The header went into the frame's spare capacity: no second, grown buffer.
    assert_eq!(bytes.capacity(), bytes.len());
}

#[test]
fn s09_a1_preview_hover() {
    let f = Fx::new("a1-hover");
    let session = f.state.engine.open_linear(synth(64, 48)).unwrap();
    let preset = rawflow_core::presets::load_all()
        .values()
        .next()
        .map(|l| l.preset.id.clone())
        .expect("a bundled preset");
    let req = PreviewHoverReq {
        session,
        request_id: 2,
        doc_json: DOC_EMPTY.into(),
        preset_id: Some(preset.clone()),
        view: None,
    };
    let bytes = preview_hover(&f.state, &*f.ev, req).unwrap();
    let core = Engine::new(false);
    let s2 = core.open_linear(synth(64, 48)).unwrap();
    let want = core
        .hover_doc(s2, 2, &EditDoc::default(), Some(&preset), None)
        .unwrap();
    assert_eq!(bytes[32..], want.rgba[..]);
    assert_eq!(header(&bytes).kind, 1);
}

#[test]
fn s09_a1_preview_histogram() {
    let f = Fx::new("a1-hist");
    let session = f.state.engine.open_linear(synth(64, 48)).unwrap();
    let req = PreviewHistogramReq {
        session,
        doc_json: DOC_EMPTY.into(),
    };
    let got = preview_histogram(&f.state, &*f.ev, req).unwrap();
    let core = Engine::new(false);
    let s2 = core.open_linear(synth(64, 48)).unwrap();
    assert_eq!(got, core.histogram_doc(s2, &EditDoc::default()).unwrap());
}

#[test]
fn s09_a1_app_paths() {
    let f = Fx::new("a1-paths");
    let p = app_paths(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(p.data_dir, rawflow_core::shoot::data_dir());
    assert_eq!(p.cache_dir, rawflow_core::shoot::cache_dir());
    assert_eq!(p.log_dir, p.data_dir.join("logs"));
}

// ---------- Phase 3 commands ----------

const DOC_A: &str = r#"{"v":2,"ops":[{"basic":{"exposure_ev":0.5}}]}"#;
const DOC_B: &str = r#"{"v":2,"ops":[{"basic":{"exposure_ev":1.0}}]}"#;

fn doc(json: &str) -> EditDoc {
    let Loaded::Current(d) = EditDoc::parse(json).unwrap() else {
        panic!("not a current document")
    };
    d
}

fn current(f: &Fx, hash: &str) -> EditDoc {
    match f.lib().state(hash).unwrap().document {
        StateDoc::Current(d) => d,
        other => panic!("not a current document: {other:?}"),
    }
}

/// A photo with two committed edits, A then B.
fn edited(f: &Fx, folder: &str) -> Hash {
    let h = f.photo(folder);
    assert!(f.commit(&h, DOC_A).unwrap());
    assert!(f.commit(&h, DOC_B).unwrap());
    h
}

fn changed_events(f: &Fx) -> Vec<LibraryChanged> {
    f.rec
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::LibraryChanged(c) => Some(c),
            _ => None,
        })
        .collect()
}

fn hash_req(h: &str) -> HashReq {
    HashReq {
        hash: h.to_string(),
    }
}

#[test]
fn s09_a1_library_undo() {
    let f = Fx::new("a1-undo");
    let h = edited(&f, "p");
    let before = changed_events(&f).len();
    assert!(library_undo(&f.state, &*f.ev, hash_req(&h)).unwrap());
    assert_eq!(current(&f, &h), doc(DOC_A));
    assert_eq!(changed_events(&f).len(), before + 1);
    // undone to the start: false, and nothing is sent for that call
    let mut n = 1;
    while library_undo(&f.state, &*f.ev, hash_req(&h)).unwrap() {
        n += 1;
    }
    assert_eq!(changed_events(&f).len(), before + n);
    let e = library_undo(&f.state, &*f.ev, hash_req("0")).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PHOTO_UNKNOWN);
}

#[test]
fn s09_a1_library_redo() {
    let f = Fx::new("a1-redo");
    let h = edited(&f, "p");
    assert!(library_undo(&f.state, &*f.ev, hash_req(&h)).unwrap());
    assert!(library_redo(&f.state, &*f.ev, hash_req(&h)).unwrap());
    assert_eq!(current(&f, &h), doc(DOC_B));
    assert!(!library_redo(&f.state, &*f.ev, hash_req(&h)).unwrap());
}

#[test]
fn s09_a1_library_reset() {
    let f = Fx::new("a1-reset");
    let h = edited(&f, "p");
    assert!(library_reset(&f.state, &*f.ev, hash_req(&h)).unwrap());
    assert_ne!(current(&f, &h), doc(DOC_B));
    assert_eq!(
        changed_events(&f).last().unwrap(),
        &LibraryChanged {
            hashes: vec![h],
            folders: false
        }
    );
}

#[test]
fn s09_a1_library_restore() {
    let f = Fx::new("a1-restore");
    let h = edited(&f, "p");
    let seq = f
        .lib()
        .history(&h)
        .unwrap()
        .into_iter()
        .find(|e| e.document == StateDoc::Current(doc(DOC_A)))
        .unwrap()
        .seq;
    let req = RestoreReq {
        hash: h.clone(),
        seq,
    };
    assert!(library_restore(&f.state, &*f.ev, req).unwrap());
    assert_eq!(current(&f, &h), doc(DOC_A));
    let req = RestoreReq {
        hash: h,
        seq: 99_999,
    };
    let e = library_restore(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_HISTORY_UNKNOWN);
}

#[test]
fn s09_a1_library_snapshot() {
    let f = Fx::new("a1-snapshot");
    let h = edited(&f, "p");
    let req = SnapshotReq {
        hash: h.clone(),
        label: "before the sky".into(),
    };
    library_snapshot(&f.state, &*f.ev, req).unwrap();
    let hist = f.lib().history(&h).unwrap();
    assert!(hist
        .iter()
        .any(|e| e.origin == "snapshot" && e.label.as_deref() == Some("before the sky")));
}

#[test]
fn s09_a1_library_metadata() {
    let f = Fx::new("a1-metadata");
    let png = f.dir("p").join("t.png");
    write_png(&png, 40, 30);
    let got = library_metadata(&f.state, &*f.ev, MetadataReq { path: png.clone() });
    let want = rawflow_core::exif::read(&png);
    match (got, want) {
        (Ok(g), Ok(w)) => assert_eq!(g, w),
        (Err(g), Err(w)) => assert_eq!(g.code.as_str(), w.code()),
        (g, w) => panic!("differ: {g:?} / {w:?}"),
    }
    let req = MetadataReq {
        path: f.root.join("none.ARW"),
    };
    let e = library_metadata(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_FILE_UNREADABLE);
}

#[test]
fn s09_a1_library_details() {
    let f = Fx::new("a1-details");
    let png = f.dir("p").join("t.png");
    write_png(&png, 40, 30);
    let req = DetailsReq {
        path: png.clone(),
        hash: Some("h1".into()),
    };
    let got = library_details(&f.state, &*f.ev, req).unwrap();
    assert_eq!(
        got,
        rawflow_core::details::details(&png, Some("h1")).unwrap()
    );
    assert!(got.important.iter().any(|d| d.label == "Dimensions"));
    let req = DetailsReq {
        path: f.root.join("none.ARW"),
        hash: None,
    };
    let e = library_details(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_FILE_UNREADABLE);
}

#[test]
fn s05_a68_version_commands() {
    let f = Fx::new("a68-versions");
    let h = f.photo("p");
    let one = |slot| VersionReq {
        hash: h.clone(),
        slot,
    };
    let before = f.rec.events().len();
    let r = library_version_add(
        &f.state,
        &*f.ev,
        VersionAddReq {
            hash: h.clone(),
            name: Some("B&W".into()),
        },
    )
    .unwrap();
    let want = Event::LibraryChanged(LibraryChanged {
        hashes: vec![h.clone()],
        folders: false,
    });
    assert_eq!(f.rec.events()[before..], [want]);
    assert_eq!((r.list.open, r.list.versions.len()), (2, 2));
    let now = library_state(&f.state, &*f.ev, hash_req(&h)).unwrap();
    assert_eq!(r.state, Some(now));
    let req = VersionRenameReq {
        hash: h.clone(),
        slot: 1,
        name: "Colour".into(),
    };
    let r = library_version_rename(&f.state, &*f.ev, req).unwrap();
    assert_eq!(
        (r.list.versions[0].name.as_str(), r.state),
        ("Colour", None)
    );
    let r = library_version_switch(&f.state, &*f.ev, one(1)).unwrap();
    assert!(r.list.open == 1 && r.state.is_some());
    let r = library_version_copy_from(&f.state, &*f.ev, one(2)).unwrap();
    assert_eq!(r.state, None, "equal already");
    let r = library_version_duplicate(&f.state, &*f.ev, one(2)).unwrap();
    assert!(r.list.open == 3 && r.state.is_some());
    let r = library_version_delete(&f.state, &*f.ev, one(2)).unwrap();
    assert!(r.list.versions.len() == 2 && r.state.is_none());
    library_version_delete(&f.state, &*f.ev, one(1)).unwrap();
    let e = library_version_delete(&f.state, &*f.ev, one(3)).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_VERSION_LAST);
    let list = library_versions(&f.state, &*f.ev, hash_req(&h)).unwrap();
    assert_eq!((list.open, list.versions.len()), (3, 1));
}

#[test]
fn s09_a1_library_info_get_set() {
    let f = Fx::new("a1-info");
    let h = f.photo("p");
    let info = PhotoInfo {
        title: "T".into(),
        keywords: vec!["a".into()],
        ..PhotoInfo::default()
    };
    let before = f.rec.events().len();
    let req = InfoSetReq {
        hash: h.clone(),
        info: info.clone(),
    };
    library_info_set(&f.state, &*f.ev, req).unwrap();
    let want = Event::LibraryChanged(LibraryChanged {
        hashes: vec![h.clone()],
        folders: false,
    });
    assert_eq!(f.rec.events()[before..], [want]);
    let got = library_info_get(&f.state, &*f.ev, hash_req(&h)).unwrap();
    assert_eq!(got, info);
    let req = InfoSetReq {
        hash: h,
        info: PhotoInfo {
            title: "x".repeat(201),
            ..info
        },
    };
    let e = library_info_set(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_ARG);
}

#[test]
fn s09_a1_library_history() {
    let f = Fx::new("a1-history");
    let h = edited(&f, "p");
    let got = library_history(&f.state, &*f.ev, hash_req(&h)).unwrap();
    assert_eq!(got, f.lib().history(&h).unwrap());
    assert!(got.len() >= 2);
}

#[test]
fn s09_a1_library_undo_batch() {
    let f = Fx::new("a1-undo-batch");
    let h = f.photo("p");
    let item = BatchItem {
        hash: h.clone(),
        doc: doc(DOC_A),
        reason: None,
        expect_cursor: None,
    };
    let done = f
        .lib()
        .commit_batch(&[item], Origin::Paste)
        .unwrap()
        .changed;
    assert_eq!(done.len(), 1);
    let got = library_undo_batch(&f.state, &*f.ev, UndoBatchReq { done }).unwrap();
    assert_eq!(got.changed.len(), 1);
    assert_ne!(current(&f, &h), doc(DOC_A));
    assert_eq!(
        changed_events(&f).last().unwrap().hashes,
        vec![h],
        "library_changed names the photo"
    );
}

#[test]
fn s09_a1_library_migrate_v1_a9_two_progress_events() {
    let f = Fx::new("a1-migrate");
    let job = library_migrate_v1(&f.state, &f.ev, MigrateReq { dry_run: false }).unwrap();
    let done = f.rec.done(job);
    assert_eq!(done.kind, JobKind::Migrate);
    assert_eq!(
        done.result,
        JobResult::Migrate(f.core().migrate_v1(false).unwrap())
    );
    let steps: Vec<(u64, u64)> = f
        .rec
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::JobProgress(p) if p.job == job => Some((p.done, p.total)),
            _ => None,
        })
        .collect();
    assert_eq!(steps, vec![(0, 1), (1, 1)]);
    // nothing imported: no library_changed
    assert!(changed_events(&f).is_empty());
}

/// Records each event with the time it arrived.
#[derive(Default)]
struct Stamped(Mutex<Vec<(Instant, Event)>>);

impl Emit for Stamped {
    fn emit(&self, e: Event) {
        self.0.lock().unwrap().push((Instant::now(), e));
    }
}

#[test]
fn s09_a9_progress_is_at_most_ten_per_second() {
    let f = Fx::new("a9");
    let stamped = Arc::new(Stamped::default());
    let ev: Arc<dyn Emit> = stamped.clone();
    let job = spawn(&f.state, &ev, JobKind::Scan, None, |job| {
        for i in 1..=1000u64 {
            job.progress(Progress {
                done: i,
                total: 1000,
                current: None,
            });
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok((JobResult::Scan(ScanReport::default()), None))
    })
    .unwrap();
    let until = Instant::now() + Duration::from_secs(60);
    while f.state.jobs.running() > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let log = stamped.0.lock().unwrap();
    let times: Vec<Instant> = log
        .iter()
        .filter(|(_, e)| matches!(e, Event::JobProgress(p) if p.job == job))
        .map(|(t, _)| *t)
        .collect();
    assert!(
        times.len() >= 5,
        "a long job still reports: {}",
        times.len()
    );
    for t in &times {
        let n = times
            .iter()
            .filter(|u| **u >= *t && u.duration_since(*t) < Duration::from_secs(1))
            .count();
        assert!(n <= 10, "{n} events within one second");
    }
    // the last step is always sent
    assert!(log
        .iter()
        .any(|(_, e)| matches!(e, Event::JobProgress(p) if p.done == 1000)));
}

fn pending_targets(f: &Fx, n: u8) -> Vec<ItemKey> {
    let dir = f.dir("many");
    (0..n)
        .map(|i| {
            let p = dir.join(format!("IMG_{i:03}.ARW"));
            fake_raw(&p, i + 1);
            ItemKey::Pending(p)
        })
        .collect()
}

fn paste_req(targets: Vec<ItemKey>) -> PasteBatchReq {
    PasteBatchReq {
        source: None,
        doc_json: DOC_A.into(),
        groups: vec![rawflow_core::edit::Group::Light],
        targets,
    }
}

#[test]
fn s09_a1_workflow_paste_batch() {
    let f = Fx::new("a1-paste");
    let (a, b) = (f.photo_seed("a", 1), f.photo_seed("b", 2));
    let targets = vec![ItemKey::Hash(a.clone()), ItemKey::Hash(b.clone())];
    let job = workflow_paste_batch(&f.state, &f.ev, paste_req(targets.clone())).unwrap();
    let done = f.rec.done(job);
    assert_eq!(done.kind, JobKind::PasteBatch);
    let JobResult::PasteBatch(rep) = done.result else {
        panic!("not a paste result")
    };
    assert_eq!(rep.changed.len(), 2, "{rep:?}");
    for h in [&a, &b] {
        let want = rawflow_core::workflow::paste(
            &rawflow_core::edit::EditDoc::default(),
            &doc(DOC_A),
            &[rawflow_core::edit::Group::Light],
        );
        assert_eq!(current(&f, h).ops, want.ops);
    }
    // a document that does not parse starts nothing
    let mut bad = paste_req(targets);
    bad.doc_json = "not json".into();
    let e = workflow_paste_batch(&f.state, &f.ev, bad).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_PARSE);
    assert_eq!(f.state.jobs.running(), 0);
}

#[test]
fn s09_a14_a43_paste_batch_over_pending_files() {
    let f = Fx::new("a14-batch");
    let targets = pending_targets(&f, 50);
    f.add_folder(&f.root.join("many")).unwrap();
    let job = workflow_paste_batch(&f.state, &f.ev, paste_req(targets)).unwrap();
    let done = f.rec.done(job);
    let JobResult::PasteBatch(rep) = done.result else {
        panic!("not a paste result")
    };
    assert_eq!(rep.changed.len(), 50, "all 50 change: {rep:?}");
    assert!(!rep.cancelled);
    // library_changed arrives before job_done of the same job (S09-A14)
    let names: Vec<&str> = f.rec.events().iter().map(Event::name).collect();
    let last_changed = names.iter().rposition(|n| *n == "library_changed").unwrap();
    let job_done = names.iter().rposition(|n| *n == "job_done").unwrap();
    assert!(last_changed < job_done);
    let c = changed_events(&f).pop().unwrap();
    assert_eq!(c.hashes.len(), 50);
    assert!(c.folders, "pending files were hashed");
}

/// Forwards every event to `inner`; a `job_progress` with `done == at` first reports `reached`, then waits
/// for `release`, so the test holds the job at that step.
struct Gate {
    inner: Arc<Rec>,
    at: u64,
    reached: Mutex<std::sync::mpsc::Sender<()>>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Emit for Gate {
    fn emit(&self, e: Event) {
        if matches!(&e, Event::JobProgress(p) if p.done == self.at) {
            self.reached.lock().unwrap().send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
        }
        self.inner.emit(e);
    }
}

#[test]
fn s09_a43_cancel_stops_a_batch_before_its_commit_only() {
    let f = Fx::with_cores("a43", Some(16));
    f.add_folder(&f.dir("many")).unwrap();
    let hashes: Vec<Hash> = (0..50u8)
        .map(|i| {
            let p = f.dir("many").join(format!("IMG_{i:03}.ARW"));
            fake_raw(&p, i + 1);
            f.lib().ensure_hashed(&p).unwrap()
        })
        .collect();
    let keys: Vec<ItemKey> = hashes.iter().cloned().map(ItemKey::Hash).collect();
    let before: Vec<EditDoc> = hashes.iter().map(|h| current(&f, h)).collect();
    // The real command over N = 2 pending files, held at a progress step by a gate on the event sink.
    // Step N−1 (1 of 2): job_cancel answers true and no photo's document changes.
    let pending = vec![
        ItemKey::Pending(f.dir("many").join("NEW_1.ARW")),
        ItemKey::Pending(f.dir("many").join("NEW_2.ARW")),
    ];
    for (i, k) in pending.iter().enumerate() {
        if let ItemKey::Pending(p) = k {
            fake_raw(p, 200 + i as u8);
        }
    }
    let gated = |at: u64| {
        let (reached_tx, reached) = std::sync::mpsc::channel::<()>();
        let (release, release_rx) = std::sync::mpsc::channel::<()>();
        let gate: Arc<dyn Emit> = Arc::new(Gate {
            inner: f.rec.clone(),
            at,
            reached: Mutex::new(reached_tx),
            release: Mutex::new(release_rx),
        });
        (gate, reached, release)
    };
    let (gate, reached, release) = gated(1);
    let job = workflow_paste_batch(&f.state, &gate, paste_req(pending.clone())).unwrap();
    reached.recv().unwrap();
    assert!(job_cancel(&f.state, &*f.ev, JobCancelReq { job }).unwrap());
    release.send(()).unwrap();
    let JobResult::PasteBatch(rep) = f.rec.done(job).result else {
        panic!("not a paste result")
    };
    assert!(rep.cancelled && rep.changed.is_empty(), "{rep:?}");
    let after: Vec<EditDoc> = hashes.iter().map(|h| current(&f, h)).collect();
    assert_eq!(before, after, "no photo's document changed");

    // Step N (2 of 2): only the commit is left, job_cancel answers false and both photos change.
    let (gate, reached, release) = gated(2);
    let job = workflow_paste_batch(&f.state, &gate, paste_req(pending)).unwrap();
    reached.recv().unwrap();
    assert!(!job_cancel(&f.state, &*f.ev, JobCancelReq { job }).unwrap());
    release.send(()).unwrap();
    let JobResult::PasteBatch(rep) = f.rec.done(job).result else {
        panic!("not a paste result")
    };
    assert_eq!(rep.changed.len(), 2, "{rep:?}");
    assert!(!rep.cancelled);

    // Photos that need no hashing have only their commit: not cancellable from the start.
    let job = workflow_paste_batch(&f.state, &f.ev, paste_req(keys)).unwrap();
    let cancelled = job_cancel(&f.state, &*f.ev, JobCancelReq { job }).unwrap();
    assert!(!cancelled);
    f.rec.done(job);
}

#[test]
fn s09_a1_workflow_apply_preset_batch() {
    let f = Fx::new("a1-preset");
    let h = f.photo("p");
    let entry = rawflow_core::presets::list()
        .into_iter()
        .find(|e| e.state == rawflow_core::presets::PresetState::Ok)
        .expect("a bundled preset");
    let req = ApplyPresetBatchReq {
        preset_id: entry.id.clone(),
        targets: vec![ItemKey::Hash(h.clone())],
    };
    let done = f
        .rec
        .done(workflow_apply_preset_batch(&f.state, &f.ev, req).unwrap());
    assert_eq!(done.kind, JobKind::ApplyPresetBatch);
    assert_eq!(current(&f, &h).preset.as_deref(), Some(entry.id.as_str()));
    // an id that is not installed ends the job with the core's code
    let req = ApplyPresetBatchReq {
        preset_id: "nope@1".into(),
        targets: vec![ItemKey::Hash(h)],
    };
    let job = workflow_apply_preset_batch(&f.state, &f.ev, req).unwrap();
    assert_eq!(f.rec.failed(job).error.code, ErrorCode::E_PRESET_MISSING);
}

#[test]
fn s09_a1_workflow_auto_batch_and_auto() {
    let f = Fx::new("a1-auto");
    // a file that cannot be decoded is skipped with its S02 code, not a failed job
    let h = f.photo("p");
    let req = AutoBatchReq {
        targets: vec![ItemKey::Hash(h.clone())],
    };
    let done = f
        .rec
        .done(workflow_auto_batch(&f.state, &f.ev, req).unwrap());
    assert_eq!(done.kind, JobKind::AutoBatch);
    let JobResult::AutoBatch(rep) = done.result else {
        panic!("not an auto result")
    };
    assert_eq!(rep.skipped.len(), 1, "{rep:?}");
    assert!(rep.skipped[0].1.starts_with("E_DECODE"), "{rep:?}");
    // workflow_auto maps both inner errors of the core as the other commands do
    let e = workflow_auto(&f.state, &*f.ev, hash_req(&h)).unwrap_err();
    assert!(e.code.as_str().starts_with("E_DECODE"), "{e:?}");
    let e = workflow_auto(&f.state, &*f.ev, hash_req("0")).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PHOTO_UNKNOWN);
}

/// S04 item 38: a restore runs alone, waits for commands that hold the library, and leaves it open again.
#[test]
fn s04_a79_library_copies_through_the_commands() {
    let f = Fx::new("a79");
    let daily = |f: &Fx| {
        let job = library_copy_daily(&f.state, &f.ev, ()).unwrap();
        let JobResult::LibraryCopyDaily(made) = f.rec.done(job).result else {
            panic!("another job's result");
        };
        made
    };
    assert_eq!(daily(&f), None, "no photo yet");
    let hash = f.photo("p");
    f.rating(&hash, 2).unwrap();
    let copy = daily(&f).unwrap();
    assert_eq!(daily(&f), None, "once a day");
    f.rating(&hash, 5).unwrap();
    let list = library_copies(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(list, std::slice::from_ref(&copy));
    let id = copy.id.clone();
    let req = || LibraryCopyReq { id: id.clone() };
    let plan = library_copy_plan(&f.state, &*f.ev, req()).unwrap();
    assert_eq!((plan.copy, plan.photos_now), (copy.clone(), Some(1)));

    // A running job (held at its first event) keeps the restore from starting, and the restore other jobs.
    let folder = f.add_folder(&f.dir("many")).unwrap();
    for i in 0..3 {
        fake_raw(&f.root.join(format!("many/{i}.ARW")), i + 10);
    }
    let gate = f.rec.lock();
    let scan = f.scan(folder).unwrap();
    let e = library_copy_restore(&f.state, &f.ev, req()).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_JOB_BUSY);
    assert!(e.message.contains("busy with something else"), "{e:?}");
    drop(gate);
    f.rec.done(scan);

    // A command that holds the library for a moment is waited for; jobs are refused meanwhile.
    let held = f.lib();
    let job = library_copy_restore(&f.state, &f.ev, req()).unwrap();
    assert_eq!(
        f.state.jobs.hold_trip(&[]).err().unwrap().code,
        ErrorCode::E_JOB_BUSY
    );
    assert!(!f.state.jobs.cancel(job));
    std::thread::sleep(Duration::from_millis(50));
    drop(held);
    let JobResult::LibraryCopyRestore(done) = f.rec.done(job).result else {
        panic!("another job's result");
    };
    assert_eq!(done.copy, copy);
    assert_eq!(f.state_of(&hash).unwrap().rating, 2);
    let all = Event::LibraryChanged(LibraryChanged {
        hashes: vec![],
        folders: true,
    });
    let events = f.rec.events();
    assert_eq!(events[events.len() - 2], all, "sent before the job's end");

    // One that never lets go: refused, and the library is the same one, still open.
    let held = f.lib();
    let kept = LibraryCopyReq {
        id: done.kept.unwrap(),
    };
    let job = library_copy_restore(&f.state, &f.ev, kept.clone()).unwrap();
    assert_eq!(f.rec.failed(job).error.code, ErrorCode::E_JOB_BUSY);
    assert!(Arc::ptr_eq(&held, &f.lib()));
    drop(held);
    // a refused copy leaves the library open too
    let none = LibraryCopyReq {
        id: "library-2020-01-01".into(),
    };
    let job = library_copy_restore(&f.state, &f.ev, none).unwrap();
    assert_eq!(f.rec.failed(job).error.code, ErrorCode::E_ARG);
    assert_eq!(f.state_of(&hash).unwrap().rating, 2);
    let job = library_copy_restore(&f.state, &f.ev, kept).unwrap();
    f.rec.done(job);
    assert_eq!(f.state_of(&hash).unwrap().rating, 5);
}

#[test]
fn s09_a7_auto_error_maps_both_inner_errors() {
    use rawflow_core::workflow::AutoError;
    let edit: IpcError = AutoError::Edit(EditError::BatchStale).into();
    assert_eq!(edit.code, ErrorCode::E_BATCH_STALE);
    let render: IpcError = AutoError::Render(RenderError::DecodeCorrupt).into();
    assert_eq!(render.code, ErrorCode::E_DECODE_CORRUPT);
    assert!(!render.message.is_empty());
}

#[test]
fn s09_a1_edit_reset_group() {
    let f = Fx::new("a1-reset-group");
    let req = ResetGroupReq {
        doc_json: DOC_A.into(),
        group: rawflow_core::edit::Group::Light,
        section: false,
    };
    let got = edit_reset_group(&f.state, &*f.ev, req).unwrap();
    assert_eq!(
        got,
        rawflow_core::edit::reset_group(&doc(DOC_A), rawflow_core::edit::Group::Light)
    );
    let req = ResetGroupReq {
        doc_json: "not json".into(),
        group: rawflow_core::edit::Group::Light,
        section: false,
    };
    let e = edit_reset_group(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_PARSE);
}

#[test]
fn s09_a1_edit_rotate() {
    let f = Fx::new("a1-rotate");
    let req = RotateReq {
        doc_json: DOC_A.into(),
        quarter_turns: 1,
    };
    let got = edit_rotate(&f.state, &*f.ev, req).unwrap();
    assert_eq!(got, rawflow_core::edit::rotate_by(&doc(DOC_A), 1));
    let req = RotateReq {
        doc_json: "not json".into(),
        quarter_turns: 1,
    };
    let e = edit_rotate(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_PARSE);
}

#[test]
fn s09_a1_edit_flip() {
    let f = Fx::new("a1-flip");
    let req = FlipReq {
        doc_json: DOC_A.into(),
        horizontal: true,
    };
    let got = edit_flip(&f.state, &*f.ev, req).unwrap();
    assert_eq!(got, rawflow_core::edit::flip_by(&doc(DOC_A), true));
    let req = FlipReq {
        doc_json: "not json".into(),
        horizontal: false,
    };
    let e = edit_flip(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_PARSE);
}

#[test]
fn s09_a1_edit_crop_nudge() {
    use rawflow_core::edit::CropHandle;
    let f = Fx::new("a1-crop-nudge");
    let req = CropNudgeReq {
        rect: [0.1, 0.1, 0.5, 0.5],
        handle: CropHandle::Move,
        dx: 0.01,
        dy: -0.02,
        ratio: None,
    };
    let got = edit_crop_nudge(&f.state, &*f.ev, req).unwrap();
    let want = rawflow_core::edit::crop_nudge([0.1, 0.1, 0.5, 0.5], CropHandle::Move, 0.01, -0.02)
        .unwrap();
    assert_eq!(got, want);
    // locked: the core's `crop_nudge_lock`
    let req = CropNudgeReq {
        rect: [0.1, 0.1, 0.5, 0.5],
        handle: CropHandle::BottomRight,
        dx: 0.05,
        dy: 0.0,
        ratio: Some(1.0),
    };
    let got = edit_crop_nudge(&f.state, &*f.ev, req).unwrap();
    let want = rawflow_core::edit::crop_nudge_lock(
        [0.1, 0.1, 0.5, 0.5],
        CropHandle::BottomRight,
        0.05,
        0.0,
        1.0,
    )
    .unwrap();
    assert_eq!(got, want);
    let req = CropNudgeReq {
        rect: [0.5, 0.0, 0.6, 1.0],
        handle: CropHandle::Move,
        dx: 0.01,
        dy: 0.0,
        ratio: None,
    };
    let e = edit_crop_nudge(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_INVALID);
    let req = CropNudgeReq {
        rect: [0.1, 0.1, 0.5, 0.5],
        handle: CropHandle::Move,
        dx: 0.0,
        dy: 0.0,
        ratio: Some(0.01),
    };
    let e = edit_crop_nudge(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_RANGE);
}

#[test]
fn s09_a1_edit_crop_snap() {
    use rawflow_core::edit::CropHandle;
    let f = Fx::new("a1-crop-snap");
    let rect = [0.1, 0.1, 0.5, 0.5];
    let req = CropSnapReq {
        rect,
        handle: CropHandle::Right,
        dx: -0.0275,
        dy: 0.0,
        aspect: 1.6,
        snap: true,
    };
    let got = edit_crop_snap(&f.state, &*f.ev, req).unwrap();
    let want =
        rawflow_core::edit::crop_nudge_snap(rect, CropHandle::Right, -0.0275, 0.0, 1.6, true)
            .unwrap();
    assert_eq!(got, want);
    assert_eq!(got.ratio.as_deref(), Some("3:2"));
    // snap: false is the plain nudge
    let req = CropSnapReq {
        rect,
        handle: CropHandle::Right,
        dx: -0.0275,
        dy: 0.0,
        aspect: 1.6,
        snap: false,
    };
    let got = edit_crop_snap(&f.state, &*f.ev, req).unwrap();
    let plain = rawflow_core::edit::crop_nudge(rect, CropHandle::Right, -0.0275, 0.0).unwrap();
    assert_eq!(got.rect, plain);
    let req = CropSnapReq {
        rect: [0.5, 0.0, 0.6, 1.0],
        handle: CropHandle::Move,
        dx: 0.01,
        dy: 0.0,
        aspect: 1.5,
        snap: true,
    };
    let e = edit_crop_snap(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_INVALID);
}

#[test]
fn s09_a1_edit_crop_fit() {
    let f = Fx::new("a1-crop-fit");
    let rect = [0.1, 0.1, 0.6, 0.6];
    let req = CropFitReq { rect, frac: 1.5 };
    let got = edit_crop_fit(&f.state, &*f.ev, req).unwrap();
    assert_eq!(got, rawflow_core::edit::crop_fit(rect, 1.5).unwrap());
    let req = CropFitReq { rect, frac: 0.01 };
    let e = edit_crop_fit(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_RANGE);
}

#[test]
fn s09_a1_edit_crop_swap() {
    let f = Fx::new("a1-crop-swap");
    let rect = [0.0, 0.0, 1.0, 1.0];
    let req = CropSwapReq {
        rect,
        ratio: "4:5".into(),
        aspect: 1.5,
    };
    let got = edit_crop_swap(&f.state, &*f.ev, req).unwrap();
    assert_eq!(
        got,
        rawflow_core::edit::crop_swap(rect, "4:5", 1.5).unwrap()
    );
    let req = CropSwapReq {
        rect,
        ratio: "nope".into(),
        aspect: 1.5,
    };
    let e = edit_crop_swap(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_INVALID);
}

#[test]
fn s09_a1_preview_crop_frame() {
    let f = Fx::new("a1-crop-frame");
    let session = f.state.engine.open_linear(synth(64, 48)).unwrap();
    let req = PreviewHistogramReq {
        session,
        doc_json: DOC_EMPTY.into(),
    };
    let got = preview_crop_frame(&f.state, &*f.ev, req).unwrap();
    let core = Engine::new(false);
    let s2 = core.open_linear(synth(64, 48)).unwrap();
    assert_eq!(got, core.crop_frame(s2, &EditDoc::default()).unwrap());
    preview_close(&f.state, &*f.ev, PreviewCloseReq { session }).unwrap();
    let req = PreviewHistogramReq {
        session,
        doc_json: DOC_EMPTY.into(),
    };
    let e = preview_crop_frame(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PREVIEW_SESSION);
}

#[test]
fn s09_a1_preview_faces() {
    let f = Fx::new("a1-faces");
    let session = f.state.engine.open_linear(synth(64, 48)).unwrap();
    let req = PreviewHistogramReq {
        session,
        doc_json: DOC_EMPTY.into(),
    };
    let got = preview_faces(&f.state, &*f.ev, req).unwrap();
    assert!(got.is_empty());
    preview_close(&f.state, &*f.ev, PreviewCloseReq { session }).unwrap();
    let req = PreviewHistogramReq {
        session,
        doc_json: DOC_EMPTY.into(),
    };
    let e = preview_faces(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PREVIEW_SESSION);
}

/// S09-A49: the mask commands answer what the core does, and a frame says which masks are not in it.
#[test]
fn s09_a49_mask_commands_and_the_frame_header() {
    use rawflow_core::edit::{local_edit, LocalOp};
    use rawflow_core::local::{Skip, Skipped};
    use rawflow_core::preview::{ExplainView, LocalKind};
    let f = Fx::new("a49");
    let session = f.state.engine.open_linear(synth(300, 200)).unwrap();
    let engine = &f.state.engine;
    let mut d = doc(DOC_A);
    for shape in [LocalKind::Linear, LocalKind::Sky, LocalKind::Radial] {
        let req = LocalNewReq {
            session,
            doc_json: d.to_canonical_json(),
            shape,
        };
        let new = preview_local_new(&f.state, &*f.ev, req).unwrap();
        assert_eq!(new, engine.local_new(session, &d, shape).unwrap());
        let op = LocalOp::AddMask { new };
        let req = LocalReq {
            doc_json: d.to_canonical_json(),
            op: op.clone(),
        };
        let got = edit_local(&f.state, &*f.ev, req).unwrap();
        assert_eq!(got, local_edit(&d, op).unwrap());
        d = got.doc;
    }
    let marks = RetouchMarksReq {
        session,
        doc_json: d.to_canonical_json(),
        uncropped: false,
    };
    let got = preview_local_marks(&f.state, &*f.ev, marks).unwrap();
    assert_eq!(got, engine.local_marks(session, &d, false).unwrap());
    let at = vec![[0.5, 0.5], [1.5, 0.5]];
    let points = LocalPointsReq {
        session,
        doc_json: d.to_canonical_json(),
        at: at.clone(),
        r: 0.1,
        uncropped: false,
    };
    let got = preview_local_points(&f.state, &*f.ev, points).unwrap();
    assert_eq!(
        got,
        engine.local_points(session, &d, &at, 0.1, false).unwrap()
    );
    let full =
        serde_json::json!({ "v": 3, "ops": [{ "local": { "masks": vec![&d.masks()[0]; 8] } }] });
    let req = LocalReq {
        doc_json: full.to_string(),
        op: LocalOp::DuplicateMask { mask: 0 },
    };
    let e = edit_local(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_MASK_LIMIT);
    assert!(e.message.starts_with("A photo can have 8 masks."));

    // A tint shows a mask that does nothing yet; one whose model no build has is named in byte 27.
    let sky = serde_json::json!({ "parts": [{ "shape": { "sky": { "model": "m" } } }], "adjust": { "tint": 9 } });
    let masks = serde_json::json!([d.masks()[0], sky]);
    let text = serde_json::json!({ "v": 3, "ops": [{ "local": { "masks": masks } }] }).to_string();
    let render = |request_id, show_mask| {
        let req = PreviewRenderReq {
            session,
            request_id,
            doc_json: text.clone(),
            view: View {
                zoom: Zoom::Fit,
                center: (0.5, 0.5),
                viewport: (300, 200),
            },
            before: false,
            clip_highlights: false,
            clip_shadows: false,
            dragging: false,
            uncropped: false,
            show_mask,
            show_tones: None,
            tones_before_curve: false,
        };
        preview_render(&f.state, &*f.ev, req).unwrap()
    };
    let (plain, tinted) = (render(1, None), render(2, Some(0)));
    let h = header(&plain);
    assert_eq!((h.embedded, h.pad), (0, 0b10));
    assert_ne!(plain[32..], tinted[32..]);
    let mut frame = engine
        .explain_doc(session, 3, &d, ExplainView::Fit { w: 30, h: 20 })
        .unwrap();
    frame.skipped_masks = vec![
        Skipped {
            mask: 0,
            why: Skip::NoPerson,
        },
        Skipped {
            mask: 7,
            why: Skip::NoModel,
        },
    ];
    let h = header(&frame_bytes(frame));
    assert_eq!((h.embedded, h.pad), (0b10, 0b1000_0001));
}

#[test]
fn s09_a1_edit_curve() {
    use rawflow_core::edit::{CurveChannel, CurveOp};
    let f = Fx::new("a1-curve");
    let op = CurveOp::Insert { x: 0.25, y: 0.4 };
    let req = CurveReq {
        doc_json: DOC_A.into(),
        channel: CurveChannel::Luma,
        op,
    };
    let got = edit_curve(&f.state, &*f.ev, req).unwrap();
    let want = rawflow_core::edit::curve_edit(&doc(DOC_A), CurveChannel::Luma, op).unwrap();
    assert_eq!(got, want);
    let req = CurveReq {
        doc_json: "not json".into(),
        channel: CurveChannel::Luma,
        op,
    };
    let e = edit_curve(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_PARSE);
    let req = CurveReq {
        doc_json: DOC_A.into(),
        channel: CurveChannel::Luma,
        op: CurveOp::Move {
            index: 9,
            x: 0.5,
            y: 0.5,
        },
    };
    let e = edit_curve(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_ARG);
}

#[test]
fn s09_a1_edit_before_doc() {
    let f = Fx::new("a1-before");
    let ask = |json: &str| {
        let req = BeforeDocReq {
            doc_json: json.into(),
        };
        edit_before_doc(&f.state, &*f.ev, req).unwrap()
    };
    assert_eq!(ask(DOC_A), rawflow_core::edit::before_doc(&doc(DOC_A)));
    // a newer or unreadable document gives the implicit document's before, not an error (S05-A42)
    let implicit = rawflow_core::edit::before_doc(&rawflow_core::edit::implicit());
    assert_eq!(ask(r#"{"v":99}"#), implicit);
    assert_eq!(ask("not json"), implicit);
}

#[test]
fn s09_a1_edit_origin_label() {
    let f = Fx::new("a1-label");
    let ask = |origin: &str, label: Option<&str>, preset: Option<&str>| {
        let req = OriginLabelReq {
            origin: origin.into(),
            label: label.map(str::to_string),
            preset_name: preset.map(str::to_string),
            device_name: None,
        };
        edit_origin_label(&f.state, &*f.ev, req).unwrap()
    };
    assert_eq!(
        ask("preset", None, Some("Warm")),
        rawflow_core::edit::origin_label("preset", None, Some("Warm"), None)
    );
    assert_eq!(ask("snapshot", Some("mine"), None), "mine");
}

/// A 400 × 200 image with a grey patch at the centre and a clipped white one at (0.1, 0.75).
fn patch_image() -> Linear {
    let (w, h) = (400usize, 200usize);
    let mut px: Vec<[f32; 3]> = vec![[0.2, 0.2, 0.2]; w * h];
    let mut patch = |cx: usize, cy: usize, c: [f32; 3]| {
        for y in cy - 4..=cy + 4 {
            for x in cx - 4..=cx + 4 {
                px[y * w + x] = c;
            }
        }
    };
    patch(200, 100, [0.3, 0.3, 0.3]);
    patch(40, 150, [0.99, 0.99, 0.99]);
    Linear {
        px,
        w,
        h,
        orientation: 1,
        raw: true,
        knots: None,
        cam: None,
    }
}

#[test]
fn s09_a1_preview_explain() {
    let f = Fx::new("a1-explain");
    let session = f.state.engine.open_linear(synth(64, 48)).unwrap();
    let req = PreviewExplainReq {
        session,
        request_id: 9,
        doc_json: DOC_EMPTY.into(),
        view: rawflow_core::preview::ExplainView::Fit { w: 64, h: 48 },
    };
    let bytes = preview_explain(&f.state, &*f.ev, req).unwrap();
    let h = header(&bytes);
    assert_eq!((h.kind, h.request_id, h.session), (2, 9, session.0));
    let core = Engine::new(false);
    let s2 = core.open_linear(synth(64, 48)).unwrap();
    let want = core
        .explain_doc(
            s2,
            9,
            &EditDoc::default(),
            rawflow_core::preview::ExplainView::Fit { w: 64, h: 48 },
        )
        .unwrap();
    assert_eq!(bytes[32..], want.rgba[..]);
}

#[test]
fn s09_a1_edit_explain_plan() {
    use rawflow_core::edit::HslTab;
    use rawflow_core::preview::ExplainView;
    let f = Fx::new("a1-explain-plan");
    let req = |control: &str| ExplainPlanReq {
        doc_json: DOC_EMPTY.into(),
        control: control.into(),
        tab: HslTab::H,
    };
    let plan = edit_explain_plan(&f.state, &*f.ev, req("basic.exposure_ev")).unwrap();
    assert_eq!(plan.captions, ["-1.5", "1.5"]);
    assert_eq!(plan.view, ExplainView::Fit { w: 480, h: 320 });
    let e = edit_explain_plan(&f.state, &*f.ev, req("auto")).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_ARG);
}

#[test]
fn s09_a1_edit_fine_tune() {
    let f = Fx::new("a1-fine-tune");
    let req = |doc: &str| FineTuneReq {
        doc_json: doc.into(),
    };
    let t = edit_fine_tune(
        &f.state,
        &*f.ev,
        req(r#"{"v":2,"preset":"punchy@1.0.0","ops":[{"basic":{"contrast":5}}]}"#),
    )
    .unwrap();
    assert!(!t.preset_missing);
    let c = t
        .fields
        .iter()
        .find(|x| x.path == "basic.contrast")
        .unwrap();
    assert_eq!((c.base, c.own), (20.0, Some(5.0)));
    assert_eq!(c.shown, c.base + 5.0);
    let t = edit_fine_tune(&f.state, &*f.ev, req(r#"{"v":2,"preset":"nope@1"}"#)).unwrap();
    assert!(t.preset_missing);
    let e = edit_fine_tune(&f.state, &*f.ev, req("not json")).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_DOC_PARSE);
}

#[test]
fn s09_a1_preview_explain_pair() {
    use rawflow_core::edit::HslTab;
    let f = Fx::new("a1-explain-pair");
    let session = f.state.engine.open_linear(synth(64, 48)).unwrap();
    let req = PreviewExplainPairReq {
        session,
        request_id: 9,
        doc_json: DOC_EMPTY.into(),
        control: "basic.exposure_ev".into(),
        tab: HslTab::H,
    };
    let bytes = preview_explain_pair(&f.state, &*f.ev, req).unwrap();
    let h = header(&bytes);
    assert_eq!((h.kind, h.request_id, h.session), (2, 9, session.0));
    let core = Engine::new(false);
    let s2 = core.open_linear(synth(64, 48)).unwrap();
    let want = core
        .explain_pair_doc(s2, 9, &EditDoc::default(), "basic.exposure_ev", HslTab::H)
        .unwrap();
    assert_eq!(want.len(), 2);
    let mut at = 0;
    for w in &want {
        let h = header(&bytes[at..]);
        assert_eq!((h.kind, h.request_id, h.session), (2, 9, session.0));
        assert_eq!(bytes[at + 32..at + 32 + w.rgba.len()], w.rgba[..]);
        at += 32 + w.rgba.len();
    }
    assert_eq!(at, bytes.len());
}

#[test]
fn s09_a1_a36_preview_pick_white() {
    let f = Fx::new("a1-pick");
    let session = f.state.engine.open_linear(patch_image()).unwrap();
    let ask = |u: f32, v: f32| {
        let req = PickWhiteReq {
            session,
            doc_json: DOC_EMPTY.into(),
            u,
            v,
        };
        preview_pick_white(&f.state, &*f.ev, req)
    };
    let gains = ask(0.5, 0.5).unwrap();
    assert!(gains.iter().all(|g| (0.25..=4.0).contains(g)), "{gains:?}");
    let want = f
        .state
        .engine
        .pick_white(session, &EditDoc::default(), 0.5, 0.5);
    assert_eq!(Ok(gains), want.map_err(|e| e.code()));
    // the clipped white patch
    let e = ask(0.1, 0.75).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PICK_UNUSABLE);
}

#[test]
fn s09_a1_auto_reason_parts() {
    let f = Fx::new("a1-reason");
    let reason = "Warm look · people in frame";
    let req = ReasonPartsReq {
        reason: reason.into(),
    };
    let got = auto_reason_parts(&f.state, &*f.ev, req).unwrap();
    assert_eq!(got, rawflow_core::auto::reason_parts(reason));
    assert!(!got.is_empty());
}

#[test]
fn s09_a1_preset_list() {
    let f = Fx::new("a1-presets");
    assert!(rawflow_core::shoot::data_dir().starts_with(&f.root));
    let got = preset_list(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(got, rawflow_core::preset::list(&f.lib()));
    // one row per bundled preset file, and no user row yet
    let files = rawflow_core::presets::preset_files(&rawflow_core::presets::presets_dir()).len();
    assert_eq!(files, 72);
    assert_eq!(got.iter().filter(|e| e.builtin).count(), files);
    assert!(got.iter().all(|e| e.builtin));
    // an installed user preset appears
    let id = installed_id(install(&f, &new_preset_json(&f, "Listed")));
    let got = preset_list(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(got.iter().filter(|e| e.builtin).count(), files);
    let user: Vec<_> = got.iter().filter(|e| !e.builtin).collect();
    assert_eq!(user.len(), 1);
    assert!(user[0].id.starts_with(&id));
    assert_eq!(user[0].name, "Listed");
}

#[test]
fn s09_a1_preset_get_returns_the_json_of_an_installed_or_built_in_preset() {
    let f = Fx::new("a1-preset-get");
    let json = preset_get(
        &f.state,
        &*f.ev,
        PresetIdReq {
            id: "true-natural".into(),
        },
    )
    .unwrap();
    assert_eq!(
        rawflow_core::preset::parse(&json).unwrap().id,
        "true-natural"
    );
    let id = installed_id(install(&f, &new_preset_json(&f, "Fetched")));
    let json = preset_get(
        &f.state,
        &*f.ev,
        PresetIdReq {
            id: format!("{id}@1.0.0"),
        },
    )
    .unwrap();
    assert_eq!(rawflow_core::preset::parse(&json).unwrap().name, "Fetched");
    let e = preset_get(
        &f.state,
        &*f.ev,
        PresetIdReq {
            id: "no-such".into(),
        },
    )
    .unwrap_err();
    assert_eq!(e.code.as_str(), "E_PRESET_UNKNOWN");
}

// ---------- S06 commands: presets, sharing, open_external ----------

/// A new valid preset as JSON text, made by `preset_from_edit` from the implicit document.
fn new_preset_json(f: &Fx, name: &str) -> String {
    let req = PresetFromEditReq {
        source_preset_json: None,
        doc_json: DOC_EMPTY.to_string(),
        name: name.to_string(),
        groups: vec![
            rawflow_core::edit::Group::Light,
            rawflow_core::edit::Group::Colour,
        ],
    };
    preset_from_edit(&f.state, &*f.ev, req).unwrap()
}

fn install(f: &Fx, preset_json: &str) -> InstallOutcome {
    let req = PresetInstallReq {
        preset_json: preset_json.to_string(),
        lut: None,
    };
    preset_install(&f.state, &*f.ev, req).unwrap()
}

fn installed_id(o: InstallOutcome) -> String {
    match o {
        InstallOutcome::Installed { id } | InstallOutcome::AlreadyInstalled { id } => id,
    }
}

fn listed(f: &Fx) -> Vec<rawflow_core::presets::PresetEntry> {
    preset_list(&f.state, &*f.ev, ()).unwrap()
}

fn detail(e: &IpcError, key: &str) -> Option<serde_json::Value> {
    e.detail.as_ref().and_then(|d| d.get(key)).cloned()
}

#[test]
fn s09_a1_preset_install_update_usage_delete_round_trip() {
    let f = Fx::new("a1-roundtrip");
    let before = listed(&f).len();
    let json = new_preset_json(&f, "Round trip");
    let id = installed_id(install(&f, &json));
    // installed once; again is `AlreadyInstalled`
    assert_eq!(
        install(&f, &json),
        InstallOutcome::AlreadyInstalled { id: id.clone() }
    );
    let rows = listed(&f);
    assert_eq!(rows.len(), before + 1);
    let row = rows.iter().find(|e| e.id.starts_with(&id)).unwrap();
    assert_eq!(row.name, "Round trip");
    // update raises the patch number
    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
    v["name"] = json!("Renamed");
    let req = PresetUpdateReq {
        id: id.clone(),
        preset_json: v.to_string(),
    };
    preset_update(&f.state, &*f.ev, req).unwrap();
    let row = listed(&f)
        .into_iter()
        .find(|e| e.id.starts_with(&id))
        .unwrap();
    assert_eq!(row.name, "Renamed");
    assert_ne!(row.version, "1.0.0");
    // usage counts the photos whose document references it
    let usage = |id: &str| {
        library_preset_usage(&f.state, &*f.ev, PresetIdReq { id: id.to_string() }).unwrap()
    };
    assert_eq!(usage(&id), 0);
    let h = f.photo("usage");
    let doc = format!(r#"{{"v":2,"preset":"{id}@{}"}}"#, row.version);
    f.commit(&h, &doc).unwrap();
    assert_eq!(usage(&id), 1);
    // delete
    preset_delete(&f.state, &*f.ev, PresetIdReq { id: id.clone() }).unwrap();
    assert_eq!(listed(&f).len(), before);
    let e = preset_delete(&f.state, &*f.ev, PresetIdReq { id: id.clone() }).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_UNKNOWN);
    assert_eq!(detail(&e, "id"), Some(json!(id)));
    let builtin = listed(&f).into_iter().find(|e| e.builtin).unwrap().id;
    let builtin = builtin.split('@').next().unwrap().to_string();
    let e = preset_delete(&f.state, &*f.ev, PresetIdReq { id: builtin }).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_BUILTIN);
}

#[test]
fn s09_a1_preset_from_edit_and_install_validate_at_the_boundary() {
    let f = Fx::new("a1-validate");
    let core = rawflow_core::preset::from_edit(
        None,
        &rawflow_core::edit::implicit(),
        "Core",
        &[rawflow_core::edit::Group::Light],
        "Me",
    );
    let json = new_preset_json(&f, "Core");
    let got = rawflow_core::preset::parse(&json).unwrap();
    assert_eq!(got.name, core.name);
    assert_eq!(got.attribution.authors, core.attribution.authors);
    let req = PresetInstallReq {
        preset_json: "{\"nope\":".to_string(),
        lut: None,
    };
    let e = preset_install(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_INVALID);
    assert!(detail(&e, "why").is_some());
}

#[test]
fn s09_a1_share_credit_to_code_from_code_and_qr_png() {
    let f = Fx::new("a1-code");
    let json = new_preset_json(&f, "Shared");
    let p = rawflow_core::preset::parse(&json).unwrap();
    let credit = share_credit(
        &f.state,
        &*f.ev,
        PresetJsonReq {
            preset_json: json.clone(),
        },
    )
    .unwrap();
    assert_eq!(credit, rawflow_core::share::credit(&p));
    let code = share_to_code(
        &f.state,
        &*f.ev,
        PresetJsonReq {
            preset_json: json.clone(),
        },
    )
    .unwrap();
    assert!(code.starts_with("RF1."));
    let back = share_from_code(&f.state, &*f.ev, ShareCodeReq { code: code.clone() }).unwrap();
    let back = rawflow_core::preset::parse(&back).unwrap();
    assert!(rawflow_core::preset::same(&p, None, &back, None));
    let e = share_from_code(
        &f.state,
        &*f.ev,
        ShareCodeReq {
            code: "RF1.not-a-code".to_string(),
        },
    )
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::E_SHARE_CORRUPT);
    let png = share_qr_png(&f.state, &*f.ev, QrPngReq { code, px: 256 }).unwrap();
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    let e = share_qr_png(
        &f.state,
        &*f.ev,
        QrPngReq {
            code: "x".to_string(),
            px: 10,
        },
    )
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_INVALID);
}

/// The wire form of the raw command: a PNG answers through the registry as `Raw`.
#[test]
fn s09_a1_share_qr_png_is_raw() {
    let c = registry::commands();
    let q = c.iter().find(|c| c.name == "share_qr_png").unwrap();
    assert_eq!(q.kind, Kind::Raw);
    assert_eq!(q.res, "ArrayBuffer");
}

fn capability() -> serde_json::Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities/default.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn permission_id(p: &serde_json::Value) -> String {
    match p {
        serde_json::Value::String(s) => s.clone(),
        o => o["identifier"].as_str().unwrap().to_string(),
    }
}

fn credit_with(urls: &[(&str, bool)]) -> rawflow_core::share::Credit {
    use rawflow_core::share::{Credit, CreditAuthor, CreditLink};
    Credit {
        name: "N".to_string(),
        description: None,
        authors: vec![CreditAuthor {
            name: "A".to_string(),
            role: None,
            links: urls
                .iter()
                .map(|(u, c)| CreditLink {
                    label: "l".to_string(),
                    url: (*u).to_string(),
                    clickable: *c,
                })
                .collect(),
        }],
        license: None,
        verified: "Not verified".to_string(),
        lineage: vec![],
    }
}

/// S09-A28: the capability file.
#[test]
fn s09_a28_capability_lists_dialog_and_one_scoped_opener_permission() {
    let cap = capability();
    let perms = cap["permissions"].as_array().unwrap();
    let ids: Vec<String> = perms.iter().map(permission_id).collect();
    assert!(ids.iter().any(|i| i.starts_with("dialog:")), "{ids:?}");
    let opener: Vec<&serde_json::Value> = perms
        .iter()
        .filter(|p| permission_id(p).starts_with("opener:"))
        .collect();
    assert_eq!(opener.len(), 1, "{ids:?}");
    assert_eq!(permission_id(opener[0]), "opener:allow-open-url");
    assert_eq!(
        opener[0]["allow"],
        json!([{ "url": "http://*" }, { "url": "https://*" }])
    );
    for i in &ids {
        for bad in ["fs:", "shell:", "http:"] {
            assert!(!i.starts_with(bad), "{i}");
        }
    }
}

/// S09-A28: `open_external` opens a clickable link and nothing else.
#[test]
fn s09_a28_open_external_opens_only_clickable_links() {
    let f = Fx::new("a28-open");
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let rec = seen.clone();
    let fail = Arc::new(AtomicBool::new(false));
    let failing = fail.clone();
    f.state.set_url_opener(move |u| {
        if failing.load(Ordering::SeqCst) {
            return Err("no browser".to_string());
        }
        rec.lock().unwrap().push(u.to_string());
        Ok(())
    });
    let credit = credit_with(&[
        ("https://example.org/a", true),
        ("javascript:alert(1)", false),
        ("file:///etc/passwd", false),
        ("file:///etc/hosts", true), // a lie from the UI: the core checks again
    ]);
    let open = |link: usize| {
        let req = OpenExternalReq {
            credit: credit.clone(),
            author: 0,
            link,
        };
        open_external(&f.state, &*f.ev, req)
    };
    open(0).unwrap();
    assert_eq!(*seen.lock().unwrap(), ["https://example.org/a"]);
    for link in [1, 2, 3, 9] {
        let e = open(link).unwrap_err();
        assert_eq!(e.code, ErrorCode::E_ARG, "link {link}");
    }
    let req = OpenExternalReq {
        credit: credit.clone(),
        author: 5,
        link: 0,
    };
    assert_eq!(
        open_external(&f.state, &*f.ev, req).unwrap_err().code,
        ErrorCode::E_ARG
    );
    assert_eq!(seen.lock().unwrap().len(), 1);
    // an opener that fails is an error, not a silent success
    fail.store(true, Ordering::SeqCst);
    let e = open(0).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_INTERNAL);
    assert!(e.message.contains("could not be opened"), "{}", e.message);
    assert_eq!(seen.lock().unwrap().len(), 1);
}

/// With no opener set, `open_external` is an error and opens nothing.
#[test]
fn s09_a28_open_external_without_an_opener_is_an_error() {
    let f = Fx::new("a28-noopener");
    let req = OpenExternalReq {
        credit: credit_with(&[("https://example.org/a", true)]),
        author: 0,
        link: 0,
    };
    let e = open_external(&f.state, &*f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_INTERNAL);
    assert!(e.message.contains("could not be opened"), "{}", e.message);
}

/// A preset text over the core's limit is refused before it is parsed, as the core refuses a big file.
#[test]
fn s09_a1_preset_json_over_the_size_limit_is_refused() {
    let f = Fx::new("a1-oversize");
    let big = format!(
        "{{\"pad\":\"{}\"}}",
        "x".repeat(rawflow_core::preset::MAX_BYTES)
    );
    let want = rawflow_core::preset::parse(&big).unwrap_err();
    assert_eq!(want.code(), "E_PRESET_INVALID");
    let check = |e: IpcError| {
        assert_eq!(e.code, ErrorCode::E_PRESET_INVALID);
        assert_eq!(detail(&e, "why"), want.detail().get("why").cloned());
    };
    check(
        preset_install(
            &f.state,
            &*f.ev,
            PresetInstallReq {
                preset_json: big.clone(),
                lut: None,
            },
        )
        .unwrap_err(),
    );
    check(
        preset_update(
            &f.state,
            &*f.ev,
            PresetUpdateReq {
                id: "x".into(),
                preset_json: big.clone(),
            },
        )
        .unwrap_err(),
    );
    check(
        share_credit(
            &f.state,
            &*f.ev,
            PresetJsonReq {
                preset_json: big.clone(),
            },
        )
        .unwrap_err(),
    );
    check(
        share_to_code(
            &f.state,
            &*f.ev,
            PresetJsonReq {
                preset_json: big.clone(),
            },
        )
        .unwrap_err(),
    );
    check(
        preset_from_edit(
            &f.state,
            &*f.ev,
            PresetFromEditReq {
                source_preset_json: Some(big),
                doc_json: DOC_EMPTY.to_string(),
                name: "n".to_string(),
                groups: vec![],
            },
        )
        .unwrap_err(),
    );
}

/// S09-A37: import reads and installs nothing.
#[test]
fn s09_a37_share_import_path_installs_nothing() {
    let f = Fx::new("a37-import");
    let root = f.root.clone();
    let json = new_preset_json(&f, "Imported");
    let p = rawflow_core::preset::parse(&json).unwrap();
    let before = listed(&f);
    let file = root.join("in.rfpreset");
    std::fs::write(&file, rawflow_core::share::to_file(&p, None).unwrap()).unwrap();
    let got = share_import_path(&f.state, &*f.ev, SharePathReq { path: file }).unwrap();
    let back = rawflow_core::preset::parse(&got.preset_json).unwrap();
    assert!(rawflow_core::preset::same(&p, None, &back, None));
    assert_eq!(got.credit, rawflow_core::share::credit(&back));
    assert_eq!(got.lut, None);
    // a PNG holding the preset's QR code
    let code = rawflow_core::share::to_code(&p).unwrap();
    let png = share_qr_png(&f.state, &*f.ev, QrPngReq { code, px: 512 }).unwrap();
    let qr = root.join("in.png");
    std::fs::write(&qr, png).unwrap();
    let got = share_import_path(&f.state, &*f.ev, SharePathReq { path: qr }).unwrap();
    let back = rawflow_core::preset::parse(&got.preset_json).unwrap();
    assert!(rawflow_core::preset::same(&p, None, &back, None));
    assert_eq!(listed(&f), before);
    // a file that is neither
    let junk = root.join("junk.txt");
    std::fs::write(&junk, b"hello").unwrap();
    let e = share_import_path(&f.state, &*f.ev, SharePathReq { path: junk }).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_INVALID);
    assert_eq!(listed(&f), before);
}

/// S09-A37: export writes a new path, asks before replacing, never touches an original or the data dir.
#[test]
fn s09_a37_share_export_path_rules() {
    let f = Fx::new("a37-export");
    let root = f.root.clone();
    let id = installed_id(install(&f, &new_preset_json(&f, "Exported")));
    let export = |path: &Path, overwrite: bool| {
        let req = ShareExportReq {
            id: id.clone(),
            path: path.to_path_buf(),
            kind: rawflow_core::share::ExportKind::File,
            overwrite,
        };
        share_export_path(&f.state, &*f.ev, req)
    };
    let target = root.join("out.rfpreset");
    export(&target, false).unwrap();
    let first = std::fs::read(&target).unwrap();
    assert!(!first.is_empty());
    // existing: `exists`, file untouched
    let e = export(&target, false).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_IO);
    assert_eq!(detail(&e, "why"), Some(json!("exists")));
    assert_eq!(std::fs::read(&target).unwrap(), first);
    // overwrite replaces
    std::fs::write(&target, b"old").unwrap();
    export(&target, true).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), first);
    // a QR PNG
    let qr = root.join("out.png");
    let req = ShareExportReq {
        id: id.clone(),
        path: qr.clone(),
        kind: rawflow_core::share::ExportKind::QrPng { px: 256 },
        overwrite: false,
    };
    share_export_path(&f.state, &*f.ev, req).unwrap();
    assert!(std::fs::read(&qr)
        .unwrap()
        .starts_with(&[0x89, b'P', b'N', b'G']));
    // a known original
    f.photo("a37-orig");
    let orig = f.dir("a37-orig").join("a.ARW");
    let before = std::fs::read(&orig).unwrap();
    let e = export(&orig, true).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_IO);
    assert_eq!(detail(&e, "why"), Some(json!("protected")));
    assert_eq!(std::fs::read(&orig).unwrap(), before);
    // a symlink to the original is the original
    let link = root.join("link.arw");
    std::os::unix::fs::symlink(&orig, &link).unwrap();
    let e = export(&link, true).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_IO);
    assert_eq!(detail(&e, "why"), Some(json!("protected")));
    assert_eq!(std::fs::read(&orig).unwrap(), before);
    assert!(std::fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    // a path that does not exist yet, inside the data dir, is refused without overwrite too
    let fresh = rawflow_core::shoot::data_dir().join("fresh.rfpreset");
    let e = export(&fresh, false).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_IO);
    assert_eq!(detail(&e, "why"), Some(json!("protected")));
    assert!(!fresh.exists());
    // a file inside the data dir
    let inside = rawflow_core::shoot::data_dir().join("keep.txt");
    std::fs::create_dir_all(inside.parent().unwrap()).unwrap();
    std::fs::write(&inside, b"mine").unwrap();
    let e = export(&inside, true).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_PRESET_IO);
    assert_eq!(detail(&e, "why"), Some(json!("protected")));
    assert_eq!(std::fs::read(&inside).unwrap(), b"mine");
    // an unknown id
    let req = ShareExportReq {
        id: "nope".to_string(),
        path: root.join("x"),
        kind: rawflow_core::share::ExportKind::File,
        overwrite: false,
    };
    assert_eq!(
        share_export_path(&f.state, &*f.ev, req).unwrap_err().code,
        ErrorCode::E_PRESET_UNKNOWN
    );
}

// ---------- settings (S09 §3.7) ----------

fn set(f: &Fx, key: &str, value: serde_json::Value) -> Result<(), IpcError> {
    let req = SettingsSetReq {
        key: key.to_string(),
        value,
    };
    settings_set(&f.state, &*f.ev, req)
}

fn all_settings(f: &Fx) -> serde_json::Value {
    settings_get(&f.state, &*f.ev, ()).unwrap()
}

#[test]
fn s09_a1_settings_get() {
    let f = Fx::new("a1-settings-get");
    assert_eq!(all_settings(&f), f.lib().settings().unwrap());
}

#[test]
fn s09_a44_settings_defaults_on_a_new_library() {
    let f = Fx::new("a44");
    let s = all_settings(&f);
    assert_eq!(s["theme"], json!("system"));
    assert_eq!(s["learning_mode"], json!(true));
    assert_eq!(s["show_paired_jpegs"], json!(false));
    assert_eq!(s["panel_layout"]["reset_gen"], json!(0));
    for k in ["pinned", "hidden", "promoted"] {
        assert_eq!(s["panel_layout"][k], json!([]), "{k}");
    }
    assert_eq!(s["author_name"], json!("Me"));
}

#[test]
fn s09_a1_settings_set_a23_refusals_and_change() {
    let f = Fx::new("a23");
    let before = all_settings(&f);
    let many = |n: usize| json!((0..n).map(|i| format!("p{i}@1")).collect::<Vec<_>>());
    let big = json!((0..300).map(|_| "x".repeat(300)).collect::<Vec<_>>());
    let twelve = json!(vec!["light"; 12]);
    let export_bad = {
        let bad = ExportSettings {
            quality: 0,
            dest: f.root.clone(),
            ..ExportSettings::default()
        };
        serde_json::to_value(bad).unwrap()
    };
    let refused = [
        ("nope", json!(1)),
        ("show_paired_jpegs", json!("yes")),
        ("favourite_presets", many(301)),
        ("hidden_presets", big),
        ("paste_groups", twelve),
        ("author_name", json!("")),
        ("author_name", json!("a".repeat(81))),
        ("author_name", json!("x\u{202E}y")),
    ];
    for (key, value) in refused {
        let e = set(&f, key, value.clone()).unwrap_err();
        assert_eq!(e.code, ErrorCode::E_ARG, "{key}: {value}");
    }
    let e = set(&f, "export_settings", export_bad).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_EXPORT_SETTING);
    let req = LocalSetReq {
        key: "window".into(),
        value: json!(5),
    };
    assert_eq!(
        local_set(&f.state, &*f.ev, req).unwrap_err().code,
        ErrorCode::E_ARG
    );
    assert_eq!(all_settings(&f), before, "none writes");
    assert!(f.rec.events().is_empty(), "no settings_changed");
    // a valid change sends settings_changed with the key
    set(&f, "author_name", json!("Ana")).unwrap();
    assert_eq!(all_settings(&f)["author_name"], json!("Ana"));
    assert_eq!(
        f.rec.events(),
        vec![Event::SettingsChanged(SettingsChanged {
            keys: vec!["author_name".into()]
        })]
    );
    // the same value again changes nothing and sends nothing
    set(&f, "author_name", json!("Ana")).unwrap();
    assert_eq!(f.rec.events().len(), 1);
}

#[test]
fn s09_a1_a24_local_get_local_set_never_in_settings() {
    let f = Fx::new("a24");
    let window = json!({"x": 1, "y": 2, "w": 1200, "h": 800});
    let usage = json!({"exposure": 3});
    for (key, value) in [("window", &window), ("control_usage", &usage)] {
        let req = LocalSetReq {
            key: key.into(),
            value: value.clone(),
        };
        local_set(&f.state, &*f.ev, req).unwrap();
        let got = local_get(&f.state, &*f.ev, LocalGetReq { key: key.into() }).unwrap();
        assert_eq!(&got, value);
    }
    let s = all_settings(&f);
    assert!(
        s.get("window").is_none() && s.get("control_usage").is_none(),
        "{s}"
    );
    assert!(!s.to_string().contains("control_usage"));
    // unset: null
    let got = local_get(
        &f.state,
        &*f.ev,
        LocalGetReq {
            key: "last_folder".into(),
        },
    )
    .unwrap();
    assert_eq!(got, serde_json::Value::Null);
    let e = local_get(&f.state, &*f.ev, LocalGetReq { key: "zzz".into() }).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_ARG);
}

// ---------- jobs: single flight, pool, quit ----------

/// A job of `kind` that waits until the test sends on the returned channel.
fn held(f: &Fx, kind: JobKind, folder: Option<FolderId>) -> (JobId, std::sync::mpsc::Sender<()>) {
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let (running, is_running) = std::sync::mpsc::channel::<()>();
    let job = spawn(&f.state, &f.ev, kind, folder, move |_| {
        running.send(()).unwrap();
        wait.recv().unwrap();
        Ok((JobResult::EnsureHashed("x".into()), None))
    })
    .unwrap();
    // The body runs only once the job holds a pool slot: wait for it, so a job spawned next can't take
    // this slot first.
    is_running
        .recv_timeout(Duration::from_secs(10))
        .expect("held job never got a slot");
    (job, go)
}

#[test]
fn s09_a40_single_flight_per_kind_and_per_scan_folder() {
    let f = Fx::with_cores("a40", Some(16));
    let (a, b) = (f.dir("a"), f.dir("b"));
    let (id_a, id_b) = (f.add_folder(&a).unwrap(), f.add_folder(&b).unwrap());
    let (j1, go1) = held(&f, JobKind::Scan, Some(id_a));
    let e = f.scan(id_a).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_JOB_BUSY);
    assert_eq!(e.message, "This is already running.");
    // folder b at the same time starts
    let j2 = f.scan(id_b).unwrap();
    f.rec.done(j2);
    // a second export_run while one runs
    let (j3, go3) = held(&f, JobKind::ExportRun, None);
    let plan = ExportPlan {
        settings: ExportSettings {
            dest: f.dir("dest"),
            ..ExportSettings::default()
        },
        items: vec![],
        skipped: vec![],
    };
    let e = export_run(&f.state, &f.ev, ExportRunReq { plan }).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_JOB_BUSY);
    go1.send(()).unwrap();
    go3.send(()).unwrap();
    f.rec.done(j1);
    f.rec.done(j3);
    // nothing but the held jobs and folder b's scan ever existed
    assert_eq!(f.state.jobs.running(), 0);
}

#[test]
fn s09_a13_a_third_job_waits_for_a_slot_while_quick_commands_answer() {
    let f = Fx::with_cores("a13", Some(4));
    assert_eq!(f.state.jobs.threads(), 2, "a 4-core machine: 2 job threads");
    let h = f.photo("p");
    let session = f.state.engine.open_linear(synth(64, 48)).unwrap();
    let (j1, go1) = held(&f, JobKind::Scan, None);
    let (j2, go2) = held(&f, JobKind::ExportRun, None);
    // a third job has no slot and does not start
    let (started, seen) = std::sync::mpsc::channel::<()>();
    let j3 = spawn(&f.state, &f.ev, JobKind::HashPending, None, move |_| {
        started.send(()).unwrap();
        Ok((JobResult::EnsureHashed("x".into()), None))
    })
    .unwrap();
    assert!(seen.recv_timeout(Duration::from_millis(300)).is_err());
    // both slots are taken: the quick commands answer before any job ends
    assert!(f.state_of(&h).is_ok());
    let req = PreviewRenderReq {
        session,
        request_id: 1,
        doc_json: DOC_EMPTY.into(),
        view: view_64(),
        before: false,
        clip_highlights: false,
        clip_shadows: false,
        dragging: false,
        uncropped: false,
        show_mask: None,
        show_tones: None,
        tones_before_curve: false,
    };
    assert!(preview_render(&f.state, &*f.ev, req).is_ok());
    assert_eq!(f.state.jobs.running(), 3);
    go1.send(()).unwrap();
    go2.send(()).unwrap();
    f.rec.done(j1);
    f.rec.done(j2);
    f.rec.done(j3);
    assert!(
        seen.try_recv().is_ok(),
        "the third job ran once a slot was free"
    );
}

/// S09-A46 (§2 item 5): commands run as the registry's wrappers run them, spawned on the async runtime
/// through `blocking`. With 4 × cores `library_thumbnail` calls parked on the decode gate (its one
/// background permit held here), all of them have started and `preview_backend` answers in under 50 ms.
/// (The wrappers themselves need a window's `AppHandle`; this drives the same helper with the real
/// command functions.)
#[test]
fn s09_a46_parked_thumbnails_do_not_block_preview_backend() {
    use rawflow_app::error::blocking;
    use tauri::async_runtime;
    struct Permits;
    impl Drop for Permits {
        fn drop(&mut self) {
            rawflow_core::mem::set_decode_permits(rawflow_core::mem::limits().background + 1);
        }
    }
    let f = Fx::new("a46");
    let n = 4 * std::thread::available_parallelism().map_or(4, |c| c.get());
    let dir = f.dir("photos");
    // one background permit in all, held by this thread: every thumbnail decode waits for it
    rawflow_core::mem::set_decode_permits(2);
    let _restore = Permits;
    let held = rawflow_core::mem::acquire(rawflow_core::mem::Class::Background);
    let started = Arc::new(AtomicU32::new(0));
    let parked: Vec<_> = (0..n)
        .map(|i| {
            let png = dir.join(format!("t{i}.png"));
            write_png(&png, 32, 24);
            let (state, ev, started) = (f.state.clone(), f.ev.clone(), started.clone());
            async_runtime::spawn(blocking(move || {
                started.fetch_add(1, Ordering::SeqCst);
                let req = ThumbnailReq {
                    key: ItemKey::Pending(png),
                    kind: ThumbKind::Base,
                };
                library_thumbnail(&state, &*ev, req)
            }))
        })
        .collect();
    let until = Instant::now() + Duration::from_secs(10);
    while (started.load(Ordering::SeqCst) as usize) < n && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        started.load(Ordering::SeqCst) as usize,
        n,
        "every call started"
    );
    let (state, ev) = (f.state.clone(), f.ev.clone());
    let t = Instant::now();
    let (tx, rx) = std::sync::mpsc::channel();
    async_runtime::spawn(async move {
        let _ = tx.send(blocking(move || preview_backend(&state, &*ev, ())).await);
    });
    let backend = rx.recv_timeout(Duration::from_secs(10)).expect("an answer");
    let took = t.elapsed();
    assert_eq!(backend.unwrap(), Engine::new(false).backend());
    assert!(
        took < Duration::from_millis(50),
        "preview_backend took {took:?}"
    );
    drop(held);
    for p in parked {
        assert!(async_runtime::block_on(p).unwrap().is_ok());
    }
}

#[test]
fn s09_a42_wind_down_cancels_and_waits_up_to_the_limit() {
    let f = Fx::with_cores("a42", Some(16));
    // a job that stops between items once its cancel flag is set
    let job = spawn(&f.state, &f.ev, JobKind::Scan, None, |job| {
        while !job.cancel.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok((JobResult::Scan(ScanReport::default()), None))
    })
    .unwrap();
    assert!(rawflow_app::wind_down(
        &f.state.jobs,
        Duration::from_secs(10)
    ));
    f.rec.done(job);
    // once quitting, no job starts
    let e = f.scan(1).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_JOB_BUSY);
    assert_eq!(f.state.jobs.running(), 0);

    // a job that does not stop is abandoned after the limit
    drop(f); // one fixture at a time: it holds the environment lock
    let f = Fx::with_cores("a42b", Some(16));
    let (j2, go) = held(&f, JobKind::ExportRun, None);
    assert!(!rawflow_app::wind_down(
        &f.state.jobs,
        Duration::from_millis(100)
    ));
    go.send(()).unwrap();
    f.rec.done(j2);
    // the quit path starts once: the first caller wins
    assert!(!f.state.jobs.start_quit());
}

#[test]
fn s09_a15_photo_hashed_carries_each_files_hash() {
    let f = Fx::new("a15");
    let photos = f.dir("photos");
    let paths: Vec<PathBuf> = (0..3u8)
        .map(|i| {
            let p = photos.join(format!("IMG_{i}.ARW"));
            fake_raw(&p, i + 7);
            p
        })
        .collect();
    let id = f.add_folder(&photos).unwrap();
    f.rec.done(f.scan(id).unwrap());
    f.rec.done(f.hash_pending(10));
    let core = f.core();
    core.add_folder(&photos).unwrap();
    let mut want: Vec<(PathBuf, Hash)> = paths
        .iter()
        .map(|p| (p.clone(), core.ensure_hashed(p).unwrap()))
        .collect();
    let mut got: Vec<(PathBuf, Hash)> = f
        .rec
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::PhotoHashed(p) => Some((p.path, p.hash)),
            _ => None,
        })
        .collect();
    want.sort();
    got.sort();
    assert_eq!(got, want);
}

#[test]
fn s09_a14_library_changed_follows_a_change_only() {
    let f = Fx::new("a14");
    let h = f.photo("p");
    assert!(f.commit(&h, DOC_A).unwrap());
    assert_eq!(
        changed_events(&f),
        vec![LibraryChanged {
            hashes: vec![h.clone()],
            folders: false
        }]
    );
    assert!(!f.commit(&h, DOC_A).unwrap(), "the same document again");
    assert_eq!(
        changed_events(&f).len(),
        1,
        "a call that wrote nothing sends none"
    );
    f.add_folder(&f.dir("more")).unwrap();
    assert!(changed_events(&f).last().unwrap().folders);
}

#[test]
fn s09_a38_folders_in_path_order_with_counts_and_offline() {
    let f = Fx::new("a38");
    let (a, b) = (f.dir("a"), f.dir("b"));
    fake_raw(&a.join("one.ARW"), 1);
    fake_raw(&a.join("two.ARW"), 2);
    let id_b = f.add_folder(&b).unwrap();
    let id_a = f.add_folder(&a).unwrap();
    f.rec.done(f.scan(id_a).unwrap());
    let got = library_folders(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(
        got.iter().map(|x| x.path.clone()).collect::<Vec<_>>(),
        vec![a.clone(), b.clone()]
    );
    assert_eq!(
        (got[0].id, got[0].pending, got[0].offline),
        (id_a, 2, false)
    );
    assert_eq!((got[1].id, got[1].pending), (id_b, 0));
    std::fs::remove_dir_all(&b).unwrap();
    let got = library_folders(&f.state, &*f.ev, ()).unwrap();
    assert!(!got[0].offline && got[1].offline);
}

// ---------- start-up without a library (S09 §2 item 8) ----------

fn bytes_of(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap()
}

#[test]
fn s09_a19_a20_a26_open_errors_reach_every_library_command() {
    let root = tmp("a19");
    let (data, cache) = (root.join("data"), root.join("cache"));
    // random bytes in library.db: S01's E_LIBRARY_IO, and nothing written
    std::fs::create_dir_all(&data).unwrap();
    let db = data.join("library.db");
    let noise: Vec<u8> = (0..4096u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    std::fs::write(&db, &noise).unwrap();
    let (d, c) = (data.clone(), cache.clone());
    let state = Arc::new(AppState::with_opener(
        move || Library::open_in(&d, &c),
        Engine::new(false),
    ));
    let rec: Arc<dyn Emit> = Arc::new(Rec::default());
    let e = library_folders(&state, &*rec, ()).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_LIBRARY_IO, "{e:?}");
    assert!(!e.message.is_empty());
    for e in [
        library_query(&state, &*rec, Query::default()).unwrap_err(),
        library_state(&state, &*rec, hash_req("0")).unwrap_err(),
        library_migrate_v1(&state, &rec, MigrateReq { dry_run: false }).unwrap_err(),
    ] {
        assert_eq!(e.code, ErrorCode::E_LIBRARY_IO);
    }
    assert_eq!(bytes_of(&db), noise, "nothing written");
    assert_eq!(state.jobs.running(), 0, "a failed open starts no job");
}

#[test]
fn s09_a19_a20_a26_newer_library_is_not_retried_busy_is() {
    use std::sync::atomic::AtomicUsize;
    let root = tmp("a19b");
    let calls = Arc::new(AtomicUsize::new(0));
    let busy = Arc::new(AtomicBool::new(true));
    let newer = Arc::new(AtomicBool::new(false));
    let (c, b, n, dirs) = (calls.clone(), busy.clone(), newer.clone(), root.clone());
    let open = move || {
        c.fetch_add(1, Ordering::SeqCst);
        if n.load(Ordering::SeqCst) {
            return Err(EditError::LibraryNewer { version: 2 });
        }
        if b.load(Ordering::SeqCst) {
            return Err(EditError::LibraryBusy);
        }
        Library::open_in(&dirs.join("data"), &dirs.join("cache"))
    };
    let state = AppState::with_opener(open, Engine::new(false));
    let rec = Rec::default();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    // busy: S01's text; the next command tries again (the UI's Retry is library_folders)
    let e = library_folders(&state, &rec, ()).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_LIBRARY_BUSY);
    assert_eq!(e.message, EditError::LibraryBusy.to_string());
    let req = CommitReq {
        hash: "0".into(),
        doc_json: DOC_A.into(),
        origin: Origin::Edit,
        reason: None,
    };
    let e = library_commit(&state, &rec, req.clone()).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_LIBRARY_BUSY, "S09-A26 command half");
    assert!(rec.events().is_empty());
    let tries = calls.load(Ordering::SeqCst);
    assert_eq!(tries, 3);
    // the lock is released: the next command opens the library
    busy.store(false, Ordering::SeqCst);
    assert!(library_folders(&state, &rec, ()).unwrap().is_empty());
    let after = calls.load(Ordering::SeqCst);
    assert!(library_folders(&state, &rec, ()).is_ok());
    assert_eq!(
        calls.load(Ordering::SeqCst),
        after,
        "open: not opened again"
    );

    // a newer library: S01's text, and never tried again
    let state = AppState::with_opener(
        {
            newer.store(true, Ordering::SeqCst);
            let calls = calls.clone();
            let n = newer.clone();
            move || {
                calls.fetch_add(1, Ordering::SeqCst);
                if n.load(Ordering::SeqCst) {
                    Err(EditError::LibraryNewer { version: 2 })
                } else {
                    Err(EditError::LibraryBusy)
                }
            }
        },
        Engine::new(false),
    );
    let before = calls.load(Ordering::SeqCst);
    for _ in 0..3 {
        let e = library_folders(&state, &rec, ()).unwrap_err();
        assert_eq!(e.code, ErrorCode::E_LIBRARY_NEWER);
        assert_eq!(
            e.message,
            EditError::LibraryNewer { version: 2 }.to_string()
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), before, "not retried");
}

#[test]
fn s09_a12_a_busy_library_is_the_commands_own_error_with_no_job() {
    let rec = Arc::new(Rec::default());
    let ev: Arc<dyn Emit> = rec.clone();
    let state = Arc::new(AppState::with_opener(
        || Err(EditError::LibraryBusy),
        Engine::new(false),
    ));
    let e = library_migrate_v1(&state, &ev, MigrateReq { dry_run: false }).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_LIBRARY_BUSY);
    assert_eq!(state.jobs.running(), 0, "no JobId, nothing in the table");
    assert!(rec.events().is_empty(), "no job event");
}

#[test]
fn s09_a12_an_export_to_a_busy_destination_is_the_commands_own_error_with_no_job() {
    let f = Fx::new("a12-export");
    let dest = f.dir("dest");
    // another run holds the destination's lock
    let held = export::lock_dest(&dest).unwrap();
    let plan = ExportPlan {
        settings: ExportSettings {
            dest: dest.clone(),
            ..ExportSettings::default()
        },
        items: vec![],
        skipped: vec![],
    };
    let e = export_run(&f.state, &f.ev, ExportRunReq { plan: plan.clone() }).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_EXPORT_BUSY);
    assert_eq!(f.state.jobs.running(), 0, "no JobId, nothing in the table");
    assert!(f.rec.events().is_empty(), "no job event");
    // once released, the same run starts a job
    drop(held);
    let job = export_run(&f.state, &f.ev, ExportRunReq { plan }).unwrap();
    assert_eq!(f.rec.done(job).kind, JobKind::ExportRun);
}

// ---------- logging (S09 §2 item 12) ----------

use rawflow_app::log as applog;

#[test]
fn s09_a32_eleven_mib_leaves_five_files_of_at_most_two_mib() {
    let dir = tmp("a32");
    let path = dir.join("logs").join("rawflow.log");
    let mut w = applog::RotatingFile::new(path.clone(), applog::MAX_BYTES, applog::KEEP);
    let line = format!("1700000000 ERROR E_ARG library_state {}", "x".repeat(70));
    let lines = 11 * 1024 * 1024 / (line.len() + 1);
    for _ in 0..lines {
        w.write_line(&line).unwrap();
    }
    let mut names: Vec<String> = std::fs::read_dir(dir.join("logs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "rawflow.log",
            "rawflow.log.1",
            "rawflow.log.2",
            "rawflow.log.3",
            "rawflow.log.4"
        ]
    );
    for n in &names {
        let len = std::fs::metadata(dir.join("logs").join(n)).unwrap().len();
        assert!(len <= applog::MAX_BYTES, "{n}: {len}");
    }
}

#[test]
fn s09_a33_the_log_holds_the_file_name_and_code_not_the_folders() {
    let e: IpcError = EditError::FileUnreadable {
        path: "/Users/a/Photos/Trip/IMG_1.ARW".into(),
        cause: "cannot read /Users/a/Photos/Trip/IMG_1.ARW: denied".into(),
    }
    .into();
    let line = applog::error_line("library_ensure_hashed", &e);
    assert!(line.contains("IMG_1.ARW"), "{line}");
    assert!(line.contains("E_FILE_UNREADABLE"), "{line}");
    assert!(!line.contains("/Users/a/Photos"), "{line}");
    // through the writer, as the logger does
    let dir = tmp("a33");
    let path = dir.join("rawflow.log");
    let mut w = applog::RotatingFile::new(path.clone(), applog::MAX_BYTES, applog::KEEP);
    w.write_line(&line).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("IMG_1.ARW") && !text.contains("/Users/a/Photos"));
    assert_eq!(
        applog::last_component("/Users/a/Photos/Trip/IMG_1.ARW"),
        "IMG_1.ARW"
    );
    assert_eq!(
        applog::scrub("see /a/b/c.txt, and (/x/y)"),
        "see c.txt, and (y)"
    );
}

#[test]
fn s09_a33_paths_with_spaces_key_values_urls_and_third_party_records() {
    // an added folder whose name holds a space: replaced before the text is split into words
    applog::add_root(Path::new("/Users/a/My Photos"));
    let s = applog::scrub("cannot read /Users/a/My Photos/Trip/IMG_1.ARW now");
    assert!(!s.contains("My Photos") && !s.contains("/Users/a"), "{s}");
    assert!(s.contains("IMG_1.ARW"), "{s}");
    assert_eq!(applog::scrub("opened /Users/a/My Photos"), "opened …");
    // key=/path and file:///path
    assert_eq!(applog::scrub("path=/Users/b/x/IMG_2.ARW"), "path=IMG_2.ARW");
    assert_eq!(
        applog::scrub("see file:///Users/b/x/IMG_3.ARW"),
        "see file:IMG_3.ARW"
    );
    // the home folder, wherever it is, never reaches the log
    if let Some(home) = std::env::var_os("HOME") {
        applog::add_default_roots();
        let h = home.to_string_lossy().into_owned();
        let s = applog::scrub(&format!("x {h}/Pictures/a b/IMG_4.ARW y"));
        assert!(!s.contains(&h) && s.contains("IMG_4.ARW"), "{s}");
    }
    // a record from any crate, through the installed logger, is scrubbed
    let dir = tmp("a33-logger");
    applog::init(&dir);
    ::log::error!("third party: failed on /Users/z/q/secret.ARW");
    let text = std::fs::read_to_string(dir.join("rawflow.log")).unwrap();
    assert!(text.contains("secret.ARW"), "{text}");
    assert!(!text.contains("/Users/z/q"), "{text}");
}

// ---------- native menu (S10 §2.5, test S10-A37) ----------

/// The accelerator strings of `keys.json` use only what Tauri's parser takes: `CmdOrCtrl`, `Shift`,
/// `Alt`, then one key. Parsing with muda itself needs a window system (and `muda` is not a
/// dependency of this crate), so this checks the grammar and the one known trap, `Plus`.
#[test]
fn s10_a37_accelerator_strings_use_the_parser_grammar() {
    let rows = rawflow_app::menu::rows().unwrap();
    let menus = rawflow_app::menu::layout(&rows);
    let registered: Vec<String> = menus
        .iter()
        .flat_map(|m| &m.items)
        .filter_map(|i| i.accelerator.clone())
        .collect();
    assert!(!registered.is_empty());
    {
        for a in registered {
            let parts: Vec<&str> = a.split('+').collect();
            let (key, mods) = parts.split_last().unwrap();
            assert!(!a.contains("Plus"), "{a}");
            assert!(
                mods.iter()
                    .all(|m| ["CmdOrCtrl", "Shift", "Alt"].contains(m)),
                "{a}"
            );
            let one = key.chars().count() == 1 && !key.contains('+');
            let named = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].contains(key);
            assert!(one || named, "{a}");
        }
    }
    assert_eq!(rawflow_app::menu::accelerator_of("Cmd+Plus"), "CmdOrCtrl+=");
}

#[test]
fn s10_a37_every_key_row_is_one_menu_item_with_no_forbidden_or_repeated_key() {
    let rows = rawflow_app::menu::rows().unwrap();
    let menus = rawflow_app::menu::layout(&rows);
    let items: Vec<_> = menus.iter().flat_map(|m| &m.items).collect();
    assert_eq!(items.len(), rows.len(), "one item per row");
    for r in &rows {
        let item = items.iter().find(|i| i.action == r.action).unwrap();
        let menu = menus.iter().find(|m| m.items.contains(item)).unwrap();
        assert_eq!(menu.name, r.menu);
        // a bare-key row, and a row on a key the standard Edit items own (Undo, Redo, Copy, Paste,
        // Select all), shows its keys in the text and registers nothing
        let responder =
            ["Cmd+Z", "Shift+Cmd+Z", "Cmd+C", "Cmd+V", "Cmd+A"].contains(&r.keys[0].as_str());
        assert_eq!(
            item.accelerator.is_some(),
            r.accelerator && !responder,
            "{}",
            r.action
        );
        if item.accelerator.is_none() {
            assert!(item.text.contains(&r.keys[0]), "{}", r.action);
        }
    }
    let mut accelerators = std::collections::HashSet::new();
    for i in &items {
        if let Some(a) = &i.accelerator {
            assert!(accelerators.insert(a.clone()), "{a} registered twice");
        }
    }
    // the app menu holds Settings…
    let app = menus.iter().find(|m| m.name == "rawflow").unwrap();
    assert!(app.items.iter().any(|i| i.text == "Settings…"));
    let mut seen = std::collections::HashSet::new();
    for r in &rows {
        for k in &r.keys {
            assert!(seen.insert(k.clone()), "{k} appears twice");
            for bad in ["Cmd+Q", "Cmd+W", "Cmd+H", "Cmd+M", "Cmd+Tab", "Cmd+Space"] {
                assert_ne!(k, bad, "{} uses {bad}", r.action);
            }
        }
    }
}
