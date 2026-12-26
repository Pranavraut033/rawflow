// SPDX-License-Identifier: GPL-3.0-or-later
//! The optional downloads (S09 §3.1): list, download and remove a model.

use crate::commands::AppState;
use crate::error::IpcError;
use crate::jobs::{spawn, Emit, JobId, JobKind, JobResult};
use rawflow_core::models::{self, Model, ModelInfo};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Request of `model_fetch` and `model_remove`: a `ModelInfo.id`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ModelReq {
    pub id: String,
}

/// Every model rawflow can download, with its state now.
pub fn models_status(
    _state: &AppState,
    _events: &dyn Emit,
    _req: (),
) -> Result<Vec<ModelInfo>, IpcError> {
    Ok(models::status())
}

/// Downloads a model the person asked for; progress is in bytes. The result is the model as it is then: a cancelled
/// download ends with `not_installed`, not with an error.
pub fn model_fetch(
    state: &Arc<AppState>,
    events: &Arc<dyn Emit>,
    req: ModelReq,
) -> Result<JobId, IpcError> {
    fetch(state, events, models::find(&req.id)?)
}

fn fetch(state: &Arc<AppState>, events: &Arc<dyn Emit>, model: Model) -> Result<JobId, IpcError> {
    spawn(state, events, JobKind::ModelFetch, None, move |job| {
        models::fetch(&model, &|p| job.progress(p), &job.cancel)?;
        Ok((JobResult::ModelFetch(model.info()), None))
    })
}

/// Deletes a downloaded model; answers it as it is then.
pub fn model_remove(
    _state: &AppState,
    _events: &dyn Emit,
    req: ModelReq,
) -> Result<ModelInfo, IpcError> {
    let model = models::find(&req.id)?;
    models::remove(&model)?;
    Ok(model.info())
}

/// The job with a made-up model from a small server on this computer; no real one is asked for.
#[cfg(all(test, feature = "clip"))]
mod tests {
    use super::*;
    use crate::commands::{job_cancel, JobCancelReq};
    use crate::error::ErrorCode;
    use crate::jobs::Event;
    use rawflow_core::library::Library;
    use rawflow_core::models::ModelState;
    use rawflow_core::preview::Engine;
    use std::io::{Read, Write};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::Mutex;

    struct Sent(Mutex<Sender<Event>>);
    impl Emit for Sent {
        fn emit(&self, e: Event) {
            let _ = self.0.lock().unwrap().send(e);
        }
    }

    /// Answers one request with `body` of a promised `len` bytes; closes once `hold`'s sender is gone.
    fn serve(len: usize, body: &'static [u8], hold: Receiver<()>) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0u8; 4096]);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n");
            let _ = s.write_all(body);
            let _ = hold.recv();
        });
        url
    }

    #[test]
    fn s09_a48_the_job_ends_with_the_model_as_it_is() {
        let dir = std::env::temp_dir().join(format!("rawflow-api-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); // our own, from an earlier run
        let lib = Library::open_in(&dir.join("data"), &dir.join("cache")).unwrap();
        let state = Arc::new(AppState::new(lib, Engine::new(false)));
        let (tx, rx) = channel();
        let events: Arc<dyn Emit> = Arc::new(Sent(Mutex::new(tx)));
        let body: &'static [u8] = b"tiny";
        let (go, wait) = channel();
        let mut m = models::find("subject").unwrap();
        m.path = dir.join("models/tiny.onnx");
        m.bytes = 4;
        m.blake3 = "0".repeat(64);
        m.url = serve(4, &body[..2], wait);

        // Cancelled while the server is silent: an ordinary end.
        let job = fetch(&state, &events, m.clone()).unwrap();
        loop {
            match rx.recv().unwrap() {
                Event::JobProgress(p) if p.done == 2 || p.done == 0 => break,
                e => assert!(matches!(e, Event::JobProgress(_)), "{e:?}"),
            }
        }
        assert_eq!(m.info().state, ModelState::Downloading);
        assert!(
            fetch(&state, &events, m.clone()).is_err(),
            "one download at a time"
        );
        assert!(job_cancel(&state, &*events, JobCancelReq { job }).unwrap());
        let end = |rx: &Receiver<Event>| loop {
            match rx.recv().unwrap() {
                Event::JobProgress(_) => {}
                e => return e,
            }
        };
        let Event::JobDone(d) = end(&rx) else {
            panic!("a cancel is no failure")
        };
        assert_eq!(d.job, job);
        let JobResult::ModelFetch(info) = d.result else {
            panic!("the job answers the model")
        };
        assert_eq!(info.state, ModelState::NotInstalled);
        drop(go);

        // Other bytes than the pinned ones: a failure with words, and nothing kept.
        let (go, wait) = channel();
        drop(go);
        m.url = serve(4, body, wait);
        fetch(&state, &events, m.clone()).unwrap();
        let Event::JobFailed(f) = end(&rx) else {
            panic!("not the pinned file")
        };
        assert!(f.error.message.contains("not the right one"), "{f:?}");
        assert_eq!(f.error.code, ErrorCode::E_MODEL_HASH);
        assert_eq!(m.info().state, ModelState::NotInstalled);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
