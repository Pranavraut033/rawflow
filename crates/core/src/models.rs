// SPDX-License-Identifier: GPL-3.0-or-later
//! The models rawflow can download: one list for the CLI and the app, their state, and the download.
//!
//! Nothing here downloads by itself: a front end calls [`fetch`] after the person asked for it. The file is written to
//! `<name>.part`, checked against the pinned size and BLAKE3, then renamed, so a stopped or broken download never
//! looks like a model. Licences and where each was read: docs/agents/core-auto.md.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::EditDoc;
use crate::export::{self, DestLock, ExportError, ExportPlan, ExportReport, PlanItem};
use crate::library::{ItemKey, Library, Progress, StateDoc};
use crate::{faces, scene, subject};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// One downloadable model.
#[derive(Debug, Clone)]
pub struct Model {
    /// The name the CLI and the app ask for it by.
    pub id: &'static str,
    pub name: &'static str,
    /// What it is for, in plain words.
    pub purpose: &'static str,
    /// The pinned version, which is also its folder.
    pub version: &'static str,
    pub url: String,
    pub bytes: u64,
    pub blake3: String,
    pub license: &'static str,
    pub path: PathBuf,
}

/// Where a model stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ModelState {
    NotInstalled,
    /// Here or in another rawflow (the CLI).
    Downloading,
    Installed,
    /// This build cannot run models (no `clip` feature).
    Unavailable,
}

/// A model as a front end lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub purpose: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub license: String,
    /// The address it is downloaded from.
    pub source: String,
    pub state: ModelState,
}

/// Why a model was not downloaded or removed. A cancel is no error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    Unknown(String),
    Unavailable,
    /// A download of the same model runs, here or in the CLI.
    Busy,
    /// An export that needs the model runs, here or in the CLI.
    InUse,
    /// The site was never reached.
    Offline,
    /// The download broke off; the cause, which goes to the log.
    Broken(String),
    /// What arrived is not the pinned file.
    Mismatch,
    /// Disk space (`shoot::check_space`'s words) or a file error.
    Disk(String),
}

impl std::error::Error for ModelError {}

/// The code of a photo that is not exported because its Subject light needs a model that is not here.
const MISSING: &str = "E_MODEL_MISSING";

impl ModelError {
    /// The stable code (S09 §3.4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unknown(_) => "E_ARG",
            Self::Unavailable => MISSING,
            Self::Busy | Self::InUse => "E_JOB_BUSY",
            Self::Offline => "E_MODEL_OFFLINE",
            Self::Broken(_) => "E_MODEL_DOWNLOAD",
            Self::Mismatch => "E_MODEL_HASH",
            Self::Disk(_) => "E_MODEL_DISK",
        }
    }
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(id) => write!(f, "unknown model {id}"),
            Self::Unavailable => write!(
                f,
                "this build has no ONNX models (built without the `clip` feature)"
            ),
            Self::Busy => write!(f, "This is already being downloaded."),
            Self::InUse => write!(
                f,
                "An export is using this. Try again when it is done."
            ),
            Self::Offline => write!(
                f,
                "You're offline, or the download site cannot be reached. Check your internet connection, then try again."
            ),
            Self::Broken(_) => write!(f, "The download did not finish. Try again."),
            Self::Mismatch => write!(
                f,
                "The file that arrived is not the right one, so it was not kept. Try again."
            ),
            Self::Disk(why) => write!(f, "{why}"),
        }
    }
}

fn disk(e: std::io::Error) -> ModelError {
    ModelError::Disk(format!("The model could not be saved: {e}"))
}

/// Every model rawflow can download.
pub fn all() -> Vec<Model> {
    vec![
        Model {
            id: "clip",
            name: "Scene recognition",
            purpose: "Auto sees what a photo shows, such as a sunset, snow or food, and picks a look for it.",
            version: scene::MODEL_ID,
            url: scene::MODEL_URL.into(),
            bytes: scene::MODEL_BYTES,
            blake3: scene::MODEL_BLAKE3.into(),
            license: scene::MODEL_LICENSE,
            path: scene::model_path(),
        },
        Model {
            id: "subject",
            name: "Finding people",
            purpose: "Subject light makes people brighter and leaves the background alone. Auto uses it for people in shadow.",
            version: subject::MODEL_ID,
            url: subject::MODEL_URL.into(),
            bytes: subject::MODEL_BYTES,
            blake3: subject::MODEL_BLAKE3.into(),
            license: subject::MODEL_LICENSE,
            path: subject::model_path(),
        },
        Model {
            id: "animals",
            name: "Finding animals",
            purpose: "Cull checks that the animal in a photo is sharp. Faces and eyes need no download.",
            version: faces::YOLOX_ID,
            url: faces::YOLOX_URL.into(),
            bytes: faces::YOLOX_BYTES,
            blake3: faces::YOLOX_BLAKE3.into(),
            license: faces::YOLOX_LICENSE,
            path: faces::yolox_path(),
        },
    ]
}

pub fn find(id: &str) -> Result<Model, ModelError> {
    all()
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| ModelError::Unknown(id.into()))
}

pub fn status() -> Vec<ModelInfo> {
    all().iter().map(Model::info).collect()
}

/// A held lock on a model. Closing the file is not enough to release it: a child process that another thread starts at
/// that moment (`df`, `rclone`) has a copy of it until its own program runs.
struct Held(std::fs::File);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Model {
    /// The file is there with the pinned size. Its hash was checked when it was downloaded.
    pub fn present(&self) -> bool {
        std::fs::metadata(&self.path).is_ok_and(|m| m.len() == self.bytes)
    }

    fn part(&self) -> PathBuf {
        self.path.with_extension("part")
    }

    /// The file whose lock a download or removal holds, and an export shares: the app and the CLI may both be asked.
    fn lock_file(&self) -> Result<std::fs::File, ModelError> {
        let dir = self.path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir).map_err(disk)?;
        std::fs::File::create(self.path.with_extension("lock")).map_err(disk)
    }

    fn lock(&self) -> Result<Option<Held>, ModelError> {
        let f = self.lock_file()?;
        match f.try_lock() {
            Ok(()) => Ok(Some(Held(f))),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(e)) => Err(disk(e)),
        }
    }

    /// Keeps the model from being removed until the answer is dropped. None: it is being removed or checked now.
    fn hold(&self) -> Option<Held> {
        let f = self.lock_file().ok()?;
        f.try_lock_shared().is_ok().then(|| Held(f))
    }

    /// Why `lock` found it taken: only a download has a `.part`.
    fn taken(&self) -> ModelError {
        if self.part().exists() {
            ModelError::Busy
        } else {
            ModelError::InUse
        }
    }

    pub fn state(&self) -> ModelState {
        if !cfg!(feature = "clip") {
            ModelState::Unavailable
        } else if self.part().exists() && matches!(self.lock(), Ok(None)) {
            // A `.part` nobody holds is left over from a crash; the next download writes over it.
            ModelState::Downloading
        } else if self.present() {
            ModelState::Installed
        } else {
            ModelState::NotInstalled
        }
    }

    pub fn info(&self) -> ModelInfo {
        ModelInfo {
            id: self.id.into(),
            name: self.name.into(),
            purpose: self.purpose.into(),
            bytes: self.bytes,
            license: self.license.into(),
            source: self.url.clone(),
            state: self.state(),
        }
    }
}

fn lifts_subject(doc: &EditDoc) -> bool {
    let lift = doc.normalize.as_ref().and_then(|n| n.subject_lift);
    lift.is_some_and(|ev| ev as f32 != 0.0)
}

/// The document has Subject light, and the model that finds people is not here: the render leaves the light out without
/// a word.
pub(crate) fn lacks_subject(doc: &EditDoc) -> bool {
    lifts_subject(doc) && !subject::available()
}

fn item_lifts(lib: &Library, item: &PlanItem) -> bool {
    let doc = match item.version {
        None => lib.state(&item.hash).ok().map(|s| s.document),
        Some(slot) => lib.other_versions(&item.hash).ok().and_then(|all| {
            let one = all.into_iter().find(|(v, _)| v.slot == slot);
            one.map(|(_, d)| d)
        }),
    };
    // What cannot be read here is the run's to report.
    matches!(doc, Some(StateDoc::Current(d)) if lifts_subject(&d))
}

/// Takes out of `plan` the photos whose Subject light cannot be drawn (S08 item 22): their files would lack it and
/// still count as up to date.
// ponytail: a step around `export::plan` and `run`, which every front end takes; a caller of `export::run` itself is not
// covered. Its place is `plan_one` and `run_one`.
fn take_unlit(lib: &Library, plan: &mut ExportPlan, have: bool) -> Vec<String> {
    if have {
        return vec![];
    }
    let (out, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut plan.items)
        .into_iter()
        .partition(|i| item_lifts(lib, i));
    plan.items = keep;
    out.into_iter().map(|i| i.hash).collect()
}

/// Moves the photos of a fresh `export::plan` that need a model which is not here to `skipped`.
pub fn check_plan(lib: &Library, plan: &mut ExportPlan) {
    let unlit = take_unlit(lib, plan, subject::available()).into_iter();
    plan.skipped
        .extend(unlit.map(|h| (ItemKey::Hash(h), MISSING.to_string())));
}

/// `export::run_locked` that fails the photos which need a model that is not here (it may have been removed since the
/// plan), and keeps the model from being removed until the run ends.
pub fn run_export(
    lib: &Library,
    plan: &ExportPlan,
    lock: Option<DestLock>,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<ExportReport, ExportError> {
    let mut plan = plan.clone();
    let wanted = plan.items.iter().any(|i| item_lifts(lib, i));
    let model = find("subject")
        .ok()
        .filter(|_| wanted && subject::available());
    let held = model.and_then(|m| m.hold());
    // Asked again under the hold: a removal may have ended just before it. One that runs now gives no hold.
    let have = held.is_some() && subject::available();
    let unlit = take_unlit(lib, &mut plan, have).into_iter();
    let mut rep = export::run_locked(lib, &plan, lock, progress, cancel)?;
    drop(held);
    rep.failed.extend(unlit.map(|h| (h, MISSING.to_string())));
    Ok(rep)
}

/// Deletes a downloaded model; it can be downloaded again. One that is not there is no error.
// ponytail: a model already loaded stays in memory until rawflow quits; every use asks for the file first.
pub fn remove(m: &Model) -> Result<(), ModelError> {
    let _lock = m.lock()?.ok_or_else(|| m.taken())?;
    for p in [m.part(), m.path.clone()] {
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(ModelError::Disk(format!(
                    "The model could not be removed: {e}"
                )))
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(not(feature = "clip"))]
pub fn fetch(_: &Model, _: &(dyn Fn(Progress) + Sync), _: &AtomicBool) -> Result<bool, ModelError> {
    Err(ModelError::Unavailable)
}

/// Downloads `m` when it is not there with the right hash. Progress is in bytes. False: cancelled. Whatever goes
/// wrong, no half file is left and the next call starts afresh.
#[cfg(feature = "clip")]
pub fn fetch(
    m: &Model,
    progress: &(dyn Fn(Progress) + Sync),
    cancel: &AtomicBool,
) -> Result<bool, ModelError> {
    let _lock = m.lock()?.ok_or_else(|| m.taken())?;
    if m.present() && crate::shoot::hash_file(&m.path).map_err(disk)? == m.blake3 {
        return Ok(true);
    }
    let dir = m.path.parent().unwrap_or(Path::new(".")).to_path_buf();
    crate::shoot::check_space(&[(dir, m.bytes)]).map_err(|e| ModelError::Disk(e.to_string()))?;
    let part = m.part();
    let r = download(m, &part, progress, cancel);
    if let Err(ModelError::Broken(why)) = &r {
        log::warn!("download of model {}: {why}", m.id);
    }
    if !matches!(r, Ok(true)) {
        let _ = std::fs::remove_file(&part);
        return r;
    }
    if let Err(e) = std::fs::rename(&part, &m.path) {
        let _ = std::fs::remove_file(&part);
        return Err(disk(e));
    }
    Ok(true)
}

#[cfg(feature = "clip")]
fn download(
    m: &Model,
    part: &Path,
    progress: &(dyn Fn(Progress) + Sync),
    cancel: &AtomicBool,
) -> Result<bool, ModelError> {
    use std::io::Write;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::RecvTimeoutError;
    let step = |done| Progress {
        done,
        total: m.bytes,
        current: None,
    };
    let mut w = std::fs::File::create(part).map_err(disk)?;
    progress(step(0));
    // The network is read on its own thread, so a cancel counts at once also while the other end says nothing. A
    // thread left behind ends with its next chunk or its timeout.
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Vec<u8>, ModelError>>(4);
    let url = m.url.clone();
    std::thread::Builder::new()
        .name("model-download".into())
        .spawn(move || {
            if let Err(e) = read(&url, |chunk| tx.send(Ok(chunk)).is_ok()) {
                let _ = tx.send(Err(e));
            }
        })
        .map_err(disk)?;
    let (mut h, mut n) = (blake3::Hasher::new(), 0u64);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let chunk = match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(r) => r?,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        n += chunk.len() as u64;
        if n > m.bytes {
            return Err(ModelError::Mismatch);
        }
        h.update(&chunk);
        w.write_all(&chunk).map_err(disk)?;
        progress(step(n));
    }
    if n != m.bytes || h.finalize().to_hex().as_str() != m.blake3 {
        return Err(ModelError::Mismatch);
    }
    w.sync_all().map_err(disk)?;
    Ok(true)
}

/// Reads `url` to its end; `each` takes a chunk and answers false when nobody wants more.
#[cfg(feature = "clip")]
fn read(url: &str, mut each: impl FnMut(Vec<u8>) -> bool) -> Result<(), ModelError> {
    use std::io::Read;
    const WAIT: Option<std::time::Duration> = Some(std::time::Duration::from_secs(30));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_resolve(WAIT)
        .timeout_connect(WAIT)
        .timeout_recv_response(WAIT)
        .timeout_per_read(WAIT)
        .build()
        .into();
    let mut r = agent
        .get(url)
        .call()
        .map_err(|e| no_answer(&e))?
        .into_body()
        .into_reader();
    loop {
        let mut buf = vec![0u8; 1 << 18];
        let k = r
            .read(&mut buf)
            .map_err(|e| ModelError::Broken(e.to_string()))?;
        buf.truncate(k);
        if k == 0 || !each(buf) {
            return Ok(());
        }
    }
}

/// Why no answer came. A name that is not found has no error kind of its own in std, so every failure to get a
/// connection reads as offline; an answer with an error status does not.
#[cfg(feature = "clip")]
fn no_answer(e: &ureq::Error) -> ModelError {
    use ureq::Error as E;
    match e {
        E::HostNotFound
        | E::ConnectionFailed
        | E::ConnectProxyFailed(_)
        | E::Io(_)
        | E::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect) => ModelError::Offline,
        E::StatusCode(c) => ModelError::Broken(format!("the site answered {c}")),
        e => ModelError::Broken(e.to_string()),
    }
}

/// Against a small server on this computer: nothing leaves it, and no real model is asked for.
#[cfg(all(test, feature = "clip"))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::Ordering;
    use std::sync::{mpsc, Arc, Mutex};

    const BODY: &[u8] = b"a very small model";

    /// Answers one request with `head` and `body`, then waits for `hold` to be dropped before it closes.
    fn serve(head: String, body: &'static [u8], hold: Option<mpsc::Receiver<()>>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m.onnx", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
            let _ = s.flush();
            if let Some(h) = hold {
                let _ = h.recv();
            }
        });
        url
    }

    fn ok(len: usize) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n")
    }

    fn fake(tag: &str) -> Model {
        let dir = std::env::temp_dir().join(format!("rawflow-models-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); // our own, from an earlier run
        Model {
            id: "fake",
            name: "Fake",
            purpose: "Tests",
            version: "1",
            url: String::new(),
            bytes: BODY.len() as u64,
            blake3: blake3::hash(BODY).to_hex().to_string(),
            license: "none",
            path: dir.join("fake.onnx"),
        }
    }

    fn done(m: &Model) {
        std::fs::remove_dir_all(m.path.parent().unwrap()).unwrap();
    }

    fn quiet(_: Progress) {}

    #[test]
    fn s09_a47_downloads_checks_and_removes() {
        let mut m = fake("ok");
        assert_eq!(m.state(), ModelState::NotInstalled);
        m.url = serve(ok(BODY.len()), BODY, None);
        let seen = Mutex::new(Vec::new());
        let go = AtomicBool::new(false);
        assert_eq!(
            fetch(&m, &|p| seen.lock().unwrap().push((p.done, p.total)), &go),
            Ok(true)
        );
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.first(), Some(&(0, m.bytes)));
        assert_eq!(seen.last(), Some(&(m.bytes, m.bytes)));
        assert_eq!(std::fs::read(&m.path).unwrap(), BODY);
        assert!(!m.part().exists());
        assert_eq!(m.state(), ModelState::Installed);
        // there and right: nothing is asked of the network
        m.url = "http://127.0.0.1:1/".into();
        assert_eq!(fetch(&m, &quiet, &go), Ok(true));
        // not while an export holds it
        let held = m.hold().unwrap();
        assert_eq!(remove(&m), Err(ModelError::InUse));
        assert_eq!(m.state(), ModelState::Installed);
        drop(held);
        remove(&m).unwrap();
        assert_eq!(m.state(), ModelState::NotInstalled);
        remove(&m).unwrap();
        done(&m);
    }

    /// Every way it can go wrong leaves no file, and the next try works.
    #[test]
    fn s09_a47_a_broken_download_leaves_nothing_and_a_retry_works() {
        let mut m = fake("broken");
        let go = AtomicBool::new(false);
        let wrong: &'static [u8] = b"a very small mOdel";
        let long: &'static [u8] = b"a very small model and more";
        for (head, body, want) in [
            (ok(wrong.len()), wrong, "mismatch"),
            (ok(long.len()), long, "mismatch"),
            (ok(BODY.len()), &BODY[..5], "broken"),
            (ok(5), &BODY[..5], "mismatch"),
            (
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
                &BODY[..0],
                "broken",
            ),
        ] {
            m.url = serve(head, body, None);
            let e = fetch(&m, &quiet, &go).unwrap_err();
            let got = match e {
                ModelError::Mismatch => "mismatch",
                ModelError::Broken(_) => "broken",
                _ => "other",
            };
            assert_eq!(got, want, "{e:?}");
            assert!(!m.part().exists() && !m.path.exists());
            assert_eq!(m.state(), ModelState::NotInstalled);
        }
        // nobody listens there
        let gone = TcpListener::bind("127.0.0.1:0").unwrap();
        m.url = format!("http://{}/", gone.local_addr().unwrap());
        drop(gone);
        assert_eq!(fetch(&m, &quiet, &go), Err(ModelError::Offline));
        // half a file from a crash is written over
        std::fs::write(m.part(), "half").unwrap();
        assert_eq!(m.state(), ModelState::NotInstalled);
        m.url = serve(ok(BODY.len()), BODY, None);
        assert_eq!(fetch(&m, &quiet, &go), Ok(true));
        assert_eq!(std::fs::read(&m.path).unwrap(), BODY);
        // a file of the right size with other bytes is not taken for the model
        std::fs::write(&m.path, wrong).unwrap();
        m.url = serve(ok(BODY.len()), BODY, None);
        assert_eq!(fetch(&m, &quiet, &go), Ok(true));
        assert_eq!(std::fs::read(&m.path).unwrap(), BODY);
        done(&m);
    }

    /// The server sends half and then says nothing: a cancel still ends it, and meanwhile nobody else may start.
    #[test]
    fn s09_a47_cancel_ends_a_silent_download() {
        let mut m = fake("cancel");
        let (hold, held) = mpsc::channel();
        m.url = serve(ok(BODY.len()), &BODY[..5], Some(held));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let (m2, stop2) = (m.clone(), stop.clone());
        let run = std::thread::spawn(move || {
            fetch(
                &m2,
                &|p| {
                    let _ = tx.lock().unwrap().send(p.done);
                },
                &stop2,
            )
        });
        assert!(rx.iter().any(|n| n == 5), "half of it came");
        assert_eq!(m.state(), ModelState::Downloading);
        assert_eq!(fetch(&m, &quiet, &stop), Err(ModelError::Busy));
        assert_eq!(remove(&m), Err(ModelError::Busy));
        assert_eq!(ModelError::Busy.code(), "E_JOB_BUSY");
        stop.store(true, Ordering::Relaxed);
        assert_eq!(run.join().unwrap(), Ok(false));
        assert!(!m.part().exists() && !m.path.exists());
        assert_eq!(m.state(), ModelState::NotInstalled);
        drop(hold);
        m.url = serve(ok(BODY.len()), BODY, None);
        assert_eq!(fetch(&m, &quiet, &AtomicBool::new(false)), Ok(true));
        done(&m);
    }

    #[test]
    fn the_list_is_what_the_cli_offers_over_https() {
        let ids: Vec<_> = all().iter().map(|m| m.id).collect();
        assert_eq!(ids, ["clip", "subject", "animals"]);
        assert!(all()
            .iter()
            .all(|m| m.url.starts_with("https://") && m.blake3.len() == 64 && m.bytes > 0));
        assert_eq!(
            find("nope").unwrap_err(),
            ModelError::Unknown("nope".into())
        );
    }
}
