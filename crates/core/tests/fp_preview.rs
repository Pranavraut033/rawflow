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
use rawflow_core::render::{Linear, WbPreset};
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
        has_matrix: false,
    }
}

fn tiff(name: &str, w: u32, h: u32) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rawflow-fp-preview-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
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
    let id = e.open(&path, WbPreset::AsShot).unwrap();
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
        e.open(&path, WbPreset::AsShot).unwrap_err(),
        PreviewError::Memory { context: "open" }
    );
    assert!(e.stats().held.is_empty());
    rawflow_core::failpoint::clear();

    let id = e.open(&path, WbPreset::AsShot).unwrap();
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
    let a = e.open(&path, WbPreset::AsShot).unwrap();
    for _ in 0..3 {
        e.open(&path, WbPreset::AsShot).unwrap();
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
