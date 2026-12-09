// SPDX-License-Identifier: GPL-3.0-or-later
//! S09 §3.1 v1 (Phase 4) card commands, with S09-A1 (one test per command), A3 and A40 for them.
//! A fake card is a temp folder; the data and cache dirs point at a fresh temp root before the first call
//! (and `RCLONE_CONFIG` at an empty file), so no real shoot, card or rclone remote is ever touched. Backups
//! go to a local temp folder only. Every test holds `ENV`, since the environment is the process's.

use rawflow_app::card::*;
use rawflow_app::commands::*;
use rawflow_app::error::ErrorCode;
use rawflow_app::jobs::*;
use rawflow_core::library::{Item, ItemKey, Library, Query};
use rawflow_core::preview::Engine;
use rawflow_core::shoot;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

static ENV: Mutex<()> = Mutex::new(());

/// A fresh temp root with the data and cache dirs pointed at it; holds the env lock.
struct Env {
    root: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

fn env(name: &str) -> Env {
    let guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!("rawflow-appcard-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // our own temp dir from an earlier run
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("empty.conf"), b"").unwrap();
    // SAFETY: every test in this binary holds ENV while it touches the environment.
    unsafe {
        std::env::set_var("RCLONE_CONFIG", root.join("empty.conf"));
        std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
        std::env::set_var("RAWFLOW_CACHE_DIR", root.join("cache"));
        std::env::set_var(
            "RAWFLOW_PRESETS_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"),
        );
        std::env::remove_var("RAWFLOW_RCLONE");
    }
    assert!(shoot::data_dir().starts_with(&root));
    assert!(shoot::cache_dir().starts_with(&root));
    Env {
        root: root.canonicalize().unwrap(),
        _guard: guard,
    }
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
    fn events(&self) -> Vec<Event> {
        self.log.lock().unwrap().clone()
    }

    /// The end of job `id`; no end within 120 s fails the test.
    fn end(&self, id: JobId) -> Result<JobDone, JobFailed> {
        let until = Instant::now() + Duration::from_secs(120);
        let mut g = self.log.lock().unwrap();
        loop {
            for e in g.iter() {
                match e {
                    Event::JobDone(d) if d.job == id => return Ok(d.clone()),
                    Event::JobFailed(f) if f.job == id => return Err(f.clone()),
                    _ => {}
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "job {id:?} did not end");
            g = self.cv.wait_timeout(g, left).unwrap().0;
        }
    }

    fn done(&self, id: JobId) -> JobResult {
        self.end(id)
            .unwrap_or_else(|f| panic!("job failed: {f:?}"))
            .result
    }

    fn failed(&self, id: JobId) -> JobFailed {
        self.end(id).expect_err("the job was expected to fail")
    }
}

struct Fx {
    e: Env,
    state: Arc<AppState>,
    rec: Arc<Rec>,
    ev: Arc<dyn Emit>,
}

impl Fx {
    fn new(name: &str) -> Fx {
        let e = env(name);
        let lib = Library::open_in(&e.root.join("lib-data"), &e.root.join("lib-cache")).unwrap();
        let rec = Arc::new(Rec::default());
        Fx {
            state: Arc::new(AppState::new(lib, Engine::new(false))),
            ev: rec.clone(),
            rec,
            e,
        }
    }

    fn import(&self, card: &Path, shoot: Option<&str>) -> CardImportResult {
        let req = CardImportReq {
            src: card.to_path_buf(),
            shoot: shoot.map(str::to_string),
        };
        let job = card_import(&self.state, &self.ev, req).unwrap();
        match self.rec.done(job) {
            JobResult::CardImport(r) => r,
            other => panic!("not an import result: {other:?}"),
        }
    }

    fn backup_req(&self, dest: &Path, rejects: bool, videos: bool) -> CardBackupReq {
        CardBackupReq {
            shoot: Some("t".into()),
            dest: CardDest::Local(dest.to_path_buf()),
            rejects,
            videos,
        }
    }

    fn backup(&self, req: CardBackupReq) -> BackupReport {
        let job = card_backup_apply(&self.state, &self.ev, req).unwrap();
        match self.rec.done(job) {
            JobResult::CardBackup(r) => r,
            other => panic!("not a backup result: {other:?}"),
        }
    }

    fn free_plan(&self) -> CardFreePlan {
        let req = CardFreePlanReq {
            shoot: Some("t".into()),
            rejects_without_backup: false,
        };
        card_free_plan(&self.state, &*self.ev, req).unwrap()
    }

    fn free_apply(&self, plan_id: &str) -> FreeResult {
        let req = CardFreeApplyReq {
            plan_id: plan_id.to_string(),
        };
        let job = card_free_apply(&self.state, &self.ev, req).unwrap();
        match self.rec.done(job) {
            JobResult::CardFree(r) => r,
            other => panic!("not a free result: {other:?}"),
        }
    }

    fn items(&self, folder: i64) -> Vec<Item> {
        let q = Query {
            folder: Some(folder),
            ..Query::default()
        };
        library_query(&self.state, &*self.ev, q).unwrap()
    }
}

fn put(p: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// 3 ARW (the first with a JPEG pair, 9 bytes of "raw-one" etc.), 1 video, 1 file rawflow does not track.
fn fake_card(root: &Path) -> PathBuf {
    let c = root.join("card");
    let d = c.join("DCIM/100MSDCF");
    put(&d.join("DSC00001.ARW"), b"raw-one");
    put(&d.join("DSC00001.JPG"), b"jpg-one");
    put(&d.join("DSC00002.ARW"), b"raw-two-longer");
    put(&d.join("DSC00003.ARW"), b"raw-three-longest");
    put(&c.join("PRIVATE/M4ROOT/CLIP/C0001.MP4"), b"video-bytes");
    put(&c.join("NOTE.TXT"), b"not tracked");
    c
}

fn card_file(card: &Path, name: &str) -> PathBuf {
    card.join("DCIM/100MSDCF").join(name)
}

fn is_pending(items: &[Item]) -> bool {
    items.iter().all(|i| matches!(i.key, ItemKey::Pending(_)))
}

// ---------- card_import ----------

#[test]
fn s09_a1_card_import() {
    let f = Fx::new("import");
    let card = fake_card(&f.e.root);
    let r = f.import(&card, Some("t"));
    assert_eq!(r.shoot, "t");
    assert_eq!(r.report.shoot, "t");
    assert_eq!(
        (r.report.photos_found, r.report.imported, r.report.videos),
        (3, 3, 1)
    );
    assert!(!r.report.cancelled);
    // the shoot is a library folder; its photos are listed, still pending
    let folders = library_folders(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(Some(folders[0].id), r.folder);
    assert_eq!(
        folders[0].path,
        shoot::cache_dir().join("t").canonicalize().unwrap()
    );
    let items = f.items(r.folder.unwrap());
    assert_eq!(items.len(), 3, "{items:?}");
    assert!(is_pending(&items));
    // progress, then library_changed (folders), then job_done
    let ev = f.rec.events();
    assert!(ev
        .iter()
        .any(|e| matches!(e, Event::JobProgress(p) if p.kind == JobKind::CardImport)));
    let ch = ev
        .iter()
        .position(|e| matches!(e, Event::LibraryChanged(c) if c.folders))
        .unwrap();
    let done = ev
        .iter()
        .position(|e| matches!(e, Event::JobDone(_)))
        .unwrap();
    assert!(ch < done);
    // no shoot name: the date of the oldest ARW (v1's default), and a second shoot
    let r2 = f.import(&card, None);
    assert_eq!(r2.shoot, shoot::default_name(&card));
    assert_ne!(r2.folder, r.folder);
}

/// A shoot whose working copy lies inside an added folder is shown by that folder (entry 92).
#[test]
fn s09_a1_card_import_into_an_added_parent_scans_the_parent() {
    let f = Fx::new("import-nested");
    let card = fake_card(&f.e.root);
    std::fs::create_dir_all(shoot::cache_dir()).unwrap();
    let parent = f
        .state
        .library()
        .unwrap()
        .add_folder(&shoot::cache_dir())
        .unwrap();
    let r = f.import(&card, Some("t"));
    assert_eq!(r.folder, Some(parent));
    assert_eq!(library_folders(&f.state, &*f.ev, ()).unwrap().len(), 1);
    let items = f.items(parent);
    assert_eq!(items.len(), 3, "{items:?}");
    assert!(is_pending(&items));
}

// ---------- card_cull ----------

/// Fake ARWs cannot be measured: every photo is a failure row, nothing is decided.
#[test]
fn s09_a1_card_cull() {
    let f = Fx::new("cull");
    let card = fake_card(&f.e.root);
    f.import(&card, Some("t"));
    let req = CardCullReq {
        shoot: Some("t".into()),
    };
    let job = card_cull(&f.state, &f.ev, req).unwrap();
    let JobResult::CardCull(rep) = f.rec.done(job) else {
        panic!("not a cull result")
    };
    assert_eq!(rep.failed.len(), 3, "{rep:?}");
    assert!(rep.photos.is_empty() && !rep.cancelled);
}

/// A real RAW from `RAWFLOW_SAMPLES`, copied into a fake card (never written into the samples folder).
#[test]
fn s09_a1_card_cull_sample_raw() {
    let Some(dir) = std::env::var_os("RAWFLOW_SAMPLES") else {
        eprintln!("SKIP samples: RAWFLOW_SAMPLES is not set");
        return;
    };
    let mut raws: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("arw")))
                .collect()
        })
        .unwrap_or_default();
    raws.sort();
    let Some(raw) = raws.first() else {
        eprintln!("SKIP samples: no ARW in RAWFLOW_SAMPLES");
        return;
    };
    let f = Fx::new("cull-sample");
    let card = f.e.root.join("card");
    let dst = card_file(&card, "DSC00001.ARW");
    std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
    std::fs::copy(raw, &dst).unwrap();
    f.import(&card, Some("t"));
    let req = CardCullReq { shoot: None };
    let job = card_cull(&f.state, &f.ev, req).unwrap();
    let JobResult::CardCull(rep) = f.rec.done(job) else {
        panic!("not a cull result")
    };
    assert_eq!(rep.failed.len() + rep.photos.len(), 1, "{rep:?}");
    assert!(!rep.cancelled);
}

// ---------- card_backup_plan, card_backup_apply ----------

#[test]
fn s09_a1_card_backup_plan() {
    let f = Fx::new("backup-plan");
    let card = fake_card(&f.e.root);
    f.import(&card, Some("t"));
    let dest = f.e.root.join("dest");
    let p = card_backup_plan(&f.state, &*f.ev, f.backup_req(&dest, false, true)).unwrap();
    assert_eq!(
        (p.selected, p.bytes, p.already_verified),
        (5, 7 + 7 + 14 + 17 + 11, 0)
    );
    assert_eq!((p.rejects_left_out, p.videos_left_out), (0, 0));
    assert!(p
        .files
        .iter()
        .any(|e| e.name == "C0001.MP4" && e.sub == "videos"));
    // without videos: left out; `shoot: None` is the newest shoot, here "t"
    let mut req = f.backup_req(&dest, false, false);
    req.shoot = None;
    let q = card_backup_plan(&f.state, &*f.ev, req).unwrap();
    assert_eq!((q.selected, q.videos_left_out), (4, 1));
    assert!(!dest.exists(), "the plan wrote into the destination");
}

#[test]
fn s09_a1_card_backup_apply() {
    let f = Fx::new("backup-apply");
    let card = fake_card(&f.e.root);
    f.import(&card, Some("t"));
    let dest = f.e.root.join("dest");
    let r = f.backup(f.backup_req(&dest, false, true));
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!((r.selected, r.verified, r.cancelled), (5, 5, false));
    assert_eq!(
        std::fs::read(dest.join("t/DSC00001.ARW")).unwrap(),
        b"raw-one"
    );
    assert!(dest.join("t/videos/C0001.MP4").exists());
    // the same plan again: everything is verified already, and a re-run does nothing
    let p = card_backup_plan(&f.state, &*f.ev, f.backup_req(&dest, false, true)).unwrap();
    assert_eq!((p.selected, p.already_verified), (5, 5));
    let r = f.backup(f.backup_req(&dest, false, true));
    assert_eq!((r.verified, r.already_verified), (0, 5));
}

// ---------- card_free_plan, card_free_apply ----------

/// Import, then back up the photos (not the video) to a local folder.
fn backed_up(f: &Fx) -> PathBuf {
    let card = fake_card(&f.e.root);
    f.import(&card, Some("t"));
    let r = f.backup(f.backup_req(&f.e.root.join("dest"), false, false));
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    card
}

#[test]
fn s09_a1_card_free_plan() {
    let f = Fx::new("free-plan");
    let card = backed_up(&f);
    let p = f.free_plan();
    assert_eq!(p.shoot, "t");
    assert_eq!(p.files.len(), 4); // 3 ARW + the JPEG; the video was never backed up
    assert_eq!(p.bytes, 7 + 7 + 14 + 17);
    assert!(p
        .files
        .iter()
        .all(|x| Path::new(&x.card_path).starts_with(&card)));
    assert!(p.only_copy.is_empty(), "a local copy exists");
    assert_eq!(p.remotes.len(), 1);
    assert!(p.remotes[0].starts_with("local:"), "{:?}", p.remotes);
    assert!(!p.plan_id.is_empty());
    for x in &p.files {
        assert!(Path::new(&x.card_path).exists(), "planning deleted a file");
    }
}

#[test]
fn s09_a1_card_free_apply() {
    let f = Fx::new("free-apply");
    let card = backed_up(&f);
    let p = f.free_plan();
    let r = f.free_apply(&p.plan_id);
    assert!(
        r.refused.is_empty() && r.errors.is_empty() && !r.cancelled,
        "{r:?}"
    );
    assert_eq!((r.deleted.len(), r.bytes), (4, p.bytes));
    for x in &p.files {
        assert!(
            !Path::new(&x.card_path).exists(),
            "{} is still there",
            x.card_path
        );
    }
    // what was not in the plan stays
    assert!(card.join("PRIVATE/M4ROOT/CLIP/C0001.MP4").exists());
    assert!(card.join("NOTE.TXT").exists());
    assert!(f
        .rec
        .events()
        .iter()
        .any(|e| matches!(e, Event::JobProgress(p) if p.kind == JobKind::CardFree)));
}

#[test]
fn s09_a1_card_free_apply_refuses_when_a_card_file_changed() {
    let f = Fx::new("free-changed");
    let card = backed_up(&f);
    let p = f.free_plan();
    std::fs::write(card_file(&card, "DSC00002.ARW"), b"changed after the plan!").unwrap();
    let r = f.free_apply(&p.plan_id);
    assert!(r.deleted.is_empty() && r.bytes == 0, "{r:?}");
    assert!(
        r.refused
            .iter()
            .any(|s| s.card_path.ends_with("DSC00002.ARW")),
        "{r:?}"
    );
    for x in &p.files {
        assert!(
            Path::new(&x.card_path).exists(),
            "{} was deleted",
            x.card_path
        );
    }
}

// ---------- E_V1, single flight ----------

#[test]
fn s09_a1_card_v1_errors_are_e_v1_with_v1s_text() {
    let f = Fx::new("v1-errors");
    // a quick command: no shoot of that name
    let mut req = f.backup_req(&f.e.root.join("dest"), false, false);
    req.shoot = Some("nope".into());
    let e = card_backup_plan(&f.state, &*f.ev, req.clone()).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_V1);
    assert!(e.message.contains("no shoot named"), "{}", e.message);
    let e = card_free_plan(
        &f.state,
        &*f.ev,
        CardFreePlanReq {
            shoot: None,
            rejects_without_backup: false,
        },
    )
    .unwrap_err();
    assert_eq!(
        (e.code, e.message.as_str()),
        (ErrorCode::E_V1, "no shoots imported yet")
    );
    // jobs end with job_failed
    let job = card_backup_apply(&f.state, &f.ev, req).unwrap();
    assert_eq!(f.rec.failed(job).error.code, ErrorCode::E_V1);
    let job = card_cull(
        &f.state,
        &f.ev,
        CardCullReq {
            shoot: Some("nope".into()),
        },
    )
    .unwrap();
    assert_eq!(f.rec.failed(job).error.code, ErrorCode::E_V1);
    // a plan id that is not one of ours, also not a path
    for id in ["zz", "../../x", ""] {
        let job =
            card_free_apply(&f.state, &f.ev, CardFreeApplyReq { plan_id: id.into() }).unwrap();
        let failed = f.rec.failed(job);
        assert_eq!(failed.kind, JobKind::CardFree);
        assert_eq!(failed.error.code, ErrorCode::E_V1, "{id}");
        assert!(
            failed.error.message.contains("bad plan id"),
            "{}",
            failed.error.message
        );
    }
    // an import from a folder that is not there
    let missing = CardImportReq {
        src: f.e.root.join("no-card"),
        shoot: Some("t".into()),
    };
    let job = card_import(&f.state, &f.ev, missing).unwrap();
    assert_eq!(f.rec.failed(job).error.code, ErrorCode::E_V1);
}

/// A second job of a running card kind is `E_JOB_BUSY` with nothing started; `job_cancel` says yes to all four.
#[test]
fn s09_a40_a_second_card_job_of_a_running_kind_is_busy() {
    let f = Fx::new("busy");
    let hold = |kind: JobKind| {
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let job = spawn(&f.state, &f.ev, kind, None, move |_| {
            wait.recv().unwrap();
            Ok((JobResult::EnsureHashed("x".into()), None))
        })
        .unwrap();
        (job, go)
    };
    let dest = f.e.root.join("dest");
    let busy = |r: Result<JobId, rawflow_app::error::IpcError>| {
        let e = r.unwrap_err();
        assert_eq!(e.code, ErrorCode::E_JOB_BUSY);
        assert_eq!(e.message, "This is already running.");
    };
    let held: Vec<_> = [
        JobKind::CardImport,
        JobKind::CardCull,
        JobKind::CardBackup,
        JobKind::CardFree,
    ]
    .into_iter()
    .map(hold)
    .collect();
    let import = CardImportReq {
        src: f.e.root.join("card"),
        shoot: None,
    };
    busy(card_import(&f.state, &f.ev, import));
    busy(card_cull(&f.state, &f.ev, CardCullReq { shoot: None }));
    busy(card_backup_apply(
        &f.state,
        &f.ev,
        f.backup_req(&dest, false, false),
    ));
    busy(card_free_apply(
        &f.state,
        &f.ev,
        CardFreeApplyReq {
            plan_id: "0".into(),
        },
    ));
    for (job, _) in &held {
        let cancelled = job_cancel(&f.state, &*f.ev, JobCancelReq { job: *job }).unwrap();
        assert!(cancelled, "a card job is cancellable");
    }
    for (job, go) in held {
        go.send(()).unwrap();
        f.rec.done(job);
    }
    assert_eq!(f.state.jobs.running(), 0);
    assert!(!dest.exists());
}

// ---------- cancel, boundary checks, refusals, mirrors ----------

/// Cancels the job of `kind` at its first progress event, as the person's Cancel would.
struct Canceller {
    inner: Arc<Rec>,
    state: Arc<AppState>,
    kind: JobKind,
}

impl Emit for Canceller {
    fn emit(&self, e: Event) {
        if let Event::JobProgress(p) = &e {
            if p.kind == self.kind && p.done >= 1 {
                assert!(self.state.jobs.cancel(p.job));
            }
        }
        self.inner.emit(e);
    }
}

fn canceller(f: &Fx, kind: JobKind) -> Arc<dyn Emit> {
    Arc::new(Canceller {
        inner: f.rec.clone(),
        state: f.state.clone(),
        kind,
    })
}

#[test]
fn s09_a1_card_import_cancelled_adds_and_scans_nothing() {
    let f = Fx::new("import-cancel");
    let card = fake_card(&f.e.root);
    let req = CardImportReq {
        src: card,
        shoot: Some("t".into()),
    };
    let job = card_import(&f.state, &canceller(&f, JobKind::CardImport), req).unwrap();
    let JobResult::CardImport(r) = f.rec.done(job) else {
        panic!("not an import result")
    };
    assert!(r.report.cancelled && r.folder.is_none(), "{r:?}");
    assert_eq!(r.report.imported, 1);
    assert!(library_folders(&f.state, &*f.ev, ()).unwrap().is_empty());
    let ev = f.rec.events();
    assert!(!ev.iter().any(|e| matches!(e, Event::LibraryChanged(_))));
}

#[test]
fn s09_a1_card_free_apply_cancelled_keeps_the_rest() {
    let f = Fx::new("free-cancel");
    backed_up(&f);
    let p = f.free_plan();
    let req = CardFreeApplyReq { plan_id: p.plan_id };
    let job = card_free_apply(&f.state, &canceller(&f, JobKind::CardFree), req).unwrap();
    let JobResult::CardFree(r) = f.rec.done(job) else {
        panic!("not a free result")
    };
    assert!(r.cancelled && r.refused.is_empty(), "{r:?}");
    assert_eq!(r.deleted.len(), 1);
    let left = p
        .files
        .iter()
        .filter(|x| Path::new(&x.card_path).exists())
        .count();
    assert_eq!(left, 3);
    assert!(!Path::new(&r.deleted[0]).exists());
}

/// The index changes after the plan (a reject flag): refused, nothing deleted.
#[test]
fn s09_a1_card_free_apply_refuses_when_the_index_changed_after_the_plan() {
    let f = Fx::new("free-index");
    backed_up(&f);
    let p = f.free_plan();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    // one backup row goes back to `uploaded`: the plan no longer holds that file
    let row = ix.backups().unwrap().into_iter().next().unwrap();
    ix.set_backup(
        &row.card_path,
        &row.remote,
        &row.remote_path,
        "uploaded",
        None,
    )
    .unwrap();
    drop(ix);
    let r = f.free_apply(&p.plan_id);
    assert!(!r.refused.is_empty() && r.deleted.is_empty(), "{r:?}");
    for x in &p.files {
        assert!(
            Path::new(&x.card_path).exists(),
            "{} was deleted",
            x.card_path
        );
    }
}

/// A shoot is one plain name and a remote is no rclone option: `E_IPC_ARG`, nothing started.
#[test]
fn s09_a1_card_requests_with_a_bad_shoot_or_remote_are_ipc_arg() {
    let f = Fx::new("ipc-arg");
    let dest = CardDest::Local(f.e.root.join("dest"));
    let ipc = |e: rawflow_app::error::IpcError| assert_eq!(e.code, ErrorCode::E_IPC_ARG);
    for bad in ["", ".", "..", "../x", "a/b", "a\\b", ".hidden"] {
        let s = Some(bad.to_string());
        let backup = CardBackupReq {
            shoot: s.clone(),
            dest: dest.clone(),
            rejects: false,
            videos: false,
        };
        let import = CardImportReq {
            src: f.e.root.join("card"),
            shoot: s.clone(),
        };
        ipc(card_import(&f.state, &f.ev, import).unwrap_err());
        ipc(card_cull(&f.state, &f.ev, CardCullReq { shoot: s.clone() }).unwrap_err());
        ipc(card_backup_plan(&f.state, &*f.ev, backup.clone()).unwrap_err());
        ipc(card_backup_apply(&f.state, &f.ev, backup).unwrap_err());
        let free = CardFreePlanReq {
            shoot: s,
            rejects_without_backup: false,
        };
        ipc(card_free_plan(&f.state, &*f.ev, free).unwrap_err());
    }
    for bad in ["", "-oops"] {
        let req = CardBackupReq {
            shoot: Some("t".into()),
            dest: CardDest::Remote(bad.into()),
            rejects: false,
            videos: false,
        };
        ipc(card_backup_plan(&f.state, &*f.ev, req.clone()).unwrap_err());
        ipc(card_backup_apply(&f.state, &f.ev, req).unwrap_err());
    }
    assert_eq!(f.state.jobs.running(), 0);
}

/// A `card_import` that is scanning a folder blocks `library_scan` of it, and `library_remove_folder`
/// cancels it and waits.
#[test]
fn s09_a40_a_card_import_scan_is_single_flight_and_stopped_by_remove_folder() {
    let f = Fx::new("import-scan");
    let dir = f.e.root.join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    let id = f.state.library().unwrap().add_folder(&dir).unwrap();
    let (up, ready) = std::sync::mpsc::channel::<()>();
    let up = Mutex::new(up);
    let job = spawn(&f.state, &f.ev, JobKind::CardImport, None, move |job| {
        job.scanning(id);
        up.lock().unwrap().send(()).unwrap();
        while !job.cancel.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok((JobResult::EnsureHashed("x".into()), None))
    })
    .unwrap();
    ready.recv().unwrap();
    let req = ScanReq {
        folder: id,
        show_paired_jpegs: false,
    };
    let e = library_scan(&f.state, &f.ev, req).unwrap_err();
    assert_eq!(e.code, ErrorCode::E_JOB_BUSY);
    library_remove_folder(&f.state, &*f.ev, id).unwrap();
    assert_eq!(f.state.jobs.running(), 0);
    f.rec.done(job);
    assert!(library_folders(&f.state, &*f.ev, ()).unwrap().is_empty());
}

/// Each mirror type keeps every key of the core report it mirrors.
#[test]
fn s09_a1_card_mirrors_keep_every_key_of_the_core_reports() {
    use rawflow_core::{backup, cull};
    fn keeps<M: serde::Serialize + serde::de::DeserializeOwned>(core: &impl serde::Serialize) {
        let v = serde_json::to_value(core).unwrap();
        let m: M = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(serde_json::to_value(&m).unwrap(), v);
    }
    keeps::<ImportReport>(&shoot::ImportReport {
        shoot: "t".into(),
        cache_dir: "/c".into(),
        photos_found: 1,
        imported: 2,
        already_imported: 3,
        jpeg_pairs: 4,
        videos: 5,
        video_bytes: 6,
        bytes_copied: 7,
        conflicts: vec!["x".into()],
        cancelled: true,
    });
    keeps::<BackupPlan>(&backup::BackupPlan {
        dest: "d".into(),
        selected: 1,
        bytes: 2,
        rejects_left_out: 3,
        videos_left_out: 4,
        already_verified: 5,
        files: vec![backup::PlanEntry {
            name: "n".into(),
            size: 9,
            sub: "rejects".into(),
        }],
    });
    keeps::<BackupReport>(&backup::Report {
        dest: "d".into(),
        method: Some(backup::Method::Cryptcheck),
        selected: 1,
        bytes: 2,
        verified: 3,
        already_verified: 4,
        failed: vec![serde_json::json!({"a": 1})],
        layout: Some(rawflow_core::card::LayoutReport::default()),
        cancelled: true,
    });
    keeps::<CullReport>(&cull::SuggestReport {
        measured: 2,
        failed: vec![serde_json::json!({"id": "a", "error": "e"})],
        tags: [("ok".to_string(), 3u64)].into(),
        bursts: 1,
        animals_model: true,
        tuning: cull::Tuning::default(),
        photos: vec![cull::PhotoSuggestion {
            id: "a".into(),
            blake3: "b".into(),
            path: "/c/a.ARW".into(),
            suggestion: cull::Suggestion::default(),
        }],
        cancelled: true,
    });
}
