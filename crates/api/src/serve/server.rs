// SPDX-License-Identifier: GPL-3.0-or-later
//! The serve loop (S14 §2.2, §2.9): one stdout writer thread fed by one channel, one stdin reader
//! thread, one thread per request against the shared `AppState`, and the quit sequence.
//!
//! `serve_ready` is queued on the writer channel before the reader starts, so it is always the
//! first line. Raw replies go into the frame ring first; their reply (a `FrameRef`) is queued only
//! after the ring write finished (§2.2 item 5).

use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::protocol::{
    parse_request, read_line, EventLine, FrameRef, Line, ReplyBody, ReplyLine, ServeReady,
    PROTOCOL, SUPPORTED_PROTOCOLS,
};
use super::ring::{Ring, RingError, SLOTS, SLOT_BYTES};
use crate::commands::AppState;
use crate::error::IpcError;
use crate::jobs::{Emit, Event};
use crate::registry::{dispatch, Reply};

/// At most this many requests run at once; at the cap the reader waits (§2.2 item 1).
pub const MAX_IN_FLIGHT: usize = 32;

/// How long quit waits for request threads in flight, in total (§2.9 item 2 step 3).
pub const REQUEST_WAIT: Duration = Duration::from_secs(1);

/// How long quit gives the writer to write what is queued (§2.9 item 2 step 4).
pub const WRITER_WAIT: Duration = Duration::from_millis(500);

/// The S09 §3.6 frame header.
const FRAME_HEADER: usize = 32;

/// How serve ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// End of input: exit code 0.
    Eof,
    /// A stdout write error (the client has gone): exit code 1 (§2.2 item 6).
    WriteError,
}

/// Why serve could not start, exit 1: the ring could not be created or filled (§2.5 item 2), or
/// `serve_ready` could not be written (a ring path that is not UTF-8 does not serialise).
#[derive(Debug)]
pub enum StartError {
    Ring(RingError),
    Ready(serde_json::Error),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Ring(e) => e.fmt(f),
            StartError::Ready(e) => write!(f, "serve_ready did not serialise: {e}"),
        }
    }
}

impl std::error::Error for StartError {}

/// What the writer thread receives.
enum Out {
    Line(String),
    /// Write nothing more; answer on the sender once everything before it is written.
    Stop(Sender<()>),
}

/// Why the main thread starts quitting.
enum Quit {
    Eof,
    WriteError,
}

/// `Emit` for serve: each event becomes an `{"event":…,"payload":…}` line on the writer channel,
/// so a job's `library_changed` keeps its place before its `job_done` (§2.2 item 3).
struct ServeEmit {
    out: Sender<Out>,
}

impl Emit for ServeEmit {
    fn emit(&self, event: Event) {
        // `menu` only comes from the Tauri menu (§2.3 item 3).
        if matches!(event, Event::Menu(_)) {
            return;
        }
        let payload = match event.payload() {
            Ok(p) => p,
            Err(e) => {
                crate::log::bug(
                    "E_INTERNAL",
                    &format!(
                        "the payload of event {} did not serialise: {e}",
                        event.name()
                    ),
                );
                return;
            }
        };
        let line = EventLine {
            event: event.name().to_string(),
            payload,
        };
        send_json(&self.out, &line);
    }
}

/// Queues one JSON line. A send fails only once the writer has stopped; then the line is dropped.
fn send_json(out: &Sender<Out>, value: &impl serde::Serialize) {
    match serde_json::to_string(value) {
        Ok(line) => {
            let _ = out.send(Out::Line(line));
        }
        Err(e) => crate::log::bug(
            "E_INTERNAL",
            &format!("a serve line did not serialise: {e}"),
        ),
    }
}

fn reply(out: &Sender<Out>, id: u64, body: ReplyBody) {
    send_json(out, &ReplyLine { id, body });
}

/// Requests in flight: the count and a condvar woken whenever it falls.
#[derive(Default)]
struct InFlight {
    count: Mutex<usize>,
    fell: Condvar,
}

impl InFlight {
    /// Waits while `MAX_IN_FLIGHT` requests run, then counts one more.
    fn enter(&self) {
        let guard = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        let mut count = self
            .fell
            .wait_while(guard, |c| *c >= MAX_IN_FLIGHT)
            .unwrap_or_else(PoisonError::into_inner);
        *count += 1;
    }

    fn leave(&self) {
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        *count = count.saturating_sub(1);
        self.fell.notify_all();
    }

    /// Waits up to `limit` for every request to end; the count still running.
    fn wait_idle(&self, limit: Duration) -> usize {
        let guard = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        let (count, _) = self
            .fell
            .wait_timeout_while(guard, limit, |c| *c > 0)
            .unwrap_or_else(PoisonError::into_inner);
        *count
    }
}

/// Leaves the in-flight count when the request thread ends, also on a panic.
struct Leave(Arc<InFlight>);

impl Drop for Leave {
    fn drop(&mut self) {
        self.0.leave();
    }
}

/// Runs serve on `input` and `output` until end of input or a write error (§2.1 item 5). The ring
/// is created in `ring_dir` (`<cache_dir>/serve/`) before anything is written.
pub fn run(
    state: Arc<AppState>,
    input: impl BufRead + Send + 'static,
    output: impl Write + Send + 'static,
    ring_dir: &Path,
) -> Result<Exit, StartError> {
    let ring = Arc::new(Ring::create(ring_dir, SLOT_BYTES).map_err(StartError::Ring)?);
    let ring_path = ring.path().to_path_buf();
    let ready = ServeReady {
        protocol: PROTOCOL,
        supported: SUPPORTED_PROTOCOLS.to_vec(),
        pid: std::process::id(),
        ring: ring_path.clone(),
        slots: SLOTS,
        slot_bytes: SLOT_BYTES,
        backend: state.engine.backend(),
    };
    // Serialised before anything is written: a client must never get a `serve_ready` without
    // its payload. On error the ring drops here and deletes its file.
    let ready = serde_json::to_value(&ready).map_err(StartError::Ready)?;
    let (out_tx, out_rx) = mpsc::channel::<Out>();
    let (quit_tx, quit_rx) = mpsc::channel::<Quit>();

    // The writer starts first; `serve_ready` is its first line (§2.2 item 1).
    {
        let quit_tx = quit_tx.clone();
        thread::spawn(move || writer(output, out_rx, quit_tx));
    }
    send_json(
        &out_tx,
        &EventLine {
            event: "serve_ready".to_string(),
            payload: ready,
        },
    );

    let emit: Arc<dyn Emit> = Arc::new(ServeEmit {
        out: out_tx.clone(),
    });
    let in_flight = Arc::new(InFlight::default());
    let stop = Arc::new(AtomicBool::new(false));
    {
        let (state, emit, ring, in_flight, stop, out_tx) = (
            state.clone(),
            emit.clone(),
            ring.clone(),
            in_flight.clone(),
            stop.clone(),
            out_tx.clone(),
        );
        thread::spawn(move || {
            reader(input, &state, &emit, &ring, &in_flight, &stop, &out_tx);
            let _ = quit_tx.send(Quit::Eof);
        });
    }

    // The quit sequence (§2.9 item 2): the first of end of input or a write error.
    let exit = match quit_rx.recv() {
        Ok(Quit::WriteError) => Exit::WriteError,
        Ok(Quit::Eof) | Err(_) => Exit::Eof,
    };
    // 1. Stop reading: the reader starts no request after this, and no job starts either (as
    // the Tauri quit path does). A reader blocked in a read is abandoned; process exit ends it.
    state.jobs.start_quit();
    stop.store(true, Ordering::SeqCst);
    // 2. Cancel jobs and wait up to QUIT_WAIT.
    if !crate::wind_down(&state.jobs, crate::QUIT_WAIT) {
        ::log::info!("serve quit: a job was still running after the quit wait; abandoned");
    }
    // 3. Requests in flight get REQUEST_WAIT in total.
    let left = in_flight.wait_idle(REQUEST_WAIT);
    if left > 0 {
        ::log::info!("serve quit: {left} request(s) still running; abandoned");
    }
    // 4. The writer gets WRITER_WAIT for what is queued.
    let (ack_tx, ack_rx) = mpsc::channel();
    if out_tx.send(Out::Stop(ack_tx)).is_ok() {
        let _ = ack_rx.recv_timeout(WRITER_WAIT);
    }
    // 5. Delete the ring file. Abandoned threads may still hold the `Ring`, so its `Drop` may
    // never run; the file goes now.
    let _ = fs::remove_file(&ring_path);
    Ok(exit)
}

/// Tells the main thread to quit as after a write error if the writer thread unwinds: a writer that
/// panicked can write no reply, so serve must exit (code 1) for the client to see it gone and
/// restart it, instead of reading requests it can never answer.
struct WriterPanic(Sender<Quit>);

impl Drop for WriterPanic {
    fn drop(&mut self) {
        if thread::panicking() {
            let _ = self.0.send(Quit::WriteError);
        }
    }
}

/// The stdout writer: one line per message, flushed. On the first write error it logs once, tells
/// the main thread to quit, and writes nothing more (§2.2 item 6). A panic here quits the same way.
fn writer(mut output: impl Write, rx: Receiver<Out>, quit: Sender<Quit>) {
    let _panic = WriterPanic(quit.clone());
    let mut failed = false;
    for msg in rx {
        match msg {
            Out::Line(line) if !failed => {
                let r = output
                    .write_all(line.as_bytes())
                    .and_then(|()| output.write_all(b"\n"))
                    .and_then(|()| output.flush());
                if let Err(e) = r {
                    ::log::error!("serve: stdout write failed, quitting: {e}");
                    failed = true;
                    let _ = quit.send(Quit::WriteError);
                }
            }
            Out::Line(_) => {}
            Out::Stop(ack) => {
                let _ = ack.send(());
                return;
            }
        }
    }
}

/// The stdin reader: one request thread per line; never waits for an answer, except at the
/// in-flight cap.
fn reader(
    mut input: impl BufRead,
    state: &Arc<AppState>,
    emit: &Arc<dyn Emit>,
    ring: &Arc<Ring>,
    in_flight: &Arc<InFlight>,
    stop: &AtomicBool,
    out: &Sender<Out>,
) {
    let mut buf = Vec::new();
    loop {
        let got = read_line(&mut input, &mut buf);
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match got {
            Ok(Line::Eof) => return,
            Err(e) => {
                ::log::error!("serve: stdin read failed, quitting: {e}");
                return;
            }
            Ok(Line::TooLong) => reply(
                out,
                0,
                ReplyBody::Err(IpcError::ipc_arg(format_args!(
                    "request line longer than {} bytes",
                    super::protocol::MAX_LINE
                ))),
            ),
            Ok(Line::Line) => match parse_request(&buf) {
                Err(rejected) => reply(
                    out,
                    rejected.id,
                    ReplyBody::Err(IpcError::ipc_arg(rejected.cause)),
                ),
                Ok(req) => {
                    in_flight.enter();
                    let leave = Leave(in_flight.clone());
                    let id = req.id;
                    let (state, emit, ring, to_out) =
                        (state.clone(), emit.clone(), ring.clone(), out.clone());
                    let spawned = thread::Builder::new()
                        .name(format!("serve-req-{id}"))
                        .spawn(move || {
                            let _leave = leave;
                            // `dispatch` has its own guard; this one also covers `answer`'s ring
                            // write, so a panic anywhere still gets a reply, never silence.
                            let body = crate::error::guard(|| {
                                Ok(answer(&state, &emit, &ring, &req.cmd, req.req))
                            })
                            .unwrap_or_else(ReplyBody::Err);
                            reply(&to_out, req.id, body);
                        });
                    if let Err(e) = spawned {
                        // The closure (and its `Leave`) was dropped, so the count is already
                        // right. The request still gets an answer, never silence.
                        crate::log::bug(
                            "E_INTERNAL",
                            &format!("serve could not start a request thread: {e}"),
                        );
                        reply(out, id, ReplyBody::Err(IpcError::internal()));
                    }
                }
            },
        }
    }
}

/// Runs one command and turns its `Reply` into the reply body; a Raw row's bytes go into the ring.
fn answer(
    state: &Arc<AppState>,
    emit: &Arc<dyn Emit>,
    ring: &Ring,
    cmd: &str,
    req: Value,
) -> ReplyBody {
    // ponytail: `share_qr_png` is the one Raw row that is not a frame; its serve form is decided in
    // the Presets slice (§2.4). Until then serve refuses it instead of putting a PNG in the ring.
    if cmd == "share_qr_png" {
        return ReplyBody::Err(IpcError::ipc_arg(
            "share_qr_png is not served yet (S14 §2.4)",
        ));
    }
    match dispatch(state, emit, cmd, req) {
        Reply::Json(v) => ReplyBody::Ok(v),
        Reply::Err(e) => ReplyBody::Err(e),
        Reply::Bytes(bytes) => raw_reply(ring, cmd, &bytes),
    }
}

/// A Raw row's reply: its bytes go into the ring and the reply is their `FrameRef`. A payload the
/// ring refuses (larger than a slot, §2.5 item 6) is `E_INTERNAL`, logged as a bug with its size.
pub(super) fn raw_reply(ring: &Ring, cmd: &str, bytes: &[u8]) -> ReplyBody {
    match frame_ref(ring, bytes) {
        Ok(f) => match serde_json::to_value(f) {
            Ok(v) => ReplyBody::Ok(v),
            Err(e) => {
                crate::log::bug("E_INTERNAL", &format!("a FrameRef did not serialise: {e}"));
                ReplyBody::Err(IpcError::internal())
            }
        },
        Err(why) => {
            crate::log::bug("E_INTERNAL", &format!("{cmd}: {why}"));
            ReplyBody::Err(IpcError::internal())
        }
    }
}

/// The first frame's header fields (S09 §3.6): `request_id` 0–7, `session` 8–15, `w` 16–19,
/// `h` 20–23, `kind` 24, `backend` 25, `embedded` 26 (bit 0), skipped masks 27, `ms` (f32) 28–31.
struct Header {
    request_id: u64,
    session: u64,
    w: u32,
    h: u32,
    kind: u8,
    backend: u8,
    embedded: bool,
    ms: f32,
}

fn header(bytes: &[u8]) -> Option<Header> {
    let h: &[u8; FRAME_HEADER] = bytes.first_chunk()?;
    let u64_at =
        |i: usize| -> Option<u64> { Some(u64::from_le_bytes(*h.get(i..i + 8)?.first_chunk()?)) };
    let u32_at =
        |i: usize| -> Option<u32> { Some(u32::from_le_bytes(*h.get(i..i + 4)?.first_chunk()?)) };
    Some(Header {
        request_id: u64_at(0)?,
        session: u64_at(8)?,
        w: u32_at(16)?,
        h: u32_at(20)?,
        kind: *h.get(24)?,
        backend: *h.get(25)?,
        embedded: *h.get(26)? & 1 != 0,
        ms: f32::from_bits(u32_at(28)?),
    })
}

/// Walks the payload's frames (each a header plus `w × h × 4` bytes, back to back) and returns
/// their count; `None` unless they fill the payload exactly.
fn count_frames(mut bytes: &[u8]) -> Option<u32> {
    let mut count = 0u32;
    while !bytes.is_empty() {
        let h = header(bytes)?;
        if h.w == 0 || h.h == 0 {
            return None;
        }
        let size = usize::try_from(h.w)
            .ok()?
            .checked_mul(usize::try_from(h.h).ok()?)?
            .checked_mul(4)?
            .checked_add(FRAME_HEADER)?;
        bytes = bytes.get(size..)?;
        count = count.checked_add(1)?;
    }
    Some(count)
}

/// Writes a Raw payload into the ring and builds its `FrameRef` from the first frame's header.
fn frame_ref(ring: &Ring, bytes: &[u8]) -> Result<FrameRef, String> {
    let first = header(bytes)
        .ok_or_else(|| format!("payload of {} bytes has no frame header", bytes.len()))?;
    let count = count_frames(bytes)
        .ok_or_else(|| format!("payload of {} bytes is not whole frames", bytes.len()))?;
    let written = ring.write(bytes).map_err(|e| e.to_string())?;
    Ok(FrameRef {
        slot: written.slot,
        gen: written.gen,
        len: written.len,
        count,
        request_id: first.request_id,
        session: first.session,
        w: first.w,
        h: first.h,
        kind: first.kind,
        backend: first.backend,
        embedded: first.embedded,
        ms: f64::from(first.ms),
    })
}

/// Serve's panic hook (§2.8 item 1), installed once by the front door before [`run`]. A panic
/// outside `error::guard` (the writer, the reader, a thread a dependency starts) gets the
/// `log::panic_line` that `guard` writes for its own, then the previous hook runs (the default one
/// prints to stderr, never stdout). A panic inside `guard` is left to `guard`: logged once, and
/// nothing on stderr, so the client's last stderr line is never a panic serve survived (§2.8 item 2:
/// serve's own lines go to the log; serve itself writes nothing to stderr).
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if crate::error::in_guard() {
            return;
        }
        let thread = thread::current();
        let at = info
            .location()
            .map(|l| format!(" at {}:{}", l.file(), l.line()))
            .unwrap_or_default();
        crate::log::panic_line(&format!(
            "{} (thread {}{at})",
            info.payload_as_str().unwrap_or_default(),
            thread.name().unwrap_or("unnamed"),
        ));
        previous(info);
    }));
}

/// `<cache_dir>/serve/`, where the ring lives (§2.5 item 1).
pub fn ring_dir() -> PathBuf {
    rawflow_core::shoot::cache_dir().join("serve")
}
