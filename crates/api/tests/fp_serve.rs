// SPDX-License-Identifier: GPL-3.0-or-later
//! `api::serve::run` in process, on in-memory pipes, with the failpoints of S14 §3.6 set through
//! `failpoint::set` (S14 §2.16 item 1). Cases: S14-A3, A4, A7, A10, A31, A34.
//!
//! Failpoints are process-wide: run with
//! `cargo test -p rawflow-api --features serve,failpoints -- --test-threads=1`.

#![cfg(all(feature = "serve", feature = "failpoints"))]

use api::commands::AppState;
use api::jobs::JobTable;
use api::serve::{run, Exit, StartError};
use rawflow_core::failpoint::{self, Action};
use rawflow_core::library::Library;
use rawflow_core::preview::Engine;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, PipeWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// Longest wait for one line or signal: a debug-build decode under load is slow.
const WAIT: Duration = Duration::from_secs(120);
/// S14 §2.9 item 2: `QUIT_WAIT` + `REQUEST_WAIT` + the writer's 0.5 s.
const QUIT_DEADLINE: Duration = Duration::from_millis(11_500);

static NEXT: AtomicU32 = AtomicU32::new(0);

/// The shared log dir and environment, set once for the process: the log is installed once, and
/// the core reads the presets, data and cache dirs from the environment.
fn base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let b = std::env::temp_dir().join(format!("rawflow-fp-serve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        let b = b.canonicalize().unwrap();
        // SAFETY: set once, before any serve of this binary starts a thread that reads them;
        // the tests run with --test-threads=1.
        unsafe {
            std::env::set_var("RAWFLOW_DATA_DIR", b.join("data"));
            std::env::set_var("RAWFLOW_CACHE_DIR", b.join("cache"));
            std::env::set_var(
                "RAWFLOW_PRESETS_DIR",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"),
            );
        }
        api::log::init(&b.join("logs"));
        b
    })
}

fn log_text() -> String {
    std::fs::read_to_string(base().join("logs/rawflow.log")).unwrap_or_default()
}

/// A small valid RGB PNG (one stored deflate block), written by hand: this crate has no image
/// encoder.
fn write_png(p: &Path, w: u32, h: u32, seed: u8) {
    fn crc32(d: &[u8]) -> u32 {
        let mut c = !0u32;
        for &b in d {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let body: Vec<u8> = ty.iter().chain(data).copied().collect();
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
    }
    let mut raw = vec![];
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            raw.extend([(x * 255 / w) as u8, (y * 255 / h) as u8, seed]);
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
    ihdr.extend([8, 2, 0, 0, 0]);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &z);
    chunk(&mut png, b"IEND", &[]);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, png).unwrap();
}

/// A gate a failpoint action waits on until the test opens it.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    cv: Condvar,
}

impl Gate {
    fn wait(&self) {
        let g = self.open.lock().unwrap();
        drop(self.cv.wait_while(g, |open| !*open).unwrap());
    }

    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

/// A signal a failpoint action sends to the test (the sender behind a mutex, so it is `Sync`).
fn signal() -> (Arc<Mutex<Sender<()>>>, Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    (Arc::new(Mutex::new(tx)), rx)
}

fn ring_files(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.contains("-frames.bin"))
                .collect()
        })
        .unwrap_or_default()
}

/// One serve running in process.
struct Serve {
    state: Arc<AppState>,
    root: PathBuf,
    input: Option<PipeWriter>,
    lines: Receiver<Value>,
    seen: Vec<Value>,
    used: HashSet<usize>,
    done: Receiver<Result<Exit, StartError>>,
    next_id: u64,
}

impl Serve {
    /// A fresh library in a temp root, served with `cores` cores' worth of job slots.
    fn start(tag: &str, cores: usize) -> Serve {
        let root = base().join(format!("{tag}-{}", NEXT.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&root).unwrap();
        let lib = Library::open_in(&root.join("library"), &root.join("cache")).unwrap();
        let mut state = AppState::new(lib, Engine::new(false));
        state.jobs = JobTable::with_cores(cores);
        let state = Arc::new(state);

        let (in_read, in_write) = std::io::pipe().unwrap();
        let (out_read, out_write) = std::io::pipe().unwrap();
        let (line_tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(out_read).lines() {
                let Ok(line) = line else { break };
                let v = serde_json::from_str(&line).unwrap_or_else(|_| json!({ "not_json": line }));
                if line_tx.send(v).is_err() {
                    break;
                }
            }
        });
        let (done_tx, done) = mpsc::channel();
        let (st, ring_dir) = (state.clone(), root.join("serve"));
        thread::spawn(move || {
            let r = run(st, BufReader::new(in_read), out_write, &ring_dir);
            let _ = done_tx.send(r);
        });
        let mut s = Serve {
            state,
            root,
            input: Some(in_write),
            lines,
            seen: Vec::new(),
            used: HashSet::new(),
            done,
            next_id: 1,
        };
        let first = s.next_line();
        assert_eq!(first["event"], "serve_ready", "{first}");
        s
    }

    fn ring_dir(&self) -> PathBuf {
        self.root.join("serve")
    }

    fn next_line(&mut self) -> Value {
        let v = self.lines.recv_timeout(WAIT).expect("no line from serve");
        assert!(v.get("not_json").is_none(), "{v}");
        self.seen.push(v.clone());
        v
    }

    fn send(&mut self, cmd: &str, req: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let line = json!({"v": 1, "id": id, "cmd": cmd, "req": req}).to_string();
        let input = self.input.as_mut().expect("input closed");
        input.write_all(line.as_bytes()).unwrap();
        input.write_all(b"\n").unwrap();
        id
    }

    fn take(&mut self, want: impl Fn(&Value) -> bool) -> Value {
        let mut i = 0;
        loop {
            while i < self.seen.len() {
                if !self.used.contains(&i) && want(&self.seen[i]) {
                    self.used.insert(i);
                    return self.seen[i].clone();
                }
                i += 1;
            }
            self.next_line();
        }
    }

    fn reply(&mut self, id: u64) -> Value {
        self.take(|l| l["id"] == json!(id) && (l.get("ok").is_some() || l.get("err").is_some()))
    }

    fn ok(&mut self, cmd: &str, req: Value) -> Value {
        let id = self.send(cmd, req.clone());
        let r = self.reply(id);
        assert!(r.get("ok").is_some(), "{cmd} {req}: {r}");
        r["ok"].clone()
    }

    fn job_done(&mut self, job: &Value) -> Value {
        let job = job.clone();
        let end = self.take(|l| {
            (l["event"] == "job_done" || l["event"] == "job_failed") && l["payload"]["job"] == job
        });
        assert_eq!(end["event"], "job_done", "{end}");
        end["payload"].clone()
    }

    /// A hashed photo in folder `name`, added through the core (no failpoint is hit).
    fn photo(&self, name: &str) -> (PathBuf, String) {
        let p = self.root.join(name).join("a.png");
        write_png(&p, 64, 48, 9);
        let lib = self.state.library().unwrap();
        lib.add_folder(p.parent().unwrap()).unwrap();
        let hash = lib.ensure_hashed(&p).unwrap();
        (p, hash)
    }

    /// A folder of `n` photos, added through the core and not scanned yet.
    fn folder(&self, name: &str, n: u8) -> Value {
        let dir = self.root.join(name);
        for i in 0..n {
            write_png(&dir.join(format!("p{i}.png")), 16, 12, i);
        }
        json!(self.state.library().unwrap().add_folder(&dir).unwrap())
    }

    fn open(&mut self, path: &Path) -> Value {
        self.ok("preview_open", json!({"path": path, "wb": "as_shot"}))
    }

    /// Closes the input: serve's quit sequence starts (S14 §2.9 item 2).
    fn close_input(&mut self) -> Instant {
        drop(self.input.take());
        Instant::now()
    }

    /// `run`'s result, waited for up to `limit`.
    fn exit(&self, limit: Duration) -> Result<Exit, StartError> {
        match self.done.recv_timeout(limit) {
            Ok(r) => r,
            Err(e) => panic!("run did not return within {limit:?}: {e}"),
        }
    }
}

fn render_req(session: &Value, request_id: u64) -> Value {
    json!({
        "session": session, "request_id": request_id, "doc_json": r#"{"v":2}"#,
        "view": {"zoom": "fit", "center": [0.5, 0.5], "viewport": [320, 240]},
        "before": false, "clip_highlights": false, "clip_shadows": false, "dragging": false
    })
}

fn superseded(r: &Value) {
    assert_eq!(r["err"]["code"], "E_PREVIEW_SUPERSEDED", "{r}");
    assert_eq!(r["err"]["message"], "", "{r}");
}

#[test]
fn s14_a3_superseded_reply() {
    let _fp = failpoint::Guard::new();
    let mut s = Serve::start("a3", 4);
    let (path, _) = s.photo("shoot");
    let session = s.open(&path);

    // The first render to reach the engine is held; every later one passes.
    let gate = Arc::new(Gate::default());
    let (entered_tx, entered) = signal();
    let first = Arc::new(AtomicBool::new(true));
    {
        let gate = gate.clone();
        failpoint::set(
            "preview.before_render",
            Action::Call(Box::new(move || {
                if first.swap(false, Ordering::SeqCst) {
                    let _ = entered_tx.lock().unwrap().send(());
                    gate.wait();
                }
            })),
        );
    }
    let (waiting_tx, waiting) = signal();
    failpoint::set(
        "preview.lane_wait",
        Action::Call(Box::new(move || {
            let _ = waiting_tx.lock().unwrap().send(());
        })),
    );

    let r4 = s.send("preview_render", render_req(&session, 4));
    entered
        .recv_timeout(WAIT)
        .expect("render 4 never reached the engine");
    let r5 = s.send("preview_render", render_req(&session, 5));
    waiting
        .recv_timeout(WAIT)
        .expect("render 5 never took the waiting slot");
    let r6 = s.send("preview_render", render_req(&session, 6));
    waiting
        .recv_timeout(WAIT)
        .expect("render 6 never took the waiting slot");
    superseded(&s.reply(r5));
    // An older id is refused at once, while 4 still holds the lane.
    let r3 = s.send("preview_render", render_req(&session, 3));
    superseded(&s.reply(r3));
    // Another lane is not held up: a hover answers while 4 is held.
    let hover = s.ok(
        "preview_hover",
        json!({"session": session, "request_id": 1, "doc_json": r#"{"v":2}"#,
               "preset_id": "alpine-clear"}),
    );
    assert_eq!(
        (hover["kind"].clone(), hover["request_id"].clone()),
        (json!(1), json!(1))
    );

    gate.release();
    for (id, request_id) in [(r4, 4), (r6, 6)] {
        let r = s.reply(id);
        let f = &r["ok"];
        assert_eq!(
            (f["kind"].clone(), f["request_id"].clone()),
            (json!(0), json!(request_id)),
            "{r}"
        );
        assert_eq!(f["session"], session);
    }
    s.close_input();
    assert_eq!(s.exit(QUIT_DEADLINE).unwrap(), Exit::Eof);
}

#[test]
fn s14_a4_quick_answers_during_job() {
    let _fp = failpoint::Guard::new();
    // 4 cores: max(2, 4 - 2) = 2 job slots (S09-A13).
    let mut s = Serve::start("a4", 4);
    let (path, hash) = s.photo("shoot");
    let session = s.open(&path);
    let (a, b) = (s.folder("fa", 3), s.folder("fb", 3));

    let gate = Arc::new(Gate::default());
    let (held_tx, held) = signal();
    {
        let gate = gate.clone();
        failpoint::set(
            "scan.after_row",
            Action::Call(Box::new(move || {
                let _ = held_tx.lock().unwrap().send(());
                gate.wait();
            })),
        );
    }
    let ja = s.ok(
        "library_scan",
        json!({"folder": a, "show_paired_jpegs": false}),
    );
    let jb = s.ok(
        "library_scan",
        json!({"folder": b, "show_paired_jpegs": false}),
    );
    for _ in 0..2 {
        held.recv_timeout(WAIT)
            .expect("a scan never reached its first row");
    }
    // Both slots are held: quick commands still answer.
    let st = s.ok("library_state", json!({ "hash": hash }));
    assert_eq!(st["hash"], json!(hash));
    let f = s.ok("preview_render", render_req(&session, 1));
    assert_eq!(f["kind"], 0);
    assert!(
        s.seen.iter().all(|l| l["event"] != "job_done"),
        "a job ended before it was released"
    );

    gate.release();
    for j in [ja, jb] {
        let done = s.job_done(&j);
        assert_eq!(done["result"]["value"]["cancelled"], false, "{done}");
    }
    s.close_input();
    assert_eq!(s.exit(QUIT_DEADLINE).unwrap(), Exit::Eof);
}

#[test]
fn s14_a7_panic_is_internal() {
    let _fp = failpoint::Guard::new();
    let mut s = Serve::start("a7", 4);
    let (_, hash) = s.photo("shoot");
    failpoint::set("dispatch.before_call", Action::Panic);
    let id = s.send("library_state", json!({ "hash": hash }));
    let r = s.reply(id);
    assert_eq!(r["err"]["code"], "E_INTERNAL", "{r}");
    failpoint::clear();

    let log = log_text();
    let line = log
        .find("E_INTERNAL panic: failpoint dispatch.before_call")
        .expect("no panic line in the log");
    assert!(log[line..].contains("backtrace"), "no backtrace: {log}");
    // Later commands still answer, and `run` keeps running.
    let st = s.ok("library_state", json!({ "hash": hash }));
    assert_eq!(st["hash"], json!(hash));
    assert!(matches!(s.done.try_recv(), Err(mpsc::TryRecvError::Empty)));
    s.close_input();
    assert_eq!(s.exit(QUIT_DEADLINE).unwrap(), Exit::Eof);
}

#[test]
fn s14_a10_quit_cancels_jobs() {
    let _fp = failpoint::Guard::new();
    // 1. A held scan is cancelled at quit and reports it.
    let mut s = Serve::start("a10", 4);
    let folder = s.folder("many", 20);
    let gate = Arc::new(Gate::default());
    let (held_tx, held) = signal();
    {
        let gate = gate.clone();
        failpoint::set(
            "scan.after_row",
            Action::Call(Box::new(move || {
                let _ = held_tx.lock().unwrap().send(());
                gate.wait();
            })),
        );
    }
    let job = s.ok(
        "library_scan",
        json!({"folder": folder, "show_paired_jpegs": false}),
    );
    held.recv_timeout(WAIT)
        .expect("the scan never reached its first row");
    let ring = s.ring_dir();
    assert_eq!(ring_files(&ring).len(), 1);
    let closed = s.close_input();
    // Serve's quit has started once the job table refuses new work; only then is the row let go.
    let until = Instant::now() + WAIT;
    while s.state.jobs.hold_trip(&[]).is_ok() {
        assert!(Instant::now() < until, "quit never started");
        thread::sleep(Duration::from_millis(5));
    }
    gate.release();
    assert_eq!(s.exit(QUIT_DEADLINE).unwrap(), Exit::Eof);
    assert!(
        closed.elapsed() <= Duration::from_secs(10),
        "{:?}",
        closed.elapsed()
    );
    let done = s.job_done(&job);
    assert_eq!(done["kind"], "scan");
    assert_eq!(done["result"]["value"]["cancelled"], true, "{done}");
    assert!(ring_files(&ring).is_empty(), "the ring file is left");

    // 2. A job that ignores cancel is abandoned after the quit wait. One file only, so the
    // abandoned scan never reaches this failpoint again once it wakes.
    let mut s = Serve::start("a10b", 4);
    let folder = s.folder("one", 1);
    let (held_tx, held) = signal();
    failpoint::set(
        "scan.after_row",
        Action::Call(Box::new(move || {
            let _ = held_tx.lock().unwrap().send(());
            thread::sleep(Duration::from_secs(30));
        })),
    );
    s.ok(
        "library_scan",
        json!({"folder": folder, "show_paired_jpegs": false}),
    );
    held.recv_timeout(WAIT)
        .expect("the scan never reached its first row");
    let closed = s.close_input();
    assert_eq!(
        s.exit(QUIT_DEADLINE + Duration::from_secs(1)).unwrap(),
        Exit::Eof
    );
    let took = closed.elapsed();
    assert!(took <= QUIT_DEADLINE, "{took:?}");
    assert!(
        took >= api::QUIT_WAIT,
        "returned before the quit wait: {took:?}"
    );
    assert!(
        log_text().contains("serve quit: a job was still running after the quit wait; abandoned"),
        "the abandoned job is not logged"
    );
    assert!(ring_files(&s.ring_dir()).is_empty());
}

#[test]
fn s14_a31_ring_fill_failure() {
    let _fp = failpoint::Guard::new();
    failpoint::set("ring_create.mid_fill", Action::Error);
    let root = base().join(format!("a31-{}", NEXT.fetch_add(1, Ordering::SeqCst)));
    let lib = Library::open_in(&root.join("library"), &root.join("cache")).unwrap();
    let state = Arc::new(AppState::new(lib, Engine::new(false)));
    let ring_dir = root.join("serve");
    let (in_read, _in_write) = std::io::pipe().unwrap();
    let (out_read, out_write) = std::io::pipe().unwrap();
    let err = run(state, BufReader::new(in_read), out_write, &ring_dir)
        .expect_err("run must fail to start");
    // Nothing was written: `serve_ready` never went out, and the output is closed.
    let mut out = String::new();
    std::io::Read::read_to_string(&mut BufReader::new(out_read), &mut out).unwrap();
    assert_eq!(out, "");
    // The one stderr line the CLI prints (`rawflow serve: {err}`, exit 1) names the path and the
    // error.
    let text = err.to_string();
    let path = ring_dir.join(format!("{}-frames.bin", std::process::id()));
    assert!(text.contains(&path.display().to_string()), "{text}");
    assert!(
        text.contains(&std::io::Error::from(std::io::ErrorKind::StorageFull).to_string()),
        "{text}"
    );
    assert!(
        ring_files(&ring_dir).is_empty(),
        "{:?}",
        ring_files(&ring_dir)
    );
}

#[test]
fn s14_a34_quit_deadline_with_stuck_request() {
    let _fp = failpoint::Guard::new();
    let mut s = Serve::start("a34", 4);
    let (_, hash) = s.photo("shoot");
    let (stuck_tx, stuck) = signal();
    failpoint::set(
        "dispatch.before_call",
        Action::Call(Box::new(move || {
            let _ = stuck_tx.lock().unwrap().send(());
            // Blocks until the test process ends.
            loop {
                thread::park();
            }
        })),
    );
    s.send("library_state", json!({ "hash": hash }));
    stuck
        .recv_timeout(WAIT)
        .expect("the request never reached dispatch");
    let ring = s.ring_dir();
    assert_eq!(ring_files(&ring).len(), 1);
    let closed = s.close_input();
    assert_eq!(s.exit(QUIT_DEADLINE).unwrap(), Exit::Eof);
    assert!(closed.elapsed() <= QUIT_DEADLINE, "{:?}", closed.elapsed());
    assert!(
        log_text().contains("serve quit: 1 request(s) still running; abandoned"),
        "the abandoned request is not logged"
    );
    assert!(ring_files(&ring).is_empty(), "the ring file is left");
}

/// An output whose every write panics: the writer thread, which runs outside `guard`, panics.
struct PanicOut;

impl Write for PanicOut {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        panic!("s14 test writer panic");
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// S14 §2.8 item 1: with serve's panic hook, a panic on a serve thread outside `guard` writes the
/// panic line; a panic `guard` catches is still logged exactly once. A writer that panicked can
/// answer nothing, so serve quits as after a write error (exit 1) while its input is still open.
#[test]
fn s14_a7_panic_hook_outside_guard() {
    static HOOK: OnceLock<()> = OnceLock::new();
    HOOK.get_or_init(api::serve::install_panic_hook);
    let _fp = failpoint::Guard::new();

    // The writer panics on `serve_ready`; serve quits without its input closing.
    let root = base().join(format!("hook-{}", NEXT.fetch_add(1, Ordering::SeqCst)));
    let lib = Library::open_in(&root.join("library"), &root.join("cache")).unwrap();
    let state = Arc::new(AppState::new(lib, Engine::new(false)));
    let (in_read, in_write) = std::io::pipe().unwrap();
    let (done_tx, done) = mpsc::channel();
    let ring_dir = root.join("serve");
    thread::spawn(move || {
        let _ = done_tx.send(run(state, BufReader::new(in_read), PanicOut, &ring_dir));
    });
    let until = Instant::now() + WAIT;
    while !log_text().contains("E_INTERNAL panic: s14 test writer panic") {
        assert!(Instant::now() < until, "no panic line: {}", log_text());
        thread::sleep(Duration::from_millis(20));
    }
    let log = log_text();
    let at = log.find("E_INTERNAL panic: s14 test writer panic").unwrap();
    assert!(log[at..].contains("backtrace"), "no backtrace: {log}");
    assert_eq!(
        done.recv_timeout(QUIT_DEADLINE).unwrap().unwrap(),
        Exit::WriteError
    );
    drop(in_write);

    // A panic inside `dispatch`'s guard: one line, not a second from the hook.
    let count = || {
        log_text()
            .matches("E_INTERNAL panic: failpoint dispatch.before_call")
            .count()
    };
    let before = count();
    let mut s = Serve::start("hook", 4);
    let (_, hash) = s.photo("shoot");
    failpoint::set("dispatch.before_call", Action::Panic);
    let id = s.send("library_state", json!({ "hash": hash }));
    assert_eq!(s.reply(id)["err"]["code"], "E_INTERNAL");
    failpoint::clear();
    assert_eq!(count(), before + 1, "{}", log_text());
    s.close_input();
    assert_eq!(s.exit(QUIT_DEADLINE).unwrap(), Exit::Eof);
}
