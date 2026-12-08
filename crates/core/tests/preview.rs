// SPDX-License-Identifier: GPL-3.0-or-later
//! S03 preview engine, CPU path (S11 §3.3 Phase 1 rows of `preview.rs`). GPU halves are in
//! `parity.rs`, failpoint cases in `fp_preview.rs`.

mod common;

use rawflow_core::look::Params;
use rawflow_core::preview::{
    Backend, DocRequest, Engine, FrameKind, PreviewError, RenderRequest, SessionId, View, Zoom,
};
use rawflow_core::render::{Linear, WbPreset};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
        has_matrix: false,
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
    let dir = std::env::temp_dir().join(format!("rawflow-preview-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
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
    let id = e.open(&arw, WbPreset::AsShot).unwrap();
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
    let open = || e.open(&path, WbPreset::AsShot).unwrap();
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
    let dir = std::env::temp_dir().join(format!("rawflow-preview-{}-orient", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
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
        let id = e.open(&oriented_jpeg(o), WbPreset::AsShot).unwrap();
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
    let tif = e.open(&tiff("emb", 64, 48), WbPreset::AsShot).unwrap();
    assert!(e.embedded(tif).is_none());
    assert!(e.embedded(SessionId(u64::MAX)).is_none());
    let Some(arw) = first_arw() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset or absent; embedded JPEG half",
        );
    };
    let id = e.open(&arw, WbPreset::AsShot).unwrap();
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
    let p = rawflow_core::look::resolve(&look.preset, &v1);
    let a = e.hover_doc(s, 3, &doc, &pid).unwrap();
    assert_eq!((a.request_id, a.kind), (3, FrameKind::Hover));
    let b = e.hover(s, 4, &p, Some(&look)).unwrap();
    assert_eq!(a.rgba, b.rgba);
    assert_eq!(
        e.hover_doc(s, 5, &doc, "no-such-preset")
            .unwrap_err()
            .code(),
        "E_PRESET_MISSING"
    );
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
    let dir = std::env::temp_dir().join(format!("rawflow-preview-{}-a29", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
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
    let code = |p: &Path| e.open(p, WbPreset::AsShot).err().map(|e| e.code());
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

#[test]
fn s03_a41_changed_file_after_eviction() {
    let a_path = tiff("a41a", 600, 400);
    let other = tiff("a41b", 600, 400);
    let e = Engine::new(false);
    let a = e.open(&a_path, WbPreset::AsShot).unwrap();
    for _ in 0..3 {
        e.open(&other, WbPreset::AsShot).unwrap();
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
    let h = e.hover(id, 1, &Params::default(), None).unwrap();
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
    let p = rawflow_core::look::resolve(&look.preset, &v1);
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

/// S03-A8: `AsShot`, `Tungsten`, `Tungsten`, `Tungsten` + exposure leave `decodes = 2` for a RAW
/// with a camera matrix; a non-RAW ignores `wb_preset` (S02 §2.10): `decodes` stays 1.
fn check_wb_redecode(path: &Path, raw: bool) {
    let e = Engine::new(false);
    let id = e.open(path, WbPreset::AsShot).unwrap();
    let mut n = 0;
    wb_frame(&e, id, &mut n, WbPreset::AsShot, 0.0).unwrap();
    assert_eq!(e.stats().decodes, 1, "as shot: the open's decode");
    let after = if raw { 2 } else { 1 };
    wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap();
    assert_eq!(e.stats().decodes, after, "first Tungsten");
    wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap();
    wb_frame(&e, id, &mut n, WbPreset::Tungsten, 1.0).unwrap();
    assert_eq!(
        e.stats().decodes,
        after,
        "same preset, other exposure: no decode"
    );
}

#[test]
fn s03_a8_wb_preset_redecodes_once() {
    check_wb_redecode(&tiff("a8", 64, 48), false);
    let Some(arw) = first_arw() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset or absent; S03-A8 RAW half",
        );
    };
    check_wb_redecode(&arw, true);
}

/// S03-A37: a failed re-decode is returned, counted once, remembered per preset; the old decode
/// stays and renders as before.
fn check_failed_redecode(path: &Path, keep: usize) {
    let e = Engine::new(false);
    let id = e.open(path, WbPreset::AsShot).unwrap();
    let mut n = 0;
    let before = wb_frame(&e, id, &mut n, WbPreset::AsShot, 0.0).unwrap();
    // The file is replaced by a truncated copy after the open.
    let bytes = std::fs::read(path).unwrap();
    let cut = std::env::temp_dir().join(format!(
        "rawflow-preview-{}-cut-{}",
        std::process::id(),
        path.file_name().unwrap().to_string_lossy()
    ));
    std::fs::write(&cut, &bytes[..keep.min(bytes.len())]).unwrap();
    std::fs::rename(&cut, path).unwrap();
    let err = wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap_err();
    eprintln!("S03-A37: truncated {} → {}", path.display(), err.code());
    assert!(
        ["E_DECODE_CORRUPT", "E_DECODE_UNSUPPORTED"].contains(&err.code()),
        "{err:?}"
    );
    assert_eq!(e.stats().decodes, 2, "the failed decode counts");
    let again = wb_frame(&e, id, &mut n, WbPreset::Tungsten, 0.0).unwrap_err();
    assert_eq!(again, err);
    assert_eq!(e.stats().decodes, 2, "a failed preset is not retried");
    let back = wb_frame(&e, id, &mut n, WbPreset::AsShot, 0.0).unwrap();
    assert_eq!(back.rgba, before.rgba, "the old decode renders as before");
    assert_eq!(e.stats().decodes, 2);
}

#[test]
fn s03_a37_failed_wb_decode_is_remembered() {
    // A non-RAW never re-decodes for `wb_preset`, so a replaced file is not even read again.
    let path = tiff("a37", 64, 48);
    let e = Engine::new(false);
    let id = e.open(&path, WbPreset::AsShot).unwrap();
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
    let dir = common::tmp_dir("a37");
    let copy = dir.join("copy.ARW");
    std::fs::copy(arw, &copy).unwrap();
    check_failed_redecode(&copy, 4096);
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
    let id = e.open(path, WbPreset::AsShot).unwrap();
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
        let id = e.open(&arw, WbPreset::AsShot).unwrap();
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
