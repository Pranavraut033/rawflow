// SPDX-License-Identifier: GPL-3.0-or-later
//! S03 GPU parity (S11 §3.3): GPU frames against CPU frames of the same request, tolerance
//! max ≤ 2/255 and mean ≤ 0.25/255 per channel value. Every case skips `gpu` without an adapter.
#![cfg(feature = "gpu")]

mod common;

use rawflow_core::geometry;
use rawflow_core::lens;
use rawflow_core::look::{self, Params};
use rawflow_core::preview::{Backend, Engine, Frame, RenderRequest, View, Zoom};
use rawflow_core::render::{self, Linear, WbPreset};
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
        cam: None,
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
        show_mask: None,
        show_tones: None,
        tones_before_curve: false,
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
    let doc = rawflow_core::edit::EditDoc::default();
    let mut bad = Vec::new();
    for (i, (id, preset)) in rawflow_core::presets::load_all().into_iter().enumerate() {
        let mut r = fit(i as u64 + 1, (1600, 1067));
        r.params = rawflow_core::edit::resolve(&preset.preset, &doc);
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
            split: [200.0, v.abs() * 0.5, 0.0, 0.0, 40.0, v.abs() * 0.4, v * 0.3],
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

// ---------- Phase 2: every op, the geometry chain, the shader's noise ----------

/// The golden chart of `golden.rs` (256×128, linear), as `preview.rs` builds it.
fn chart() -> Linear {
    let (w, h) = (256usize, 128usize);
    let hsv = |h: f32, s: f32, v: f32| -> [f32; 3] {
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let (r, g, b) = match (h / 60.0) as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        [r + v - c, g + v - c, b + v - c]
    };
    let mut px = vec![[0.0; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let t = x as f32 / (w - 1) as f32;
            px[y * w + x] = match y {
                0..=31 => [0.18 * (t * 10.0 - 6.0).exp2(); 3],
                32..=63 => hsv((x / 16) as f32 * 22.5, 0.35, 0.3),
                64..=95 => hsv((x / 16) as f32 * 22.5, 0.85, 0.3),
                96..=111 => hsv(
                    20.0 + (x / 32) as f32 * 3.0,
                    0.3 + (x / 32) as f32 * 0.05,
                    0.12 + (x / 32) as f32 * 0.06,
                ),
                _ => hsv((x / 32) as f32 * 45.0, 0.2, 1.2 + t * 1.8),
            };
        }
    }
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

/// `chart` with multiplicative noise and a grey line every 16 px (S02 §3.12 `detail_chart`).
fn detail_chart() -> Linear {
    let mut lin = chart();
    let mut s: u32 = 1;
    for (i, p) in lin.px.iter_mut().enumerate() {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let n = ((s >> 8) as f32 / 16_777_216.0 - 0.5) * 0.1;
        *p = p.map(|c| c * (1.0 + n));
        if (i % lin.w).is_multiple_of(16) {
            *p = [0.9; 3];
        }
    }
    lin
}

/// `chart` with independent multiplicative noise per channel, plus grey lines (the `nr` cases).
fn noisy_chart() -> Linear {
    let mut lin = chart();
    let mut s: u32 = 3;
    for (i, p) in lin.px.iter_mut().enumerate() {
        *p = p.map(|c| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            c * (1.0 + ((s >> 8) as f32 / 16_777_216.0 - 0.5) * 0.2)
        });
        if (i % lin.w).is_multiple_of(16) {
            *p = [0.9; 3];
        }
    }
    lin
}

/// Params with auto white balance off (the preview's auto WB is measured on the decode).
fn params() -> Params {
    Params {
        auto_wb: look::AutoWb::Off,
        ..Default::default()
    }
}

/// The export's pixels of `lin` under `p`: `develop` then the float stage 5, `quantize8`.
fn reference(lin: &Linear, p: &Params) -> image::RgbImage {
    let mut px = lin.px.clone();
    let auto_ev = match &p.wb_cam {
        // Measured at the preset's white balance.
        Some(c) => {
            let px: Vec<_> = lin.px.iter().map(|v| c.apply(*v)).collect();
            render::auto_exposure_ev(&px)
        }
        None => render::auto_exposure_ev(&lin.px),
    } + p.exposure_target_ev;
    let (w, h) = (lin.w, lin.h);
    let full = (w as u32, h as u32);
    let desat = lin.fades();
    let mut p = p.clone();
    let shot = render::auto_exposure_ev(&lin.px);
    p.local_layers = rawflow_core::local::layers(&p.local, &lin.px, w, h, shot, None).on;
    let p = &p;
    let f = render::develop_region(
        &mut px,
        w,
        h,
        (0, 0),
        full,
        auto_ev,
        p,
        None,
        0,
        None,
        1.0,
        desat,
    );
    let knots = lens::in_use(lin.knots.as_deref(), p, (lin.w, lin.h));
    render::quantize8(&geometry::apply(
        f,
        &p.geometry,
        lin.orientation,
        knots.as_deref(),
    ))
}

/// `(max, mean)` of the frame against an 8-bit image of the same size.
fn diff_img(a: &Frame, b: &image::RgbImage) -> (u8, f64) {
    assert_eq!((a.width, a.height), b.dimensions());
    let (mut max, mut sum, mut n) = (0u8, 0u64, 0u64);
    for (pa, pb) in a.rgba.chunks_exact(4).zip(b.pixels()) {
        for (x, y) in pa.iter().zip(pb.0) {
            let d = x.abs_diff(y);
            max = max.max(d);
            sum += d as u64;
            n += 1;
        }
    }
    (max, sum as f64 / n as f64)
}

/// One GPU-vs-CPU case at `s = 1` on the chart: the GPU frame, the CPU preview frame and the
/// export's pixels. Prints `PARITY name: …` (S02 G3) and returns the failures. With `neutral`
/// the op must also be visible: the CPU frame differs from the neutral one by more than 3.
fn case(
    name: &str,
    gpu: &Engine,
    cpu: &Engine,
    lin: &Linear,
    p: &Params,
    neutral: Option<&Params>,
) -> Vec<String> {
    let mut bad = Vec::new();
    let mut r = fit(1, (1600, 1000));
    r.params = p.clone();
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin.clone()).unwrap(),
    );
    let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
    if !matches!(fg.backend, Backend::Gpu { .. }) {
        bad.push(format!("{name}: backend {:?}", fg.backend));
    }
    let (dg, dc) = (diff(&fc, &fg), diff_img(&fc, &reference(lin, p)));
    eprintln!(
        "PARITY {name}: gpu vs cpu max {} mean {:.4}; cpu preview vs export max {} mean {:.4}",
        dg.0, dg.1, dc.0, dc.1
    );
    if !within(dg) {
        bad.push(format!("{name}: gpu max {} mean {:.4}", dg.0, dg.1));
    }
    if dc.0 != 0 {
        bad.push(format!("{name}: cpu preview vs export max {}", dc.0));
    }
    if let Some(n) = neutral {
        let want = reference(lin, n);
        let (dn, dgn) = (diff_img(&fc, &want), diff_img(&fg, &want));
        if dn.0 <= 3 || dgn.0 <= 3 {
            bad.push(format!(
                "{name}: not visible, cpu {} gpu {} against neutral",
                dn.0, dgn.0
            ));
        }
    }
    bad
}

fn curves(luma: &[[f32; 2]], r: &[[f32; 2]], g: &[[f32; 2]], b: &[[f32; 2]]) -> look::Curves {
    look::Curves {
        luma: luma.to_vec(),
        r: r.to_vec(),
        g: g.to_vec(),
        b: b.to_vec(),
    }
}

/// S02-A60: a frame whose highlights were rebuilt at decode (`Linear::cam`, values far above 1) gets no fade on
/// either backend, with and without `nr` (which has its own first pass); without a matrix both still fade it.
#[test]
fn s02_a60_rebuilt_highlights_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A60");
    };
    let cpu = engine(false, false);
    let mut lin = noisy_chart();
    for (i, p) in lin.px.iter_mut().enumerate() {
        // Rows 32..64: warm to neutral, up to 3.3; the values a rebuilt sky or lamp has.
        if (32..64).contains(&(i / lin.w)) {
            let t = (i % lin.w) as f32 / (lin.w - 1) as f32;
            *p = [0.8 + 2.5 * t, 0.6 + 2.7 * t, 0.4 + 2.9 * t];
        }
    }
    let faded = lin.clone();
    lin.cam = Some(common::sony_cam([2.6, 1.0, 1.8]));
    assert!(faded.fades() && !lin.fades());
    let mut bad = Vec::new();
    let nr = Params {
        nr_luma: 60.0,
        nr_color: 60.0,
        ..params()
    };
    let dark = Params {
        exposure_ev: -2.0,
        ..params()
    };
    // 3.3 · 2^3 is past 16, where the CPU's sigmoid table ends and the formula takes over.
    let bright = Params {
        exposure_ev: 3.0 - render::auto_exposure_ev(&lin.px),
        ..params()
    };
    for (name, p) in [
        ("plain", params()),
        ("dark", dark),
        ("bright", bright),
        ("nr", nr),
    ] {
        bad.extend(case(&format!("rebuilt_{name}"), &gpu, &cpu, &lin, &p, None));
        bad.extend(case(&format!("faded_{name}"), &gpu, &cpu, &faded, &p, None));
        let (a, b) = (reference(&lin, &p), reference(&faded, &p));
        assert_ne!(a, b, "{name}: the fade makes no difference");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// S02-A63: the tone limit and `wb_preset`, the GPU against the CPU: totals the limit acts on, and a preset alone,
/// with `nr`, with `dehaze` and with both, on a RAW with negative and blown pixels, at `Fit` and off centre at 1:1.
#[test]
fn s02_a63_tone_limit_and_wb_preset_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A63");
    };
    let cpu = engine(false, false);
    let mut bad = Vec::new();
    let tones = |[shadows, highlights, blacks, whites]: [f32; 4]| Params {
        shadows,
        highlights,
        blacks,
        whites,
        ..params()
    };
    let plain = chart();
    for t in [
        [0.0, -100.0, 0.0, 0.0],
        [0.0, -100.0, 0.0, -100.0],
        [100.0, -100.0, 0.0, 0.0],
        [100.0, -100.0, 100.0, -100.0],
        [250.0, -250.0, 130.0, -250.0],
        [-250.0, 250.0, 250.0, -90.0],
        [-37.0, -180.0, 211.0, 64.0],
    ] {
        let name = format!("tone_{t:?}");
        assert_ne!(render::tone_limits(t), t, "{name}: the limit does nothing");
        bad.extend(case(&name, &gpu, &cpu, &plain, &tones(t), Some(&params())));
    }

    // The noisy chart in camera RGB, rows 32..64 a coloured light through clipping, as a decode would hold it.
    let mut lin = noisy_chart();
    lin.raw = true;
    lin.cam = Some(render::CamColor {
        top: [1.0, 1.02, 1.07],
        ..common::sony_cam([2.6, 1.0, 1.8])
    });
    for (i, p) in lin.px.iter_mut().enumerate() {
        let t = (i % lin.w) as f32 / (lin.w - 1) as f32;
        if (32..64).contains(&(i / lin.w)) {
            *p = [0.3 + 2.4 * t, 0.2 + 2.0 * t, 0.5 + 2.6 * t];
        } else if i % 3 == 0 {
            *p = [p[0], p[1], p[2] - 0.15];
        }
    }
    assert!(lin.px.iter().flatten().any(|c| *c < 0.0));
    let shot = params();
    let mut low = lin.clone();
    if let Some(c) = &mut low.cam {
        c.top = [0.93, 0.93, 0.92]; // a sensor that stops under its white level (S02-A68)
    }
    for (lin, wb_preset) in [
        (&lin, WbPreset::Tungsten),
        (&lin, WbPreset::Daylight),
        (&lin, WbPreset::Shade),
        (&low, WbPreset::Tungsten),
        (&low, WbPreset::Daylight),
    ] {
        let c = render::CamWb::new(lin, wb_preset).unwrap();
        assert!(lin.px.iter().any(|p| c.cam(*p).iter().all(|k| *k > 0.98)));
        let base = Params {
            wb_preset,
            wb_cam: Some(c),
            ..params()
        };
        let nr = Params {
            nr_luma: 60.0,
            nr_color: 60.0,
            ..base.clone()
        };
        let all = Params {
            dehaze: 60.0,
            highlights: -100.0,
            shadows: 60.0,
            ..nr.clone()
        };
        let haze = Params {
            dehaze: 60.0,
            ..base.clone()
        };
        for (name, p) in [("plain", base), ("nr", nr), ("dehaze", haze), ("all", all)] {
            let name = format!("wb_{wb_preset:?}_{name}");
            bad.extend(case(&name, &gpu, &cpu, lin, &p, Some(&shot)));
            let mut r = fit(1, (128, 96));
            r.view.zoom = Zoom::Ratio(1.0);
            r.view.center = (0.4, 0.35);
            r.params = p;
            let ids = (
                cpu.open_linear(lin.clone()).unwrap(),
                gpu.open_linear(lin.clone()).unwrap(),
            );
            let (a, b) = (
                cpu.render(ids.0, &r).unwrap(),
                gpu.render(ids.1, &r).unwrap(),
            );
            assert!(matches!(b.backend, Backend::Gpu { .. }));
            let d = diff(&a, &b);
            if !within(d) {
                bad.push(format!("{name} at 1:1: max {} mean {:.4}", d.0, d.1));
            }
        }
    }

    // One open photo from preset to preset with dehaze on: each has its own haze map, none is left from the last.
    let ids = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin.clone()).unwrap(),
    );
    let presets = [WbPreset::Tungsten, WbPreset::Shade, WbPreset::AsShot];
    for (i, wb_preset) in presets.into_iter().cycle().take(5).enumerate() {
        let mut r = fit(1 + i as u64, (128, 96));
        r.params = Params {
            wb_preset,
            dehaze: 60.0,
            ..params()
        };
        let fresh = cpu.open_linear(lin.clone()).unwrap();
        let want = cpu.render(fresh, &r).unwrap();
        cpu.close(fresh);
        let (a, b) = (
            cpu.render(ids.0, &r).unwrap(),
            gpu.render(ids.1, &r).unwrap(),
        );
        assert!(matches!(b.backend, Backend::Gpu { .. }));
        assert!(a.rgba == want.rgba, "{wb_preset:?}: another preset's haze");
        let d = diff(&want, &b);
        if !within(d) {
            bad.push(format!("switch to {wb_preset:?}: {} {:.4}", d.0, d.1));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// S02-A34: every new op, the GPU against the CPU, on the chart (`detail_chart` for `nr` and
/// `sharpen`); each also visible against its neutral render.
#[test]
fn s02_a34_op_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A34 op parity");
    };
    let cpu = engine(false, false);
    let (chart, detail, noisy) = (chart(), detail_chart(), noisy_chart());
    let p = params;
    let ops: Vec<(&str, &Linear, Params)> = vec![
        (
            "nr_luma",
            &noisy,
            Params {
                nr_luma: 100.0,
                ..p()
            },
        ),
        (
            "nr_color",
            &noisy,
            Params {
                nr_color: 100.0,
                ..p()
            },
        ),
        (
            "nr_detail_0",
            &noisy,
            Params {
                nr_luma: 80.0,
                nr_detail: 0.0,
                ..p()
            },
        ),
        (
            "nr_detail_100",
            &noisy,
            Params {
                // Finest luma level at weight 0; colour on so the case is visible on per-pixel noise.
                nr_luma: 100.0,
                nr_color: 60.0,
                nr_detail: 100.0,
                ..p()
            },
        ),
        (
            "nr_both",
            &noisy,
            Params {
                nr_luma: 60.0,
                nr_color: 80.0,
                exposure_ev: 0.5,
                ..p()
            },
        ),
        (
            "dehaze",
            &chart,
            Params {
                dehaze: 70.0,
                ..p()
            },
        ),
        (
            "sharpen",
            &detail,
            Params {
                sharpen_amount: 100.0,
                ..p()
            },
        ),
        (
            "sharpen_r3",
            &detail,
            Params {
                sharpen_amount: 70.0,
                sharpen_radius: 3.0,
                ..p()
            },
        ),
        (
            "sharpen_masking",
            &detail,
            Params {
                sharpen_amount: 100.0,
                sharpen_masking: 60.0,
                grain_amount: 30.0,
                grain_size: 2.0,
                ..p()
            },
        ),
        (
            "curve_luma",
            &chart,
            Params {
                curves_photo: curves(&[[0.0, 0.1], [1.0, 1.0]], &[], &[], &[]),
                ..p()
            },
        ),
        (
            "curve_luma_s",
            &chart,
            Params {
                curves_photo: curves(&[[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]], &[], &[], &[]),
                ..p()
            },
        ),
        (
            "curve_rgb",
            &chart,
            Params {
                curves_photo: curves(
                    &[],
                    &[[0.0, 0.0], [1.0, 0.5]],
                    &[[0.0, 0.1], [0.5, 0.4], [1.0, 1.0]],
                    &[[0.0, 0.0], [0.3, 0.5], [1.0, 0.9]],
                ),
                ..p()
            },
        ),
        (
            "curve_preset_and_photo",
            &chart,
            Params {
                curves_preset: curves(
                    &[[0.0, 0.05], [1.0, 1.0]],
                    &[[0.0, 0.0], [1.0, 0.7]],
                    &[],
                    &[],
                ),
                curves_photo: curves(
                    &[[0.0, 0.0], [0.4, 0.5], [1.0, 1.0]],
                    &[],
                    &[],
                    &[[0.0, 0.2], [1.0, 1.0]],
                ),
                ..p()
            },
        ),
        (
            "wb_pick",
            &chart,
            Params {
                wb_pick: [1.4, 0.7],
                ..p()
            },
        ),
        (
            "flip_h",
            &chart,
            Params {
                geometry: geometry::Geometry {
                    flip_h: true,
                    ..Default::default()
                },
                ..p()
            },
        ),
        (
            "flip_v",
            &chart,
            Params {
                geometry: geometry::Geometry {
                    flip_v: true,
                    ..Default::default()
                },
                ..p()
            },
        ),
    ];
    let mut bad = Vec::new();
    for (name, lin, params) in &ops {
        bad.extend(case(name, &gpu, &cpu, lin, params, Some(&p())));
    }
    assert!(bad.is_empty(), "S02-A34:\n{}", bad.join("\n"));
}

/// S02-A34, the v1 slider ops one at a time on the chart (parity only; the new ops are above).
#[test]
fn s02_a34_v1_slider_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A34 v1 sliders");
    };
    let cpu = engine(false, false);
    let lin = chart();
    let mut hsl = [[0.0; 3]; 8];
    for (k, h) in hsl.iter_mut().enumerate() {
        *h = [20.0, 30.0 - k as f32 * 8.0, -25.0];
    }
    let sliders: Vec<(&str, Params)> = vec![
        (
            "exposure",
            Params {
                exposure_ev: 1.0,
                ..params()
            },
        ),
        (
            "temp",
            Params {
                temp: 40.0,
                ..params()
            },
        ),
        (
            "tint",
            Params {
                tint: -30.0,
                ..params()
            },
        ),
        (
            "contrast",
            Params {
                contrast: 40.0,
                ..params()
            },
        ),
        (
            "skew",
            Params {
                skew: 30.0,
                ..params()
            },
        ),
        (
            "highlights",
            Params {
                highlights: -60.0,
                ..params()
            },
        ),
        (
            "shadows",
            Params {
                shadows: 60.0,
                ..params()
            },
        ),
        (
            "whites",
            Params {
                whites: 40.0,
                ..params()
            },
        ),
        (
            "blacks",
            Params {
                blacks: -40.0,
                ..params()
            },
        ),
        (
            "saturation",
            Params {
                saturation: 40.0,
                ..params()
            },
        ),
        (
            "vibrance",
            Params {
                vibrance: 50.0,
                ..params()
            },
        ),
        ("hsl", Params { hsl, ..params() }),
        (
            "clarity",
            Params {
                clarity: 50.0,
                ..params()
            },
        ),
        (
            "split",
            Params {
                split: [30.0, 40.0, 0.0, 0.0, 210.0, 40.0, 20.0],
                ..params()
            },
        ),
        (
            "fade",
            Params {
                fade: 50.0,
                ..params()
            },
        ),
        (
            "vignette",
            Params {
                vignette: -50.0,
                ..params()
            },
        ),
        (
            "grain",
            Params {
                grain_amount: 40.0,
                grain_size: 2.0,
                ..params()
            },
        ),
        (
            "mono",
            Params {
                mono: 1.0,
                ..params()
            },
        ),
    ];
    let mut bad = Vec::new();
    for (name, p) in &sliders {
        bad.extend(case(name, &gpu, &cpu, &lin, p, None));
    }
    assert!(bad.is_empty(), "S02-A34 v1 sliders:\n{}", bad.join("\n"));
}

/// S02-A34, the other half: every bundled preset on the chart, with the v2 resolve (curves, `nr`
/// and `sharpen` of the presets included).
#[test]
fn s02_a34_bundled_presets_on_chart() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A34 presets");
    };
    let cpu = engine(false, false);
    let lin = chart();
    let mut bad = Vec::new();
    for (id, preset) in rawflow_core::presets::load_all() {
        let mut p =
            rawflow_core::edit::resolve(&preset.preset, &rawflow_core::edit::EditDoc::default());
        p.auto_wb = look::AutoWb::Off;
        let mut r = fit(1, (1600, 1000));
        r.params = p;
        r.look = Some(preset);
        let (c, g) = (
            cpu.open_linear(lin.clone()).unwrap(),
            gpu.open_linear(lin.clone()).unwrap(),
        );
        let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
        let d = diff(&fc, &fg);
        eprintln!("PARITY preset {id}: max {} mean {:.4}", d.0, d.1);
        if !matches!(fg.backend, Backend::Gpu { .. }) || !within(d) {
            bad.push(format!(
                "{id}: max {} mean {:.4} {:?}",
                d.0, d.1, fg.backend
            ));
        }
        cpu.close(c);
        gpu.close(g);
    }
    assert!(bad.is_empty(), "S02-A34 presets:\n{}", bad.join("\n"));
}

/// S02-A3, GPU half: neutral values written out give the bytes of `Params::default()`, and a
/// neutral op adds no pass (the result stays byte-identical).
#[test]
fn s02_a3_neutral_params_gpu_bytes() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A3 GPU half");
    };
    let lin = detail_chart();
    let id = gpu.open_linear(lin).unwrap();
    let mut r = fit(1, (1600, 1000));
    r.params = Params::default();
    let base = gpu.render(id, &r).unwrap();
    // Passes run: scene + display only; each op adds exactly its own passes (S02 §2.3).
    let passes = |gpu: &Engine, p: Params, n: u64| {
        let mut r = fit(n, (1600, 1000));
        r.params = p;
        gpu.render(id, &r).unwrap();
        gpu.gpu_last_passes().unwrap()
    };
    assert_eq!(gpu.gpu_last_passes(), Some(2), "default: scene, display");
    let sharp = Params {
        sharpen_amount: 50.0,
        ..Default::default()
    };
    let flip = Params {
        geometry: geo(|g| g.flip_h = true),
        ..Default::default()
    };
    let clar = Params {
        clarity: 20.0,
        ..Default::default()
    };
    let crop = Params {
        geometry: geo(|g| g.crop = [0.25, 0.25, 0.5, 0.5]),
        ..Default::default()
    };
    let nr = Params {
        nr_luma: 50.0,
        ..Default::default()
    };
    // scene, style, sharpen h, sharpen v, final.
    assert_eq!(passes(&gpu, sharp, 10), 5);
    // scene, display to float, resample.
    assert_eq!(passes(&gpu, flip, 11), 3);
    // scene, blur h, blur v, display.
    assert_eq!(passes(&gpu, clar, 12), 4);
    // A crop moves no pixel: no resample pass. `nr`: nr_in + 5 levels + scene + display.
    assert_eq!(passes(&gpu, crop, 13), 2);
    assert_eq!(passes(&gpu, nr, 14), 8);
    r.request_id = 20;
    r.params = Params {
        nr_luma: 0.0,
        nr_color: 0.0,
        sharpen_amount: 0.0,
        sharpen_radius: 2.0,
        sharpen_masking: 40.0,
        wb_pick: [1.0, 1.0],
        curves_preset: curves(
            &[[0.0, 0.0], [1.0, 1.0]],
            &[[0.0, 0.0], [1.0, 1.0]],
            &[],
            &[],
        ),
        curves_photo: curves(
            &[[0.0, 0.0], [1.0, 1.0]],
            &[],
            &[[0.0, 0.0], [1.0, 1.0]],
            &[],
        ),
        geometry: geometry::Geometry::default(),
        ..Default::default()
    };
    let neutral = gpu.render(id, &r).unwrap();
    assert_eq!(base.rgba, neutral.rgba);
    assert_eq!(
        gpu.gpu_last_passes(),
        Some(2),
        "explicit neutral: no extra pass"
    );
}

/// S02-A81: colour grading with midtones, alone and with all three, GPU against CPU, without a pass of its own.
#[test]
fn s02_a81_grading_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A81");
    };
    let cpu = engine(false, false);
    let lin = chart();
    let mut bad = Vec::new();
    for split in [
        [0.0, 0.0, 120.0, 80.0, 0.0, 0.0, 0.0],
        [220.0, 60.0, 120.0, 70.0, 40.0, 60.0, -35.0],
    ] {
        let p = Params { split, ..params() };
        let name = format!("grading_{split:?}");
        bad.extend(case(&name, &gpu, &cpu, &lin, &p, Some(&params())));
        assert_eq!(gpu.gpu_last_passes(), Some(2), "{name}: scene, display");
    }
    assert!(bad.is_empty(), "S02-A81:\n{}", bad.join("\n"));
}

/// S02-A82: the black and white mix (the mixer's Luminance with Black and white on), GPU against CPU.
#[test]
fn s02_a82_black_and_white_mix_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A82");
    };
    let cpu = engine(false, false);
    let mono = Params {
        mono: 1.0,
        ..params()
    };
    let mut p = mono.clone();
    for (k, h) in p.hsl.iter_mut().enumerate() {
        h[2] = if k % 2 == 0 { 80.0 } else { -80.0 };
    }
    let bad = case("bw_mix", &gpu, &cpu, &chart(), &p, Some(&mono));
    assert!(bad.is_empty(), "S02-A82:\n{}", bad.join("\n"));
}

/// S02-A80: the `nr` passes run again only when their input changes, and a frame drawn from the kept planes has the
/// bytes of one that ran them.
#[test]
fn s02_a80_nr_passes_are_kept_while_their_input_is() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A80");
    };
    let mut lin = noisy_chart();
    lin.raw = true;
    lin.cam = Some(common::sony_cam([2.6, 1.0, 1.8]));
    let id = gpu.open_linear(lin.clone()).unwrap();
    let nr = |f: fn(&mut Params)| {
        let mut p = Params {
            nr_luma: 60.0,
            nr_color: 40.0,
            ..params()
        };
        f(&mut p);
        p
    };
    // (what changed since the frame before, passes: 6 of `nr`, then scene and display)
    let steps: [(&str, Params, usize); 10] = [
        ("first", nr(|_| {}), 8),
        ("exposure", nr(|p| p.exposure_ev = 0.4), 2),
        (
            "contrast, colour",
            nr(|p| (p.contrast, p.temp) = (30.0, 25.0)),
            2,
        ),
        ("nr luma", nr(|p| p.nr_luma = 61.0), 8),
        (
            "nr detail",
            nr(|p| (p.nr_luma, p.nr_detail) = (61.0, 20.0)),
            8,
        ),
        (
            "wb preset: signed",
            nr(|p| p.wb_preset = WbPreset::Tungsten),
            8,
        ),
        (
            "exposure over it",
            nr(|p| (p.wb_preset, p.exposure_ev) = (WbPreset::Tungsten, 0.3)),
            2,
        ),
        ("as shot again", nr(|_| {}), 8),
        ("nr off", params(), 2),
        ("nr on again", nr(|_| {}), 2),
    ];
    let mut bad = Vec::new();
    for (i, (name, p, passes)) in steps.into_iter().enumerate() {
        let mut r = fit(i as u64 + 1, (1600, 1000));
        r.params = p;
        let kept = gpu.render(id, &r).unwrap();
        let got = gpu.gpu_last_passes();
        if got != Some(passes) {
            bad.push(format!("{name}: {got:?} passes, not {passes}"));
        }
        // A new engine has nothing kept.
        let fresh = engine(true, false);
        let other = fresh.open_linear(lin.clone()).unwrap();
        if fresh.render(other, &r).unwrap().rgba != kept.rgba {
            bad.push(format!("{name}: not the bytes of a new render"));
        }
    }
    assert!(bad.is_empty(), "S02-A80:\n{}", bad.join("\n"));
}

fn geo(f: impl FnOnce(&mut geometry::Geometry)) -> geometry::Geometry {
    let mut g = geometry::Geometry::default();
    f(&mut g);
    g
}

/// S02-A55 and S03-A27: the geometry chain (lens distortion, rotate 90, `flip_h`, straighten 5°,
/// crop), separately and all at once, on the hard-edged chart: GPU against the CPU preview, the
/// CPU preview against the export's float stage 5.
#[test]
fn s02_a55_geometry_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A55 geometry parity");
    };
    let cpu = engine(false, false);
    let knots = vec![1.0f32, 1.04, 1.12];
    let lens = |mut l: Linear| {
        l.knots = Some(knots.clone());
        l
    };
    let all = geo(|g| {
        g.rotate = 90;
        g.flip_h = true;
        g.straighten = 5.0;
        g.crop = [0.1, 0.1, 0.8, 0.8];
    });
    let cases: Vec<(&str, Linear, Params)> = vec![
        (
            "rotate90",
            detail_chart(),
            Params {
                geometry: geo(|g| g.rotate = 90),
                ..params()
            },
        ),
        (
            "rotate180",
            detail_chart(),
            Params {
                geometry: geo(|g| g.rotate = 180),
                ..params()
            },
        ),
        (
            "flip_h",
            detail_chart(),
            Params {
                geometry: geo(|g| g.flip_h = true),
                ..params()
            },
        ),
        (
            "straighten5",
            detail_chart(),
            Params {
                geometry: geo(|g| g.straighten = 5.0),
                ..params()
            },
        ),
        (
            "perspective",
            detail_chart(),
            Params {
                geometry: geo(|g| {
                    g.vertical = 40.0;
                    g.horizontal = -25.0;
                }),
                ..params()
            },
        ),
        (
            "straighten + perspective + lens",
            lens(detail_chart()),
            Params {
                geometry: geo(|g| {
                    g.straighten = -4.0;
                    g.vertical = -30.0;
                    g.horizontal = 15.0;
                }),
                ..params()
            },
        ),
        (
            "crop",
            detail_chart(),
            Params {
                geometry: geo(|g| g.crop = [0.25, 0.25, 0.5, 0.5]),
                ..params()
            },
        ),
        ("lens", lens(detail_chart()), params()),
        (
            "lens_off",
            lens(detail_chart()),
            Params {
                distortion: false,
                ..params()
            },
        ),
        (
            "orientation6",
            {
                let mut l = detail_chart();
                l.orientation = 6;
                l
            },
            params(),
        ),
        (
            "all five",
            lens(detail_chart()),
            Params {
                geometry: all,
                ..params()
            },
        ),
        (
            "all five + ops",
            lens(detail_chart()),
            Params {
                geometry: all,
                sharpen_amount: 80.0,
                clarity: 40.0,
                nr_luma: 50.0,
                grain_amount: 20.0,
                vignette: -30.0,
                ..params()
            },
        ),
    ];
    let mut bad = Vec::new();
    for (name, lin, p) in &cases {
        bad.extend(case(&format!("geometry {name}"), &gpu, &cpu, lin, p, None));
    }
    assert!(bad.is_empty(), "S02-A55:\n{}", bad.join("\n"));
}

/// S02-A84: a clone spot shows on the GPU as on the CPU, without a pass of its own.
#[test]
fn s02_a84_clone_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A84");
    };
    let cpu = engine(false, false);
    let mut r = fit(1, (1600, 1000));
    let shot = |e: &Engine, r: &RenderRequest| {
        let id = e.open_linear(chart()).unwrap();
        e.render(id, r).unwrap()
    };
    let plain = shot(&cpu, &r);
    r.params.retouch = vec![rawflow_core::edit::Spot {
        kind: rawflow_core::edit::SpotKind::Clone,
        x: 0.25,
        y: 0.4,
        r: 0.1,
        feather: 0.3,
        sx: Some(0.75),
        sy: Some(0.6),
    }];
    let (c, g) = (shot(&cpu, &r), shot(&gpu, &r));
    assert!(matches!(g.backend, Backend::Gpu { .. }));
    assert_eq!(gpu.gpu_last_passes(), Some(2), "scene, display");
    let d = diff(&c, &g);
    assert!(within(d), "{d:?}");
    assert!(diff(&c, &plain).0 > 3);
}

/// S02-A83: manual distortion alone (a JPEG too), over the camera's knots and with them off, GPU against CPU, preview
/// against export; amount 0 adds no pass, and a frame after another amount has the bytes of a new engine's.
#[test]
fn s02_a83_manual_distortion_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A83");
    };
    let cpu = engine(false, false);
    let mut camera = detail_chart();
    camera.raw = true;
    camera.knots = Some(vec![1.0, 1.04, 1.12]);
    let at = |distortion_amount: f32, distortion: bool| Params {
        distortion_amount,
        distortion,
        ..params()
    };
    let mut bad = Vec::new();
    for (name, lin, p) in [
        ("no knots 70", &detail_chart(), at(70.0, true)),
        ("no knots -70", &detail_chart(), at(-70.0, false)),
        ("camera 70", &camera, at(70.0, true)),
        ("camera off 70", &camera, at(70.0, false)),
    ] {
        let name = format!("manual distortion, {name}");
        bad.extend(case(&name, &gpu, &cpu, lin, &p, Some(&at(0.0, true))));
    }
    case("neutral", &gpu, &cpu, &detail_chart(), &params(), None);
    assert_eq!(gpu.gpu_last_passes(), Some(2), "scene, display");

    let id = gpu.open_linear(camera.clone()).unwrap();
    for (i, p) in [
        at(40.0, true),
        at(41.0, true),
        at(41.0, false),
        at(0.0, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = fit(i as u64 + 1, (1600, 1000));
        r.params = p;
        let kept = gpu.render(id, &r).unwrap();
        let fresh = engine(true, false);
        let other = fresh.open_linear(camera.clone()).unwrap();
        if fresh.render(other, &r).unwrap().rgba != kept.rgba {
            bad.push(format!("step {i}: the map of another amount"));
        }
    }
    assert!(bad.is_empty(), "S02-A83:\n{}", bad.join("\n"));
}

/// S03-A35 (the region half): a 1:1 frame off centre of a larger image with lens, rotate,
/// `flip_h` and straighten (and the same with perspective), on both backends, against the same rectangle of the
/// export. The neighbourhood steps are on, so a margin one pixel short would show at the frame's edge.
#[test]
fn s03_a35_geometry_region_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A35 region parity");
    };
    for (vertical, horizontal, amount) in [(0.0, 0.0, 0.0), (30.0, -20.0, 0.0), (0.0, 0.0, 80.0)] {
        region_parity(&gpu, vertical, horizontal, amount);
    }
}

fn region_parity(gpu: &Engine, vertical: f32, horizontal: f32, distortion_amount: f32) {
    let cpu = engine(false, false);
    let mut lin = synth(2000, 1500);
    lin.knots = Some(vec![1.0, 1.03, 1.1]);
    let p = Params {
        distortion_amount,
        geometry: geo(|g| {
            g.rotate = 90;
            g.flip_h = true;
            g.straighten = 5.0;
            g.vertical = vertical;
            g.horizontal = horizontal;
        }),
        sharpen_amount: 60.0,
        clarity: 30.0,
        nr_luma: 50.0,
        nr_color: 60.0,
        vignette: -40.0,
        grain_amount: 40.0,
        grain_size: 2.0,
        ..params()
    };
    let mut r = fit(1, (800, 600));
    r.view.zoom = Zoom::Ratio(1.0);
    r.view.center = (0.3, 0.6);
    r.params = p.clone();
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin.clone()).unwrap(),
    );
    let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
    assert!(
        matches!(fg.backend, Backend::Gpu { .. }),
        "{:?}",
        fg.backend
    );
    assert_eq!((fc.width, fc.height), (800, 600));
    let d = diff(&fc, &fg);
    eprintln!(
        "PARITY region geometry: gpu vs cpu max {} mean {:.4}",
        d.0, d.1
    );
    assert!(within(d), "gpu vs cpu max {} mean {:.4}", d.0, d.1);
    // The same rectangle of the export (the frame's offset: centre 0.3, 0.6 of the output).
    let full = reference(&lin, &p);
    let (ow, oh) = full.dimensions();
    let at = |c: f32, n: u32, f: u32| {
        ((c * n as f32 - f as f32 / 2.0).round().max(0.0) as u32).min(n - f)
    };
    let (x0, y0) = (at(0.3, ow, 800), at(0.6, oh, 600));
    let want = image::imageops::crop_imm(&full, x0, y0, 800, 600).to_image();
    for (name, f) in [("cpu", &fc), ("gpu", &fg)] {
        let d = diff_img(f, &want);
        eprintln!(
            "PARITY region geometry: {name} vs export max {} mean {:.4}",
            d.0, d.1
        );
        assert!(within(d), "{name} vs export max {} mean {:.4}", d.0, d.1);
    }
}

/// Geometry at `s < 1`: a 6000×4000 frame at Fit with lens, rotate 90, straighten 5° and `flip_h`,
/// the GPU against the CPU preview (both sample the same level).
#[test]
fn s03_geometry_below_one_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; geometry at s < 1");
    };
    let cpu = engine(false, false);
    let mut lin = synth(6000, 4000);
    lin.knots = Some(vec![1.0, 1.03, 1.1]);
    let mut r = fit(1, (1600, 1000));
    r.params = Params {
        geometry: geo(|g| {
            g.rotate = 90;
            g.flip_h = true;
            g.straighten = 5.0;
        }),
        ..params()
    };
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin).unwrap(),
    );
    let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
    assert!(
        matches!(fg.backend, Backend::Gpu { .. }),
        "{:?}",
        fg.backend
    );
    assert!(fc.width.max(fc.height) <= 1600 && fc.width.max(fc.height) > 600);
    let d = diff(&fc, &fg);
    eprintln!(
        "PARITY geometry s<1 ({}x{}): gpu vs cpu max {} mean {:.4}",
        fc.width, fc.height, d.0, d.1
    );
    assert!(within(d), "max {} mean {:.4}", d.0, d.1);
}

/// S03-A52 (the GPU half): the uncropped frame (alpha 0 off the turned picture) with lens, rotate 90,
/// straighten 10° and `flip_h`: the GPU against the CPU preview, alpha equal byte for byte.
#[test]
fn s03_a52_uncropped_frame_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A52 uncropped parity");
    };
    let cpu = engine(false, false);
    let mut lin = synth(6000, 4000);
    lin.knots = Some(vec![1.0, 1.03, 1.1]);
    let mut r = fit(1, (1600, 1000));
    r.params = Params {
        geometry: geo(|g| {
            g.rotate = 90;
            g.flip_h = true;
            g.straighten = 10.0;
            g.uncropped = true;
        }),
        ..params()
    };
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin).unwrap(),
    );
    let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
    assert!(
        matches!(fg.backend, Backend::Gpu { .. }),
        "{:?}",
        fg.backend
    );
    let alpha = |f: &Frame| {
        f.rgba
            .iter()
            .skip(3)
            .step_by(4)
            .copied()
            .collect::<Vec<u8>>()
    };
    let a = alpha(&fc);
    assert!(
        a.contains(&0) && a.contains(&255),
        "both inside and outside pixels"
    );
    assert_eq!(a, alpha(&fg), "alpha");
    let d = diff(&fc, &fg);
    eprintln!(
        "PARITY uncropped ({}x{}): gpu vs cpu max {} mean {:.4}",
        fc.width, fc.height, d.0, d.1
    );
    assert!(within(d), "max {} mean {:.4}", d.0, d.1);
}

/// Auto white balance (measured on the decode, applied in the gain step) on the chart: GPU
/// against CPU for a preset and for both modes.
#[test]
fn s02_a34_auto_wb_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; auto WB parity");
    };
    let cpu = engine(false, false);
    let lin = chart();
    let looks = rawflow_core::presets::load_all();
    let look = &looks["true-natural"];
    let mut bad = Vec::new();
    for (name, mode) in [
        ("assist", look::AutoWb::Assist),
        ("full", look::AutoWb::Full),
    ] {
        let mut p =
            rawflow_core::edit::resolve(&look.preset, &rawflow_core::edit::EditDoc::default());
        p.auto_wb = mode;
        let mut r = fit(1, (1600, 1000));
        r.params = p;
        r.look = Some(look.clone());
        let (c, g) = (
            cpu.open_linear(lin.clone()).unwrap(),
            gpu.open_linear(lin.clone()).unwrap(),
        );
        let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
        // The mode must change the picture against "off".
        r.params.auto_wb = look::AutoWb::Off;
        r.request_id = 2;
        let off = cpu.render(c, &r).unwrap();
        let (d, dv) = (diff(&fc, &fg), diff(&fc, &off));
        eprintln!(
            "PARITY auto_wb {name}: gpu vs cpu max {} mean {:.4}; vs off max {}",
            d.0, d.1, dv.0
        );
        // "assist" leaves this chart alone (its gains deviate more than 0.15); "full" must show.
        if !within(d) || (name == "full" && dv.0 <= 3) {
            bad.push(format!("{name}: {d:?} vs off {}", dv.0));
        }
    }
    assert!(bad.is_empty(), "auto WB:\n{}", bad.join("\n"));
}

/// S02-A1: the CPU export of a PNG of the chart gives the same JPEG bytes with a GPU engine
/// alive and drawing, and with none.
#[test]
fn s02_a1_export_bytes_with_and_without_adapter() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A1 needs a machine with one");
    };
    let dir = common::tmp_dir("a1");
    let lin = chart();
    // An 8-bit PNG of the chart, sRGB-encoded.
    let png = dir.join("chart.png");
    image::RgbImage::from_fn(lin.w as u32, lin.h as u32, |x, y| {
        let p = lin.px[y as usize * lin.w + x as usize];
        image::Rgb(p.map(|c| (render::srgb_encode(c.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8))
    })
    .save(&png)
    .unwrap();
    let looks = rawflow_core::presets::load_all();
    let look = &looks["true-natural"];
    let doc = rawflow_core::edit::EditDoc::default();
    let export = |name: &str| {
        let out = dir.join(name);
        render::render(&png, look, &doc, &out, None, 42).unwrap();
        std::fs::read(out).unwrap()
    };
    // With an adapter: the GPU engine is alive and has drawn the same photo.
    let id = gpu.open_linear(lin.clone()).unwrap();
    let f = gpu.render(id, &fit(1, (1600, 1000))).unwrap();
    assert!(matches!(f.backend, Backend::Gpu { .. }));
    let with = export("with.jpg");
    // With none: an engine that found no adapter (`RAWFLOW_NO_GPU`), and no GPU engine drawing.
    drop(gpu);
    let none = engine(true, true);
    assert!(matches!(none.backend(), Backend::Cpu { .. }));
    let without = export("without.jpg");
    assert_eq!(with, without);
    assert!(!with.is_empty());
}

/// S02-A35: the shader's `noise(seed, x, y)` equals the CPU's bit for bit for 10⁶ triples, and
/// the grain cell index the shader reads equals `(x as f32 / size) as u32`.
#[test]
fn s02_a35_noise_and_grain_cells_bit_exact() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S02-A35");
    };
    // 10⁶ triples: a 64-bit LCG for the seed and the cell, the edges of u32 forced in.
    let mut s: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        s
    };
    let edge = [
        0u32,
        1,
        2,
        0xffff,
        0x1_0000,
        0x7fff_ffff,
        0x8000_0000,
        u32::MAX,
    ];
    let triples: Vec<[u32; 4]> = (0..1_000_000)
        .map(|i| {
            let (a, b) = (next(), next());
            let mut t = [a as u32, (a >> 32) as u32, b as u32, (b >> 32) as u32];
            if i < 512 {
                t[2] = edge[i % 8];
                t[3] = edge[i / 8 % 8];
                t[0] = edge[i / 64 % 8];
            }
            t
        })
        .collect();
    let got = gpu.gpu_probe_noise(&triples).expect("a GPU probe");
    assert_eq!(got.len(), triples.len());
    let bad = triples
        .iter()
        .zip(&got)
        .filter(|(t, g)| {
            let seed = t[0] as u64 | (t[1] as u64) << 32;
            render::noise(seed, t[2], t[3]).to_bits() != **g
        })
        .count();
    eprintln!("A35: {} of {} noise values differ", bad, triples.len());
    assert_eq!(bad, 0);
    for size in [1.0f32, 1.5, 2.7, 4.0] {
        for n in [1600usize, 6000] {
            let got = gpu.gpu_probe_cells(size, n).expect("a GPU probe");
            let want: Vec<u32> = (0..n).map(|x| (x as f32 / size) as u32).collect();
            assert_eq!(got, want, "size {size} width {n}");
        }
    }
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

// ---------- Phase 3: uploads, levels, region frames, a 108 MP photo ----------

/// The 6000×4000 and 108 MP cases are held one at a time, to bound the memory of a test run.
static HEAVY: Mutex<()> = Mutex::new(());

fn req_at(id: u64, zoom: Zoom, center: (f32, f32), viewport: (u32, u32)) -> RenderRequest {
    let mut r = fit(id, viewport);
    r.view.zoom = zoom;
    r.view.center = center;
    r
}

#[test]
fn s03_a16_gpu_uploads_and_levels() {
    let _heavy = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A16");
    };
    let s = gpu.open_linear(synth(6000, 4000)).unwrap();
    let mut id = 0;
    let mut go = |zoom: Zoom, center: (f32, f32), ev: f32| {
        id += 1;
        let mut r = req_at(id, zoom, center, (1600, 1000));
        r.params.exposure_ev = ev;
        let f = gpu.render(s, &r).unwrap();
        assert!(matches!(f.backend, Backend::Gpu { .. }), "{:?}", f.backend);
        gpu.stats().uploads
    };
    let mid = (0.5, 0.5);
    assert_eq!(go(Zoom::Fit, mid, 0.0), 1);
    for i in 1..=20 {
        assert_eq!(go(Zoom::Fit, mid, i as f32 * 0.05), 1, "step {i}");
    }
    assert_eq!(go(Zoom::Ratio(1.0), mid, 0.0), 2);
    assert_eq!(go(Zoom::Ratio(1.0), (0.3, 0.6), 0.0), 3);
    // 0.8 would be 4800×3200, above 4096: only its rectangle is downscaled, no zoom level is kept.
    go(Zoom::Ratio(0.8), mid, 0.0);
    assert_eq!(gpu.levels(s), vec![(1500, 1000)], "only the Fit level");
    go(Zoom::Ratio(0.5), mid, 0.0);
    let mut levels = gpu.levels(s);
    levels.sort();
    assert_eq!(levels, vec![(1500, 1000), (3000, 2000)]);
}

/// S03-A47 on a GPU engine: `Crop1to1` is a CPU render and uploads nothing.
#[test]
fn s03_a47_gpu_engine_crops_on_cpu() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A47 crop on a GPU engine");
    };
    let s = gpu.open_linear(synth(1200, 800)).unwrap();
    let doc = rawflow_core::edit::EditDoc::default();
    let view = rawflow_core::preview::ExplainView::Crop1to1 { w: 240, h: 160 };
    let f = gpu.explain_doc(s, 1, &doc, view).unwrap();
    assert_eq!((f.width, f.height), (240, 160));
    assert!(matches!(f.backend, Backend::Cpu { .. }), "{:?}", f.backend);
    assert_eq!(gpu.stats().uploads, 0);
    assert!(matches!(gpu.backend(), Backend::Gpu { .. }));
}

/// S03-A17: a frame at `s = 1` equals the same rectangle of the export's frame, on both backends.
#[test]
fn s03_a17_region_frame_equals_the_exports() {
    use rawflow_core::edit;
    let _heavy = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let looks = rawflow_core::presets::load_all();
    let look = &looks["true-natural"];
    let mut doc = edit::EditDoc::default();
    for (k, v) in [
        ("detail.nr.color", "100"),
        ("clarity", "50"),
        ("detail.sharpen.amount", "100"),
        ("detail.sharpen.radius", "3.0"),
        ("vignette", "-50"),
        ("grain.amount", "50"),
    ] {
        doc.set(k, v).unwrap();
    }
    let lin = synth(6000, 4000);
    // The export's pixels x 2600..3400, y 1700..2300 (seed 0, as `open_linear` sessions use).
    let want = {
        let (f, _) = render::frame_from_linear(lin.clone(), look, &doc, 0);
        image::imageops::crop_imm(&render::quantize8(&f), 2600, 1700, 800, 600).to_image()
    };
    let mut r = req_at(1, Zoom::Ratio(1.0), (0.5, 0.5), (800, 600));
    r.params = edit::resolve(&look.preset, &doc);
    r.look = Some(look.clone());
    let cpu = engine(false, false);
    let gpu = gpu();
    let mut engines = vec![("cpu", cpu)];
    engines.extend(gpu.map(|g| ("gpu", g)));
    let on_gpu = engines.len() == 2;
    for (name, e) in engines {
        let s = e.open_linear(lin.clone()).unwrap();
        let f = e.render(s, &r).unwrap();
        assert_eq!(
            matches!(f.backend, Backend::Gpu { .. }),
            name == "gpu",
            "{:?}",
            f.backend
        );
        let d = diff_img(&f, &want);
        eprintln!("S03-A17 {name}: max {} mean {:.4}", d.0, d.1);
        assert!(within(d), "{name}: max {} mean {:.4}", d.0, d.1);
        let corner = f
            .rgba
            .iter()
            .zip(want.get_pixel(0, 0).0)
            .map(|(a, b)| a.abs_diff(b));
        assert!(corner.max().is_some_and(|m| m <= 2), "{name}: frame (0, 0)");
    }
    if !on_gpu {
        common::skip("gpu", "no adapter; S03-A17 GPU half");
    }
}

/// S03-A18: a 108 MP photo at 1:1 renders a 1600×1000 frame from a texture bounded by the frame
/// and the margin, not by the photo.
#[test]
fn s03_a18_108_megapixel_texture_is_bounded() {
    let _heavy = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A18");
    };
    let (w, h) = (12000usize, 9000usize);
    let mut px = vec![[0.4f32; 3]; w * h];
    for (y, row) in px.chunks_mut(w).enumerate() {
        for (x, p) in row.iter_mut().enumerate() {
            if x % 200 < 4 {
                *p = [0.9; 3];
            } else {
                *p = [x as f32 / w as f32, y as f32 / h as f32, 0.4];
            }
        }
    }
    let lin = Linear {
        px,
        w,
        h,
        orientation: 1,
        raw: true,
        knots: None,
        cam: None,
    };
    // The spec's 1.5 GiB (16 GiB of RAM), not this machine's RAM-sized default: the decode is 1.3 GB.
    gpu.set_budget(3 << 29);
    let s = gpu.open_linear(lin).unwrap();
    // Clarity on: r = 9000 / 150 = 60, margin 60 + 13 + 62 (`nr` reach) = 135.
    let mut r = req_at(1, Zoom::Ratio(1.0), (0.5, 0.5), (1600, 1000));
    r.params.clarity = 30.0;
    let f = gpu.render(s, &r).unwrap();
    assert!(matches!(f.backend, Backend::Gpu { .. }), "{:?}", f.backend);
    assert_eq!((f.width, f.height), (1600, 1000));
    let (tw, th) = gpu.last_rect();
    eprintln!("S03-A18 texture {tw}×{th}");
    let bound = 1600 + 1000 + 2 * (60 + 13 + 62);
    assert!(tw <= bound && th <= bound, "{tw}×{th} above {bound}");
}

// ---------- masks ----------

fn masks(v: serde_json::Value) -> Vec<rawflow_core::edit::LocalMask> {
    serde_json::from_value(v).unwrap()
}

fn mask_shapes() -> [(&'static str, serde_json::Value); 4] {
    use serde_json::json;
    [
        (
            "linear",
            json!({ "linear": { "x0": 0.1, "y0": 0.2, "x1": 0.8, "y1": 0.9 } }),
        ),
        (
            "radial",
            json!({ "radial": { "x": 0.55, "y": 0.5, "rx": 0.35, "ry": 0.2, "angle": 25, "feather": 0.6 } }),
        ),
        (
            "brush",
            json!({ "brush": { "strokes": [
                { "r": 0.12, "soft": 0.7, "pts": [300, 600, 2000, 3000, 3900, 1500] },
                { "r": 0.05, "soft": 0.4, "erase": true, "pts": [2000, 0, 2000, 4095] }
            ] } }),
        ),
        (
            "whole",
            json!({ "linear": { "x0": 1.5, "y0": 0, "x1": 2, "y1": 0 } }),
        ),
    ]
}

/// Eight masks on top of each other: every shape twice, with ranges, inverted and with a part taken away.
fn eight_masks() -> serde_json::Value {
    use serde_json::json;
    let s = mask_shapes().map(|s| s.1);
    let one = |i: usize, k: f64| {
        json!({ "parts": [{ "shape": s[i % 4] }], "amount": 0.8, "adjust": {
            "exposure_ev": 0.6 * k, "contrast": -25.0 * k, "highlights": -40.0 * k, "shadows": 35.0 * k,
            "whites": 20.0 * k, "blacks": -20.0 * k, "temp": 25.0 * k, "tint": -20.0 * k, "saturation": 30.0 * k } })
    };
    let mut all: Vec<_> = (0..8)
        .map(|i| one(i, if i % 3 == 0 { 1.0 } else { -0.7 }))
        .collect();
    all[1]["invert"] = json!(true);
    all[3]["range"] = json!({ "luma": [0.1, 0.3, 0.6, 0.8] });
    all[7]["range"] = json!({ "colour": { "hue": 200, "width": 60, "soft": 30 } });
    all[4]["parts"] = json!([{ "shape": s[0] }, { "op": "subtract", "shape": s[1] }]);
    json!(all)
}

/// S03-A61: masks on the GPU against the CPU preview, and that against the export: every shape and range, every
/// slider both ways on top of the photo's own, eight at once, with noise reduction, a `wb_preset` and a turn.
#[test]
fn s03_a61_mask_parity() {
    use serde_json::json;
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A61");
    };
    let cpu = engine(false, false);
    let (chart, noisy) = (chart(), noisy_chart());
    let mut bad = Vec::new();
    let with = |v: serde_json::Value, p: Params| Params {
        local: masks(v),
        ..p
    };
    let strong = json!({ "exposure_ev": 1.2, "shadows": 50, "temp": 40, "saturation": -40 });
    for (name, shape) in mask_shapes() {
        let p = with(
            json!([{ "parts": [{ "shape": shape }], "adjust": strong }]),
            params(),
        );
        let name = format!("mask_{name}");
        bad.extend(case(&name, &gpu, &cpu, &chart, &p, Some(&params())));
    }
    let whole = mask_shapes()[3].1.clone();
    for (name, range) in [
        ("luma", json!({ "luma": [0.2, 0.4, 0.6, 0.8] })),
        (
            "colour",
            json!({ "colour": { "hue": 30, "width": 40, "soft": 30 } }),
        ),
    ] {
        let p = with(
            json!([{ "parts": [{ "shape": whole }], "range": range, "adjust": strong }]),
            params(),
        );
        let name = format!("mask_{name}");
        bad.extend(case(&name, &gpu, &cpu, &chart, &p, Some(&params())));
    }
    let own = Params {
        contrast: 20.0,
        shadows: 30.0,
        highlights: -20.0,
        whites: 10.0,
        blacks: -10.0,
        temp: 15.0,
        tint: 10.0,
        saturation: -15.0,
        ..params()
    };
    let oval = mask_shapes()[1].1.clone();
    for slider in [
        "exposure_ev",
        "contrast",
        "highlights",
        "shadows",
        "whites",
        "blacks",
        "temp",
        "tint",
        "saturation",
    ] {
        for sign in [1.0, -1.0] {
            let v = sign * if slider == "exposure_ev" { 3.0 } else { 100.0 };
            // Inverted: full in the corners, where the chart is darkest and brightest.
            let m =
                json!([{ "parts": [{ "shape": oval }], "invert": true, "adjust": { slider: v } }]);
            let name = format!("mask_{slider}_{v}");
            let p = with(m, own.clone());
            bad.extend(case(&name, &gpu, &cpu, &chart, &p, Some(&own)));
        }
    }
    let nr = Params {
        nr_luma: 60.0,
        nr_color: 60.0,
        ..own.clone()
    };
    let turned = Params {
        geometry: geo(|g| g.straighten = 5.0),
        ..own.clone()
    };
    for (name, lin, p) in [
        ("eight", &chart, own.clone()),
        ("eight_nr", &noisy, nr),
        ("eight_straightened", &chart, turned),
    ] {
        let p8 = with(eight_masks(), p.clone());
        bad.extend(case(
            &format!("mask_{name}"),
            &gpu,
            &cpu,
            lin,
            &p8,
            Some(&p),
        ));
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// S03-A61, the views: eight masks at `Fit`, off centre at 1:1 and straightened with the lens on, with noise reduction and
/// `show_mask`, on a photo larger than a grid.
#[test]
fn s03_a61_mask_views_parity() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A61 views");
    };
    let cpu = engine(false, false);
    let mut lin = synth(3000, 2000);
    lin.knots = Some(vec![1.0, 1.02, 1.05]);
    let (c, g) = (
        cpu.open_linear(lin.clone()).unwrap(),
        gpu.open_linear(lin).unwrap(),
    );
    let base = Params {
        nr_luma: 40.0,
        nr_color: 40.0,
        local: masks(eight_masks()),
        distortion: false,
        ..params()
    };
    let turned = Params {
        geometry: geo(|g| {
            g.straighten = 5.0;
            g.rotate = 90;
        }),
        distortion: true,
        ..base.clone()
    };
    let mut bad = Vec::new();
    let mut n = 0;
    for (what, p) in [("plain", &base), ("turned", &turned)] {
        for zoom in [Zoom::Fit, Zoom::Ratio(1.0)] {
            for show_mask in [None, Some(4)] {
                n += 1;
                let mut r = req_at(n, zoom, (0.3, 0.6), (1200, 800));
                r.params = p.clone();
                r.show_mask = show_mask;
                let (fc, fg) = (cpu.render(c, &r).unwrap(), gpu.render(g, &r).unwrap());
                assert!(matches!(fg.backend, Backend::Gpu { .. }));
                let d = diff(&fc, &fg);
                eprintln!(
                    "PARITY masks {what} {zoom:?} {show_mask:?}: max {} mean {:.4}",
                    d.0, d.1
                );
                if !within(d) {
                    bad.push(format!("{what} {zoom:?} {show_mask:?}: {d:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// S03-A62: what a render sends to the GPU: a slider nothing, a changed shape its one grid (also when it now sorts
/// elsewhere), no mask holds no texture and runs no pass more.
#[test]
fn s03_a62_only_a_changed_shape_is_sent() {
    let Some(gpu) = gpu() else {
        return common::skip("gpu", "no adapter; S03-A62");
    };
    let s = gpu.open_linear(synth(1200, 800)).unwrap();
    let mut n = 0;
    let mut go = |local: &[rawflow_core::edit::LocalMask]| {
        n += 1;
        let mut r = fit(n, (1200, 800));
        r.params.local = local.to_vec();
        let f = gpu.render(s, &r).unwrap();
        assert!(matches!(f.backend, Backend::Gpu { .. }));
        let (sent, bytes) = gpu.gpu_masks().unwrap();
        (sent, bytes, gpu.gpu_last_passes().unwrap(), f.rgba)
    };
    let grid = 1200 * 800 * 2;
    let none = go(&[]);
    assert_eq!((none.0, none.1), (0, 0));
    let mut m = masks(eight_masks());
    // The eight have shapes in common, but none twice with the same range.
    m[5].invert = false;
    m[6].invert = true;
    m[0].invert = true;
    let first = go(&m);
    assert_eq!((first.0, first.1), (8, 8 * grid));
    assert_eq!(first.2, none.2, "no extra pass");
    m[3].adjust.exposure_ev = -2.0;
    m[2].amount = 0.3;
    let slid = go(&m);
    assert_eq!(slid.0, 8);
    assert_ne!(slid.3, first.3);
    // Its own first number decides where a gradient sorts: from the first of them to the last.
    let shape = |x0: f64| rawflow_core::edit::MaskShape::Linear {
        x0,
        y0: 0.2,
        x1: 0.8,
        y1: 0.9,
    };
    for (k, x0) in [0.01, 0.9, 0.3].into_iter().enumerate() {
        m[0].parts[0].shape = shape(x0);
        assert_eq!(go(&m).0, 9 + k as u64);
    }
    let fresh = {
        let s = gpu.open_linear(synth(1200, 800)).unwrap();
        let mut r = fit(1, (1200, 800));
        r.params.local = m.clone();
        gpu.render(s, &r).unwrap().rgba
    };
    let sent = gpu.gpu_masks().unwrap().0;
    let again = go(&m);
    assert!(again.3 == fresh, "a grid is in the wrong place");
    assert_eq!(again.0, sent + 8, "another photo's grids were there");
    let last = go(&[]);
    assert_eq!((last.1, last.2), (0, none.2));
    assert!(last.3 == none.3);
}
