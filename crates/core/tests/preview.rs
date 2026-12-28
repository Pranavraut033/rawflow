// SPDX-License-Identifier: GPL-3.0-or-later
//! S03 preview engine, CPU path (S11 §3.3 Phase 1 rows of `preview.rs`). GPU halves are in
//! `parity.rs`, failpoint cases in `fp_preview.rs`.

mod common;

use rawflow_core::edit::{EditDoc, Spot, SpotKind};
use rawflow_core::look::Params;
use rawflow_core::preview::{
    Backend, DocRequest, Engine, ExplainView, Frame, FrameKind, PreviewError, RenderRequest,
    SessionId, View, Zoom,
};
use rawflow_core::render::{Linear, WbPreset};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The params the preview resolves: the v1 subset `to_v1` leaves of a document, read back as v2,
/// over the preset.
fn v1_resolve(preset: &rawflow_core::preset::Preset, v1: &rawflow_core::look::EditDoc) -> Params {
    let rawflow_core::edit::Loaded::Current(doc) = EditDoc::parse(&v1.to_json()).unwrap() else {
        panic!("a v1 document is never newer");
    };
    rawflow_core::edit::resolve(preset, &doc)
}

/// The golden chart of `golden.rs` (256×128, linear).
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
    linear(px, w, h)
}

fn linear(px: Vec<[f32; 3]>, w: usize, h: usize) -> Linear {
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

/// Synthetic linear image as K1's: gradients, noise, hard edges every 200 px.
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
    linear(px, w, h)
}

/// An 8-bit TIFF with gradients and hard edges, written to a fresh temp dir.
fn tiff(name: &str, w: u32, h: u32) -> PathBuf {
    let dir = common::tmp_dir(name);
    let path = dir.join(format!("{name}.tif"));
    image::RgbImage::from_fn(w, h, |x, y| {
        let edge = x % 200 < 4;
        image::Rgb(if edge {
            [230; 3]
        } else {
            [
                (x * 255 / w) as u8,
                (y * 255 / h) as u8,
                ((x ^ y) & 0xff) as u8,
            ]
        })
    })
    .save(&path)
    .unwrap();
    path
}

fn req(id: u64, p: Params, zoom: Zoom, viewport: (u32, u32)) -> RenderRequest {
    RenderRequest {
        request_id: id,
        params: p,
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

fn fit(id: u64, viewport: (u32, u32)) -> RenderRequest {
    req(id, Params::default(), Zoom::Fit, viewport)
}

fn size(f: &rawflow_core::preview::Frame) -> (u32, u32) {
    assert_eq!(f.rgba.len(), (f.width * f.height * 4) as usize);
    (f.width, f.height)
}

fn first_arw() -> Option<PathBuf> {
    let dir = common::samples_dir().unwrap()?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")))
        .collect();
    files.sort();
    files.into_iter().next()
}

fn blake(path: &Path) -> String {
    blake3::hash(&std::fs::read(path).unwrap())
        .to_hex()
        .to_string()
}

#[cfg(not(feature = "gpu"))]
#[test]
fn s03_a2_no_default_features_is_cpu() {
    let e = Engine::new(true);
    assert_eq!(
        e.backend(),
        Backend::Cpu {
            reason: "feature off".into()
        }
    );
    let id = e.open_linear(chart()).unwrap();
    let f = e.render(id, &fit(1, (1600, 1000))).unwrap();
    assert_eq!(f.rgba.len(), (f.width * f.height * 4) as usize);
}

#[test]
fn s03_a3_prefer_gpu_false_is_cpu() {
    let reason = if cfg!(feature = "gpu") {
        "prefer_gpu false"
    } else {
        "feature off"
    };
    assert_eq!(
        Engine::new(false).backend(),
        Backend::Cpu {
            reason: reason.into()
        }
    );
}

/// Failpoint-free half: whatever the machine has, `new(true)` never fails and the chart renders;
/// with no adapter the reason is "no adapter" (forced in `fp_preview.rs`).
#[test]
fn s03_a4_no_adapter_still_renders() {
    let e = Engine::new(true);
    if let Backend::Cpu { reason } = e.backend() {
        assert!(
            ["no adapter", "feature off", "RAWFLOW_NO_GPU"].contains(&reason.as_str()),
            "{reason}"
        );
    }
    let id = e.open_linear(chart()).unwrap();
    let f = e.render(id, &fit(1, (1600, 1000))).unwrap();
    assert_eq!(size(&f), (256, 128));
}

#[test]
fn s03_a6_raw_decodes_once() {
    let Some(arw) = first_arw() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset or absent; S03-A6 needs a RAW",
        );
    };
    let e = Engine::new(false);
    let id = e.open(&arw).unwrap();
    for i in 0..10 {
        let p = Params {
            exposure_ev: -1.0 + i as f32 * 0.2,
            ..Default::default()
        };
        e.render(id, &req(i + 1, p, Zoom::Fit, (800, 600))).unwrap();
    }
    assert_eq!(e.stats().decodes, 1);
}

#[test]
fn s03_a7_fit_sizes() {
    let e = Engine::new(false);
    let id = e.open_linear(synth(6000, 4000)).unwrap();
    for (i, (vp, want)) in [
        ((800, 600), (800, 533)),
        ((1600, 1067), (1600, 1067)),
        ((5000, 3000), (2304, 1536)),
        ((400, 300), (512, 341)),
    ]
    .into_iter()
    .enumerate()
    {
        let f = e.render(id, &fit(i as u64 + 1, vp)).unwrap();
        assert_eq!(size(&f), want, "viewport {vp:?}");
    }
    let small = e.open_linear(synth(400, 300)).unwrap();
    assert_eq!(
        size(&e.render(small, &fit(1, (1600, 1000))).unwrap()),
        (400, 300)
    );
}

#[test]
fn s03_a9_memory_lru() {
    let path = tiff("a9", 6000, 4000);
    let e = Engine::new(false);
    // The spec's 1.5 GiB (16 GiB of RAM), not this machine's RAM-sized default.
    e.set_budget(3 << 29);
    let open = || e.open(&path).unwrap();
    let (a, b, c) = (open(), open(), open());
    assert_eq!(e.stats().decodes, 3);
    e.render(a, &fit(1, (800, 600))).unwrap();
    let d = open();
    let set = |v: &[SessionId]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    assert_eq!(set(&e.stats().held), set(&[a, c, d]));
    e.render(b, &fit(1, (800, 600))).unwrap();
    assert_eq!(e.stats().decodes, 5);
    assert_eq!(set(&e.stats().held), set(&[a, d, b]));

    // Budget clause, scaled 1:1024 (1.5 MiB budget, four 600 KB images) to spare test memory.
    let e = Engine::new(false);
    e.set_budget(3 << 19);
    for _ in 0..4 {
        let id = e.open_linear(synth(250, 200)).unwrap();
        let held = e.stats().held;
        assert!(held.len() <= 2 && held.contains(&id), "{held:?}");
    }
}

#[test]
fn s03_a12_cpu_drag_mode() {
    let e = Engine::new(false);
    let id = e.open_linear(synth(6000, 4000)).unwrap();
    let mut r = fit(1, (1600, 1067));
    r.dragging = true;
    assert_eq!(size(&e.render(id, &r).unwrap()), (800, 533));
    r.request_id = 2;
    r.dragging = false;
    assert_eq!(size(&e.render(id, &r).unwrap()), (1600, 1067));
    let mut r = req(3, Params::default(), Zoom::Ratio(1.0), (800, 600));
    r.dragging = true;
    assert_eq!(size(&e.render(id, &r).unwrap()), (512, 384));
}

#[test]
fn s03_a13_cpu_drag_long_edge_512() {
    let e = Engine::new(false);
    let id = e.open_linear(synth(6000, 4000)).unwrap();
    let mut r = fit(1, (800, 600));
    r.dragging = true;
    let (w, h) = size(&e.render(id, &r).unwrap());
    assert_eq!(w.max(h), 512);
}

#[test]
fn s03_a14_latest_wins() {
    let e = Arc::new(Engine::new(false));
    let id = e.open_linear(chart()).unwrap();
    let spawn = |n: u64| {
        let e = e.clone();
        std::thread::spawn(move || e.render(id, &fit(n, (1600, 1067))))
    };
    // Each step waits for the lane state it needs; no timing.
    let until = |want: (Option<u64>, bool, Option<u64>)| {
        while e.lane(id, FrameKind::Main) != Some(want) {
            std::thread::yield_now();
        }
    };
    let gate = e.pause();
    let first = spawn(1);
    until((Some(1), true, None));
    let mut rest = Vec::new();
    for n in 2..=4 {
        rest.push(spawn(n));
        until((Some(n), true, Some(n)));
    }
    // 2 and 3 were replaced while 1 was in flight: they return before any draw can run.
    let last = rest.pop().unwrap();
    for h in rest {
        assert_eq!(h.join().unwrap().unwrap_err(), PreviewError::Superseded);
    }
    drop(gate);
    // Exactly two renders run: 1, then 4.
    assert_eq!(first.join().unwrap().unwrap().request_id, 1);
    assert_eq!(last.join().unwrap().unwrap().request_id, 4);
    assert_eq!(e.lane(id, FrameKind::Main), Some((Some(4), false, None)));
}

/// A 32×16 JPEG, left half red, right half blue, with EXIF orientation `o`.
fn oriented_jpeg(o: u16) -> PathBuf {
    let dir = common::tmp_dir("orient");
    let img = image::RgbImage::from_fn(32, 16, |x, _| {
        image::Rgb(if x < 16 { [230, 20, 20] } else { [20, 20, 230] })
    });
    let mut jpg = std::io::Cursor::new(Vec::new());
    img.write_to(&mut jpg, image::ImageFormat::Jpeg).unwrap();
    let jpg = jpg.into_inner();
    // APP1 Exif: little-endian TIFF, one IFD entry 0x0112 (SHORT, 1) = o.
    let mut app1 = vec![0xff, 0xe1, 0, 34];
    app1.extend_from_slice(b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0");
    app1.extend_from_slice(&o.to_le_bytes());
    app1.extend_from_slice(&[0; 6]);
    let mut out = jpg[..2].to_vec();
    out.extend_from_slice(&app1);
    out.extend_from_slice(&jpg[2..]);
    let path = dir.join(format!("o{o}.jpg"));
    std::fs::write(&path, out).unwrap();
    path
}

/// Mirrored EXIF orientations of JPEG/PNG/TIFF are left unchanged (S02 §3.2).
#[test]
fn s02_mirrored_orientations() {
    let e = Engine::new(false);
    let red_at = |o: u16, (x, y): (u32, u32)| {
        let id = e.open(&oriented_jpeg(o)).unwrap();
        let f = e.render(id, &fit(1, (1600, 1000))).unwrap();
        let i = ((y * f.width + x) * 4) as usize;
        ((f.width, f.height), f.rgba[i] > f.rgba[i + 2])
    };
    // 2 and 5: no mirror and no turn, so red stays on the left of the 32×16 image.
    for o in [2, 5] {
        assert_eq!(red_at(o, (4, 8)), ((32, 16), true), "{o}");
        assert_eq!(red_at(o, (28, 8)), ((32, 16), false), "{o}");
    }
}

#[test]
fn s03_embedded_belongs_to_session() {
    let e = Engine::new(false);
    let tif = e.open(&tiff("emb", 64, 48)).unwrap();
    assert!(e.embedded(tif).is_none());
    assert!(e.embedded(SessionId(u64::MAX)).is_none());
    let Some(arw) = first_arw() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset or absent; embedded JPEG half",
        );
    };
    let id = e.open(&arw).unwrap();
    let f = e.embedded(id).expect("an embedded JPEG");
    assert_eq!(
        (f.session, f.request_id, f.kind, f.embedded),
        (id, 0, FrameKind::Main, true)
    );
}

#[test]
fn s03_hover_doc() {
    let e = Engine::new(false);
    let s = e.open_linear(chart()).unwrap();
    let (pid, look) = rawflow_core::presets::load_all()
        .into_iter()
        .next()
        .unwrap();
    let doc = rawflow_core::edit::EditDoc::default();
    let applied = rawflow_core::edit::EditDoc {
        preset: Some(look.preset.key()),
        strength: Some(1.0),
        ..doc.clone()
    };
    let (look, v1) = rawflow_core::edit::to_v1(&applied).unwrap();
    let p = v1_resolve(&look.preset, &v1);
    let a = e.hover_doc(s, 3, &doc, Some(&pid), None).unwrap();
    assert_eq!((a.request_id, a.kind), (3, FrameKind::Hover));
    let b = e.hover(s, 4, &p, Some(&look), None).unwrap();
    assert_eq!(a.rgba, b.rgba);
    assert_eq!(
        e.hover_doc(s, 5, &doc, Some("no-such-preset"), None)
            .unwrap_err()
            .code(),
        "E_PRESET_MISSING"
    );
}

#[test]
fn s03_look_thumbs_doc() {
    let e = Engine::new(false);
    let s = e.open_linear(chart()).unwrap();
    let ids: Vec<String> = rawflow_core::presets::load_all()
        .into_keys()
        .take(3)
        .collect();
    let doc = rawflow_core::edit::EditDoc::default();
    let frames = e.look_thumbs_doc(s, 7, &doc, &ids, 160).unwrap();
    assert_eq!(frames.len(), 3);
    for f in &frames {
        assert_eq!((f.request_id, f.kind), (7, FrameKind::Look));
        assert_eq!(f.width.max(f.height), 160);
    }
    // Hover is fixed at 320, so compare the presets with each other instead.
    for (i, a) in frames.iter().enumerate() {
        for b in &frames[i + 1..] {
            assert_ne!(a.rgba, b.rgba);
        }
    }
    let bad = vec!["no-such-preset".to_string()];
    assert_eq!(
        e.look_thumbs_doc(s, 8, &doc, &bad, 160).unwrap_err().code(),
        "E_PRESET_MISSING"
    );
}

/// S03-A25: the hover frame carries its request id and kind, has a long edge of 320 and matches the
/// CPU render of the same `Params` and preset at `s = 320 / out_long`; of hovers 8, 9, 10 sent while
/// 7 is in flight, 10 returns a frame and 8 and 9 are superseded.
#[test]
fn s03_a25_hover_frame_and_latest_wins() {
    let e = Arc::new(Engine::new(false));
    let id = e.open_linear(synth(640, 400)).unwrap();
    let look = rawflow_core::presets::load_all()
        .remove("moody-dark")
        .unwrap();
    let doc = rawflow_core::edit::EditDoc {
        preset: Some(look.preset.key()),
        strength: Some(1.0),
        ..Default::default()
    };
    let p = rawflow_core::edit::resolve(&look.preset, &doc);
    let f = e.hover(id, 7, &p, Some(&look), None).unwrap();
    assert_eq!((f.request_id, f.kind), (7, FrameKind::Hover));
    assert_eq!(size(&f), (320, 200));
    // The reference: the same Params and preset, rendered at s = 320 / 640 = 0.5 (a Ratio view).
    let mut r = req(1, p.clone(), Zoom::Ratio(0.5), (640, 400));
    r.look = Some(look.clone());
    let want = e.render(id, &r).unwrap();
    assert_eq!(size(&want), (320, 200));
    let max = f
        .rgba
        .iter()
        .zip(&want.rgba)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(max <= 1, "hover vs CPU preview: {max}/255");

    // Latest wins on the hover lane, as on Main's (`s03_a14_latest_wins`).
    let spawn = |n: u64| {
        let (e, p, look) = (e.clone(), p.clone(), look.clone());
        std::thread::spawn(move || e.hover(id, n, &p, Some(&look), None))
    };
    let until = |want: (Option<u64>, bool, Option<u64>)| {
        wait_lane(&e, id, FrameKind::Hover, Some(want));
    };
    let gate = e.pause();
    let first = spawn(7);
    until((Some(7), true, None));
    let mut rest = Vec::new();
    for n in 8..=10 {
        rest.push(spawn(n));
        until((Some(n), true, Some(n)));
    }
    let last = rest.pop().unwrap();
    for h in rest {
        assert_eq!(h.join().unwrap().unwrap_err(), PreviewError::Superseded);
    }
    drop(gate);
    assert_eq!(first.join().unwrap().unwrap().request_id, 7);
    let f = last.join().unwrap().unwrap();
    assert_eq!((f.request_id, f.kind), (10, FrameKind::Hover));
}

/// S03-A44: `hover_doc` gives the bytes of `hover` with the `Params` resolved from the document with the
/// preset applied as S05's apply-preset writes it (`workflow::apply_preset_batch`: the preset's
/// `id@version` and strength 1.0, the ops untouched).
#[test]
fn s03_a44_hover_doc_is_hover_of_the_document_with_the_preset_applied() {
    let e = Engine::new(false);
    let s = e.open_linear(chart()).unwrap();
    let look = rawflow_core::presets::load_all()
        .remove("moody-dark")
        .unwrap();
    let mut doc = doc_with(&[("exposure_ev", "0.3"), ("contrast", "15")]);
    doc.preset = Some("true-natural@1.0.0".to_string());
    doc.strength = Some(0.4);
    let applied = rawflow_core::edit::EditDoc {
        preset: Some(look.preset.key()),
        strength: Some(1.0),
        ..doc.clone()
    };
    assert_ne!(applied, doc);
    let p = rawflow_core::edit::resolve(&look.preset, &applied);
    let want = e.hover(s, 3, &p, Some(&look), None).unwrap();
    let got = e.hover_doc(s, 3, &doc, Some("moody-dark"), None).unwrap();
    assert_eq!((got.request_id, got.kind), (3, FrameKind::Hover));
    assert_eq!(got.rgba, want.rgba);
    // The version in the id is informational, as everywhere (S06-A9).
    let again = e
        .hover_doc(s, 4, &doc, Some("moody-dark@0.0.1"), None)
        .unwrap();
    assert_eq!(again.rgba, want.rgba);
}

/// Kept levels count against the budget (S03 §2.7).
#[test]
fn s03_levels_count_in_budget() {
    let e = Engine::new(false);
    let decode = 400 * 300 * 12;
    e.set_budget(decode * 5 / 2);
    let a = e.open_linear(synth(400, 300)).unwrap();
    // A 0.75 level of `a` (300×225) is kept: a + level = 1.56 decodes.
    e.render(
        a,
        &req(1, Params::default(), Zoom::Ratio(0.75), (1600, 1000)),
    )
    .unwrap();
    let b = e.open_linear(synth(400, 300)).unwrap();
    assert_eq!(e.stats().held, vec![b]);
}

/// S03-A50 (§2.7): a level made by a render counts at once: the render that made it drops least
/// recently used decodes, and a decode alone over the budget keeps only its `Fit` level.
#[test]
fn s03_a50_levels_trimmed_after_render() {
    let e = Engine::new(false);
    let decode = 400 * 300 * 12;
    e.set_budget(decode * 5 / 2);
    let a = e.open_linear(synth(400, 300)).unwrap();
    let b = e.open_linear(synth(400, 300)).unwrap();
    assert_eq!(e.stats().held, vec![a, b]);
    // b's 0.75 level (300×225, 0.56 of a decode) puts the two over 2.5 decodes.
    let zoom = |n| req(n, Params::default(), Zoom::Ratio(0.75), (1600, 1000));
    e.render(b, &zoom(1)).unwrap();
    assert_eq!(
        e.stats().held,
        vec![b],
        "a dropped by the render, not the next open"
    );
    assert_eq!(e.levels(b), vec![(300, 225)]);
    // Alone and still over: the zoom level goes, the decode and the frame stay.
    e.set_budget(decode * 13 / 10);
    let f = e.render(b, &zoom(2)).unwrap();
    assert_eq!(size(&f), (300, 225));
    assert_eq!(e.stats().held, vec![b]);
    assert!(e.levels(b).is_empty());
}

/// S03-A51 (§2.10): whole-output renders (histogram, hover, look thumbnails) read levels but never
/// replace the zoom level.
#[test]
fn s03_a51_histogram_and_hover_keep_the_levels() {
    let e = Engine::new(false);
    let s = e.open_linear(synth(2000, 1500)).unwrap();
    e.render(s, &fit(1, (800, 600))).unwrap();
    e.render(s, &req(2, Params::default(), Zoom::Ratio(0.5), (800, 600)))
        .unwrap();
    let mut levels = e.levels(s);
    levels.sort();
    assert_eq!(levels, vec![(800, 600), (1000, 750)]);
    let h = e.histogram(s, &Params::default(), None).unwrap();
    e.hover(s, 1, &Params::default(), None, None).unwrap();
    let mut after = e.levels(s);
    after.sort();
    assert_eq!(after, levels, "the Fit and zoom levels stay");
    // The same pixels as a session with no levels at all.
    let fresh = e.open_linear(synth(2000, 1500)).unwrap();
    assert_eq!(e.histogram(fresh, &Params::default(), None).unwrap(), h);
}

/// S03-A49 (§2.7): the size a decode will hold, read from the header before decoding; `None` for a
/// file no decoder reads (its decode is then budgeted only once held).
#[test]
fn s03_a49_decoded_px_reads_the_header() {
    let dir = common::tmp_dir("decoded-px");
    let tif = dir.join("a.tif");
    image::RgbImage::new(64, 48).save(&tif).unwrap();
    assert_eq!(rawflow_core::render::decoded_px(&tif), Some(64 * 48));
    let junk = dir.join("b.ARW");
    std::fs::write(&junk, b"not a raw").unwrap();
    assert_eq!(rawflow_core::render::decoded_px(&junk), None);
    assert_eq!(
        rawflow_core::render::decoded_px(&dir.join("gone.tif")),
        None
    );
}

/// S03 §2.17, the stale-waiter interleaving is in `fp_preview.rs` (it needs the lane seam).
#[test]
fn s03_zero_size_straighten_strip() {
    let e = Engine::new(false);
    let id = e.open_linear(synth(20000, 100)).unwrap();
    let p = Params {
        geometry: rawflow_core::geometry::Geometry {
            straighten: 10.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // Fit lands at s = 1; at 0.05 the straightened level is 28×0 before the guard.
    for (i, zoom) in [Zoom::Fit, Zoom::Ratio(0.05)].into_iter().enumerate() {
        let f = e
            .render(id, &req(i as u64 + 1, p.clone(), zoom, (1600, 1000)))
            .unwrap();
        assert!(f.width >= 1 && f.height >= 1, "{zoom:?}");
        assert_eq!(f.rgba.len(), (f.width * f.height * 4) as usize);
    }
}

#[test]
fn s03_a29_open_errors() {
    let dir = common::tmp_dir("a29");
    let heic = dir.join("x.heic");
    let mut b = vec![0, 0, 0, 24];
    b.extend_from_slice(b"ftypheic\0\0\0\0mif1heic");
    b.resize(4096, 0);
    std::fs::write(&heic, &b).unwrap();
    let jpg = dir.join("x.jpg");
    let img = image::RgbImage::from_fn(256, 256, |x, y| image::Rgb([x as u8, y as u8, 7]));
    img.save(&jpg).unwrap();
    let full = std::fs::read(&jpg).unwrap();
    // Cut inside the header: `image` decodes a JPEG cut mid-scan without error (pads the rest).
    std::fs::write(&jpg, &full[..100]).unwrap();
    let (h0, j0) = (blake(&heic), blake(&jpg));

    let e = Engine::new(false);
    let code = |p: &Path| e.open(p).err().map(|e| e.code());
    assert_eq!(code(&heic), Some("E_DECODE_UNSUPPORTED"));
    assert_eq!(code(&jpg), Some("E_DECODE_CORRUPT"));
    assert!(e.stats().held.is_empty());
    assert_eq!((blake(&heic), blake(&jpg)), (h0, j0));
    // A failed decode counts too (S03 §3.2).
    assert_eq!(e.stats().decodes, 2);
}

#[test]
fn s03_a30_lut_missing() {
    let mut look = rawflow_core::presets::load_all()
        .into_values()
        .find(|l| l.lut.is_some())
        .expect("a bundled preset with a LUT");
    look.lut = None;
    let e = Engine::new(false);
    let id = e.open_linear(chart()).unwrap();
    let mut r = fit(1, (1600, 1000));
    r.look = Some(look);
    assert_eq!(e.render(id, &r).unwrap_err().code(), "E_LUT_MISSING");
    r.request_id = 2;
    r.look = None;
    assert!(e.render(id, &r).is_ok());
}

#[test]
fn s03_a32_closed_session() {
    let e = Engine::new(false);
    let id = e.open_linear(chart()).unwrap();
    e.close(id);
    assert_eq!(
        e.render(id, &fit(1, (800, 600))).unwrap_err(),
        PreviewError::Session
    );
    assert_eq!(
        e.render(SessionId(u64::MAX), &fit(1, (800, 600)))
            .unwrap_err()
            .code(),
        "E_PREVIEW_SESSION"
    );
}

#[test]
fn s03_a39_frame_ms_session_kind() {
    let e = Engine::new(false);
    let id = e.open_linear(chart()).unwrap();
    let t = Instant::now();
    let f = e.render(id, &fit(1, (1600, 1000))).unwrap();
    let wall = t.elapsed().as_secs_f32() * 1e3;
    assert!(f.ms > 0.0 && f.ms < wall, "ms {} wall {wall}", f.ms);
    assert_eq!((f.session, f.kind), (id, FrameKind::Main));
}

/// S03-A40 on a decoded image flagged RAW (no sample needed): with no subject model, lift 1
/// renders the same bytes as lift 0.
#[test]
fn s03_a40_no_subject_model() {
    if rawflow_core::subject::model_present() {
        // The model is installed (S02-A20 needs it): re-run this test alone in a child whose data
        // dir is empty, so no model is found there. Env changes stay out of this process.
        let empty = common::tmp_dir("a40-data");
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["s03_a40_no_subject_model", "--exact", "--test-threads=1"])
            .env("RAWFLOW_DATA_DIR", &empty)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&empty);
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text.contains("1 passed"), "{text}");
        return;
    }
    let e = Engine::new(false);
    let id = e.open_linear(chart()).unwrap();
    let lifted = Params {
        subject_lift: 1.0,
        ..Default::default()
    };
    let a = e
        .render(id, &req(1, lifted, Zoom::Fit, (1600, 1000)))
        .unwrap();
    let b = e.render(id, &fit(2, (1600, 1000))).unwrap();
    assert_eq!(a.rgba, b.rgba);
}

/// S03-A56: the person mask depends on the photo alone. After renders with another preset target, exposure and
/// white balance the frame equals a fresh session's byte for byte, and both match the export.
#[cfg(feature = "clip")]
#[test]
fn s03_a56_subject_mask_does_not_move_with_the_edit() {
    use rawflow_core::{edit, render};
    if !rawflow_core::subject::model_present() {
        return common::skip("model", "subject model not installed; S03-A56");
    }
    let Some(arw) = first_arw() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset or absent; S03-A56 needs a RAW",
        );
    };
    let look = &rawflow_core::presets::load_all()["true-natural"];
    let with = |more: &[(&str, &str)]| {
        let mut d = doc_with(&[("subject_lift", "1")]);
        for (k, v) in more {
            d.set(k, v).unwrap();
        }
        d
    };
    let render = |e: &Engine, id, n, d: &EditDoc| {
        let mut r = req(
            n,
            edit::resolve(&look.preset, d),
            Zoom::Ratio(1.0),
            (1600, 1200),
        );
        r.look = Some(look.clone());
        e.render(id, &r).unwrap()
    };
    let e = Engine::new(false);
    let used = e.open(&arw).unwrap();
    let first = [
        ("exposure_ev", "3"),
        ("normalize.exposure_target_ev", "1"),
        ("basic.wb_preset", "tungsten"),
    ];
    render(&e, used, 1, &with(&first));
    for (n, more) in [
        vec![],
        vec![("exposure_ev", "-2")],
        vec![("basic.wb_preset", "tungsten")],
    ]
    .iter()
    .enumerate()
    {
        let d = with(more);
        let fresh = e.open(&arw).unwrap();
        let (a, b) = (render(&e, used, 2 + n as u64, &d), render(&e, fresh, 1, &d));
        assert!(
            a.rgba == b.rgba,
            "{more:?}: the mask came from another edit"
        );
        let seed = render::grain_seed(&blake(&arw));
        let (f, _) = render::frame(&arw, look, &d, seed).unwrap();
        let (x, y) = (
            centred(f.w, a.width as usize) as u32,
            centred(f.h, a.height as usize) as u32,
        );
        let full = render::quantize8(&f);
        let want = image::imageops::crop_imm(&full, x, y, a.width, a.height).to_image();
        let d = diff_img(&a, &want);
        eprintln!(
            "S03-A56 {more:?}: against the export max {} mean {:.4}",
            d.0, d.1
        );
        assert!(d.0 <= 2 && d.1 <= 0.25, "{more:?}: {d:?}");
        e.close(fresh);
    }
}

/// S03-A57: "no model" is not remembered. A model installed while the photo is open lifts the next frame. Runs in a
/// child whose data folder starts empty.
#[cfg(all(feature = "clip", unix))]
#[test]
fn s03_a57_a_model_installed_later_is_used() {
    const MODELS: &str = "RAWFLOW_TEST_MODELS";
    if let Some(models) = std::env::var_os(MODELS) {
        let e = Engine::new(false);
        let id = e.open_linear(chart()).unwrap();
        let lifted = Params {
            subject_lift: 1.0,
            ..Default::default()
        };
        let go = |n| e.render(id, &req(n, lifted.clone(), Zoom::Fit, (1600, 1000)));
        let without = go(1).unwrap();
        let here = PathBuf::from(std::env::var_os("RAWFLOW_DATA_DIR").unwrap());
        std::os::unix::fs::symlink(models, here.join("models")).unwrap();
        assert!(rawflow_core::subject::model_present());
        assert!(without.rgba != go(2).unwrap().rgba, "still no lift");
        return;
    }
    if !rawflow_core::subject::model_present() {
        return common::skip("model", "subject model not installed; S03-A57");
    }
    let file = rawflow_core::subject::model_path();
    let empty = common::tmp_dir("a57-data");
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["s03_a57_a_model_installed_later_is_used", "--exact"])
        .env("RAWFLOW_DATA_DIR", &empty)
        .env(MODELS, file.ancestors().nth(2).unwrap())
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&empty);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
}

#[test]
fn s03_a41_changed_file_after_eviction() {
    let a_path = tiff("a41a", 600, 400);
    let other = tiff("a41b", 600, 400);
    let e = Engine::new(false);
    let a = e.open(&a_path).unwrap();
    for _ in 0..3 {
        e.open(&other).unwrap();
    }
    assert!(!e.stats().held.contains(&a));
    let f = std::fs::File::options().write(true).open(&a_path).unwrap();
    f.set_modified(std::time::SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    let before = e.stats().decodes;
    assert_eq!(
        e.render(a, &fit(1, (800, 600))).unwrap_err(),
        PreviewError::Session
    );
    assert_eq!(e.stats().decodes, before);
}

#[test]
fn s03_a43_lower_id_after_higher() {
    let e = Engine::new(false);
    let id = e.open_linear(chart()).unwrap();
    let f = e.render(id, &fit(4, (800, 600))).unwrap();
    assert_eq!(f.request_id, 4);
    assert_eq!(
        e.render(id, &fit(3, (800, 600))).unwrap_err(),
        PreviewError::Superseded
    );
    e.render(id, &fit(10, (800, 600))).unwrap();
    let h = e.hover(id, 1, &Params::default(), None, None).unwrap();
    assert_eq!((h.request_id, h.kind), (1, FrameKind::Hover));
    assert_eq!(h.width.max(h.height), 256); // the chart is smaller than 320: s = 1
}

#[test]
fn s03_a42_doc_forms_match_params() {
    let (id, look) = rawflow_core::presets::load_all()
        .into_iter()
        .next()
        .expect("a bundled preset");
    let doc = rawflow_core::edit::EditDoc {
        preset: Some(format!("{id}@{}", look.preset.version)),
        ..Default::default()
    };
    let (look, v1) = rawflow_core::edit::to_v1(&doc).unwrap();
    let p = v1_resolve(&look.preset, &v1);
    let view = View {
        zoom: Zoom::Fit,
        center: (0.5, 0.5),
        viewport: (800, 600),
    };
    let e = Engine::new(false);
    let s = e.open_linear(chart()).unwrap();
    let a = e
        .render_doc(
            s,
            &DocRequest {
                request_id: 1,
                doc: doc.clone(),
                view,
                before: false,
                clip_highlights: false,
                clip_shadows: false,
                dragging: false,
                uncropped: false,
                show_mask: None,
                show_tones: None,
                tones_before_curve: false,
            },
        )
        .unwrap();
    let mut r = req(2, p.clone(), Zoom::Fit, (800, 600));
    r.look = Some(look.clone());
    assert_eq!(a.rgba, e.render(s, &r).unwrap().rgba);
    assert_eq!(
        e.histogram_doc(s, &doc).unwrap(),
        e.histogram(s, &p, Some(&look)).unwrap()
    );

    let missing = rawflow_core::edit::EditDoc {
        preset: Some("no-such-preset@1".into()),
        ..Default::default()
    };
    assert_eq!(
        e.histogram_doc(s, &missing).unwrap_err().code(),
        "E_PRESET_MISSING"
    );
}

/// Frame of `wb` at `id`, exposure 0, with an increasing request id.
fn wb_frame(
    e: &Engine,
    id: SessionId,
    n: &mut u64,
    wb: WbPreset,
    ev: f32,
) -> Result<rawflow_core::preview::Frame, PreviewError> {
    *n += 1;
    let p = Params {
        wb_preset: wb,
        exposure_ev: ev,
        ..Default::default()
    };
    e.render(id, &req(*n, p, Zoom::Fit, (800, 600)))
}

/// S03-A8: `AsShot`, `Tungsten`, `Tungsten`, `Tungsten` + exposure leave `decodes = 1`: a preset acts in the render. It
/// changes the frame of a RAW with a camera matrix; a non-RAW ignores it (S02 §2.10).
fn check_wb_decodes_once(path: &Path, raw: bool) {
    let e = Engine::new(false);
    let id = e.open(path).unwrap();
    let mut n = 0;
    let shot = wb_frame(&e, id, &mut n, WbPreset::AsShot, 0.0).unwrap();
    let warm = wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap();
    assert_eq!(shot.rgba != warm.rgba, raw, "first Tungsten");
    let again = wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap();
    assert_eq!(warm.rgba, again.rgba);
    wb_frame(&e, id, &mut n, WbPreset::Tungsten, 1.0).unwrap();
    let back = wb_frame(&e, id, &mut n, WbPreset::AsShot, 0.0).unwrap();
    assert_eq!(shot.rgba, back.rgba, "back to as shot");
    assert_eq!(e.stats().decodes, 1, "only the open decodes");
}

#[test]
fn s03_a8_wb_preset_needs_no_decode() {
    check_wb_decodes_once(&tiff("a8", 64, 48), false);
    let Some(arw) = first_arw() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset or absent; S03-A8 RAW half",
        );
    };
    check_wb_decodes_once(&arw, true);
}

/// S03-A37: a `wb_preset` reads no file, so one that was replaced after the open changes nothing.
#[test]
fn s03_a37_wb_preset_reads_no_file() {
    let path = tiff("a37", 64, 48);
    let e = Engine::new(false);
    let id = e.open(&path).unwrap();
    let mut n = 0;
    let before = wb_frame(&e, id, &mut n, WbPreset::AsShot, 0.0).unwrap();
    std::fs::write(&path, [0u8; 100]).unwrap();
    let after = wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap();
    assert_eq!(before.rgba, after.rgba);
    assert_eq!(e.stats().decodes, 1);
    let Some(arw) = first_arw() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset or absent; S03-A37 RAW half",
        );
    };
    let copy = common::tmp_dir("a37").join("copy.ARW");
    std::fs::copy(arw, &copy).unwrap();
    let id = e.open(&copy).unwrap();
    let want = wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap();
    std::fs::write(&copy, [0u8; 100]).unwrap();
    wb_frame(&e, id, &mut n, WbPreset::Shade, 0.0).unwrap();
    let got = wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap();
    assert_eq!(want.rgba, got.rgba);
    assert_eq!(e.stats().decodes, 2, "one per open");
}

/// S03-A55: a decode keeps negative values for `wb_preset`; as shot, every zoom and a retouched photo render as if
/// they had been clamped at decode, and switching to a preset and back reuses no pixels of the other kind.
#[test]
fn s03_a55_negative_values_do_not_show_as_shot() {
    let mut lin = chart();
    lin.raw = true;
    lin.cam = Some(common::sony_cam([2.6, 1.0, 1.8]));
    for (i, p) in lin.px.iter_mut().enumerate() {
        // Alternating, so that averaging before the clamp would show.
        *p = [p[0], p[1], p[2] - if i % 2 == 0 { 0.2 } else { 0.0 }];
    }
    let mut clamped = lin.clone();
    for p in &mut clamped.px {
        *p = p.map(|c| c.max(0.0));
    }
    let spot = Spot {
        kind: SpotKind::Heal,
        x: 0.5,
        y: 0.5,
        r: 0.05,
        feather: 0.5,
        sx: Some(0.3),
        sy: Some(0.5),
    };
    let e = Engine::new(false);
    let (a, b) = (e.open_linear(lin).unwrap(), e.open_linear(clamped).unwrap());
    let mut n = 0;
    for retouch in [vec![], vec![spot]] {
        for zoom in [Zoom::Ratio(0.5), Zoom::Ratio(1.0)] {
            let mut run = |id, wb| {
                n += 1;
                let p = Params {
                    wb_preset: wb,
                    retouch: retouch.clone(),
                    ..Default::default()
                };
                e.render(id, &req(n, p, zoom, (800, 600))).unwrap().rgba
            };
            let want = run(b, WbPreset::AsShot);
            assert_eq!(run(a, WbPreset::AsShot), want, "{zoom:?}");
            let warm = run(a, WbPreset::Tungsten);
            assert_ne!(warm, want, "{zoom:?}");
            assert_ne!(
                warm,
                run(b, WbPreset::Tungsten),
                "{zoom:?}: the negatives count"
            );
            assert_eq!(run(a, WbPreset::AsShot), want, "{zoom:?} after a preset");
            assert_eq!(run(a, WbPreset::Tungsten), warm, "{zoom:?} preset again");
        }
    }
}

/// The preview at rest (`s = 1`) of the file under `edits` on `Engine::new(prefer_gpu)` against
/// `quantize8` of `render::frame` with the seed export uses: `(max, mean)` per channel value.
fn preview_vs_frame(path: &Path, edits: &[(&str, &str)], prefer_gpu: bool) -> (u8, f64) {
    use rawflow_core::{edit, render};
    let looks = rawflow_core::presets::load_all();
    let look = &looks["true-natural"];
    let mut doc = edit::EditDoc::default();
    for (k, v) in edits {
        doc.set(k, v).unwrap();
    }
    let seed = render::grain_seed(&blake(path));
    let (f, _) = render::frame(path, look, &doc, seed).unwrap();
    let want = render::quantize8(&f);
    let e = Engine::new(prefer_gpu);
    let id = e.open(path).unwrap();
    let mut r = req(
        1,
        edit::resolve(&look.preset, &doc),
        Zoom::Fit,
        (1600, 1000),
    );
    r.look = Some(look.clone());
    let got = e.render(id, &r).unwrap();
    assert_eq!((got.width, got.height), want.dimensions());
    if prefer_gpu {
        assert!(
            matches!(got.backend, Backend::Gpu { .. }),
            "{:?}",
            got.backend
        );
    }
    let (mut max, mut sum, mut n) = (0u8, 0u64, 0u64);
    for (a, b) in got
        .rgba
        .chunks_exact(4)
        .flat_map(|p| p[..3].to_vec())
        .zip(want.as_raw())
    {
        let d = a.abs_diff(*b);
        max = max.max(d);
        sum += d as u64;
        n += 1;
    }
    (max, sum as f64 / n as f64)
}

/// Runs `preview_vs_frame` on the CPU path (exact) and, with an adapter, the GPU path.
fn check_vs_frame(name: &str, path: &Path, edits: &[(&str, &str)]) {
    let c = preview_vs_frame(path, edits, false);
    eprintln!("PREVIEW-VS-FRAME {name} cpu: max {} mean {:.4}", c.0, c.1);
    assert_eq!(c.0, 0, "{name}: CPU preview equals export");
    // Built without the `gpu` feature there is no GPU half to run (S03-A2): not a skip.
    if !cfg!(feature = "gpu") {
        return;
    }
    if !matches!(Engine::new(true).backend(), Backend::Gpu { .. }) {
        return common::skip("gpu", "no adapter; GPU half of the preview-vs-export case");
    }
    let g = preview_vs_frame(path, edits, true);
    eprintln!("PREVIEW-VS-FRAME {name} gpu: max {} mean {:.4}", g.0, g.1);
    assert!(
        g.0 <= 2 && g.1 <= 0.25,
        "{name}: gpu max {} mean {:.4}",
        g.0,
        g.1
    );
}

/// S02 §2.10 (A15, A16, A18), S03 §2.14: a dark JPEG with a bright patch. A RAW's auto exposure
/// would lift it, and a RAW's highlight desaturation would pale the patch; neither happens for a
/// JPEG, in the preview as in the export, on both backends. `exposure_target_ev` is ignored.
#[test]
fn s03_non_raw_preview_equals_export() {
    let dir = common::tmp_dir("nonraw");
    let jpg = dir.join("dark.jpg");
    image::RgbImage::from_fn(512, 384, |x, y| {
        if (200..300).contains(&x) && (150..250).contains(&y) {
            image::Rgb([255, 200, 190]) // bright and coloured: desaturation would change it
        } else {
            image::Rgb([
                (10 + x / 16) as u8,
                (14 + y / 24) as u8,
                (20 + ((x ^ y) & 7)) as u8,
            ])
        }
    })
    .save(&jpg)
    .unwrap();
    check_vs_frame("dark jpeg", &jpg, &[]);
    check_vs_frame(
        "dark jpeg, target ev",
        &jpg,
        &[("normalize.exposure_target_ev", "1")],
    );
}

/// The preview's grain seed is the export's (`render::grain_seed` of the file's BLAKE3): grain 50
/// at rest equals `render::frame` with that seed, on both backends.
#[test]
fn s03_grain_seed_is_the_exports() {
    let dir = common::tmp_dir("grainseed");
    let png = dir.join("grey.png");
    image::RgbImage::from_fn(256, 192, |x, y| {
        image::Rgb([(60 + x / 2) as u8, (90 + y / 3) as u8, 128])
    })
    .save(&png)
    .unwrap();
    check_vs_frame("grain 50", &png, &[("grain.amount", "50")]);
}

/// A session without a file keeps its image whatever `wb_preset` says.
#[test]
fn s03_open_linear_ignores_wb_preset() {
    let e = Engine::new(false);
    let id = e.open_linear(chart()).unwrap();
    let mut n = 0;
    let a = wb_frame(&e, id, &mut n, WbPreset::AsShot, 0.0).unwrap();
    let b = wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap();
    assert_eq!(a.rgba, b.rgba);
    assert_eq!(e.stats().decodes, 0);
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

/// S03-A27 at `s = 1` on the hard-edged chart (synthetic lens knots stand in for the RAW
/// fixture with camera knots): the CPU preview of every geometry case equals `quantize8` of the
/// export's float stage 5 (`geometry::apply` on `develop`), byte for byte (S02 §3.9, S03 §2.13);
/// the GPU frame is within max 2/255 and mean 0.25/255 of it, or the GPU half is skipped.
#[test]
fn s03_a27_geometry_cpu_exact_gpu_within_tolerance() {
    use rawflow_core::geometry::{self, Geometry};
    let knots = vec![1.0f32, 1.04, 1.12];
    let g = |f: fn(&mut Geometry)| {
        let mut g = Geometry::default();
        f(&mut g);
        g
    };
    let cases: Vec<(&str, Geometry, bool, u16)> = vec![
        ("rotate90", g(|g| g.rotate = 90), false, 1),
        ("rotate270", g(|g| g.rotate = 270), false, 1),
        ("orientation6", Geometry::default(), false, 6),
        ("orientation3", Geometry::default(), false, 3),
        ("flip_h", g(|g| g.flip_h = true), false, 1),
        ("flip_v", g(|g| g.flip_v = true), false, 1),
        ("straighten5", g(|g| g.straighten = 5.0), false, 1),
        ("crop", g(|g| g.crop = [0.25, 0.25, 0.5, 0.5]), false, 1),
        ("lens", Geometry::default(), true, 1),
        (
            "all five",
            g(|g| {
                g.rotate = 90;
                g.flip_h = true;
                g.straighten = 5.0;
                g.crop = [0.1, 0.1, 0.8, 0.8];
            }),
            true,
            1,
        ),
    ];
    let e = Engine::new(false);
    let gpu = Engine::new(true);
    let on_gpu = matches!(gpu.backend(), Backend::Gpu { .. });
    let neutral = {
        let id = e.open_linear(detail_chart()).unwrap();
        e.render(id, &fit(1, (1600, 1000))).unwrap()
    };
    for (name, geo, lens, orientation) in cases {
        let mut lin = detail_chart();
        lin.orientation = orientation;
        lin.knots = lens.then(|| knots.clone());
        let p = Params {
            geometry: geo,
            contrast: 20.0,
            auto_wb: rawflow_core::look::AutoWb::Off,
            ..Default::default()
        };
        let mut px = lin.px.clone();
        let auto_ev = rawflow_core::render::auto_exposure_ev(&lin.px);
        let f =
            rawflow_core::render::develop(&mut px, lin.w, lin.h, auto_ev, &p, None, 0, None, 1.0);
        let want = rawflow_core::render::quantize8(&geometry::apply(
            f,
            &p.geometry,
            orientation,
            lin.knots.as_deref(),
        ));
        let id = e.open_linear(lin.clone()).unwrap();
        let r = req(1, p, Zoom::Fit, (1600, 1000));
        let got = e.render(id, &r).unwrap();
        if on_gpu {
            let g = gpu.open_linear(lin).unwrap();
            let fg = gpu.render(g, &r).unwrap();
            assert!(matches!(fg.backend, Backend::Gpu { .. }), "{name}");
            assert_eq!((fg.width, fg.height), want.dimensions(), "{name}");
            let (mut max, mut sum, mut n) = (0u8, 0u64, 0u64);
            for (a, b) in fg
                .rgba
                .chunks_exact(4)
                .flat_map(|p| p[..3].to_vec())
                .zip(want.as_raw())
            {
                let d = a.abs_diff(*b);
                max = max.max(d);
                sum += d as u64;
                n += 1;
            }
            let mean = sum as f64 / n as f64;
            eprintln!("PREVIEW-GPU {name}: max {max} mean {mean:.4} against the export");
            assert!(max <= 2 && mean <= 0.25, "{name}: max {max} mean {mean:.4}");
        }
        assert_eq!((got.width, got.height), want.dimensions(), "{name}");
        let max = got
            .rgba
            .chunks_exact(4)
            .flat_map(|p| p[..3].to_vec())
            .zip(want.as_raw())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        eprintln!("PREVIEW-CPU {name}: max {max} against the export's float stage 5");
        assert_eq!(max, 0, "{name}");
    }
    // The flips show in the preview.
    let flipped = {
        let id = e.open_linear(detail_chart()).unwrap();
        let mut p = Params::default();
        p.geometry.flip_h = true;
        e.render(id, &req(1, p, Zoom::Fit, (1600, 1000))).unwrap()
    };
    let (w, row) = (neutral.width as usize, neutral.width as usize * 4);
    for y in [0usize, 40, 100] {
        for x in [0usize, 7, 100, 255] {
            let a = &neutral.rgba[y * row + x * 4..][..3];
            let b = &flipped.rgba[y * row + (w - 1 - x) * 4..][..3];
            assert_eq!(a, b, "flip_h mirrors ({x}, {y})");
        }
    }
    if cfg!(feature = "gpu") && !on_gpu {
        common::skip("gpu", "no adapter; S03-A27 GPU half");
    }
}

fn pct(v: &mut [f32], p: usize) -> f32 {
    v.sort_by(f32::total_cmp);
    v[(v.len() * p / 100).min(v.len() - 1)]
}

/// Not a check: prints the S03 §3.5 numbers for `docs/spikes.md` (S03-A28). Run with
/// `RAWFLOW_SAMPLES=... cargo test --release -p rawflow-core --test preview preview_latency_samples -- --nocapture`.
#[test]
fn preview_latency_samples() {
    let Some(arw) = first_arw() else {
        return common::skip("samples", "RAWFLOW_SAMPLES unset or absent; no latency run");
    };
    println!("photo: {}", arw.display());
    for prefer_gpu in [true, false] {
        let e = Engine::new(prefer_gpu);
        let t0 = Instant::now();
        let id = e.open(&arw).unwrap();
        let t_open = t0.elapsed().as_secs_f32() * 1e3;
        let emb = e.embedded(id);
        let t_emb = t0.elapsed().as_secs_f32() * 1e3;
        e.render(id, &fit(1, (1600, 1067))).unwrap();
        let t_real = t0.elapsed().as_secs_f32() * 1e3;
        let (mut ms, mut wall) = (Vec::new(), Vec::new());
        for i in 0..50u64 {
            let p = Params {
                exposure_ev: -1.0 + 2.0 * i as f32 / 49.0,
                ..Default::default()
            };
            let t = Instant::now();
            let f = e
                .render(id, &req(i + 2, p, Zoom::Fit, (1600, 1067)))
                .unwrap();
            wall.push(t.elapsed().as_secs_f32() * 1e3);
            ms.push(f.ms);
        }
        println!(
            "backend {:?}: open returns {:.1} ms, open→embedded {:.1} ms ({}), open→first real \
             frame {:.1} ms, Frame.ms p50 {:.2} p95 {:.2}, wall p50 {:.2} p95 {:.2} \
             (50 exposure steps, Fit 1600×1067)",
            e.backend(),
            t_open,
            t_emb,
            emb.map_or("none".into(), |f| format!("{}×{}", f.width, f.height)),
            t_real,
            pct(&mut ms, 50),
            pct(&mut ms, 95),
            pct(&mut wall, 50),
            pct(&mut wall, 95),
        );
    }
}

// ---------- Phase 3: before, explain, picker, clipping, histogram, regions ----------

/// The linear value a neutral pipeline shows as the 8-bit value `v`.
fn lin8(v: usize) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Params that change no pixel of a non-RAW image: the defaults, but no auto white balance
/// (its gains follow the image's colours).
fn flat() -> Params {
    Params {
        auto_wb: rawflow_core::look::AutoWb::Off,
        ..Default::default()
    }
}

/// A decoded image that is not a RAW: no auto exposure, no highlight desaturation.
fn plain(px: Vec<[f32; 3]>, w: usize, h: usize) -> Linear {
    Linear {
        raw: false,
        ..linear(px, w, h)
    }
}

fn doc_with(edits: &[(&str, &str)]) -> EditDoc {
    let mut d = EditDoc::default();
    for (k, v) in edits {
        d.set(k, v).unwrap();
    }
    d
}

fn doc_req(id: u64, doc: &EditDoc, zoom: Zoom, viewport: (u32, u32)) -> DocRequest {
    DocRequest {
        request_id: id,
        doc: doc.clone(),
        view: View {
            zoom,
            center: (0.5, 0.5),
            viewport,
        },
        before: false,
        clip_highlights: false,
        clip_shadows: false,
        dragging: false,
        uncropped: false,
        show_mask: None,
        show_tones: None,
        tones_before_curve: false,
    }
}

/// `(max, mean)` of the frame's RGB values against an 8-bit image of the same size.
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

#[test]
fn s03_a19_before_is_the_before_document() {
    use rawflow_core::edit;
    let e = Engine::new(false);
    let s = e.open_linear(chart()).unwrap();
    let doc = doc_with(&[("exposure_ev", "1"), ("contrast", "30"), ("rotate", "90")]);
    let before = edit::before_doc(&doc);
    let mut r = doc_req(1, &doc, Zoom::Fit, (1600, 1000));
    r.before = true;
    let b = e.render_doc(s, &r).unwrap();
    let a = e
        .render_doc(s, &doc_req(2, &before, Zoom::Fit, (1600, 1000)))
        .unwrap();
    assert_eq!(b.rgba, a.rgba);
    // The same bytes as `render` with the "before" document's resolved params.
    let (look, v1) = edit::to_v1(&before).unwrap();
    let mut rr = req(3, v1_resolve(&look.preset, &v1), Zoom::Fit, (1600, 1000));
    rr.look = Some(look);
    assert_eq!(b.rgba, e.render(s, &rr).unwrap().rgba);
    // The edits are off, the geometry (rotate 90: 128×256) stays.
    let after = e
        .render_doc(s, &doc_req(4, &doc, Zoom::Fit, (1600, 1000)))
        .unwrap();
    assert_ne!(after.rgba, b.rgba);
    assert_eq!((b.width, b.height), (after.width, after.height));
    assert_eq!((b.width, b.height), (128, 256));
}

#[test]
fn s03_a21_uniform_histogram() {
    let e = Engine::new(false);
    let s = e
        .open_linear(plain(vec![[lin8(118); 3]; 600 * 400], 600, 400))
        .unwrap();
    let f = e.render(s, &fit(1, (1600, 1000))).unwrap();
    assert!(f.rgba.chunks_exact(4).all(|p| p == [118, 118, 118, 255]));
    let h = e.histogram(s, &flat(), None).unwrap();
    // The histogram render is 512×341 (s = 512/600).
    let n = 512 * 341;
    for bins in [&h.r, &h.g, &h.b, &h.luma] {
        assert_eq!(bins.iter().sum::<u32>(), n);
        assert_eq!(bins[118], n);
    }
}

#[test]
fn s03_a23_clipping_overlay() {
    // The pipeline's default tone curve is not the identity and never quite reaches white, so the
    // ramps are fine and row 1 runs to 1e6 in linear light: the frame holds every value
    // 0..=255, which is checked.
    let (w, h) = (2048usize, 3usize);
    let mut px = Vec::new();
    for row in 0..h {
        for x in 0..w {
            let t = x as f32 / (w - 1) as f32;
            let l = t * t;
            px.push(match row {
                0 => [l; 3],
                1 => [1.0 + t.powi(4) * 1e6, lin8(128), lin8(10)],
                _ => [0.0, l, 0.0],
            });
        }
    }
    let e = Engine::new(false);
    let s = e.open_linear(plain(px, w, h)).unwrap();
    let mut id = 0;
    let mut go = |hi: bool, sh: bool| {
        id += 1;
        let mut r = req(id, flat(), Zoom::Fit, (2560, 1000));
        r.clip_highlights = hi;
        r.clip_shadows = sh;
        e.render(s, &r).unwrap()
    };
    let off = go(false, false);
    assert_eq!((off.width, off.height), (2048, 3));
    let mut seen = [false; 256];
    for c in off.rgba.chunks_exact(4).flat_map(|p| &p[..3]) {
        seen[*c as usize] = true;
    }
    let missing: Vec<usize> = (0..256).filter(|&v| !seen[v]).collect();
    assert!(missing.is_empty(), "the frame lacks {missing:?}");
    let want = |hi: bool, sh: bool| {
        let mut v = off.rgba.clone();
        for p in v.chunks_exact_mut(4) {
            if hi && p[..3].iter().any(|&c| c >= 254) {
                p.copy_from_slice(&[255, 0, 0, 255]);
            } else if sh && p[..3].iter().all(|&c| c <= 1) {
                p.copy_from_slice(&[0, 0, 255, 255]);
            }
        }
        v
    };
    let changed = |a: &[u8]| {
        a.chunks_exact(4)
            .zip(off.rgba.chunks_exact(4))
            .filter(|(x, y)| x != y)
            .count()
    };
    // Exactly the pixels that qualify differ: none of the ramp's pixels is already red or blue.
    let n_hi = off
        .rgba
        .chunks_exact(4)
        .filter(|p| p[..3].iter().any(|&c| c >= 254))
        .count();
    let n_sh = off
        .rgba
        .chunks_exact(4)
        .filter(|p| p[..3].iter().all(|&c| c <= 1))
        .count();
    assert!(n_hi > 0 && n_sh > 0, "{n_hi} {n_sh}");
    for (hi, sh, count) in [
        (true, false, n_hi),
        (false, true, n_sh),
        (true, true, n_hi + n_sh),
    ] {
        let f = go(hi, sh);
        assert_eq!(f.rgba, want(hi, sh), "highlights {hi} shadows {sh}");
        assert_eq!(changed(&f.rgba), count, "highlights {hi} shadows {sh}");
    }

    // One clipped pixel on a 6000×4000 of 100, in view at 1:1.
    let (w, h) = (6000usize, 4000usize);
    let mut px = vec![[lin8(100); 3]; w * h];
    px[2000 * w + 3000] = [1e6; 3];
    let big = e.open_linear(plain(px, w, h)).unwrap();
    let mut r = req(1, flat(), Zoom::Ratio(1.0), (800, 600));
    let off = e.render(big, &r).unwrap();
    let at = (300 * 800 + 400) * 4;
    assert!(off.rgba[at..at + 3].iter().all(|&c| c >= 254));
    r.request_id = 2;
    r.clip_highlights = true;
    let f = e.render(big, &r).unwrap();
    assert_eq!((f.width, f.height), (800, 600));
    let red: Vec<usize> = f
        .rgba
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, p)| *p == [255, 0, 0, 255])
        .map(|(i, _)| i)
        .collect();
    assert_eq!(red, vec![300 * 800 + 400]);
}

/// S15 §3.9: a range of brightness keeps its pixels, the rest is grey and darker; neighbouring ranges share none and miss
/// none.
#[test]
fn s15_show_tones_dims_the_rest() {
    let (w, h) = (1024usize, 2usize);
    let px = (0..w * h)
        .map(|i| {
            let t = (i % w) as f32 / (w - 1) as f32;
            [t * t, t * t, if i < w { t * t } else { 0.2 }]
        })
        .collect();
    let e = Engine::new(false);
    let s = e.open_linear(plain(px, w, h)).unwrap();
    let mut id = 0;
    let mut go = |tones| {
        id += 1;
        let mut r = req(id, flat(), Zoom::Fit, (2560, 1000));
        r.show_tones = tones;
        e.render(s, &r).unwrap().rgba
    };
    let off = go(None);
    let mut kept = vec![0; off.len() / 4];
    for range in [[0.0, 0.39], [0.39, 0.61], [0.61, 1.0]] {
        for (i, (a, b)) in off
            .chunks_exact(4)
            .zip(go(Some(range)).chunks_exact(4))
            .enumerate()
        {
            let y =
                (0.2126 * f32::from(a[0]) + 0.7152 * f32::from(a[1]) + 0.0722 * f32::from(a[2]))
                    / 255.0;
            if y >= range[0] && (y < range[1] || range[1] == 1.0) {
                assert_eq!(a, b);
                kept[i] += 1;
            } else {
                assert!(b[0] == b[1] && b[1] == b[2], "{b:?} is grey");
                assert!(
                    f32::from(b[0]) <= y * 255.0 * 0.5,
                    "{b:?} is darker than {a:?}"
                );
            }
        }
    }
    assert!(kept.iter().all(|&n| n == 1));
    // Under the curve a part is what the curve starts from: lifted blacks are still the blacks.
    let lit = |before_curve: bool| {
        let mut r = req(
            90 + u64::from(before_curve),
            flat(),
            Zoom::Fit,
            (2560, 1000),
        );
        r.params.curves_photo.luma = vec![[0.0, 0.5], [1.0, 1.0]];
        r.show_tones = Some([0.0, 0.18]);
        r.tones_before_curve = before_curve;
        let px = e.render(s, &r).unwrap().rgba;
        px.chunks_exact(4).filter(|p| p[0] >= 120).count()
    };
    assert!(lit(false) == 0 && lit(true) > 0);
}

#[test]
fn s03_a24_clipping_is_never_exported() {
    use rawflow_core::{edit, render};
    let path = tiff("a24", 640, 480);
    let looks = rawflow_core::presets::load_all();
    let look = &looks["true-natural"];
    let doc = EditDoc::default();
    let seed = render::grain_seed(&blake(&path));
    let export = || {
        let (f, _) = render::frame(&path, look, &doc, seed).unwrap();
        render::quantize8(&f)
    };
    let first = export();
    let e = Engine::new(false);
    let id = e.open(&path).unwrap();
    let p = edit::resolve(&look.preset, &doc);
    let h0 = e.histogram(id, &p, Some(look)).unwrap();
    let mut r = req(1, p.clone(), Zoom::Fit, (1600, 1000));
    r.look = Some(look.clone());
    let plain = e.render(id, &r).unwrap();
    r.request_id = 2;
    r.clip_highlights = true;
    r.clip_shadows = true;
    let marked = e.render(id, &r).unwrap();
    assert_ne!(plain.rgba, marked.rgba, "the overlay marks something");
    // The no-export guarantee is structural: `render::frame` (export) and `histogram` take no clip
    // flags, so the overlay can only exist on the preview frame. Re-taking the histogram after
    // the overlay render and the export checks that nothing it drew leaked into either.
    let h1 = e.histogram(id, &p, Some(look)).unwrap();
    assert_eq!(h0, h1);
    assert_eq!(first.as_raw(), export().as_raw());
}

/// Box downscale of the linear image to `w × h`: the spans of the engine's levels (`i·n/ln`).
fn box_lin(lin: &Linear, (w, h): (usize, usize)) -> rawflow_core::render::Frame32 {
    let span = |i: usize, n: usize, ln: usize| {
        let a = (i * n / ln).min(n - 1);
        (a, ((i + 1) * n / ln).clamp(a + 1, n))
    };
    let mut px = Vec::with_capacity(w * h);
    for j in 0..h {
        let (y0, y1) = span(j, lin.h, h);
        for i in 0..w {
            let (x0, x1) = span(i, lin.w, w);
            let mut acc = [0f32; 3];
            for y in y0..y1 {
                for p in &lin.px[y * lin.w + x0..y * lin.w + x1] {
                    for (a, v) in acc.iter_mut().zip(p) {
                        *a += v;
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as f32;
            px.push(acc.map(|a| a / n));
        }
    }
    rawflow_core::render::Frame32 { px, w, h }
}

/// Offset of a centred `f` pixels inside `n` pixels, as the engine's frame placement rounds it.
fn centred(n: usize, f: usize) -> usize {
    ((n as f32 / 2.0 - f as f32 / 2.0).round() as usize).min(n - f)
}

/// S03-A34: auto WB (`full`) and auto EV are measured on the full decode at `open`, so the `Fit`
/// frame and the 1:1 frame match the export's float frame (the `Fit` one box-downscaled).
#[test]
fn s03_a34_auto_wb_and_ev_from_the_full_decode() {
    use rawflow_core::{edit, render};
    let Some(arw) = first_arw() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset or absent; S03-A34 needs a RAW",
        );
    };
    let looks = rawflow_core::presets::load_all();
    let look = &looks["true-natural"];
    let doc = doc_with(&[("auto_wb", "full")]);
    let seed = render::grain_seed(&blake(&arw));
    let (f, _) = render::frame(&arw, look, &doc, seed).unwrap();
    let want = render::quantize8(&f);
    let (ow, oh) = (f.w, f.h);
    let e = Engine::new(false);
    let id = e.open(&arw).unwrap();
    let mk = |n: u64, zoom| {
        let mut r = req(n, edit::resolve(&look.preset, &doc), zoom, (800, 600));
        r.look = Some(look.clone());
        r
    };
    let one = e.render(id, &mk(1, Zoom::Ratio(1.0))).unwrap();
    let (fw, fh) = (one.width, one.height);
    let x0 = centred(ow, fw as usize) as u32;
    let y0 = centred(oh, fh as usize) as u32;
    let crop = image::imageops::crop_imm(&want, x0, y0, fw, fh).to_image();
    let d1 = diff_img(&one, &crop);
    let fit_req = mk(2, Zoom::Fit);
    let fitted = e.render(id, &fit_req).unwrap();
    // The reference for `Fit`: a CPU render at the same scale, the full decode box-downscaled and
    // developed with the auto EV and WB gains the engine measured at open on the full decode. (Not
    // a downscale of the sRGB export: that is a different space.)
    let lin = render::decode(&arw).unwrap();
    let (auto_ev, _, full) = e.measured(id).unwrap();
    let mut p = fit_req.params.clone();
    p.wb_auto = full;
    let ev = auto_ev + p.exposure_target_ev;
    let s = (800.0 / ow as f32).min(600.0 / oh as f32).min(1.0);
    let level = (
        ((lin.w as f32 * s).round() as usize).max(1),
        ((lin.h as f32 * s).round() as usize).max(1),
    );
    // As shot, negative values are clamped before anything is averaged.
    let mut clamped = lin.clone();
    for c in clamped.px.iter_mut().flatten() {
        *c = c.max(0.0);
    }
    let mut small = box_lin(&clamped, level);
    let dev = render::develop_region(
        &mut small.px,
        level.0,
        level.1,
        (0, 0),
        (level.0 as u32, level.1 as u32),
        ev,
        &p,
        look.lut.as_ref(),
        seed,
        None,
        s,
        lin.fades(),
    );
    let knots = lin.knots.as_deref().filter(|_| p.distortion);
    let dev = rawflow_core::geometry::apply(dev, &p.geometry, lin.orientation, knots);
    let d2 = diff_img(&fitted, &render::quantize8(&dev));
    eprintln!(
        "S03-A34 1:1 max {} mean {:.4}; Fit (same-scale CPU reference) max {} mean {:.4}",
        d1.0, d1.1, d2.0, d2.1
    );
    assert!(d2.0 <= 2 && d2.1 <= 0.25, "Fit frame {d2:?}");
    assert!(d1.0 <= 2 && d1.1 <= 0.25, "1:1 frame {d1:?}");
    assert_eq!(e.stats().decodes, 1);
}

/// 6000×4000 of mid grey with a red pixel at (5200, 3400) and a blue one at (5999, 3999), the
/// corners of the bottom-right 800×600; green decoys sit just outside it.
fn corner_markers() -> Linear {
    let (w, h) = (6000usize, 4000usize);
    let mut px = vec![[lin8(100); 3]; w * h];
    px[3400 * w + 5200] = [8.0, 0.0, 0.0];
    px[3999 * w + 5999] = [0.0, 0.0, 8.0];
    for (x, y) in [
        (5199, 3400),
        (5200, 3399),
        (5199, 3399),
        (5199, 3999),
        (5999, 3399),
    ] {
        px[y * w + x] = [0.0, 8.0, 0.0];
    }
    plain(px, w, h)
}

#[test]
fn s03_a36_a38_region_sizes_and_clamped_centre() {
    let e = Engine::new(false);
    let s = e.open_linear(corner_markers()).unwrap();
    let mut id = 0;
    let mut go = |zoom: Zoom, center: (f32, f32), crop: Option<[f64; 4]>| {
        id += 1;
        let mut r = req(id, flat(), zoom, (800, 600));
        r.view.center = center;
        if let Some(c) = crop {
            r.params.geometry.crop = c;
        }
        e.render(s, &r).unwrap()
    };
    // A36: the centre clamps, the frame is the bottom-right 800×600.
    let f = go(Zoom::Ratio(1.0), (0.99, 0.99), None);
    assert_eq!((f.width, f.height), (800, 600));
    // Only the two corner markers are in it: red first, blue last, no decoy.
    let hot: Vec<usize> = f
        .rgba
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, p)| p[..3].iter().any(|&c| c >= 200))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(hot, vec![0, 800 * 600 - 1]);
    let (first, last) = (&f.rgba[..3], &f.rgba[f.rgba.len() - 4..][..3]);
    assert!(
        first[0] >= 200 && first[1] < 100 && first[2] < 100,
        "{first:?}"
    );
    assert!(last[2] >= 200 && last[0] < 100 && last[1] < 100, "{last:?}");
    // A38.
    let c = (0.5, 0.5);
    let fit = go(Zoom::Fit, c, None);
    assert_eq!(size(&fit), (800, 533));
    assert_eq!(size(&go(Zoom::Fill, c, None)), (800, 600));
    assert!(e.levels(s).contains(&(900, 600)), "Fill s = 0.15");
    assert_eq!(size(&go(Zoom::Ratio(0.5), c, None)), (800, 600));
    assert!(e.levels(s).contains(&(3000, 2000)), "Ratio(0.5) s = 0.5");
    assert_eq!(size(&go(Zoom::Ratio(1.0), c, None)), (800, 600));
    assert_eq!(size(&go(Zoom::Ratio(2.0), c, None)), (400, 300));
    let crop = go(Zoom::Ratio(1.0), c, Some([0.45, 0.45, 0.1, 0.1]));
    assert_eq!(size(&crop), (600, 400));
}

#[test]
fn s03_a45_missing_preset_keeps_the_session() {
    let e = Engine::new(false);
    let s = e.open_linear(chart()).unwrap();
    let missing = EditDoc {
        preset: Some("no-such-preset@1".into()),
        ..Default::default()
    };
    let err = e
        .render_doc(s, &doc_req(1, &missing, Zoom::Fit, (800, 600)))
        .unwrap_err();
    assert_eq!(err.code(), "E_PRESET_MISSING");
    let f = e
        .render_doc(s, &doc_req(2, &EditDoc::default(), Zoom::Fit, (800, 600)))
        .unwrap();
    assert_eq!(f.request_id, 2);
}

#[test]
fn s03_a46_pick_white_through_the_view() {
    use rawflow_core::{edit, geometry, render};
    let (w, h) = (400usize, 200usize);
    let mut px: Vec<[f32; 3]> = (0..w * h)
        .map(|i| [0.1 + 0.4 * (i % w) as f32 / w as f32, 0.2, 0.3])
        .collect();
    let mut patch = |cx: usize, cy: usize, c: [f32; 3]| {
        for y in cy - 4..=cy + 4 {
            for x in cx - 4..=cx + 4 {
                px[y * w + x] = c;
            }
        }
    };
    // Source (0.1, 0.75) is pixel (40, 150); the view (0.5, 0.5) is the centre pixel (200, 100).
    patch(40, 150, [0.4, 0.3, 0.2]);
    patch(200, 100, [0.99; 3]);
    let lin = plain(px, w, h);
    let doc = doc_with(&[("rotate", "90"), ("auto_wb", "off")]);
    let (look, v1) = edit::to_v1(&doc).unwrap();
    let p = v1_resolve(&look.preset, &v1);
    let (su, sv) = geometry::view_to_source(0.25, 0.1, &p.geometry, 1, w, h);
    assert!(
        (su - 0.1).abs() < 1e-5 && (sv - 0.75).abs() < 1e-5,
        "{su} {sv}"
    );
    let want = render::pick_white(&lin, &p, 0.1, 0.75).unwrap();
    let e = Engine::new(false);
    let s = e.open_linear(lin).unwrap();
    let got = e.pick_white(s, &doc, 0.25, 0.1).unwrap();
    assert_eq!(got, want);
    assert!(
        (got[0] - 0.75).abs() < 1e-3 && (got[1] - 1.5).abs() < 1e-3,
        "{got:?}"
    );
    // The centre patch is 0.99 in every channel: too bright.
    assert_eq!(
        e.pick_white(s, &doc, 0.5, 0.5).unwrap_err().code(),
        "E_PICK_UNUSABLE"
    );

    // auto_wb = full: the view picks the same source pixel, but the measured full-decode gains
    // enter the result. Expected from `measured` and the 5×5 mean of the patch (40, 150), not via
    // render::pick_white.
    let mut px2: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            [
                0.1 + 0.4 * x as f32 / w as f32,
                0.2 + 0.1 * ((x * 7 + y * 3) % 11) as f32 / 11.0,
                0.3 + 0.12 * ((x * 5 + y * 13) % 7) as f32 / 7.0,
            ]
        })
        .collect();
    for y in 146..=154 {
        for x in 36..=44 {
            px2[y * w + x] = [0.4, 0.3, 0.2];
        }
    }
    let doc_full = doc_with(&[("rotate", "90"), ("auto_wb", "full")]);
    let s2 = e.open_linear(plain(px2, w, h)).unwrap();
    let (_, _, full) = e.measured(s2).unwrap();
    let full = full.expect("the full-decode gains were measured");
    assert!(
        full.iter().any(|g| (g - 1.0).abs() > 1e-3),
        "a non-trivial gain: {full:?}"
    );
    let (_, v1) = edit::to_v1(&doc_full).unwrap();
    let pf = v1_resolve(&look.preset, &v1);
    let wb = render::wb_gains(pf.temp, pf.tint);
    let m: Vec<f32> = [0.4f32, 0.3, 0.2]
        .iter()
        .zip(full.iter().zip(wb))
        .map(|(c, (a, g))| c * a * g)
        .collect();
    let want = [
        (m[1] / m[0]).clamp(0.25, 4.0),
        (m[1] / m[2]).clamp(0.25, 4.0),
    ];
    let got = e.pick_white(s2, &doc_full, 0.25, 0.1).unwrap();
    assert!(
        (got[0] - want[0]).abs() < 1e-4 && (got[1] - want[1]).abs() < 1e-4,
        "{got:?} vs {want:?}"
    );
    let off = e.pick_white(s2, &doc, 0.25, 0.1).unwrap();
    assert!(
        (off[0] - got[0]).abs() > 1e-3 || (off[1] - got[1]).abs() > 1e-3,
        "full differs from off: {off:?} {got:?}"
    );
}

/// Spin until the lane is in `want`, for at most 5 s; panics with the lane's state.
fn wait_lane(
    e: &Engine,
    session: SessionId,
    kind: FrameKind,
    want: Option<(Option<u64>, bool, Option<u64>)>,
) {
    let t0 = Instant::now();
    while e.lane(session, kind) != want {
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "lane {kind:?}: wanted {want:?}, still {:?} after 5 s",
            e.lane(session, kind)
        );
        std::thread::yield_now();
    }
}

#[test]
fn s03_a47_explain_fit_and_crop() {
    use rawflow_core::{edit, render};
    let doc = doc_with(&[("auto_wb", "off")]);
    let e = Arc::new(Engine::new(false));

    // Fit: the frame render_doc makes at the same viewport.
    // The engine treats a viewport long edge under 512 as 512 (S03 §3.3), so on a 1200×800 image
    // Fit{480,320} is 512×341 on both paths.
    let s = e.open_linear(synth(1200, 800)).unwrap();
    let x = e
        .explain_doc(s, 1, &doc, ExplainView::Fit { w: 480, h: 320 })
        .unwrap();
    assert_eq!(
        (x.kind, x.request_id, size(&x)),
        (FrameKind::Explain, 1, (512, 341))
    );
    eprintln!("S03-A47 explain Fit{{480,320}} on 1200x800: {:?}", size(&x));
    let m = e
        .render_doc(s, &doc_req(1, &doc, Zoom::Fit, (480, 320)))
        .unwrap();
    assert_eq!(size(&m), size(&x));
    assert_eq!(
        x.rgba, m.rgba,
        "explain Fit is render_doc Fit, byte for byte"
    );

    // Explain Fit keeps nothing: Main's Fit level and uploads stay, and the next Main Fit does not
    // downscale again.
    let l = e.open_linear(synth(3000, 2000)).unwrap();
    e.render_doc(l, &doc_req(1, &doc, Zoom::Fit, (1600, 1000)))
        .unwrap();
    let (levels, uploads) = (e.levels(l), e.stats().uploads);
    assert_eq!(levels, vec![(1500, 1000)]);
    let x = e
        .explain_doc(l, 1, &doc, ExplainView::Fit { w: 480, h: 320 })
        .unwrap();
    assert_eq!(size(&x), (512, 341));
    assert_eq!(
        e.levels(l),
        levels,
        "explain did not replace Main's Fit level"
    );
    assert_eq!(e.stats().uploads, uploads, "explain uploaded nothing");
    e.render_doc(l, &doc_req(2, &doc, Zoom::Fit, (1600, 1000)))
        .unwrap();
    assert_eq!(e.levels(l), levels, "the next Main Fit reused the level");
    assert_eq!(e.stats().uploads, uploads);

    // Crop1to1: S02's develop_region of the centre pixels (with the engine's own margin of context, cropped).
    let (iw, ih) = (1000usize, 700usize);
    let lin = plain(synth(iw, ih).px, iw, ih);
    let s = e.open_linear(lin.clone()).unwrap();
    let doc = doc_with(&[
        ("auto_wb", "off"),
        ("exposure_ev", "0.5"),
        ("contrast", "20"),
        ("clarity", "30"),
        ("vignette", "-40"),
        ("grain.amount", "30"),
    ]);
    let x = e
        .explain_doc(s, 2, &doc, ExplainView::Crop1to1 { w: 240, h: 160 })
        .unwrap();
    assert_eq!(size(&x), (240, 160));
    let (look, v1) = edit::to_v1(&doc).unwrap();
    let p = v1_resolve(&look.preset, &v1);
    let (x0, y0) = (380usize, 270usize); // round(1000/2 − 120), round(700/2 − 80)
                                         // The engine's margin (S03 §3.3): clarity r + 13, plus the `nr` reach. Exact equality needs the same margin: the
                                         // clarity box blur's running sums round differently in a region of another size (1 LSB at 64 or 128 px).
    let m = (iw.min(ih) / 150).max(2) + 13 + render::nr_reach(1.0);
    let (gx, gy, gw, gh) = (x0 - m, y0 - m, 240 + 2 * m, 160 + 2 * m);
    let mut px: Vec<[f32; 3]> = (0..gh)
        .flat_map(|j| lin.px[(gy + j) * iw + gx..][..gw].to_vec())
        .collect();
    let f = render::develop_region(
        &mut px,
        gw,
        gh,
        (gx as u32, gy as u32),
        (iw as u32, ih as u32),
        0.0,
        &p,
        look.lut.as_ref(),
        0,
        None,
        1.0,
        false,
    );
    let want =
        image::imageops::crop_imm(&render::quantize8(&f), m as u32, m as u32, 240, 160).to_image();
    assert_eq!(diff_img(&x, &want).0, 0);
    // It left the session's levels alone.
    assert!(e.levels(s).is_empty());

    // With a Main render in flight: it is not cancelled, and the cached levels do not change.
    let big = e.open_linear(synth(1200, 800)).unwrap();
    let main = |n: u64, zoom| doc_req(n, &doc, zoom, (480, 320));
    e.render_doc(big, &main(1, Zoom::Fit)).unwrap();
    e.render_doc(big, &main(2, Zoom::Ratio(0.5))).unwrap();
    let mut levels = e.levels(big);
    levels.sort();
    assert_eq!(levels, vec![(512, 341), (600, 400)]);
    let gate = e.pause();
    let spawn_main = {
        let e = e.clone();
        let r = main(3, Zoom::Ratio(0.5));
        std::thread::spawn(move || e.render_doc(big, &r))
    };
    wait_lane(&e, big, FrameKind::Main, Some((Some(3), true, None)));
    let spawn_explain = |n: u64, view: ExplainView| {
        let (e, doc) = (e.clone(), doc.clone());
        std::thread::spawn(move || e.explain_doc(big, n, &doc, view))
    };
    let fit_x = spawn_explain(1, ExplainView::Fit { w: 480, h: 320 });
    wait_lane(&e, big, FrameKind::Explain, Some((Some(1), true, None)));
    assert_eq!(e.lane(big, FrameKind::Main), Some((Some(3), true, None)));
    drop(gate);
    assert_eq!(spawn_main.join().unwrap().unwrap().request_id, 3);
    assert_eq!(fit_x.join().unwrap().unwrap().kind, FrameKind::Explain);
    e.explain_doc(big, 2, &doc, ExplainView::Crop1to1 { w: 240, h: 160 })
        .unwrap();
    let mut after = e.levels(big);
    after.sort();
    assert_eq!(after, levels);

    // Latest wins on the explain lane while a hover is in flight.
    let gate = e.pause();
    let hover = {
        let e = e.clone();
        std::thread::spawn(move || e.hover(big, 7, &Params::default(), None, None))
    };
    wait_lane(&e, big, FrameKind::Hover, Some((Some(7), true, None)));
    let first = spawn_explain(11, ExplainView::Fit { w: 480, h: 320 });
    wait_lane(&e, big, FrameKind::Explain, Some((Some(11), true, None)));
    let second = spawn_explain(12, ExplainView::Fit { w: 480, h: 320 });
    wait_lane(
        &e,
        big,
        FrameKind::Explain,
        Some((Some(12), true, Some(12))),
    );
    let third = spawn_explain(13, ExplainView::Fit { w: 480, h: 320 });
    assert_eq!(
        second.join().unwrap().unwrap_err(),
        PreviewError::Superseded
    );
    assert_eq!(e.lane(big, FrameKind::Hover), Some((Some(7), true, None)));
    drop(gate);
    assert_eq!(hover.join().unwrap().unwrap().request_id, 7);
    assert_eq!(first.join().unwrap().unwrap().request_id, 11);
    assert_eq!(third.join().unwrap().unwrap().request_id, 13);
}

#[test]
fn s12_a13_explain_pair_two_frames() {
    use rawflow_core::edit::{explain_plan, HslTab, EXPLAIN_FIT};
    let doc = EditDoc::default();
    let e = Engine::new(false);
    let s = e.open_linear(synth(1200, 800)).unwrap();
    let frames = e
        .explain_pair_doc(s, 5, &doc, "basic.exposure_ev", HslTab::H)
        .unwrap();
    assert_eq!(frames.len(), 2);
    let plan = explain_plan(&doc, "basic.exposure_ev", HslTab::H).unwrap();
    assert_eq!(plan.view, EXPLAIN_FIT);
    let e2 = Engine::new(false);
    let s2 = e2.open_linear(synth(1200, 800)).unwrap();
    for (f, d) in frames.iter().zip(&plan.docs) {
        assert_eq!((f.kind, f.request_id), (FrameKind::Explain, 5));
        let x = e2.explain_doc(s2, 1, d, plan.view).unwrap();
        assert_eq!(f.rgba, x.rgba);
    }
}

/// The synthetic image has no lens knots, so distortion correction changes nothing.
#[test]
fn s12_a16_explain_pair_no_change() {
    use rawflow_core::edit::HslTab;
    let e = Engine::new(false);
    let s = e.open_linear(synth(1200, 800)).unwrap();
    let frames = e
        .explain_pair_doc(s, 1, &EditDoc::default(), "optics.distortion", HslTab::H)
        .unwrap();
    assert_eq!(frames.len(), 1);
    // Not a RAW: the white balance preset changes nothing; no preset: strength changes nothing.
    for (i, id) in ["basic.wb_preset", "strength"].into_iter().enumerate() {
        let frames = e
            .explain_pair_doc(s, 2 + i as u64, &EditDoc::default(), id, HslTab::H)
            .unwrap();
        assert_eq!(frames.len(), 1, "{id}");
    }
    let frames = e
        .explain_pair_doc(s, 9, &EditDoc::default(), "basic.exposure_ev", HslTab::H)
        .unwrap();
    assert_eq!(frames.len(), 2);
}

#[test]
fn s12_a14_explain_pair_crop() {
    use rawflow_core::edit::HslTab;
    let e = Engine::new(false);
    let s = e.open_linear(synth(1200, 800)).unwrap();
    let frames = e
        .explain_pair_doc(
            s,
            1,
            &EditDoc::default(),
            "detail.sharpen.radius",
            HslTab::H,
        )
        .unwrap();
    assert_eq!(frames.len(), 2);
    assert!(frames.iter().all(|f| size(f) == (240, 160)));
}

#[test]
fn s12_a13_explain_pair_auto_is_arg() {
    use rawflow_core::edit::{EditError, HslTab};
    let e = Engine::new(false);
    let s = e.open_linear(synth(1200, 800)).unwrap();
    let r = e.explain_pair_doc(s, 1, &EditDoc::default(), "auto", HslTab::H);
    assert!(matches!(r, Err(PreviewError::Edit(EditError::Arg { .. }))));
    let x = e.explain_doc(
        s,
        1,
        &EditDoc::default(),
        ExplainView::Fit { w: 480, h: 320 },
    );
    assert!(x.is_ok());
}

/// The pixel `(x, y)` of a frame.
fn rgba_at(f: &Frame, x: usize, y: usize) -> [u8; 4] {
    let i = (y * f.width as usize + x) * 4;
    [f.rgba[i], f.rgba[i + 1], f.rgba[i + 2], f.rgba[i + 3]]
}

#[test]
fn s03_a52_uncropped_frame() {
    use rawflow_core::geometry::{output_size, Geometry};
    let e = Engine::new(false);
    let s = e.open_linear(synth(6000, 4000)).unwrap();
    let doc = doc_with(&[("geometry.straighten", "10")]);
    let mut r = doc_req(1, &doc, Zoom::Fit, (800, 600));
    r.uncropped = true;
    let f = e.render_doc(s, &r).unwrap();
    // The frame has the aspect of the bounding canvas.
    let g = Geometry {
        straighten: 10.0,
        uncropped: true,
        ..Geometry::default()
    };
    let (bw, bh) = output_size(&g, 1, (6000, 4000));
    let (w, h) = (f.width as usize, f.height as usize);
    assert!(
        (w as f64 / h as f64 - bw as f64 / bh as f64).abs() < 0.01,
        "{w}x{h} against {bw}x{bh}"
    );
    let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    for (x, y) in corners {
        assert_eq!(rgba_at(&f, x, y), [0; 4], "corner ({x}, {y})");
    }
    assert_eq!(rgba_at(&f, w / 2, h / 2)[3], 255);
    assert!(f.rgba.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255));
    // The clipping overlay leaves the transparent pixels alone.
    r.clip_shadows = true;
    r.clip_highlights = true;
    r.request_id = 2;
    let f = e.render_doc(s, &r).unwrap();
    for (x, y) in corners {
        assert_eq!(rgba_at(&f, x, y), [0; 4], "clipping on, corner ({x}, {y})");
    }
    // After uncropped renders, histogram and hover equal those of a session that never made one.
    let fresh = e.open_linear(synth(6000, 4000)).unwrap();
    assert_eq!(
        e.histogram_doc(s, &doc).unwrap(),
        e.histogram_doc(fresh, &doc).unwrap()
    );
    let (pid, _) = rawflow_core::presets::load_all()
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(
        e.hover_doc(s, 10, &doc, Some(&pid), None).unwrap().rgba,
        e.hover_doc(fresh, 10, &doc, Some(&pid), None).unwrap().rgba
    );
    // Lens distortion (the test is before the lens): no panic, the corners stay transparent.
    let mut lin = synth(1200, 800);
    lin.knots = Some(vec![1.0, 1.04, 1.12]);
    let s = e.open_linear(lin).unwrap();
    r.request_id = 3;
    let f = e.render_doc(s, &r).unwrap();
    let (w, h) = (f.width as usize, f.height as usize);
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        assert_eq!(rgba_at(&f, x, y), [0; 4], "lens, corner ({x}, {y})");
    }
    assert_eq!(rgba_at(&f, w / 2, h / 2)[3], 255);
}

/// A crop alone: `uncropped` shows the whole picture, nothing is transparent. The document
/// never carries the flag into `Params` (export reads the document only, via `resolve`).
#[test]
fn s03_a52_uncropped_crop_only_and_resolve_clears_the_flag() {
    let e = Engine::new(false);
    let s = e.open_linear(synth(600, 400)).unwrap();
    let doc = doc_with(&[("geometry.crop", "0.2,0.2,0.5,0.5")]);
    let mut r = doc_req(1, &doc, Zoom::Fit, (800, 600));
    let cropped = e.render_doc(s, &r).unwrap();
    r.uncropped = true;
    r.request_id = 2;
    let f = e.render_doc(s, &r).unwrap();
    assert!(f.rgba.chunks_exact(4).all(|p| p[3] == 255));
    // The whole picture: the frame of a document without the crop; the cropped frame differs.
    let whole = e
        .render_doc(s, &doc_req(3, &doc_with(&[]), Zoom::Fit, (800, 600)))
        .unwrap();
    assert_eq!(f.rgba, whole.rgba);
    assert_ne!(f.rgba, cropped.rgba);
    let (look, _) = rawflow_core::edit::to_v1(&doc).unwrap();
    let g = rawflow_core::edit::resolve(&look.preset, &doc).geometry;
    assert_eq!(g.crop, [0.2, 0.2, 0.5, 0.5]);
    assert!(!g.uncropped);
    let doc = doc_with(&[
        ("geometry.straighten", "10"),
        ("geometry.crop", "0.1,0.1,0.5,0.5"),
    ]);
    let g = rawflow_core::edit::resolve(&look.preset, &doc).geometry;
    assert!(g.straighten == 10.0 && !g.uncropped);
}

#[test]
fn s03_a53_crop_frame() {
    use rawflow_core::edit::crop_ratios;
    use rawflow_core::geometry::{crop_space, Geometry};
    let e = Engine::new(false);
    let s = e.open_linear(synth(600, 400)).unwrap();
    let doc = doc_with(&[("geometry.straighten", "10"), ("geometry.rotate", "90")]);
    let g = Geometry {
        straighten: 10.0,
        rotate: 90,
        ..Geometry::default()
    };
    let (inscribed, aspect) = crop_space(&g, 1, (600, 400));
    let f = e.crop_frame(s, &doc).unwrap();
    assert_eq!(f.inscribed, inscribed);
    assert_eq!(f.aspect, aspect);
    assert_eq!(f.ratios, crop_ratios(aspect));
    assert_eq!(
        e.crop_frame(SessionId(u64::MAX), &doc).unwrap_err().code(),
        "E_PREVIEW_SESSION"
    );
}

#[test]
fn s03_a54_faces_empty_without_faces() {
    let e = Engine::new(false);
    let s = e.open_linear(synth(600, 400)).unwrap();
    assert!(e.faces(s, &doc_with(&[])).unwrap().is_empty());
    assert_eq!(
        e.faces(SessionId(u64::MAX), &doc_with(&[]))
            .unwrap_err()
            .code(),
        "E_PREVIEW_SESSION"
    );
}

/// A hover with a view is the frame a main render of that view would be: same size, same pixels.
#[test]
fn hover_with_a_view_matches_the_main_frame() {
    let e = Engine::new(false);
    let s = e.open_linear(synth(2000, 1500)).unwrap();
    let r = req(1, Params::default(), Zoom::Ratio(2.0), (400, 300));
    let main = e.render(s, &r).unwrap();
    let hover = e
        .hover(s, 2, &Params::default(), None, Some(r.view))
        .unwrap();
    assert_eq!((hover.kind, hover.request_id), (FrameKind::Hover, 2));
    assert_eq!(size(&hover), size(&main));
    assert_eq!(hover.rgba, main.rgba);
}

/// `edits` and `masks` at the preset's full strength.
fn doc_masks(edits: &[(&str, &str)], masks: serde_json::Value) -> EditDoc {
    let v = serde_json::json!({ "v": 3, "ops": [{ "local": { "masks": masks } }] });
    let rawflow_core::edit::Loaded::Current(mut d) = EditDoc::parse(&v.to_string()).unwrap() else {
        panic!("newer");
    };
    for (k, v) in edits {
        d.set(k, v).unwrap();
    }
    d
}

/// S03-A63: masks in the CPU preview are the export's, on one open RAW after a change of exposure, white balance, spots and
/// preset (one with an exposure target); what a range picks would move if the preview showed it another exposure.
#[test]
fn s03_a63_masks_equal_the_export_after_changes() {
    use rawflow_core::{edit, render};
    use serde_json::json;
    let lin = synth(600, 400);
    assert!(render::auto_exposure_ev(&lin.px).abs() > 0.1);
    let mask = json!([
        { "parts": [{ "shape": { "linear": { "x0": 1.5, "y0": 0, "x1": 2, "y1": 0 } } }],
          "range": { "luma": [0.4, 0.5, 0.6, 0.7] }, "adjust": { "exposure_ev": -2, "saturation": 60 } },
        { "parts": [{ "shape": { "radial": { "x": 0.4, "y": 0.5, "rx": 0.2, "ry": 0.2, "angle": 0, "feather": 0.5 } } }],
          "adjust": { "contrast": 50, "temp": -40 } }
    ]);
    let looks = rawflow_core::presets::load_all();
    let e = Engine::new(false);
    let s = e.open_linear(lin.clone()).unwrap();
    let steps: [(&str, &[(&str, &str)]); 5] = [
        ("true-natural", &[]),
        ("true-natural", &[("exposure_ev", "2")]),
        ("matte-pastel-dream", &[]),
        ("matte-pastel-dream", &[("temp", "60")]),
        ("true-natural", &[("exposure_ev", "-1")]),
    ];
    for (n, (id, edits)) in steps.iter().enumerate() {
        let look = &looks[*id];
        let mut p = edit::resolve(&look.preset, &doc_masks(edits, mask.clone()));
        assert_eq!(*id == "matte-pastel-dream", p.exposure_target_ev != 0.0);
        let mut show = |doc: &EditDoc, id| {
            p = edit::resolve(&look.preset, doc);
            let mut r = req(id, p.clone(), Zoom::Ratio(1.0), (600, 400));
            r.look = Some(look.clone());
            e.render(s, &r).unwrap()
        };
        let doc = doc_masks(edits, mask.clone());
        let a = show(&doc, 2 * n as u64 + 1);
        let (f, info) = render::frame_from_linear(lin.clone(), look, &doc, 0);
        assert!(info.skipped_masks.is_empty() && a.skipped_masks.is_empty());
        let d = diff_img(&a, &render::quantize8(&f));
        assert!(d.0 <= 1, "{id} {edits:?}: {d:?}");
        let without = show(&doc_masks(edits, json!([])), 2 * n as u64 + 2);
        assert_ne!(a.rgba, without.rgba, "{id} {edits:?}: no mask");
    }
}

/// S03-A64: `show_mask` tints one mask on the finished frame by its weight, with every slider at 0, on a black and white
/// look and wherever crop, turn and lens put it; clipping marks stay on top and are judged without the tint.
#[test]
fn s03_a64_show_mask_tints_what_the_mask_covers() {
    use rawflow_core::{edit, local};
    use serde_json::json;
    let (w, h) = (900, 600);
    let mut lin = synth(w, h);
    lin.knots = Some(vec![1.0, 0.98, 0.94]);
    let mask = json!([
        { "parts": [{ "shape": { "linear": { "x0": 0, "y0": 0, "x1": 1, "y1": 0 } } }] },
        { "parts": [{ "shape": { "radial": { "x": 0.5, "y": 0.4, "rx": 0.3, "ry": 0.2, "angle": 20, "feather": 0.8 } } }],
          "off": true }
    ]);
    // The same weights, from a mask that acts.
    let mut acts = doc_masks(&[], mask.clone()).masks()[1].clone();
    acts.off = false;
    acts.adjust.exposure_ev = 1.0;
    let grid = &local::layers(&[acts], &lin.px, w, h, 0.0, None).on[0].grid;
    let e = Engine::new(false);
    let s = e.open_linear(lin.clone()).unwrap();
    let turned = [
        ("geometry.straighten", "6"),
        ("geometry.rotate", "90"),
        ("geometry.crop", "0.1,0.1,0.8,0.8"),
        ("basic.monochrome", "true"),
    ];
    let cropped = [
        ("geometry.crop", "0.2,0.1,0.7,0.8"),
        ("optics.distortion", "false"),
    ];
    let mut id = 0;
    for (edits, uncropped, zoom) in [
        (&turned[..], false, Zoom::Fit),
        (&turned[..], true, Zoom::Fit),
        (&cropped[..], false, Zoom::Ratio(1.0)),
    ] {
        let d = doc_masks(edits, mask.clone());
        let mut go = |show_mask, clip| {
            id += 1;
            let mut r = doc_req(id, &d, zoom, (512, 512));
            (r.show_mask, r.uncropped) = (show_mask, uncropped);
            (r.clip_highlights, r.clip_shadows) = (clip, clip);
            e.render_doc(s, &r).unwrap()
        };
        let (plain, shown) = (go(None, false), go(Some(1), false));
        assert!(plain.rgba == go(Some(7), false).rgba, "no such mask");
        let marks = |f: &Frame| -> Vec<bool> {
            let m = [[255, 0, 0, 255], [0, 0, 255, 255]];
            f.rgba
                .chunks_exact(4)
                .map(|p| m.iter().any(|c| c == p))
                .collect()
        };
        assert_eq!(marks(&go(None, true)), marks(&go(Some(1), true)));
        let (fw, fh) = size(&plain);
        let (mut tinted, mut checked) = (0, 0);
        for (y, x) in (0..fh)
            .step_by(37)
            .flat_map(|y| (0..fw).step_by(31).map(move |x| (y, x)))
        {
            let i = ((y * fw + x) * 4) as usize;
            let (a, b) = (&plain.rgba[i..i + 4], &shown.rgba[i..i + 4]);
            assert_eq!(a[3], b[3]);
            if a[3] == 0 {
                assert_eq!(a, b);
                continue;
            }
            // Where this pixel is on the photo, as the retouch tool's click finds it; only for the whole picture.
            if zoom == Zoom::Fit {
                let (u, v) = (
                    (f64::from(x) + 0.5) / f64::from(fw),
                    (f64::from(y) + 0.5) / f64::from(fh),
                );
                let at = e.retouch_point(s, &d, u, v, uncropped).unwrap();
                let k = grid.at(at.x as f32, at.y as f32);
                for (c, t) in [0.0f32, 255.0, 128.0].into_iter().enumerate() {
                    let want = f32::from(a[c]) + (t - f32::from(a[c])) * k * 0.5;
                    assert!(
                        (want - f32::from(b[c])).abs() < 3.0,
                        "{x},{y}: {k} {a:?} {b:?}"
                    );
                }
            }
            checked += 1;
            tinted += usize::from(a != b);
        }
        assert!(tinted > 20 && tinted < checked, "{tinted} of {checked}");
    }
    assert_eq!(edit::before_doc(&doc_masks(&[], mask)).masks().len(), 0);
}

/// S03-A65: a mask whose model is not here is left out of the frame whole and named, the others stay; it gets no tint.
#[test]
fn s03_a65_a_mask_without_its_model_is_named() {
    use rawflow_core::local::{Skip, Skipped};
    use serde_json::json;
    let e = Engine::new(false);
    let s = e.open_linear(chart()).unwrap();
    let oval = json!({ "parts": [{ "shape": { "radial": { "x": 0.5, "y": 0.5, "rx": 0.2, "ry": 0.2, "angle": 0, "feather": 0.5 } } }],
        "adjust": { "exposure_ev": 1 } });
    let sky = json!({ "parts": [{ "shape": { "sky": { "model": "none-yet" } } }], "invert": true, "adjust": { "exposure_ev": 1 } });
    let go = |id, masks, show_mask| {
        let mut r = doc_req(id, &doc_masks(&[], masks), Zoom::Fit, (600, 400));
        r.show_mask = show_mask;
        e.render_doc(s, &r).unwrap()
    };
    let both = go(1, json!([sky, oval]), Some(0));
    let why = Skip::NoModel;
    assert_eq!(both.skipped_masks, [Skipped { mask: 0, why }]);
    let one = go(2, json!([oval]), None);
    assert!(both.rgba == one.rgba && one.skipped_masks.is_empty());
}

/// S03-A72: on real photos, the bundled detector keeps a washed-out face from being brightened all the way, by the same amount in
/// preview and export; a face in shade and a photo without one keep the measured exposure to the bit.
#[cfg(feature = "clip")]
#[test]
fn s03_a72_real_faces_hold_back_the_exposure() {
    use rawflow_core::render;
    let Ok(Some(dir)) = common::samples_dir() else {
        return common::skip("samples", "RAWFLOW_SAMPLES unset; S03-A72");
    };
    let photos = [("DSC02773", true), ("DSC02883", false), ("DSC02450", false)];
    let e = Engine::new(false);
    for (name, less) in photos {
        let arw = dir.join(format!("{name}.ARW"));
        if !arw.exists() {
            return common::skip("samples", "the photos S03-A72 names are not here");
        }
        let lin = render::decode(&arw).unwrap();
        let free = render::auto_exposure_ev(&lin.px);
        let id = e.open(&arw).unwrap();
        let ev = e.measured(id).unwrap().0;
        eprintln!("S03-A72 {name}: {free:+.2} EV measured, {ev:+.2} used");
        if less {
            assert!((0.5..1.5).contains(&(free - ev)), "{name}: {free} {ev}");
        } else {
            assert_eq!(free, ev, "{name}");
        }
        let looks = rawflow_core::presets::load_all();
        let doc = doc_with(&[]);
        let (_, info) = render::frame_from_linear(lin, &looks["true-natural"], &doc, 1);
        let target =
            rawflow_core::edit::resolve(&looks["true-natural"].preset, &doc).exposure_target_ev;
        assert_eq!(info.auto_ev, ev + target, "{name}");
    }
}
