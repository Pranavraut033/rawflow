// SPDX-License-Identifier: GPL-3.0-or-later
//! S09 acceptance cases A6 and A21 through the command layer, with the core's failpoints (S11 §2.2).
//! Run alone and single-threaded: `--features failpoints --test fp_commands -- --test-threads=1`.
#![cfg(feature = "failpoints")]

#[path = "../../../crates/core/tests/common/temp.rs"]
mod temp;

use rawflow_app::commands::*;
use rawflow_app::error::{guard, ErrorCode};
use rawflow_app::jobs::*;
use rawflow_core::failpoint::{self, Action, Guard};
use rawflow_core::library::{Library, Origin};
use rawflow_core::preview::Engine;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("rawflow-fp-{}-{n}-{tag}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    temp::remove_at_end(&p);
    p.canonicalize().unwrap()
}

#[derive(Default)]
struct Rec {
    log: Mutex<Vec<Event>>,
    cv: Condvar,
}

impl Emit for Rec {
    fn emit(&self, e: Event) {
        self.log.lock().unwrap().push(e);
        self.cv.notify_all();
    }
}

impl Rec {
    /// The `job_failed` of job `id`; no end within 60 s fails the test.
    fn failed(&self, id: JobId) -> JobFailed {
        let until = Instant::now() + Duration::from_secs(60);
        let mut g = self.log.lock().unwrap();
        loop {
            for e in g.iter() {
                match e {
                    Event::JobFailed(f) if f.job == id => return f.clone(),
                    Event::JobDone(d) if d.job == id => {
                        panic!("the job was expected to fail: {d:?}")
                    }
                    _ => {}
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "job {id:?} did not end");
            g = self.cv.wait_timeout(g, left).unwrap().0;
        }
    }
}

struct Fx {
    state: Arc<AppState>,
    rec: Arc<Rec>,
    ev: Arc<dyn Emit>,
    root: PathBuf,
}

impl Fx {
    fn new(tag: &str) -> Fx {
        let root = tmp(tag);
        let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
        let rec = Arc::new(Rec::default());
        Fx {
            state: Arc::new(AppState::new(lib, Engine::new(false))),
            ev: rec.clone(),
            rec,
            root,
        }
    }

    /// One hashed photo in its own folder.
    fn photo(&self) -> String {
        let dir = self.root.join("photos");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.ARW"), [1u8; 64]).unwrap();
        let lib = self.state.library().unwrap();
        lib.add_folder(&dir).unwrap();
        lib.ensure_hashed(&dir.join("a.ARW")).unwrap()
    }
}

fn state_ok(f: &Fx, hash: &str) {
    let req = HashReq {
        hash: hash.to_string(),
    };
    library_state(&f.state, &*f.ev, req).unwrap();
}

/// A command made to panic returns E_INTERNAL; the transaction is rolled back and later commands answer.
#[test]
fn s09_a6_a_panicking_command_is_internal_and_the_next_command_works() {
    let _g = Guard::new();
    let f = Fx::new("a6-command");
    let h = f.photo();
    failpoint::set("commit.in_tx", Action::Panic);
    let req = CommitReq {
        hash: h.clone(),
        doc_json: r#"{"v":2,"ops":[{"basic":{"exposure_ev":0.5}}]}"#.into(),
        origin: Origin::Edit,
        reason: None,
    };
    let e = guard(|| library_commit(&f.state, &*f.ev, req.clone())).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_INTERNAL);
    assert_eq!(e.message, "Something went wrong. Please try again.");
    failpoint::clear();
    state_ok(&f, &h);
    // the transaction rolled back, so the same commit now writes
    assert!(library_commit(&f.state, &*f.ev, req).unwrap());
}

/// A `library_scan` job made to panic ends with `job_failed` E_INTERNAL; the table is empty and commands answer.
#[test]
fn s09_a6_a_panicking_scan_job_is_job_failed_internal() {
    let _g = Guard::new();
    let f = Fx::new("a6-job");
    let h = f.photo();
    let id = f.state.library().unwrap().folders().unwrap()[0].id;
    failpoint::set("scan.after_row", Action::Panic);
    let req = ScanReq {
        folder: id,
        show_paired_jpegs: false,
    };
    let job = library_scan(&f.state, &f.ev, req).unwrap();
    let failed = f.rec.failed(job);
    assert_eq!(failed.kind, JobKind::Scan);
    assert_eq!(failed.error.code, ErrorCode::E_INTERNAL);
    assert_eq!(f.state.jobs.running(), 0);
    failpoint::clear();
    state_ok(&f, &h);
}

/// Command half of S09-A21: `library_migrate_v1` that fails with `E_LIBRARY_IO` ends with `job_failed`
/// carrying that code, after its 0 of 1 progress event. The core's migrate failpoints cannot return an
/// error, so the failure is a file where the library's `tmp` folder belongs (`io_err` in `migrate::run`).
#[test]
fn s09_a21_migrate_that_fails_is_job_failed_with_library_io() {
    let _g = Guard::new();
    let f = Fx::new("a21");
    std::fs::write(f.root.join("data").join("tmp"), b"in the way").unwrap();
    let job = library_migrate_v1(&f.state, &f.ev, MigrateReq { dry_run: false }).unwrap();
    let failed = f.rec.failed(job);
    assert_eq!(failed.kind, JobKind::Migrate);
    assert_eq!(failed.error.code, ErrorCode::E_LIBRARY_IO, "{failed:?}");
    assert!(!failed.error.message.is_empty());
    assert_eq!(f.state.jobs.running(), 0);
}
