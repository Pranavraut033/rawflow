// SPDX-License-Identifier: GPL-3.0-or-later
//! `rawflow serve` as a real process (S14 §2.16 item 1): each test spawns the built binary with
//! `RAWFLOW_DATA_DIR`, `RAWFLOW_CACHE_DIR` and `HOME` in a fresh temp dir, speaks JSON lines to it
//! and checks what it answers and leaves on disk. `RAWFLOW_NO_GPU=1` keeps the backend fixed.
//! Cases: S14-A1, A2, A5, A9, A14 (serve clause), A24, A25, A27, A28, A29, A35.
//!
//! The old-protocol fixture `fixtures/serve/v1.jsonl` (S14-A27) is recorded with
//! `RAWFLOW_BLESS=1 cargo test -p rawflow-cli --test serve s14_a27`; it is never re-blessed for a
//! change that keeps `v` (S14 §2.3 item 5).

#[path = "../../core/tests/common/temp.rs"]
mod temp;

use api::commands::{AppState, HashReq};
use api::jobs::{Emit, Event};
use api::Kind;
use rawflow_core::library::Library;
use rawflow_core::preview::Engine;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The ring of S14 §3.3.
const SLOT_BYTES: u64 = 26_230_784;
const RING_LEN: u64 = 104_923_136;
/// S09's generic message for `E_IPC_ARG` and `E_INTERNAL`.
const GENERIC: &str = "Something went wrong. Please try again.";
/// Longest wait for one line: a debug build decoding under a parallel `cargo test` is slow.
const WAIT: Duration = Duration::from_secs(120);
/// S14 §2.9 item 2: serve exits at most 11.5 s after its input closes.
const QUIT_DEADLINE: Duration = Duration::from_millis(11_500);

const DOC_EXPOSURE: &str = r#"{"v":2,"ops":[{"basic":{"exposure_ev":0.5}}]}"#;

static NEXT: AtomicU32 = AtomicU32::new(0);

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/serve")
        .join(name)
}

/// A fresh temp root with the dirs serve reads.
struct Dirs {
    root: PathBuf,
    data: PathBuf,
    cache: PathBuf,
    home: PathBuf,
}

impl Dirs {
    fn new(tag: &str) -> Dirs {
        let root = std::env::temp_dir().join(format!(
            "rawflow-serve-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        temp::remove_at_end(&root);
        let root = root.canonicalize().unwrap();
        let d = Dirs {
            data: root.join("data"),
            cache: root.join("cache"),
            home: root.join("home"),
            root,
        };
        for p in [&d.data, &d.cache, &d.home] {
            std::fs::create_dir_all(p).unwrap();
        }
        d
    }

    fn ring_dir(&self) -> PathBuf {
        self.cache.join("serve")
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.data.join("logs/rawflow.log")).unwrap_or_default()
    }

    /// `n` copies of the fixture JPEG in a new folder `name`; their paths.
    fn photos(&self, name: &str, n: usize) -> (PathBuf, Vec<PathBuf>) {
        let dir = self.root.join("photos").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = std::fs::read(fixture("photo.jpg")).unwrap();
        let files = (0..n)
            .map(|i| {
                let p = dir.join(format!("p{i}.jpg"));
                // Each copy differs in its last byte (after the JPEG end marker), so each is a
                // photo of its own.
                let mut b = bytes.clone();
                b.push(i as u8);
                std::fs::write(&p, b).unwrap();
                p
            })
            .collect();
        (dir, files)
    }

    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_rawflow"));
        c.arg("serve")
            .env("RAWFLOW_DATA_DIR", &self.data)
            .env("RAWFLOW_CACHE_DIR", &self.cache)
            .env("HOME", &self.home)
            .env("RAWFLOW_NO_GPU", "1")
            .env(
                "RAWFLOW_PRESETS_DIR",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"),
            )
            .env_remove("RAWFLOW_PHOTO_DIR")
            .env_remove("RAWFLOW_FAILPOINTS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
}

/// One running serve: lines from its stdout arrive on `lines`; `seen` keeps every line read.
struct Serve {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<Value>,
    seen: Vec<Value>,
    used: HashSet<usize>,
    stderr: Arc<Mutex<String>>,
    next_id: u64,
}

fn read_stderr(child: &mut Child) -> Arc<Mutex<String>> {
    let text = Arc::new(Mutex::new(String::new()));
    let mut err = child.stderr.take().unwrap();
    let sink = text.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = err.read(&mut buf) {
            if n == 0 {
                break;
            }
            sink.lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    });
    text
}

fn read_lines(stdout: ChildStdout) -> Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let v = serde_json::from_str(&line).unwrap_or_else(|_| json!({ "not_json": line }));
            if tx.send(v).is_err() {
                break;
            }
        }
    });
    rx
}

impl Serve {
    fn start(d: &Dirs) -> Serve {
        let mut child = d.command().spawn().unwrap();
        let lines = read_lines(child.stdout.take().unwrap());
        let stderr = read_stderr(&mut child);
        Serve {
            stdin: child.stdin.take(),
            child,
            lines,
            seen: Vec::new(),
            used: HashSet::new(),
            stderr,
            next_id: 1,
        }
    }

    /// Starts serve and returns the `serve_ready` payload, which must be its first line.
    fn ready(d: &Dirs) -> (Serve, Value) {
        let mut s = Serve::start(d);
        let first = s.next_line();
        assert_eq!(first["event"], "serve_ready", "first line: {first}");
        (s, first["payload"].clone())
    }

    fn next_line(&mut self) -> Value {
        let v = self
            .lines
            .recv_timeout(WAIT)
            .unwrap_or_else(|e| panic!("no line from serve ({e}); stderr: {}", self.stderr()));
        assert!(
            v.get("not_json").is_none(),
            "serve wrote a non-JSON line: {v}"
        );
        assert_ne!(v["event"], "menu", "serve never sends `menu`");
        self.seen.push(v.clone());
        v
    }

    fn stderr(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }

    fn write(&mut self, line: &str) {
        let s = self.stdin.as_mut().expect("stdin closed");
        s.write_all(line.as_bytes()).unwrap();
        s.write_all(b"\n").unwrap();
        s.flush().unwrap();
    }

    fn send(&mut self, cmd: &str, req: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({"v": 1, "id": id, "cmd": cmd, "req": req}).to_string());
        id
    }

    /// The first line not taken yet that `want` accepts; reads on until one comes.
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

    /// The reply line to request `id` (`id` 0: the next protocol error).
    fn reply(&mut self, id: u64) -> Value {
        self.take(|l| l["id"] == json!(id) && (l.get("ok").is_some() || l.get("err").is_some()))
    }

    fn call(&mut self, cmd: &str, req: Value) -> Value {
        let id = self.send(cmd, req);
        self.reply(id)
    }

    fn ok(&mut self, cmd: &str, req: Value) -> Value {
        let r = self.call(cmd, req.clone());
        assert!(r.get("ok").is_some(), "{cmd} {req}: {r}");
        r["ok"].clone()
    }

    fn err(&mut self, cmd: &str, req: Value) -> Value {
        let r = self.call(cmd, req.clone());
        assert!(r.get("err").is_some(), "{cmd} {req}: {r}");
        r["err"].clone()
    }

    /// The `job_done` payload of `job`; a `job_failed` for it fails the test.
    fn job_done(&mut self, job: &Value) -> Value {
        let job = job.clone();
        let end = self.take(|l| {
            (l["event"] == "job_done" || l["event"] == "job_failed") && l["payload"]["job"] == job
        });
        assert_eq!(end["event"], "job_done", "{end}");
        end["payload"].clone()
    }

    /// Adds `dir` to the library and hashes `file` through serve; the file's hash.
    fn add_photo(&mut self, dir: &Path, file: &Path) -> String {
        self.ok("library_add_folder", json!({ "path": dir }));
        let job = self.ok("library_ensure_hashed", json!({ "path": file }));
        let done = self.job_done(&job);
        done["result"]["value"].as_str().unwrap().to_string()
    }

    /// Closes stdin and waits for the exit; (exit code, stderr).
    fn quit(mut self) -> (i32, String) {
        drop(self.stdin.take());
        let code = wait_exit(&mut self.child, QUIT_DEADLINE + Duration::from_secs(5));
        // Let the stderr thread drain what is left.
        std::thread::sleep(Duration::from_millis(50));
        (code, self.stderr())
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Waits up to `limit` for the child to exit; its code. Past the limit the test fails.
fn wait_exit(child: &mut Child, limit: Duration) -> i32 {
    let until = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code().unwrap_or(-1);
        }
        assert!(
            Instant::now() < until,
            "serve did not exit within {limit:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ring_files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with("-frames.bin"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Slot `slot` of the ring file as the client copies it: (`gen`, payload).
fn read_slot(ring: &Path, slot: u64) -> (u64, Vec<u8>) {
    let f = std::fs::File::open(ring).unwrap();
    let mut head = [0u8; 16];
    f.read_exact_at(&mut head, slot * SLOT_BYTES).unwrap();
    let gen = u64::from_le_bytes(head[..8].try_into().unwrap());
    let len = u64::from_le_bytes(head[8..].try_into().unwrap());
    let mut body = vec![0u8; len as usize];
    f.read_exact_at(&mut body, slot * SLOT_BYTES + 16).unwrap();
    (gen, body)
}

/// The frames of a payload, walked by their own S09 §3.6 headers: (request_id, w, h, kind).
fn walk(mut payload: &[u8]) -> Vec<(u64, u32, u32, u8)> {
    let mut out = Vec::new();
    while !payload.is_empty() {
        let id = u64::from_le_bytes(payload[0..8].try_into().unwrap());
        let w = u32::from_le_bytes(payload[16..20].try_into().unwrap());
        let h = u32::from_le_bytes(payload[20..24].try_into().unwrap());
        let size = 32 + (w as usize) * (h as usize) * 4;
        assert!(
            w >= 1 && h >= 1 && size <= payload.len(),
            "bad frame header"
        );
        out.push((id, w, h, payload[24]));
        payload = &payload[size..];
    }
    out
}

fn view() -> Value {
    json!({"zoom": "fit", "center": [0.5, 0.5], "viewport": [400, 300]})
}

fn render_req(session: &Value, request_id: u64, doc: &str) -> Value {
    json!({
        "session": session, "request_id": request_id, "doc_json": doc, "view": view(),
        "before": false, "clip_highlights": false, "clip_shadows": false, "dragging": false
    })
}

struct NoEmit;

impl Emit for NoEmit {
    fn emit(&self, _: Event) {}
}

#[test]
fn s14_a1_envelope_round_trip() {
    let d = Dirs::new("a1");
    let (dir, files) = d.photos("shoot", 1);
    // A request written before serve has started is answered after `serve_ready`.
    let mut s = Serve::start(&d);
    let early = s.send("preview_backend", Value::Null);
    let first = s.next_line();
    assert_eq!(first["event"], "serve_ready", "{first}");
    let ready = &first["payload"];
    assert_eq!(ready["protocol"], 1);
    assert_eq!(ready["supported"], json!([1]));
    assert_eq!(ready["slots"], 4);
    assert_eq!(ready["slot_bytes"], SLOT_BYTES);
    let pid = ready["pid"].as_u64().unwrap();
    assert_eq!(pid, u64::from(s.child.id()));
    assert_eq!(
        ready["ring"],
        json!(d.ring_dir().join(format!("{pid}-frames.bin")))
    );
    // `preview_backend` with `"req":null` answers a `Backend`.
    let backend = s.reply(early);
    assert!(backend["ok"].get("cpu").is_some(), "{backend}");

    let hash = s.add_photo(&dir, &files[0]);
    let state = s.ok("library_state", json!({ "hash": hash }));

    // Two requests sent together, the slower first: both answered, matched by `id`.
    let slow = s.send("preview_open", json!({"path": files[0], "wb": "as_shot"}));
    let quick = s.send("preview_backend", Value::Null);
    let quick_reply = s.reply(quick);
    let slow_reply = s.reply(slow);
    assert!(quick_reply["ok"].get("cpu").is_some(), "{quick_reply}");
    assert!(slow_reply["ok"].is_u64(), "{slow_reply}");
    let (code, _) = s.quit();
    assert_eq!(code, 0);

    // The same library, called directly, answers the same `PhotoState`.
    let lib = Library::open_in(&d.data.join("library"), &d.cache).unwrap();
    let app = AppState::new(lib, Engine::new(false));
    let direct = api::commands::library_state(&app, &NoEmit, HashReq { hash }).unwrap();
    assert_eq!(state, serde_json::to_value(direct).unwrap());
}

#[test]
fn s14_a2_strict_envelope() {
    let d = Dirs::new("a2");
    let (dir, files) = d.photos("shoot", 1);
    let (mut s, _) = Serve::ready(&d);
    let hash = s.add_photo(&dir, &files[0]);
    let before = s.ok("library_state", json!({ "hash": hash }));

    let lines = [
        json!({"v": 1, "id": 101, "cmd": "library_state", "req": {"hash": hash}, "x": 1}),
        json!({"v": 2, "id": 102, "cmd": "library_state", "req": {"hash": hash}}),
        json!({"v": 1, "id": 103, "cmd": "nope", "req": null}),
        json!({"v": 1, "id": 104, "cmd": "library_state", "req": {"hash": 5}}),
        json!({"v": 1, "id": 105, "cmd": "library_state", "req": {"hash": hash, "extra": true}}),
        // A write command with an unknown `req` key writes nothing.
        json!({"v": 1, "id": 106, "cmd": "library_commit", "req": {
            "hash": hash, "doc_json": DOC_EXPOSURE, "origin": "edit", "reason": null, "x": 1}}),
    ];
    for line in &lines {
        s.write(&line.to_string());
        let id = line["id"].as_u64().unwrap();
        let r = s.reply(id);
        assert_eq!(r["err"]["code"], "E_IPC_ARG", "{line}: {r}");
        assert_eq!(r["err"]["message"], GENERIC, "{r}");
        // Serve keeps running: the next `library_state` still answers, unchanged.
        assert_eq!(s.ok("library_state", json!({ "hash": hash })), before);
    }

    let nine_mib = "x".repeat(9 << 20);
    for bad in ["not json", r#"{"id":"7"}"#, nine_mib.as_str()] {
        s.write(bad);
        let r = s.reply(0);
        assert_eq!(r["err"]["code"], "E_IPC_ARG", "{r}");
        assert_eq!(r["err"]["message"], GENERIC, "{r}");
        assert_eq!(s.ok("library_state", json!({ "hash": hash })), before);
    }
    let (code, stderr) = s.quit();
    assert_eq!((code, stderr.as_str()), (0, ""));
}

#[test]
fn s14_a5_job_event_order() {
    let d = Dirs::new("a5");
    let (dir, _) = d.photos("three", 3);
    let (mut s, _) = Serve::ready(&d);
    let folder = s.ok("library_add_folder", json!({ "path": dir }));
    // Lines from here on belong to the scan (the folder's own `library_changed` came before).
    let start = s.seen.len();
    let job = s.ok(
        "library_scan",
        json!({"folder": folder, "show_paired_jpegs": false}),
    );
    let done = s.job_done(&job);
    assert_eq!(done["kind"], "scan");
    assert_eq!(done["result"]["kind"], "scan");
    assert_eq!(done["result"]["value"]["new_pending"], 3, "{done}");
    assert_eq!(done["result"]["value"]["cancelled"], false, "{done}");

    let at = |pred: &dyn Fn(&Value) -> bool| -> Vec<usize> {
        s.seen
            .iter()
            .enumerate()
            .filter(|(_, l)| pred(l))
            .map(|(i, _)| i)
            .collect()
    };
    let done_at = at(&|l| l["event"] == "job_done" && l["payload"]["job"] == job);
    assert_eq!(done_at.len(), 1);
    let progress = at(&|l| l["event"] == "job_progress" && l["payload"]["job"] == job);
    assert!(!progress.is_empty(), "no job_progress");
    let changed: Vec<usize> = at(&|l| l["event"] == "library_changed")
        .into_iter()
        .filter(|&i| i >= start)
        .collect();
    assert!(!changed.is_empty(), "no library_changed for the scan");
    for i in progress.iter().chain(&changed) {
        assert!(*i < done_at[0], "line {i} came after job_done");
    }
    // Nothing of the job comes after its `job_done`, and `menu` never comes (checked per line).
    let (code, _) = s.quit();
    assert_eq!(code, 0);
}

#[test]
fn s14_a9_ring_file_lifetime() {
    let d = Dirs::new("a9");
    let ring_dir = d.ring_dir();
    std::fs::create_dir_all(&ring_dir).unwrap();
    // A stale ring nobody holds.
    std::fs::write(ring_dir.join("999999-frames.bin"), b"stale").unwrap();

    let (a, ready) = Serve::ready(&d);
    let ring = PathBuf::from(ready["ring"].as_str().unwrap());
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&ring_dir), 0o700);
    assert_eq!(mode(&ring), 0o600);
    let meta = std::fs::metadata(&ring).unwrap();
    assert_eq!(meta.len(), RING_LEN);
    assert!(
        meta.blocks() * 512 >= RING_LEN,
        "the ring is sparse: {} blocks",
        meta.blocks()
    );
    let a_name = ring.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        ring_files(&ring_dir),
        vec![a_name.clone()],
        "stale ring kept"
    );

    // A second serve leaves the first one's locked ring alone.
    let (b, ready_b) = Serve::ready(&d);
    let ring_b = PathBuf::from(ready_b["ring"].as_str().unwrap());
    assert!(ring.exists() && ring_b.exists());
    assert_eq!(b.quit().0, 0);
    assert!(!ring_b.exists(), "a clean quit deletes the ring");

    // SIGKILL leaves the ring; the next start deletes it.
    let mut a = a;
    a.child.kill().unwrap();
    a.child.wait().unwrap();
    assert!(ring.exists(), "a killed serve leaves its ring");
    let (c, ready_c) = Serve::ready(&d);
    assert!(!ring.exists(), "the next start deletes the stale ring");
    let ring_c = PathBuf::from(ready_c["ring"].as_str().unwrap());
    assert_eq!(c.quit().0, 0);
    assert!(!ring_c.exists());
    assert!(ring_files(&ring_dir).is_empty());
}

#[test]
fn s14_a14_edit_panel_through_serve() {
    let d = Dirs::new("a14");
    let (mut s, _) = Serve::ready(&d);
    let panel = s.ok("edit_panel", Value::Null);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/panel.json");
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(panel, fixture);
    assert_eq!(
        panel,
        serde_json::to_value(rawflow_core::edit::panel()).unwrap()
    );
    assert_eq!(s.quit().0, 0);
}

#[test]
fn s14_a24_edit_round_trip_through_serve() {
    let d = Dirs::new("a24");
    let (dir, files) = d.photos("shoot", 1);
    let (mut s, ready) = Serve::ready(&d);
    let ring = PathBuf::from(ready["ring"].as_str().unwrap());
    let hash = s.add_photo(&dir, &files[0]);
    let h = json!({ "hash": hash });

    // Open the photo and render it with Exposure changed.
    let session = s.ok("preview_open", json!({"path": files[0], "wb": "as_shot"}));
    let frame = s.ok("preview_render", render_req(&session, 1, DOC_EXPOSURE));
    assert_eq!(
        (frame["count"].clone(), frame["kind"].clone()),
        (json!(1), json!(0))
    );
    assert_eq!(frame["session"], session);
    let (gen, payload) = read_slot(&ring, frame["slot"].as_u64().unwrap());
    assert_eq!(gen, frame["gen"].as_u64().unwrap());
    assert_eq!(payload.len() as u64, frame["len"].as_u64().unwrap());
    let frames = walk(&payload);
    assert_eq!(
        frames,
        vec![(
            1,
            frame["w"].as_u64().unwrap() as u32,
            frame["h"].as_u64().unwrap() as u32,
            0
        )]
    );

    // Commit, undo, redo.
    let commit = json!({"hash": hash, "doc_json": DOC_EXPOSURE, "origin": "edit", "reason": null});
    assert_eq!(s.ok("library_commit", commit), json!(true));
    let committed = s.ok("library_state", h.clone());
    assert_eq!(s.ok("library_undo", h.clone()), json!(true));
    assert_ne!(
        s.ok("library_state", h.clone())["document"],
        committed["document"]
    );
    assert_eq!(s.ok("library_redo", h.clone()), json!(true));
    let redone = s.ok("library_state", h.clone());
    assert_eq!(redone["document"], committed["document"]);
    // The core keeps one entry per commit and moves a cursor on undo and redo (S01 §2.10), so the
    // history is the initial entry and the edit, with the cursor back on the edit (S14-A24).
    let history = s.ok("library_history", h.clone());
    let entries: Vec<(&str, bool)> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["origin"].as_str().unwrap(), e["is_cursor"] == true))
        .collect();
    assert_eq!(
        entries,
        vec![("edit", true), ("initial", false)],
        "{history}"
    );
    s.ok("preview_close", json!({ "session": session }));
    assert_eq!(s.quit().0, 0);

    // After a restart the last state is there.
    let (mut s, _) = Serve::ready(&d);
    assert_eq!(
        s.ok("library_state", h.clone())["document"],
        committed["document"]
    );
    assert_eq!(s.ok("library_history", h), history);
    assert_eq!(s.quit().0, 0);
}

#[test]
fn s14_a25_serve_logs_to_file() {
    // An unwritable data dir: serve still starts, says once on stderr that the log cannot open,
    // and answers the library's open error.
    let d = Dirs::new("a25");
    std::fs::set_permissions(&d.data, std::fs::Permissions::from_mode(0o500)).unwrap();
    let (mut s, _) = Serve::ready(&d);
    let err = s.err("library_state", json!({"hash": "ab"}));
    assert_eq!(err["code"], "E_LIBRARY_IO", "{err}");
    let err2 = s.err("library_folders", Value::Null);
    assert_eq!(err2["code"], "E_LIBRARY_IO", "{err2}");
    let (code, stderr) = s.quit();
    std::fs::set_permissions(&d.data, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(code, 0);
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "{stderr}");
    assert!(lines[0].contains("cannot open the log"), "{stderr}");

    // A normal run: a core error goes to the log, scrubbed, and stderr stays empty.
    let d = Dirs::new("a25b");
    let (dir, files) = d.photos("shoot", 1);
    let (mut s, _) = Serve::ready(&d);
    let hash = s.add_photo(&dir, &files[0]);
    let bad = json!({"hash": hash, "doc_json": "{", "origin": "edit", "reason": null});
    assert_eq!(s.err("library_commit", bad)["code"], "E_DOC_PARSE");
    let (code, stderr) = s.quit();
    assert_eq!((code, stderr.as_str()), (0, ""));
    let log = d.log();
    assert!(
        log.lines().any(|l| l.contains("E_DOC_PARSE")),
        "no E_DOC_PARSE line in the log: {log}"
    );
    assert!(
        !log.contains(d.root.to_str().unwrap()),
        "the log holds an unscrubbed path: {log}"
    );
}

/// The A27 script: each step is a request; a step's reply may feed later steps.
fn a27_script(s: &mut Serve, d: &Dirs) -> Vec<(Value, Value)> {
    let (dir, files) = d.photos("shoot", 1);
    let mut out = Vec::new();
    let mut step = |s: &mut Serve, cmd: &str, req: Value| -> Value {
        let id = s.send(cmd, req.clone());
        let reply = s.reply(id);
        out.push((
            json!({"v": 1, "id": id, "cmd": cmd, "req": req}),
            reply.clone(),
        ));
        if job_kind(cmd) {
            s.job_done(&reply["ok"]);
        }
        reply
    };
    step(s, "preview_backend", Value::Null);
    step(s, "library_add_folder", json!({ "path": dir }));
    step(s, "library_ensure_hashed", json!({ "path": files[0] }));
    let hash = s.seen.iter().find(|l| l["event"] == "job_done").unwrap()["payload"]["result"]
        ["value"]
        .clone();
    let h = json!({ "hash": hash });
    step(s, "library_state", h.clone());
    let commit = json!({"hash": hash, "doc_json": DOC_EXPOSURE, "origin": "edit", "reason": null});
    step(s, "library_commit", commit);
    step(s, "library_undo", h.clone());
    step(s, "library_redo", h.clone());
    step(s, "library_state", h.clone());
    let session = step(
        s,
        "preview_open",
        json!({"path": files[0], "wb": "as_shot"}),
    )["ok"]
        .clone();
    step(s, "preview_render", render_req(&session, 1, DOC_EXPOSURE));
    step(s, "preview_close", json!({ "session": session }));
    let bad = json!({"hash": hash, "doc_json": "{", "origin": "edit", "reason": null});
    step(s, "library_commit", bad);
    step(s, "nope", Value::Null);
    step(s, "library_state", json!({"hash": 5}));
    out
}

fn job_kind(cmd: &str) -> bool {
    api::commands()
        .iter()
        .any(|c| c.name == cmd && c.kind == Kind::Job)
}

/// `v` with every string's `root` replaced by `$ROOT`, or back with `to_root`.
fn swap_root(v: &Value, from: &str, to: &str) -> Value {
    match v {
        Value::String(s) => Value::String(s.replace(from, to)),
        Value::Array(a) => Value::Array(a.iter().map(|x| swap_root(x, from, to)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), swap_root(x, from, to)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Every key of `want` is in `got` with the same value (`ms` ignored, new keys in `got` allowed).
fn holds(got: &Value, want: &Value, at: &str) -> Result<(), String> {
    match (got, want) {
        (Value::Object(g), Value::Object(w)) => {
            for (k, wv) in w {
                if k == "ms" {
                    continue;
                }
                let gv = g.get(k).ok_or_else(|| format!("{at}.{k} is missing"))?;
                holds(gv, wv, &format!("{at}.{k}"))?;
            }
            Ok(())
        }
        (Value::Array(g), Value::Array(w)) if g.len() == w.len() => g
            .iter()
            .zip(w)
            .enumerate()
            .try_for_each(|(i, (gv, wv))| holds(gv, wv, &format!("{at}[{i}]"))),
        _ if got == want => Ok(()),
        _ => Err(format!("{at}: got {got}, recorded {want}")),
    }
}

#[test]
fn s14_a27_old_protocol_fixture() {
    let path = fixture("v1.jsonl");
    if std::env::var_os("RAWFLOW_BLESS").is_some() {
        let d = Dirs::new("a27rec");
        let (mut s, _) = Serve::ready(&d);
        let root = d.root.to_str().unwrap().to_string();
        let mut text = String::new();
        for (req, reply) in a27_script(&mut s, &d) {
            let line = json!({"request": swap_root(&req, &root, "$ROOT"),
                              "reply": swap_root(&reply, &root, "$ROOT")});
            text.push_str(&line.to_string());
            text.push('\n');
        }
        assert_eq!(s.quit().0, 0);
        std::fs::write(&path, text).unwrap();
    }

    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; record it with RAWFLOW_BLESS=1", path.display()));
    let d = Dirs::new("a27");
    d.photos("shoot", 1);
    let root = d.root.to_str().unwrap().to_string();
    let (mut s, _) = Serve::ready(&d);
    let mut n = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let rec: Value = serde_json::from_str(line).unwrap();
        let req = swap_root(&rec["request"], "$ROOT", &root);
        s.write(&req.to_string());
        let reply = s.reply(req["id"].as_u64().unwrap());
        let got = swap_root(&reply, &root, "$ROOT");
        if let Err(e) = holds(&got, &rec["reply"], "reply") {
            panic!("{}: {e}", rec["request"]);
        }
        if job_kind(req["cmd"].as_str().unwrap()) {
            s.job_done(&reply["ok"]);
        }
        n += 1;
    }
    assert!(n >= 10, "the fixture holds only {n} requests");
    assert_eq!(s.quit().0, 0);
}

#[test]
fn s14_a28_dispatch_covers_registry() {
    let d = Dirs::new("a28");
    let (mut s, _) = Serve::ready(&d);
    let names: Vec<&str> = api::commands().iter().map(|c| c.name).collect();
    assert!(names.contains(&"edit_panel"));
    for name in &names {
        // A string is no command's request type, so each answers E_IPC_ARG from its own row.
        let err = s.err(name, json!("wrongly typed"));
        assert_eq!(err["code"], "E_IPC_ARG", "{name}: {err}");
    }
    // The control: an unknown name is logged as such, so the check below can see one.
    s.err("nope", Value::Null);
    assert_eq!(s.quit().0, 0);
    let log = d.log();
    let unknown: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("unknown command"))
        .collect();
    assert_eq!(unknown.len(), 1, "{unknown:?}");
    assert!(unknown[0].contains("\"nope\""), "{unknown:?}");
}

#[test]
fn s14_a29_look_thumbs_one_slot() {
    let d = Dirs::new("a29");
    let (_, files) = d.photos("shoot", 1);
    let (mut s, ready) = Serve::ready(&d);
    let ring = PathBuf::from(ready["ring"].as_str().unwrap());
    let session = s.ok("preview_open", json!({"path": files[0], "wb": "as_shot"}));
    let ids = ["alpine-clear", "amber-dusk", "blue-hour"];
    let f = s.ok(
        "preview_look_thumbs",
        json!({"session": session, "request_id": 7, "doc_json": r#"{"v":2}"#,
               "preset_ids": ids, "long_edge": 160}),
    );
    assert_eq!(
        (f["count"].clone(), f["kind"].clone()),
        (json!(3), json!(3)),
        "{f}"
    );
    let (gen, payload) = read_slot(&ring, f["slot"].as_u64().unwrap());
    assert_eq!(gen, f["gen"].as_u64().unwrap());
    assert_eq!(payload.len() as u64, f["len"].as_u64().unwrap());
    let frames = walk(&payload);
    assert_eq!(frames.len(), 3);
    for (id, w, h, kind) in frames {
        assert_eq!((id, kind), (7, 3));
        assert!(w.max(h) <= 160, "{w}x{h}");
    }
    assert_eq!(s.quit().0, 0);
}

#[test]
fn s14_a35_stdout_error_quits() {
    let d = Dirs::new("a35");
    let mut child = d.command().spawn().unwrap();
    let stderr = read_stderr(&mut child);
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let ready: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(ready["event"], "serve_ready");
    let ring = PathBuf::from(ready["payload"]["ring"].as_str().unwrap());
    assert!(ring.exists());

    // The client goes away: the read end of stdout closes, then one more request comes.
    drop(out);
    let mut stdin = child.stdin.take().unwrap();
    let started = Instant::now();
    stdin
        .write_all(b"{\"v\":1,\"id\":1,\"cmd\":\"preview_backend\",\"req\":null}\n")
        .unwrap();
    stdin.flush().unwrap();
    let code = wait_exit(&mut child, QUIT_DEADLINE);
    assert!(started.elapsed() <= QUIT_DEADLINE);
    drop(stdin);
    assert_eq!(code, 1);
    assert!(!ring.exists(), "the ring file is left");
    let log = std::fs::read_to_string(d.data.join("logs/rawflow.log")).unwrap();
    let writes: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("stdout write failed"))
        .collect();
    assert_eq!(writes.len(), 1, "{log}");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(stderr.lock().unwrap().as_str(), "");
}
