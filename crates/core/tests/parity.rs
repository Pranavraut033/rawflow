// SPDX-License-Identifier: GPL-3.0-or-later
//! S03 GPU parity (S11 §3.3): GPU frames against CPU frames of the same request, tolerance
//! max ≤ 2/255 and mean ≤ 0.25/255 per channel value. Every case skips `gpu` without an adapter.
#![cfg(feature = "gpu")]

mod common;

use rawflow_core::look::{self, Params};
use rawflow_core::preview::{Backend, Engine, Frame, RenderRequest, View, Zoom};
use rawflow_core::render::Linear;
use std::sync::Mutex;

/// `RAWFLOW_NO_GPU` is process-wide: every engine of this file is made under this lock.
static ENV: Mutex<()> = Mutex::new(());

fn engine(prefer_gpu: bool, no_gpu: bool) -> Engine {
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    if no_gpu {
        std::env::set_var("RAWFLOW_NO_GPU", "1");
    }
    let e = Engine::new(prefer_gpu);
    std::env::remove_var("RAWFLOW_NO_GPU");
    e
}

fn gpu() -> Option<Engine> {
    let e = engine(true, false);
    matches!(e.backend(), Backend::Gpu { .. }).then_some(e)
}

/// Same synthetic 6000×4000 image as `preview.rs`.
fn synth(w: usize, h: usize) -> Linear {
    let mut s: u32 = 1;
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = (x as f32, y as f32);
            let mut p = [
                xf / w as f32,
                yf / h as f32,
                0.5 + 0.5 * (xf * 0.05).sin() * (yf * 0.05).sin(),
            ];
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (s >> 8) as f32 / 16777216.0 * 0.1;
            for c in &mut p {
                *c *= 0.5 + n;
            }
            if x % 200 < 4 {
                p = [0.9; 3];
            }
            px.push(p);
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

fn fit(id: u64, viewport: (u32, u32)) -> RenderRequest {
    RenderRequest {
        request_id: id,
        params: Params::default(),
        look: None,
        view: View {
            zoom: Zoom::Fit,
            center: (0.5, 0.5),
            viewport,
        },
        before: false,
        dragging: false,
        clip_highlights: false,
        clip_shadows: false,
    }
}

/// `(max, mean)` absolute difference over the RGB values, in 1/255 steps.
fn diff(a: &Frame, b: &Frame) -> (u8, f64) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let (mut max, mut sum, mut n) = (0u8, 0u64, 0u64);
    for (pa, pb) in a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)) {
        for c in 0..3 {
            let d = pa[c].abs_diff(pb[c]);
            max = max.max(d);
            sum += d as u64;
            n += 1;
        }
    }
    (max, sum as f64 / n as f64)
}

fn within(d: (u8, f64)) -> bool {
    d.0 <= 2 && d.1 <= 0.25
}

#[test]
fn s03_a1_no_gpu_env_parity() {
    let cpu = engine(true, true);
    assert_eq!(
        cpu.backend(),
        Backend::Cpu {
            reason: "RAWFLOW_NO_GPU".into()
        }
    );
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A1 parity half");
    };
    let lin = synth(6000, 4000);
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin).unwrap(),
    );
    let fc = cpu.render(c, &fit(1, (1600, 1000))).unwrap();
    let fg = gpu.render(g, &fit(1, (1600, 1000))).unwrap();
    assert!(
        matches!(fg.backend, Backend::Gpu { .. }),
        "{:?}",
        fg.backend
    );
    let d = diff(&fc, &fg);
    assert!(within(d), "max {} mean {:.3}", d.0, d.1);
}

#[test]
fn s03_a3_gpu_half() {
    if gpu().is_none() {
        return common::skip("gpu", "no adapter; S03-A3 needs a machine with one");
    }
    assert_eq!(
        engine(false, false).backend(),
        Backend::Cpu {
            reason: "prefer_gpu false".into()
        }
    );
}

#[test]
fn s03_a10_bundled_presets_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A10");
    };
    let cpu = engine(false, false);
    let lin = synth(6000, 4000);
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin).unwrap(),
    );
    let doc = look::EditDoc {
        v: 1,
        strength: None,
        normalize: None,
        ops: Vec::new(),
    };
    let mut bad = Vec::new();
    for (i, (id, preset)) in rawflow_core::presets::load_all().into_iter().enumerate() {
        let mut r = fit(i as u64 + 1, (1600, 1067));
        r.params = look::resolve(&preset.preset, &doc);
        r.look = Some(preset);
        let fc = cpu.render(c, &r).unwrap();
        let fg = gpu.render(g, &r).unwrap();
        assert!(
            matches!(fg.backend, Backend::Gpu { .. }),
            "{:?}",
            fg.backend
        );
        let d = diff(&fc, &fg);
        if !within(d) {
            bad.push(format!("{id}: max {} mean {:.3}", d.0, d.1));
        }
    }
    assert!(bad.is_empty(), "outside tolerance:\n{}", bad.join("\n"));
}

/// Position-dependent steps (grain cells, vignette centre, clarity) off the image origin:
/// 1:1 view centred at (0.3, 0.6).
#[test]
fn s03_ratio1_off_centre_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; Ratio(1.0) off-centre parity");
    };
    let cpu = engine(false, false);
    let lin = synth(6000, 4000);
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin).unwrap(),
    );
    let mut r = fit(1, (1600, 1000));
    r.view.zoom = Zoom::Ratio(1.0);
    r.view.center = (0.3, 0.6);
    r.params = Params {
        grain_amount: 30.0,
        grain_size: 2.0,
        vignette: -40.0,
        clarity: 30.0,
        ..Default::default()
    };
    let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
    assert!(
        matches!(fg.backend, Backend::Gpu { .. }),
        "{:?}",
        fg.backend
    );
    let d = diff(&fc, &fg);
    assert!(within(d), "max {} mean {:.3}", d.0, d.1);
}

/// Slider sweep: highlights, shadows, HSL and split tone at a few values.
#[test]
fn s03_slider_sweep_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; slider sweep parity");
    };
    let cpu = engine(false, false);
    let lin = synth(1200, 800);
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin).unwrap(),
    );
    let mut bad = Vec::new();
    for (i, v) in [-60.0f32, -20.0, 30.0, 70.0].into_iter().enumerate() {
        let mut hsl = [[0.0; 3]; 8];
        for (k, h) in hsl.iter_mut().enumerate() {
            *h = [v * 0.3, v * (k as f32 / 8.0), -v * 0.4];
        }
        let mut r = fit(i as u64 + 1, (1600, 1000));
        r.params = Params {
            highlights: v,
            shadows: -v,
            hsl,
            split: [200.0, v.abs() * 0.5, 40.0, v.abs() * 0.4, v * 0.3],
            ..Default::default()
        };
        let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
        assert!(
            matches!(fg.backend, Backend::Gpu { .. }),
            "{:?}",
            fg.backend
        );
        let d = diff(&fc, &fg);
        if !within(d) {
            bad.push(format!("v {v}: max {} mean {:.3}", d.0, d.1));
        }
    }
    assert!(bad.is_empty(), "outside tolerance:\n{}", bad.join("\n"));
}

/// A frame above the GPU byte cap renders on the CPU; the engine stays on the GPU.
#[test]
fn s03_gpu_cap_frame_on_cpu() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; GPU cap");
    };
    let id = gpu.open_linear(synth(1200, 800)).unwrap();
    gpu.set_gpu_cap(1000);
    let f = gpu.render(id, &fit(1, (1600, 1000))).unwrap();
    assert_eq!(
        f.backend,
        Backend::Cpu {
            reason: "texture limit".into()
        }
    );
    assert!(matches!(gpu.backend(), Backend::Gpu { .. }));
    assert_eq!(gpu.take_notice(), None);
    gpu.set_gpu_cap(64 << 20);
    let f = gpu.render(id, &fit(2, (1600, 1000))).unwrap();
    assert!(matches!(f.backend, Backend::Gpu { .. }), "{:?}", f.backend);
}

#[test]
fn s03_a13_gpu_ignores_dragging() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A13 GPU half");
    };
    let id = gpu.open_linear(synth(6000, 4000)).unwrap();
    let mut r = fit(1, (1600, 1067));
    r.dragging = true;
    let f = gpu.render(id, &r).unwrap();
    assert_eq!(f.width.max(f.height), 1600);
}
