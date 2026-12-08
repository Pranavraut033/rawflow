// SPDX-License-Identifier: GPL-3.0-or-later
//! S09 acceptance cases A1, A2, A3 (Rust half), A4, A5, A6, A7, A8, A17, A34 for the Phase 1 command layer.
//! The plain command functions are called with a temp library and a recording `Emit`: no window.
//! Temp dirs live under `std::env::temp_dir()`; data and cache dirs are passed to `Library::open_in`.

use rawflow_app::commands::*;
use rawflow_app::error::{guard, ErrorCode, IpcError};
use rawflow_app::jobs::*;
use rawflow_app::registry::{self, Kind};
use rawflow_core::edit::{EditDoc, EditError, Loaded};
use rawflow_core::export::{self, ExportError, ExportPlan, ExportSettings, Resize};
use rawflow_core::library::*;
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
        let dir = self.dir(name);
        std::fs::write(dir.join("a.ARW"), [1u8; 64]).unwrap();
        self.state.library.add_folder(&dir).unwrap();
        self.state
            .library
            .ensure_hashed(&dir.join("a.ARW"))
            .unwrap()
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

/// The Phase 1 set of S09 §3.1 (card commands come at Phase 4, upscale at Phase 7).
const PHASE1: &[&str] = &[
    "library_add_folder",
    "library_folders",
    "library_scan",
    "library_hash_pending",
    "library_ensure_hashed",
    "library_query",
    "library_thumbnail",
    "library_state",
    "library_commit",
    "library_set_rating",
    "library_set_flag",
    "library_export_counts",
    "library_export_state",
    "export_plan",
    "export_run",
    "preview_backend",
    "preview_open",
    "preview_close",
    "preview_render",
    "preview_hover",
    "preview_histogram",
    "job_cancel",
    "app_paths",
];

#[test]
fn s09_a1_registry_equals_phase1_list() {
    let mut got: Vec<&str> = registry::commands().iter().map(|c| c.name).collect();
    let mut want = PHASE1.to_vec();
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
        "export_run",
    ];
    assert_eq!(jobs, want_jobs);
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
    f.state.library.add_folder(&b).unwrap();
    f.state.library.add_folder(&a).unwrap();
    let got = library_folders(&f.state, &*f.ev, ()).unwrap();
    assert_eq!(got, f.state.library.folders().unwrap());
    assert_eq!(got.len(), 2);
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
    assert_eq!(got, f.state.library.query(&q).unwrap());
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
    let want = f.state.library.thumbnail(&key, ThumbKind::Base).unwrap();
    assert_eq!(got, want);
    assert!(got.starts_with(f.root.join("cache").join("thumbs")));
}

#[test]
fn s09_a1_library_state_and_ipc_arg() {
    let f = Fx::new("a1-state");
    let h = f.photo("photos");
    let got = f.state_of(&h).unwrap();
    assert_eq!(got, f.state.library.state(&h).unwrap());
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
fn s09_a1_library_commit_and_a5_doc_errors() {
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
    let state = f.state.library.state(&h).unwrap();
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
    assert_eq!(f.state.library.state(&h).unwrap(), state, "nothing written");
    assert_eq!(f.rec.events().len(), 1);
}

#[test]
fn s09_a1_library_set_rating_set_flag_and_a4() {
    let f = Fx::new("a1-rating");
    let h = f.photo("photos");
    f.rating(&h, 4).unwrap();
    assert_eq!(f.state.library.state(&h).unwrap().rating, 4);
    assert_eq!(f.rec.events().len(), 1);
    // sent on every call, also when the rating did not change
    f.rating(&h, 4).unwrap();
    assert_eq!(f.rec.events().len(), 2);
    let req = SetFlagReq {
        hash: h.clone(),
        flag: Flag::Pick,
    };
    library_set_flag(&f.state, &*f.ev, req).unwrap();
    assert_eq!(f.state.library.state(&h).unwrap().flag, Flag::Pick);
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
    assert_eq!(got, f.state.library.export_counts().unwrap());
    assert_eq!((got.total, got.left), (1, 1));
    let req = HashReq { hash: h.clone() };
    let got = library_export_state(&f.state, &*f.ev, req).unwrap();
    assert_eq!(got, f.state.library.export_state(&h).unwrap());
}

#[test]
fn s09_a1_export_plan_and_export_run() {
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
    assert_eq!(
        got,
        export::plan(&f.state.library, &keys, &settings).unwrap()
    );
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
    let want = export::run(&f.state.library, &empty, &|_| {}, &no_cancel).unwrap();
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
    assert_eq!(
        session,
        Engine::new(false).open(&png, WbPreset::AsShot).unwrap()
    );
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
        has_matrix: false,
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
        preset_id: preset,
    };
    let bytes = preview_hover(&f.state, &*f.ev, req).unwrap();
    let h = header(&bytes);
    assert_eq!((h.request_id, h.session, h.kind), (3, session.0, 1));
    assert_eq!(bytes.len(), 32 + (h.width * h.height * 4) as usize);
    assert_eq!(h.width.max(h.height), 320);
}

#[test]
fn s09_a1_job_cancel_and_app_paths() {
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
    let job = spawn(&f.state, &f.ev, JobKind::Scan, Some(id), move |job| {
        wait.recv().unwrap();
        let no_progress = |_: Progress| {};
        let rep = job
            .state
            .library
            .scan(id, false, &no_progress, &job.cancel)?;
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
    assert_eq!(JobKind::ALL.len(), 4, "the Phase 1 job kinds");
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
    assert_eq!(f.state.library.state(&h).unwrap().flag, Flag::Pick);
    assert_eq!(f.rec.events().len(), 1);
}

#[test]
fn s09_a1_library_export_state() {
    let f = Fx::new("a1-es");
    let h = f.photo("photos");
    let got = library_export_state(&f.state, &*f.ev, HashReq { hash: h.clone() }).unwrap();
    assert_eq!(got, f.state.library.export_state(&h).unwrap());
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
    assert_eq!(
        got,
        Engine::new(false).open(&png, WbPreset::AsShot).unwrap()
    );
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
            },
        )
        .unwrap();
    assert_eq!(bytes[32..], want.rgba[..]);
    assert_eq!(header(&bytes).kind, 0);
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
        preset_id: preset.clone(),
    };
    let bytes = preview_hover(&f.state, &*f.ev, req).unwrap();
    let core = Engine::new(false);
    let s2 = core.open_linear(synth(64, 48)).unwrap();
    let want = core.hover_doc(s2, 2, &EditDoc::default(), &preset).unwrap();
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
