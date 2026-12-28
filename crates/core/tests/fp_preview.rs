// SPDX-License-Identifier: GPL-3.0-or-later
//! S03 failpoint cases (S11 §3.3). Run with `--features failpoints -- --test-threads=1`; every
//! case holds `failpoint::Guard`.
#![cfg(feature = "failpoints")]

mod common;

use rawflow_core::failpoint::{set, Action, Guard};
use rawflow_core::look::Params;
use rawflow_core::preview::{
    Backend, Engine, FrameKind, PreviewError, RenderRequest, SessionId, View, Zoom,
};
use rawflow_core::render::Linear;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

fn gradient(w: usize, h: usize) -> Linear {
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            [x, y, 0.5 * (x + y)]
        })
        .collect();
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

fn tiff(name: &str, w: u32, h: u32) -> PathBuf {
    let dir = common::tmp_dir(name);
    let path = dir.join(format!("{name}.tif"));
    image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([
            (x * 255 / w) as u8,
            (y * 255 / h) as u8,
            ((x ^ y) & 0xff) as u8,
        ])
    })
    .save(&path)
    .unwrap();
    path
}

fn req(id: u64, zoom: Zoom, viewport: (u32, u32)) -> RenderRequest {
    RenderRequest {
        request_id: id,
        params: Params::default(),
        look: None,
        view: View {
            zoom,
            center: (0.5, 0.5),
            viewport,
        },
        before: false,
        dragging: false,
        clip_highlights: false,
        clip_shadows: false,
        show_mask: None,
        show_tones: None,
        tones_before_curve: false,
    }
}

fn blake(path: &PathBuf) -> blake3::Hash {
    blake3::hash(&std::fs::read(path).unwrap())
}

fn lost() -> Backend {
    Backend::Cpu {
        reason: "gpu lost".into(),
    }
}

#[cfg(feature = "gpu")]
#[test]
fn s03_a20_gpu_fail_falls_back() {
    let _g = Guard::new();
    let e = Engine::new(true);
    if !matches!(e.backend(), Backend::Gpu { .. }) {
        return common::skip("gpu", "no adapter; S03-A20");
    }
    let path = tiff("a20", 1200, 800);
    let h0 = blake(&path);
    let id = e.open(&path).unwrap();
    let before = e.render(id, &req(1, Zoom::Fit, (800, 600))).unwrap();
    assert!(matches!(before.backend, Backend::Gpu { .. }));
    set("preview.gpu_fail", Action::Error);
    let f = e.render(id, &req(2, Zoom::Fit, (800, 600))).unwrap();
    assert_eq!(f.backend, lost());
    assert_eq!((f.width, f.height), (before.width, before.height));
    let (mut max, mut sum) = (0u8, 0u64);
    for (a, b) in f.rgba.chunks_exact(4).zip(before.rgba.chunks_exact(4)) {
        for c in 0..3 {
            let d = a[c].abs_diff(b[c]);
            max = max.max(d);
            sum += d as u64;
        }
    }
    let mean = sum as f64 / (f.rgba.len() / 4 * 3) as f64;
    assert!(max <= 2 && mean <= 0.25, "max {max} mean {mean:.3}");
    assert_eq!(e.backend(), lost());
    assert_eq!(e.take_notice().map(|n| n.0), Some("E_PREVIEW_GPU_LOST"));
    assert_eq!(e.take_notice(), None);

    let uploads = e.stats().uploads;
    let later = e.open_linear(gradient(600, 400)).unwrap();
    let f = e.render(later, &req(1, Zoom::Fit, (800, 600))).unwrap();
    assert_eq!(f.backend, lost());
    assert_eq!(e.stats().uploads, uploads);
    assert_eq!(e.take_notice(), None);
    assert_eq!(blake(&path), h0);
}

#[test]
fn s03_a31_alloc_fail() {
    let _g = Guard::new();
    let e = Engine::new(false);
    let path = tiff("a31", 6000, 4000);
    set("preview.alloc_fail", Action::Error);
    assert_eq!(
        e.open(&path).unwrap_err(),
        PreviewError::Memory { context: "open" }
    );
    assert!(e.stats().held.is_empty());
    rawflow_core::failpoint::clear();

    let id = e.open(&path).unwrap();
    set("preview.alloc_fail", Action::Error);
    assert_eq!(
        e.render(id, &req(1, Zoom::Ratio(0.5), (1600, 1000)))
            .unwrap_err(),
        PreviewError::Memory { context: "level" }
    );
    rawflow_core::failpoint::clear();
    assert!(e.render(id, &req(2, Zoom::Fit, (1600, 1000))).is_ok());
}

/// S03 §2.17: 5 in flight, 6 waiting; 5 frees the lane and 7 enters before 6 wakes. 6 must
/// return `E_PREVIEW_SUPERSEDED`, never render after 7.
#[test]
fn s03_stale_waiter_superseded() {
    let _g = Guard::new();
    let e = Arc::new(Engine::new(false));
    let id = e.open_linear(gradient(64, 48)).unwrap();
    let spawn = |n: u64| {
        let e = e.clone();
        std::thread::spawn(move || e.render(id, &req(n, Zoom::Fit, (800, 600))))
    };
    let until = |ok: &dyn Fn((Option<u64>, bool, Option<u64>)) -> bool| {
        while !e.lane(id, FrameKind::Main).is_some_and(ok) {
            std::thread::yield_now();
        }
    };
    let gate = e.pause();
    let t5 = spawn(5);
    until(&|l| l == (Some(5), true, None));
    let t6 = spawn(6);
    until(&|l| l == (Some(6), true, Some(6)));

    // 5's lane release stops between freeing the lane and waking 6, until 7 has entered.
    let (freed_tx, freed) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    let (freed_tx, go_rx, first) = (
        Mutex::new(freed_tx),
        Mutex::new(go_rx),
        AtomicBool::new(true),
    );
    set(
        "preview.lane_free",
        Action::Call(Box::new(move || {
            if first.swap(false, Ordering::SeqCst) {
                freed_tx.lock().unwrap().send(()).unwrap();
                go_rx.lock().unwrap().recv().unwrap();
            }
        })),
    );
    drop(gate);
    freed.recv().unwrap();
    let t7 = spawn(7);
    until(&|(max, running, _)| max == Some(7) && running);
    go.send(()).unwrap();

    assert_eq!(t5.join().unwrap().unwrap().request_id, 5);
    assert_eq!(t6.join().unwrap().unwrap_err(), PreviewError::Superseded);
    assert_eq!(t7.join().unwrap().unwrap().request_id, 7);
}

/// S03 §2.7: a session closed while its dropped decode is decoded again does not hold it.
#[test]
fn s03_close_during_redecode() {
    let _g = Guard::new();
    let e = Arc::new(Engine::new(false));
    let path = tiff("close", 600, 400);
    let a = e.open(&path).unwrap();
    for _ in 0..3 {
        e.open(&path).unwrap();
    }
    assert!(!e.stats().held.contains(&a));
    // `preview.alloc_fail` sits at the start of holding a decode, after the decode itself.
    let e2 = e.clone();
    set(
        "preview.alloc_fail",
        Action::Call(Box::new(move || e2.close(a))),
    );
    assert_eq!(
        e.render(a, &req(1, Zoom::Fit, (800, 600))).unwrap_err(),
        PreviewError::Session
    );
    rawflow_core::failpoint::clear();
    let held: Vec<SessionId> = e.stats().held;
    assert!(!held.contains(&a), "{held:?}");
}

/// S03-A58: a decode that fails after its session was dropped is remembered: the next render gives the same error
/// without decoding, although the file would decode again now.
#[test]
fn s03_a58_failed_redecode_is_not_tried_again() {
    let _g = Guard::new();
    let e = Engine::new(false);
    let path = tiff("failed", 600, 400);
    let a = e.open(&path).unwrap();
    for _ in 0..3 {
        e.open(&path).unwrap();
    }
    assert!(!e.stats().held.contains(&a));
    let before = e.stats().decodes;
    set("preview.decode", Action::Error);
    let first = e.render(a, &req(1, Zoom::Fit, (800, 600))).unwrap_err();
    assert_eq!(first.code(), "E_DECODE_CORRUPT");
    rawflow_core::failpoint::clear();
    let again = e.render(a, &req(2, Zoom::Fit, (800, 600))).unwrap_err();
    assert_eq!(again, first);
    assert_eq!(e.stats().decodes, before + 1);
}

#[cfg(feature = "gpu")]
#[test]
fn s03_a4_no_adapter() {
    let _g = Guard::new();
    set("preview.no_adapter", Action::Error);
    let e = Engine::new(true);
    assert_eq!(
        e.backend(),
        Backend::Cpu {
            reason: "no adapter".into()
        }
    );
    let id = e.open_linear(gradient(256, 128)).unwrap();
    let f = e.render(id, &req(1, Zoom::Fit, (1600, 1000))).unwrap();
    assert_eq!((f.width, f.height), (256, 128));
}

/// Restores the process-wide decode gate to this machine's size when a test ends.
struct Permits;

impl Permits {
    fn set(total: usize) -> Permits {
        rawflow_core::mem::set_decode_permits(total);
        Permits
    }
}

impl Drop for Permits {
    fn drop(&mut self) {
        rawflow_core::mem::set_decode_permits(rawflow_core::mem::limits().background + 1);
    }
}

/// S03-A48 (§2.7): 12 concurrent opens through a gate of 2 permits (1 background + the
/// interactive one) never hold more than 2 decode permits, and every open took one.
#[test]
fn s03_a48_preview_opens_share_the_decode_gate() {
    let _g = Guard::new();
    let _p = Permits::set(2);
    let hits = Arc::new(std::sync::atomic::AtomicU64::new(0));
    {
        let hits = hits.clone();
        set(
            "mem.decode_held",
            Action::Call(Box::new(move || {
                hits.fetch_add(1, Ordering::SeqCst);
                // hold the permit long enough for the others to queue on the gate
                std::thread::sleep(std::time::Duration::from_millis(30));
            })),
        );
    }
    let e = Arc::new(Engine::new(false));
    let path = tiff("gate", 64, 48);
    let opens: Vec<_> = (0..12)
        .map(|_| {
            let (e, path) = (e.clone(), path.clone());
            std::thread::spawn(move || e.open(&path))
        })
        .collect();
    for o in opens {
        o.join().unwrap().unwrap();
    }
    assert_eq!(hits.load(Ordering::SeqCst), 12, "every open took a permit");
    assert_eq!(
        rawflow_core::mem::gate().peak(),
        2,
        "at most 2, and both used"
    );
}

/// S03-A48 (§2.7): room is made under the permit, so with one permit every decode starts with at
/// most 2 others held, however many opens queued at once.
#[test]
fn s03_a48_concurrent_opens_make_room_under_the_permit() {
    let _g = Guard::new();
    let _p = Permits::set(1);
    let e = Arc::new(Engine::new(false));
    let seen = Arc::new(Mutex::new(Vec::new()));
    {
        let (e, seen) = (e.clone(), seen.clone());
        set(
            "preview.decode",
            Action::Call(Box::new(move || {
                seen.lock().unwrap().push(e.stats().held.len());
                std::thread::sleep(std::time::Duration::from_millis(5));
            })),
        );
    }
    let path = tiff("room", 64, 48);
    let opens: Vec<_> = (0..12)
        .map(|_| {
            let (e, path) = (e.clone(), path.clone());
            std::thread::spawn(move || e.open(&path))
        })
        .collect();
    for o in opens {
        o.join().unwrap().unwrap();
    }
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    assert_eq!(seen.len(), 12);
    assert!(
        seen.iter().all(|&n| n <= 2),
        "held at each decode: {seen:?}"
    );
}

/// S03-A49 (§2.7): when the new decode would not fit, the least recently used decodes are dropped
/// before it starts, not after it is held.
#[test]
fn s03_a49_open_evicts_before_decoding() {
    let _g = Guard::new();
    let decode = 64 * 48 * 12;
    let paths: Vec<PathBuf> = (0..4).map(|i| tiff(&format!("evict{i}"), 64, 48)).collect();
    // Count clause: three fit the budget; the fourth open drops A first (at most 2 others).
    let e = Arc::new(Engine::new(false));
    e.set_budget(decode * 4);
    let open = |e: &Engine, p: &PathBuf| e.open(p).unwrap();
    let ids: Vec<SessionId> = paths[..3].iter().map(|p| open(&e, p)).collect();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let watch = |e: &Arc<Engine>| {
        let (e, seen) = (e.clone(), seen.clone());
        set(
            "preview.decode",
            Action::Call(Box::new(move || {
                seen.lock().unwrap().push(e.stats().held);
            })),
        );
    };
    watch(&e);
    let d = open(&e, &paths[3]);
    rawflow_core::failpoint::clear();
    assert_eq!(
        std::mem::take(&mut *seen.lock().unwrap()),
        vec![vec![ids[1], ids[2]]],
        "A dropped before D decoded"
    );
    assert_eq!(e.stats().held, vec![ids[1], ids[2], d]);
    // Byte clause: 2.5 decodes of budget; C's decode needs A's room.
    let e = Arc::new(Engine::new(false));
    e.set_budget(decode * 5 / 2);
    let (a, b) = (open(&e, &paths[0]), open(&e, &paths[1]));
    assert_eq!(e.stats().held, vec![a, b]);
    watch(&e);
    let c = open(&e, &paths[2]);
    rawflow_core::failpoint::clear();
    assert_eq!(*seen.lock().unwrap(), vec![vec![b]], "A dropped first");
    assert_eq!(e.stats().held, vec![b, c]);
}

/// S03-A49 (§2.7): a render of a session whose decode was dropped decodes it again, evicting
/// least recently used decodes first.
#[test]
fn s03_a49_redecode_evicts_before_decoding() {
    let _g = Guard::new();
    let decode = 64 * 48 * 12;
    let paths: Vec<PathBuf> = (0..3)
        .map(|i| tiff(&format!("redecode{i}"), 64, 48))
        .collect();
    let e = Arc::new(Engine::new(false));
    e.set_budget(decode * 5 / 2);
    let ids: Vec<SessionId> = paths.iter().map(|p| e.open(p).unwrap()).collect();
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    assert_eq!(e.stats().held, vec![b, c], "a dropped for c");
    let seen = Arc::new(Mutex::new(Vec::new()));
    {
        let (e, seen) = (e.clone(), seen.clone());
        set(
            "preview.decode",
            Action::Call(Box::new(move || {
                seen.lock().unwrap().push(e.stats().held);
            })),
        );
    }
    e.render(a, &req(1, Zoom::Fit, (64, 48))).unwrap();
    rawflow_core::failpoint::clear();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![vec![c]],
        "b dropped before a decoded"
    );
    assert_eq!(e.stats().held, vec![c, a]);
}

/// S03-A49 (§2.7): a decode larger than the whole budget fails with `E_PREVIEW_MEMORY` and drops
/// no other decode.
#[test]
fn s03_a49_over_budget_open_drops_nothing() {
    let _g = Guard::new();
    let e = Engine::new(false);
    e.set_budget(64 * 48 * 12 * 3);
    let held: Vec<SessionId> = (0..2)
        .map(|i| e.open(&tiff(&format!("small{i}"), 64, 48)).unwrap())
        .collect();
    let big = e.open(&tiff("big", 128, 96));
    assert!(matches!(big, Err(PreviewError::Memory { .. })), "{big:?}");
    assert_eq!(e.stats().held, held);
}

/// S03-A67: while the model looks for people, for a mask or a lift, the photo's other calls go on.
#[cfg(feature = "clip")]
#[test]
fn s03_a67_finding_people_holds_up_nothing_else() {
    use rawflow_core::{edit::EditDoc, subject};
    let _g = Guard::new();
    // A file of the model's size is a model until it is loaded.
    let old = std::env::var_os("RAWFLOW_DATA_DIR");
    std::env::set_var("RAWFLOW_DATA_DIR", common::tmp_dir("a67-data"));
    std::fs::create_dir_all(subject::model_path().parent().unwrap()).unwrap();
    let f = std::fs::File::create(subject::model_path()).unwrap();
    f.set_len(subject::MODEL_BYTES).unwrap();

    let e = Arc::new(Engine::new(false));
    let id = e.open_linear(gradient(300, 200)).unwrap();
    let (at_tx, at) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    let (at_tx, go_rx) = (Mutex::new(at_tx), Mutex::new(go_rx));
    set(
        "preview.find_people",
        Action::Call(Box::new(move || {
            at_tx.lock().unwrap().send(()).unwrap();
            // Ends by itself, so that a held lock fails the test and does not hang it.
            let _ = go_rx
                .lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(10));
        })),
    );
    let mut r = req(1, Zoom::Fit, (600, 400));
    r.params.local = serde_json::from_value(serde_json::json!([
        { "parts": [{ "shape": { "subject": { "model": subject::MODEL_ID } } }], "adjust": { "exposure_ev": 1 } }
    ]))
    .unwrap();
    let e2 = e.clone();
    let masked = std::thread::spawn(move || e2.render(id, &r).unwrap());
    at.recv().unwrap();
    e.crop_frame(id, &EditDoc::default()).unwrap();
    e.hover(id, 1, &Params::default(), None, None).unwrap();
    assert!(!masked.is_finished());
    go.send(()).expect("the calls waited for the model");
    // The stand-in cannot be loaded: a failure, asked for once.
    let f = masked.join().unwrap();
    assert_eq!(f.skipped_masks.len(), 1);
    match old {
        Some(v) => std::env::set_var("RAWFLOW_DATA_DIR", v),
        None => std::env::remove_var("RAWFLOW_DATA_DIR"),
    }
}
