// SPDX-License-Identifier: GPL-3.0-or-later
//! S02 pipeline stages 1–4 and their S01 hooks (resolve, preset rules). Test names start with the
//! case id. Renders here share one process-wide switch (`render::exact_math`), so every test that
//! compares two renders holds `lock()`.
#![allow(clippy::type_complexity)]

mod common;

use rawflow_core::edit::{
    self, Basic, Curve, Detail, EditDoc, EditError, Effects, Geometry, Grain, HslAdj, Loaded,
    Normalize, Op, Optics, Sharpen, SplitTone, WbPreset,
};
use rawflow_core::look::{self, Params};
use rawflow_core::presets;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// Serialises the tests that depend on `render::exact_math`, and starts each in exact mode.
fn lock() -> MutexGuard<'static, ()> {
    static M: Mutex<()> = Mutex::new(());
    let g = M.lock().unwrap_or_else(|p| p.into_inner());
    rawflow_core::render::set_exact_math(true);
    g
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn pts(v: &[[f64; 2]]) -> Option<Vec<[f64; 2]>> {
    Some(v.to_vec())
}

// ---------- S01-A11, S01-A12 ----------

#[test]
fn s01_a11_preset_ops_refuse_photo_fields() {
    let bad = |op: Op, path: &str| match edit::validate_preset_ops(&[op]) {
        Err(EditError::DocInvalid { path: p, .. }) => assert_eq!(p, path),
        other => panic!("{path}: {other:?}"),
    };
    bad(Op::Geometry(Geometry::default()), "geometry");
    bad(Op::Optics(Optics::default()), "optics");
    bad(
        Op::Basic(Basic {
            wb_preset: Some(WbPreset::Tungsten),
            ..Default::default()
        }),
        "basic.wb_preset",
    );
    bad(
        Op::Basic(Basic {
            wb_pick: Some([2.0, 1.0]),
            ..Default::default()
        }),
        "basic.wb_pick",
    );
    let fine = [
        Op::Basic(Basic {
            contrast: Some(10.0),
            ..Default::default()
        }),
        Op::Curve(Curve {
            r: pts(&[[0.0, 0.0], [1.0, 0.5]]),
            ..Default::default()
        }),
        Op::Detail(Detail::default()),
        Op::Effects(Effects::default()),
    ];
    assert_eq!(edit::validate_preset_ops(&fine), Ok(()));
    // `strength` is not an op field; a preset's normalize may not carry `subject_lift`.
    let n = Normalize {
        subject_lift: Some(0.5),
        ..Default::default()
    };
    assert!(matches!(
        edit::validate_preset_normalize(&n),
        Err(EditError::DocInvalid { .. })
    ));
    let n = Normalize {
        exposure_target_ev: Some(0.5),
        auto_wb: Some(edit::AutoWb::Full),
        subject_lift: None,
    };
    assert_eq!(edit::validate_preset_normalize(&n), Ok(()));
}

fn doc(strength: Option<f64>, ops: Vec<Op>) -> EditDoc {
    EditDoc {
        strength,
        ops,
        ..Default::default()
    }
}

fn basic(f: impl FnOnce(&mut Basic)) -> Op {
    let mut b = Basic::default();
    f(&mut b);
    Op::Basic(b)
}

#[test]
fn s01_a12_strength_per_field() {
    let none = rawflow_core::preset::Normalize::default();
    let preset = [basic(|b| b.contrast = Some(40.0))];
    let photo = doc(Some(0.5), vec![basic(|b| b.contrast = Some(10.0))]);
    assert_eq!(
        edit::resolve_ops(&preset, &none, 0.0, &photo).contrast,
        30.0
    );

    // Curves: strength 0 leaves the photo's curve only, 1.5 uses the preset curve at 1.0.
    let c = [[0.0, 0.0], [0.5, 0.9], [1.0, 0.5]];
    let preset = [Op::Curve(Curve {
        r: pts(&c),
        ..Default::default()
    })];
    let photo_curve = Op::Curve(Curve {
        g: pts(&[[0.0, 0.0], [1.0, 0.5]]),
        ..Default::default()
    });
    let p0 = edit::resolve_ops(
        &preset,
        &none,
        0.0,
        &doc(Some(0.0), vec![photo_curve.clone()]),
    );
    assert!(
        p0.curves_preset.r.iter().all(|[x, y]| x == y),
        "{:?}",
        p0.curves_preset
    );
    assert_eq!(p0.curves_photo.g, vec![[0.0, 0.0], [1.0, 0.5]]);
    assert!(p0.curves_photo.r.is_empty());
    let p15 = edit::resolve_ops(&preset, &none, 0.0, &doc(Some(1.5), vec![]));
    assert_eq!(
        p15.curves_preset.r,
        vec![[0.0, 0.0], [0.5, 0.9], [1.0, 0.5]]
    );
    let p5 = edit::resolve_ops(&preset, &none, 0.0, &doc(Some(0.5), vec![]));
    assert_eq!(
        p5.curves_preset.r,
        vec![[0.0, 0.0], [0.5, 0.7], [1.0, 0.75]]
    );

    // grain.size of the photo wins, the amount still comes from the preset.
    let preset = [Op::Effects(Effects {
        grain: Some(Grain {
            amount: Some(30.0),
            size: Some(1.0),
        }),
        ..Default::default()
    })];
    let photo = doc(
        None,
        vec![Op::Effects(Effects {
            grain: Some(Grain {
                amount: None,
                size: Some(2.0),
            }),
            ..Default::default()
        })],
    );
    let p = edit::resolve_ops(&preset, &none, 0.0, &photo);
    assert_eq!((p.grain_size, p.grain_amount), (2.0, 30.0));

    // A photo hue with `_sat` 0 gives way to the preset's hue.
    let st = |sh: f64, sat: Option<f64>| {
        Op::Basic(Basic {
            split_tone: Some(SplitTone {
                shadow_hue: Some(sh),
                shadow_sat: sat,
                ..Default::default()
            }),
            ..Default::default()
        })
    };
    let preset = [st(200.0, Some(50.0))];
    let p = edit::resolve_ops(&preset, &none, 0.0, &doc(None, vec![st(100.0, None)]));
    assert_eq!(p.split[0], 200.0);
    let p = edit::resolve_ops(&preset, &none, 0.0, &doc(None, vec![st(100.0, Some(10.0))]));
    assert_eq!((p.split[0], p.split[1]), (100.0, 60.0));

    // Sharpen radius and masking are never scaled; unset renders as 1.0 and 0.
    let sh = |r: Option<f64>, m: Option<f64>| {
        Op::Detail(Detail {
            sharpen: Some(Sharpen {
                amount: Some(40.0),
                radius: r,
                masking: m,
            }),
            ..Default::default()
        })
    };
    let preset = [sh(Some(2.0), Some(30.0))];
    let p = edit::resolve_ops(&preset, &none, 0.0, &doc(Some(0.5), vec![]));
    assert_eq!(
        (p.sharpen_amount, p.sharpen_radius, p.sharpen_masking),
        (20.0, 2.0, 30.0)
    );
    let p = edit::resolve_ops(
        &preset,
        &none,
        0.0,
        &doc(Some(0.5), vec![sh(Some(0.5), None)]),
    );
    assert_eq!((p.sharpen_radius, p.sharpen_masking), (0.5, 30.0));
    let p = edit::resolve_ops(&[], &none, 0.0, &doc(None, vec![]));
    assert_eq!((p.sharpen_radius, p.sharpen_masking), (1.0, 0.0));

    // Photo-only fields.
    let photo = doc(
        None,
        vec![
            basic(|b| {
                b.wb_preset = Some(WbPreset::Shade);
                b.wb_pick = Some([2.0, 0.5]);
                b.hsl = Some(edit::Hsl {
                    red: Some(HslAdj {
                        h: Some(5.0),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }),
            Op::Optics(Optics {
                distortion: Some(false),
                ..Default::default()
            }),
            Op::Geometry(Geometry {
                flip_h: Some(true),
                rotate: Some(90),
                ..Default::default()
            }),
        ],
    );
    let p = edit::resolve_ops(&[], &none, 0.0, &photo);
    assert_eq!(p.wb_pick, [2.0, 0.5]);
    assert_eq!(p.wb_preset, rawflow_core::render::WbPreset::Shade);
    assert!(!p.distortion && p.geometry.flip_h && !p.geometry.flip_v);
    assert_eq!(p.geometry.rotate, 90);
    assert_eq!(p.hsl[0][0], 5.0);
}

/// `edit::resolve` over a schema-1 preset read as schema 2 and `look::resolve` over the same
/// preset as v1 agree on every field the v1 pipeline reads (the hash test goes through the v1
/// resolver, export through the new one).
#[test]
fn s01_a12_resolve_matches_v1() {
    let mut presets = Vec::new();
    for file in [
        "preset-grain-split.json",
        "presets/every-field-v1.json",
        "presets/film-grain-mono-v1.json",
    ] {
        let text = std::fs::read_to_string(fixtures().join(file)).unwrap();
        let old: look::Preset = serde_json::from_str(&text).unwrap();
        presets.push((old, rawflow_core::preset::parse_builtin(&text).unwrap()));
    }
    for file in ["edit-p1-flat.json", "edit-empty.json", "edit-v1-full.json"] {
        let text = std::fs::read_to_string(fixtures().join(file)).unwrap();
        let v1 = look::EditDoc::from_json(&text).unwrap();
        let Loaded::Current(v2) = EditDoc::parse(&text).unwrap() else {
            panic!("{file}: newer");
        };
        for (old, new) in &presets {
            let (a, b): (Params, Params) = (look::resolve(old, &v1), edit::resolve(new, &v2));
            assert_eq!(format!("{a:?}"), format!("{b:?}"), "{file} @ {}", new.id);
        }
    }
}

// ---------- stages 2–4 ----------

use rawflow_core::look::Curves;
use rawflow_core::render::{self, Linear, RenderError};

fn develop_grey(v: f32, ev: f32) -> u8 {
    let p = Params {
        exposure_ev: ev,
        ..Default::default()
    };
    let mut px = vec![[v; 3]; 4];
    let f = render::develop(&mut px, 2, 2, 0.0, &p, None, 1, None, 1.0);
    render::quantize8(&f).get_pixel(0, 0).0[0]
}

#[test]
fn s02_a7_grey_patch_encodes() {
    let _g = lock();
    assert_eq!(develop_grey(0.18, 0.0), 118);
    assert_eq!(develop_grey(0.18, 1.0), 166);
}

fn patch(rgb: [f32; 3]) -> Linear {
    Linear {
        px: vec![rgb; 12 * 12],
        w: 12,
        h: 12,
        orientation: 1,
        raw: true,
        knots: None,
        cam: Some(common::sony_cam([2.6, 1.0, 1.8])),
    }
}

#[test]
fn s02_a24_a25_grey_point_picker() {
    let p = Params::default();
    let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
    let got = render::pick_white(&patch([0.25, 0.2, 0.1]), &p, 0.5, 0.5).unwrap();
    assert!(near(got, [0.8, 2.0]), "{got:?}");
    let got = render::pick_white(&patch([0.01, 0.2, 0.2]), &p, 0.5, 0.5).unwrap();
    assert!(near(got, [4.0, 1.0]), "{got:?}");
    for bad in [[5e-5, 0.2, 0.2], [0.99, 0.5, 0.5], [0.2, 0.2, 5e-5]] {
        assert_eq!(
            render::pick_white(&patch(bad), &p, 0.5, 0.5),
            Err(RenderError::PickUnusable),
            "{bad:?}"
        );
    }
    assert_eq!(RenderError::PickUnusable.code(), "E_PICK_UNUSABLE");
    assert!(render::pick_white(&patch([0.2; 3]), &p, 0.0, 0.0).is_ok());
    assert!(render::pick_white(&patch([0.2; 3]), &p, 1.0, 1.0).is_ok());
}

/// log2 output brightness of a grey pixel at `z` (log2 of brightness over mid grey) under tone totals.
fn tone_out(z: f64, limited: [f32; 4]) -> f64 {
    let v = [(0.18 * z.exp2()) as f32; 3];
    let k = render::tone_regions(v, limited);
    // The gain alone, so that the f32 rounding of `z` does not count.
    z + (f64::from(k[1]) / f64::from(v[1])).log2()
}

const TONE_STEP: f64 = 0.01;

/// The lowest slope of log2 out over log2 in between neighbours 0.01 EV apart, over every brightness a slider reaches.
fn min_tone_slope(totals: [f32; 4]) -> f64 {
    let t = render::tone_limits(totals);
    let at = |i: i32| tone_out(-12.0 + f64::from(i) * TONE_STEP, t);
    let mut prev = at(0);
    (1..=2100).fold(f64::MAX, |m, i| {
        let y = at(i);
        let slope = (y - prev) / TONE_STEP;
        prev = y;
        m.min(slope)
    })
}

/// S02-A61: a brighter pixel stays brighter for any totals of the four tone sliders: every corner and a grid of
/// ±250, all four together, 40 000 random sets up to ±250, and sets up to ±100 000. The slope never falls under 0.03.
#[test]
fn s02_a61_tones_never_invert() {
    use rayon::prelude::*;
    let mut s: u32 = 7;
    let mut rnd = |top: f32| {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((s >> 8) as f32 / 16_777_216.0 * 2.0 - 1.0) * top
    };
    let mut sets: Vec<[f32; 4]> = Vec::new();
    for step in [250.0f32, 62.5, 25.0] {
        let n = if step == 250.0 { 1 } else { 4 };
        let at = |k: i32| (k % (2 * n + 1) - n) as f32 * step;
        let m = 2 * n + 1;
        sets.extend((0..m.pow(4)).map(|k| [at(k), at(k / m), at(k / m / m), at(k / m / m / m)]));
    }
    for top in [250.0, 100.0, 100_000.0] {
        sets.extend((0..40_000).map(|_| [rnd(top), rnd(top), rnd(top), rnd(top)]));
    }
    let (slope, worst) = sets.par_iter().map(|t| (min_tone_slope(*t), *t)).reduce(
        || (f64::MAX, [0.0; 4]),
        |a, b| if b.0 < a.0 { b } else { a },
    );
    println!(
        "S02-A61 {} sets of totals: minimum slope {slope:.4} at {worst:?}",
        sets.len()
    );
    assert!(slope >= 0.03, "slope {slope} at {worst:?}");
    // The check itself sees an inversion: Highlights −100 without the limit.
    let (a, b) = (
        tone_out(0.6, [0.0, -100.0, 0.0, 0.0]),
        tone_out(0.7, [0.0, -100.0, 0.0, 0.0]),
    );
    assert!(b < a, "{a} {b}");
}

/// S02-A61: what the limit changes. Nothing for any totals within ±30, for each slider alone up to 80, for every
/// bundled preset and every golden; the largest shift of any mix within ±100 is measured.
#[test]
fn s02_a61_normal_settings_are_as_before() {
    use rayon::prelude::*;
    let same = |t: [f32; 4], what: &str| assert_eq!(render::tone_limits(t), t, "{what}");
    for k in 0..7i32.pow(4) {
        let at = |k: i32| (k % 7 - 3) as f32 * 10.0;
        same([at(k), at(k / 7), at(k / 49), at(k / 343)], "within 30");
    }
    for i in 0..4 {
        for v in -80..=80 {
            let mut t = [0.0; 4];
            t[i] = v as f32;
            same(t, "one slider");
        }
    }
    for (id, preset) in presets::load_all() {
        let p = edit::resolve(&preset.preset, &EditDoc::default());
        same([p.shadows, p.highlights, p.blacks, p.whites], &id);
    }
    let shift = |t: [f32; 4]| {
        let l = render::tone_limits(t);
        (0..1500)
            .map(|i| {
                let z = -9.0 + f64::from(i) * 0.01;
                (tone_out(z, l) - tone_out(z, t)).abs()
            })
            .fold(0.0, f64::max)
    };
    for (what, t) in [
        ("shadows 100", [100.0, 0.0, 0.0, 0.0]),
        ("highlights -100", [0.0, -100.0, 0.0, 0.0]),
        ("blacks 100", [0.0, 0.0, 100.0, 0.0]),
        ("blacks -100", [0.0, 0.0, -100.0, 0.0]),
        ("whites -100", [0.0, 0.0, 0.0, -100.0]),
        ("whites 100", [0.0, 0.0, 0.0, 100.0]),
        ("shadows 60, highlights -60", [60.0, -60.0, 0.0, 0.0]),
        ("shadows 80, highlights -80", [80.0, -80.0, 0.0, 0.0]),
        ("shadows 100, highlights -100", [100.0, -100.0, 0.0, 0.0]),
        ("highlights -100, whites -100", [0.0, -100.0, 0.0, -100.0]),
    ] {
        println!(
            "S02-A61 {what}: shift {:.4} EV, slope {:.4}",
            shift(t),
            min_tone_slope(t)
        );
    }
    for top in [50.0f32, 100.0] {
        let sets: Vec<[f32; 4]> = (0..9i32.pow(4))
            .map(|k| {
                let at = |k: i32| (k % 9 - 4) as f32 * top / 4.0;
                [at(k), at(k / 9), at(k / 81), at(k / 729)]
            })
            .collect();
        let (most, t) = sets
            .par_iter()
            .map(|t| (shift(*t), *t))
            .reduce(|| (0.0, [0.0; 4]), |a, b| if b.0 > a.0 { b } else { a });
        println!("S02-A61 any mix within {top}: largest shift {most:.4} EV at {t:?}");
        assert!(
            most < if top == 50.0 { 0.05 } else { 1.0 },
            "{most} at {t:?}"
        );
    }
}

fn curves_of(r: &[[f32; 2]], luma: &[[f32; 2]]) -> Curves {
    Curves {
        luma: luma.to_vec(),
        r: r.to_vec(),
        ..Default::default()
    }
}

#[test]
fn s02_a28_a47_curves_map_values() {
    let none = Curves::default();
    let half = curves_of(&[[0.0, 0.0], [1.0, 0.5]], &[]);
    let out = render::apply_curves(&none, &half, [0.8, 0.8, 0.8]);
    assert!((out[0] - 0.4).abs() < 1e-5 && out[1] == 0.8, "{out:?}");
    let s = curves_of(&[], &[[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]]);
    let out = render::apply_curves(&none, &s, [0.5; 3]);
    assert!(out.iter().all(|c| (c - 0.6).abs() < 1e-3), "{out:?}");
    // A luma lift is an additive shift, not a saturated colour (S02-A47).
    let lift = curves_of(&[], &[[0.0, 0.1], [1.0, 1.0]]);
    let out = render::apply_curves(&none, &lift, [5e-4, 0.0, 0.0]);
    for (c, want) in out.iter().zip([0.1005, 0.1, 0.1]) {
        assert!((c - want).abs() < 1e-4, "{out:?}");
    }
}

/// S02-A30 through the resolver: preset and photo curves both apply, strength 0 drops the preset's.
#[test]
fn s02_a30_preset_and_photo_curves_compose() {
    let none = rawflow_core::preset::Normalize::default();
    let c = || {
        Op::Curve(Curve {
            r: pts(&[[0.0, 0.0], [1.0, 0.5]]),
            ..Default::default()
        })
    };
    let at = |strength: Option<f64>| {
        let d = EditDoc {
            strength,
            ops: vec![c()],
            ..Default::default()
        };
        let p = edit::resolve_ops(&[c()], &none, 0.0, &d);
        render::apply_curves(&p.curves_preset, &p.curves_photo, [0.8; 3])[0]
    };
    assert!((at(Some(1.0)) - 0.2).abs() < 1e-5);
    assert!((at(Some(0.0)) - 0.4).abs() < 1e-5);
}

/// S02-A29: tables of valid curves with non-decreasing y are monotone and hit both end points.
#[test]
fn s02_a29_curve_tables_are_monotone() {
    let mut s: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = move |n: u64| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s % n
    };
    for case in 0..400 {
        let n = 2 + next(15) as usize;
        let mut xs: Vec<u64> = vec![0, 1024];
        while xs.len() < n {
            let x = 1 + next(1023);
            if !xs.contains(&x) {
                xs.push(x);
            }
        }
        xs.sort_unstable();
        let mut ys: Vec<u64> = (0..n).map(|_| next(4097)).collect();
        if case % 3 == 0 {
            ys.iter_mut().for_each(|y| *y = *y / 512 * 512); // plateaus: equal neighbours
        }
        ys.sort_unstable();
        let points: Vec<[f32; 2]> = xs
            .iter()
            .zip(&ys)
            .map(|(&x, &y)| [x as f32 / 1024.0, y as f32 / 4096.0])
            .collect();
        let t = render::curve_table(&points);
        assert_eq!(t.len(), 1024);
        assert_eq!(
            (t[0], t[1023]),
            (points[0][1], points[n - 1][1]),
            "{points:?}"
        );
        for w in t.windows(2) {
            assert!(w[1] >= w[0] - 1e-6, "{points:?}: {} then {}", w[0], w[1]);
        }
    }
}

#[test]
fn s02_a32_sharpen_taps() {
    assert_eq!(render::sharpen_kernel(3.0, 1.0).map(|k| k.len()), Some(19));
    assert_eq!(render::sharpen_kernel(1.0, 1.0).map(|k| k.len()), Some(7));
    let k = render::sharpen_kernel(1.0, 1.0).unwrap();
    assert!((k.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    assert_eq!(render::sharpen_kernel(0.5, 0.5), None);
    assert!(render::sharpen_kernel(1.0, 0.5).is_some());
}

#[test]
fn s02_a45_nr_levels_at_scale() {
    let p = rawflow_core::look::Params {
        nr_luma: 100.0,
        nr_color: 100.0,
        ..Default::default()
    };
    let steps = |s: f32| -> Vec<usize> {
        render::nr_levels(&p, [0.01; 3], s)
            .iter()
            .map(|l| l.step)
            .collect()
    };
    assert_eq!(steps(1.0), [1, 2, 4, 8, 16]);
    // round(log2(1/s)) finest levels dropped.
    assert_eq!(steps(0.5), [1, 2, 4, 8]);
    assert_eq!(steps(0.27), [1, 2, 4]);
    assert!(steps(0.02).is_empty());
    let off = rawflow_core::look::Params::default();
    assert!(render::nr_levels(&off, [0.01; 3], 1.0).is_empty());
    // At 0.5 the level that ran second at full size runs first, with its strengths and σ·0.5.
    let full = render::nr_levels(&p, [0.01; 3], 1.0);
    let half = render::nr_levels(&p, [0.01; 3], 0.5);
    assert!(half[0].t[1] > 0.0 && half[0].t[1] < full[0].t[1]);
}

/// S02-A20: needs a photo with a person and the subject model; skipped otherwise. The model runs
/// only with the `clip` feature (ONNX Runtime), so the no-CLIP build has no such test.
#[cfg(feature = "clip")]
#[test]
fn s02_a20_subject_lift_applies_to_a_jpeg() {
    if !rawflow_core::subject::model_present() {
        return common::skip("model", "subject model not installed; S02-A20");
    }
    let Ok(Some(dir)) = common::samples_dir() else {
        return common::skip(
            "samples",
            "RAWFLOW_SAMPLES unset; S02-A20 needs a JPEG with a person",
        );
    };
    let Some(jpg) = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg")))
    else {
        return common::skip("samples", "no JPEG in RAWFLOW_SAMPLES; S02-A20");
    };
    let look = presets::load_all().remove("true-natural").unwrap();
    let lifted = |v: f64| EditDoc {
        normalize: Some(Normalize {
            subject_lift: Some(v),
            ..Default::default()
        }),
        ..Default::default()
    };
    let (a, ia) = render::frame(&jpg, &look, &lifted(1.0), 1).unwrap();
    let (b, _) = render::frame(&jpg, &look, &lifted(0.0), 1).unwrap();
    if ia.subject_ev == 0.0 {
        return common::skip("model", "no person found in the sample JPEG; S02-A20");
    }
    assert!(a.px != b.px);
}

/// S02-A66: `raw_max` is the model's own top value, so a frame without a person can be told from one with: the stretched
/// mask of a sample JPEG reaches 1 whatever `raw_max` is, unless the model gave 0 everywhere. Prints it.
#[cfg(feature = "clip")]
#[test]
fn s02_a66_raw_max_is_from_before_the_stretch() {
    use rawflow_core::subject;
    if !subject::model_present() {
        return common::skip("model", "subject model not installed; S02-A66");
    }
    let mut model = subject::SubjectModel::load().unwrap();
    let grey = model.mask(&image::RgbImage::from_pixel(320, 320, image::Rgb([90; 3])));
    let grey = grey.unwrap();
    let top = |m: &subject::Mask| m.px.iter().copied().fold(0.0f32, f32::max);
    eprintln!(
        "S02-A66 plain grey: raw max {:.4}, stretched {}",
        grey.raw_max,
        top(&grey)
    );
    assert!(grey.raw_max < 0.5, "{}", grey.raw_max);
    let Ok(Some(dir)) = common::samples_dir() else {
        return common::skip("samples", "RAWFLOW_SAMPLES unset; S02-A66 on real photos");
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg")))
        .collect();
    files.sort();
    for f in files {
        let m = model.mask(&image::open(&f).unwrap().into_rgb8()).unwrap();
        let big = m.px.iter().filter(|v| **v > 0.5).count() as f32 / m.px.len() as f32;
        assert!((0.0..=1.0).contains(&m.raw_max));
        // On a photo without people the model can give 0 everywhere; there is nothing to stretch then.
        let want = if m.raw_max < 1e-6 { 0.0 } else { 1.0 };
        assert_eq!(top(&m), want, "{f:?}: raw max {:e}", m.raw_max);
        let name = f.file_name().unwrap().to_string_lossy();
        eprintln!(
            "S02-A66 {name}: raw max {:.4}, mask over half {:.3}",
            m.raw_max, big
        );
    }
}

// ---------- quantise (S02 §3.9) ----------

fn frame_of(values: &[f32]) -> render::Frame32 {
    render::Frame32 {
        px: values.iter().map(|&v| [v; 3]).collect(),
        w: values.len(),
        h: 1,
    }
}

#[test]
fn s02_a49_quantize_rounds_half_up_and_clamps() {
    let v = [0.0, 1.0, 0.5, 0.00196, 0.00197, -0.2, 1.3];
    let q8: Vec<u8> = render::quantize8(&frame_of(&v))
        .pixels()
        .map(|p| p.0[0])
        .collect();
    assert_eq!(q8, [0, 255, 128, 0, 1, 0, 255]);
    let v = [0.0, 1.0, 0.5, 7.6e-6, 7.7e-6, -0.2, 1.3];
    let q16: Vec<u16> = render::quantize16(&frame_of(&v))
        .chunks(3)
        .map(|c| c[0])
        .collect();
    assert_eq!(q16, [0, 65535, 32768, 0, 1, 0, 65535]);
}

#[test]
fn s02_a50_quantize_ramp() {
    let v: Vec<f32> = (0..4096).map(|i| i as f32 / 4095.0).collect();
    let f = frame_of(&v);
    let (q8, q16) = (render::quantize8(&f), render::quantize16(&f));
    let mut d16: Vec<u16> = q16.chunks(3).map(|c| c[0]).collect();
    let mut d8: Vec<u8> = q8.pixels().map(|p| p.0[0]).collect();
    let (mut same, mut worst) = (0usize, 0i32);
    for (a, b) in d8.iter().zip(&d16) {
        let r = (f64::from(*b) / 257.0).round() as i32;
        worst = worst.max((i32::from(*a) - r).abs());
        same += usize::from(i32::from(*a) == r);
    }
    d16.dedup();
    d8.dedup();
    assert_eq!((d16.len(), d8.len()), (4096, 256));
    assert!(worst <= 1, "{worst}");
    assert!(same as f64 / 4096.0 >= 0.999, "{same} of 4096");
}

// ---------- S11-A13: the tables are invisible ----------

use rawflow_core::render::{srgb_encode, srgb_encode_table, Sigmoid};

/// S11-A13, sweep: every f32 bit pattern of each table's input range, bound 1/4096 after encoding.
#[test]
fn s11_a13_sweeps_table_vs_formula() {
    let bound = 1.0 / 4096.0;
    let max = common::sweep((0.0, 1.0), srgb_encode, srgb_encode_table, bound).unwrap();
    println!("sweep sRGB encode, input 0..=1: max error {max:e} (bound {bound:e})");
    for (contrast, skew) in [(0.0f32, 0.0f32), (100.0, 100.0), (-100.0, -100.0)] {
        let (exact, fast) = (
            Sigmoid::new(contrast, skew),
            Sigmoid::new(contrast, skew).with_table(),
        );
        let max = common::sweep(
            (0.0, 16.0),
            |x| srgb_encode(exact.apply_exact(x)),
            |x| srgb_encode(fast.apply(x)),
            bound,
        )
        .unwrap();
        println!(
            "sweep sigmoid (contrast {contrast}, skew {skew}), x' 0..=16, after sRGB encode: max error {max:e} (bound {bound:e})"
        );
    }
}

const W: usize = 256;
const H: usize = 128;

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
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
}

/// The golden chart (golden.rs), optionally with the noise and lines of `detail_chart`.
fn chart(detail: bool) -> Vec<[f32; 3]> {
    let mut s: u32 = 1;
    let mut px = vec![[0.0; 3]; W * H];
    for y in 0..H {
        for x in 0..W {
            let t = x as f32 / (W - 1) as f32;
            let mut v = match y {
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
            if detail {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let n = ((s >> 8) as f32 / 16_777_216.0 - 0.5) * 0.1;
                v = v.map(|c| c * (1.0 + n));
                if x % 16 == 0 {
                    v = [0.9; 3];
                }
            }
            px[y * W + x] = v;
        }
    }
    px
}

/// Every golden's edit (v1 presets, v1 sliders, the new ops) as `(look id, v2 edits, detail chart?)`.
fn golden_cases() -> Vec<(String, Vec<(String, String)>, bool)> {
    let s = |v: &[(&str, &str)]| -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
            .collect()
    };
    let mut v: Vec<(String, Vec<(String, String)>, bool)> = presets::load_all()
        .keys()
        .map(|id| (id.clone(), vec![], false))
        .collect();
    for (k, val) in [
        ("exposure_ev", "1"),
        ("temp", "60"),
        ("tint", "-60"),
        ("contrast", "60"),
        ("skew", "40"),
        ("highlights", "-80"),
        ("shadows", "80"),
        ("whites", "-60"),
        ("blacks", "-60"),
        ("saturation", "-60"),
        ("vibrance", "80"),
        ("hsl.orange.s", "-100"),
        ("hsl.blue.h", "60"),
        ("split_tone.shadow_sat", "60"),
        ("clarity", "80"),
        ("fade", "60"),
        ("vignette", "-80"),
        ("grain.amount", "60"),
        ("monochrome", "true"),
    ] {
        v.push(("true-natural".into(), s(&[(k, val)]), false));
    }
    for (edits, detail) in [
        (&[("curve.luma", "0,0;0.25,0.18;0.75,0.82;1,1")][..], false),
        (
            &[("curve.r", "0,0;0.5,0.6;1,1"), ("curve.b", "0,0;1,0.8")],
            false,
        ),
        (&[("basic.wb_pick", "1.4,0.8")], false),
        (&[("detail.nr.luma", "70"), ("detail.nr.color", "80")], true),
        (
            &[
                ("detail.sharpen.amount", "80"),
                ("detail.sharpen.masking", "50"),
            ],
            true,
        ),
    ] {
        v.push(("true-natural".into(), s(edits), detail));
    }
    v
}

fn max_abs(a: &[[f32; 3]], b: &[[f32; 3]]) -> f32 {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

/// S11-A13: every golden's `develop` frame with `exact_math` on and off differs by at most 1/255.
#[test]
fn s11_a13_invisible_on_every_golden_frame() {
    let _g = lock();
    let looks = presets::load_all();
    let mut worst = (0f32, String::new());
    for (id, edits, detail) in golden_cases() {
        let mut d = EditDoc::default();
        for (k, v) in &edits {
            d.set(k, v).unwrap();
        }
        let look = &looks[&id];
        let p = edit::resolve(&look.preset, &d);
        let run = |exact: bool| {
            render::set_exact_math(exact);
            let mut px = chart(detail);
            render::develop(&mut px, W, H, 0.0, &p, look.lut.as_ref(), 42, None, 1.0)
        };
        let (on, off) = (run(true), run(false));
        render::set_exact_math(true);
        let flat = |f: &render::Frame32| f.px.iter().flatten().copied().collect::<Vec<f32>>();
        let name = format!("{id} {edits:?}");
        common::invisible_check(
            (W as u32, H as u32, &flat(&on)),
            (W as u32, H as u32, &flat(&off)),
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        let m = max_abs(&on.px, &off.px);
        if m > worst.0 {
            worst = (m, name);
        }
    }
    println!(
        "invisible check, goldens' develop frames: max difference {:.3}/255 ({:e}), at {}",
        worst.0 * 255.0,
        worst.0,
        worst.1
    );
}

// ---------- S11-A18: stage timers ----------

/// Child of `s11_a18_timings`: renders the PNG that `RAWFLOW_A18_CHILD` names, then exits.
#[test]
fn s11_a18_child() {
    let Some(dir) = std::env::var_os("RAWFLOW_A18_CHILD").map(PathBuf::from) else {
        return;
    };
    let look = presets::load_all().remove("true-natural").unwrap();
    render::render(
        &dir.join("chart.png"),
        &look,
        &EditDoc::default(),
        &dir.join("out.jpg"),
        None,
        1,
    )
    .unwrap();
}

#[test]
fn s11_a18_timings() {
    let dir = common::tmp_dir("a18");
    let q = |c: f32| (srgb_encode(c.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8;
    let chart = chart(false);
    image::RgbImage::from_fn(W as u32, H as u32, |x, y| {
        image::Rgb(chart[y as usize * W + x as usize].map(q))
    })
    .save(dir.join("chart.png"))
    .unwrap();
    let run = |timings: bool| -> Vec<serde_json::Value> {
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "s11_a18_child",
            "--test-threads=1",
            "--nocapture",
        ])
        .env("RAWFLOW_A18_CHILD", &dir)
        .env_remove("RAWFLOW_TIMINGS");
        if timings {
            cmd.env("RAWFLOW_TIMINGS", "1");
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stderr)
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|v| v.get("stage").is_some())
            .collect()
    };
    let lines = run(true);
    let stages: Vec<&str> = lines.iter().filter_map(|v| v["stage"].as_str()).collect();
    assert_eq!(
        stages,
        [
            "decode",
            "scene_linear",
            "tone",
            "display",
            "geometry",
            "resize",
            "quantize",
            "encode"
        ]
    );
    for v in &lines {
        assert!(v["ms"].as_f64().is_some_and(|m| m >= 0.0), "{v}");
        assert_eq!(v["photo"], "chart.png");
    }
    assert!(
        run(false).is_empty(),
        "timers print without RAWFLOW_TIMINGS"
    );
}

// ---------- stage 5 (S02 §3.9) ----------

fn chart_linear() -> Linear {
    Linear {
        px: chart(false),
        w: W,
        h: H,
        orientation: 1,
        raw: false,
        knots: None,
        cam: None,
    }
}

fn doc_of(edits: &[(&str, &str)]) -> EditDoc {
    let mut d = EditDoc::default();
    for (k, v) in edits {
        d.set(k, v).unwrap();
    }
    d
}

fn true_natural() -> render::Look {
    presets::load_all().remove("true-natural").unwrap()
}

/// `frame_from_linear` of the chart under `true-natural` and `edits`.
fn chart_frame(edits: &[(&str, &str)]) -> render::Frame32 {
    render::frame_from_linear(chart_linear(), &true_natural(), &doc_of(edits), 42).0
}

/// S02-A33: rotate 90 + `flip_h` is `flip_h(rotate90(img))`; crop `[0,0,0.5,1]` with `flip_h` keeps the
/// mirrored right half; `flip_v` mirrors the rows. (The 2×1 case is in decode.rs.)
#[test]
fn s02_a33_flip_cases() {
    let _g = lock();
    let plain = chart_frame(&[]);
    let rot = chart_frame(&[("rotate", "90")]);
    let rot_flip = chart_frame(&[("rotate", "90"), ("geometry.flip_h", "true")]);
    assert_eq!((rot_flip.w, rot_flip.h), (rot.w, rot.h));
    for (a, b) in rot_flip.px.chunks(rot.w).zip(rot.px.chunks(rot.w)) {
        assert!(a.iter().eq(b.iter().rev()), "rotate 90 + flip_h");
    }
    let half = chart_frame(&[("crop", "0,0,0.5,1"), ("geometry.flip_h", "true")]);
    assert_eq!((half.w, half.h), (W / 2, H));
    for (j, row) in half.px.chunks(W / 2).enumerate() {
        for (i, p) in row.iter().enumerate() {
            assert_eq!(
                *p,
                plain.px[j * W + (W - 1 - i)],
                "crop + flip_h at {i},{j}"
            );
        }
    }
    let fv = chart_frame(&[("geometry.flip_v", "true")]);
    for (j, row) in fv.px.chunks(W).enumerate() {
        assert_eq!(
            row,
            &plain.px[(H - 1 - j) * W..(H - j) * W],
            "flip_v row {j}"
        );
    }
}

/// S02-A53: with identity stage 5 the resample is not run and `frame` returns the `develop` frame
/// bit for bit.
#[test]
fn s02_a53_identity_frame_is_the_develop_frame() {
    let _g = lock();
    let look = true_natural();
    let off = EditDoc {
        normalize: Some(Normalize {
            auto_wb: Some(edit::AutoWb::Off),
            ..Default::default()
        }),
        ..Default::default()
    };
    let p = edit::resolve(&look.preset, &off);
    // `develop` is the RAW path (highlight desaturation on), so the input is a RAW `Linear`; its auto EV
    // comes from `info`.
    let lin = Linear {
        raw: true,
        ..chart_linear()
    };
    let (got, info) = render::frame_from_linear(lin, &look, &off, 42);
    let mut px = chart(false);
    let want = render::develop(
        &mut px,
        W,
        H,
        info.auto_ev,
        &p,
        look.lut.as_ref(),
        42,
        None,
        1.0,
    );
    assert_eq!((got.w, got.h), (want.w, want.h));
    assert!(got.px == want.px, "identity stage 5 changed a value");
    assert_eq!((info.width, info.height), (W as u32, H as u32));
    // A sample at an integer position is bit-equal, so equality above cannot tell a skipped resample from a run one.
    // A NaN pixel can: the resample would replace it by a neighbour's value (`geometry::bicubic` keeps within them).
    let mut f = render::Frame32 {
        px: vec![[0.25, 0.5, 0.75]; 6 * 4],
        w: 6,
        h: 4,
    };
    let (nan, inf) = (f32::NAN.to_bits(), f32::INFINITY.to_bits());
    f.px[9] = [f32::NAN, f32::INFINITY, 0.5];
    let before = f.px.clone();
    let id = rawflow_core::geometry::Geometry::default();
    let out = rawflow_core::geometry::apply(f, &id, 1, None);
    assert_eq!((out.w, out.h), (6, 4));
    assert_eq!(out.px[9][0].to_bits(), nan);
    assert_eq!(out.px[9][1].to_bits(), inf);
    for (a, b) in out.px.iter().flatten().zip(before.iter().flatten()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

/// S02-A54 (and the JPEG half of A53): `render`'s bytes equal the q90 encoder applied to `quantize8` of the
/// (resized) `frame` output, for the chart PNG with each §3.12 geometry case, with and without `max_size`.
#[test]
fn s02_a54_render_is_frame_resize_quantize_encode() {
    let _g = lock();
    let dir = common::tmp_dir("a54");
    let q = |c: f32| (srgb_encode(c.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8;
    let px = chart(false);
    let png = dir.join("chart.png");
    image::RgbImage::from_fn(W as u32, H as u32, |x, y| {
        image::Rgb(px[y as usize * W + x as usize].map(q))
    })
    .save(&png)
    .unwrap();
    let look = true_natural();
    let cases: [&[(&str, &str)]; 7] = [
        &[],
        &[("rotate", "90")],
        &[("crop", "0.25,0.25,0.5,0.5")],
        &[("straighten", "5")],
        &[("geometry.flip_h", "true")],
        &[("geometry.flip_v", "true")],
        &[
            ("rotate", "90"),
            ("geometry.flip_h", "true"),
            ("straighten", "5"),
            ("crop", "0.1,0.1,0.8,0.8"),
        ],
    ];
    for edits in cases {
        for max in [None, Some(100u32)] {
            let d = doc_of(edits);
            let out = dir.join("out.jpg");
            let info = render::render(&png, &look, &d, &out, max, 42).unwrap();
            let (frame, _) = render::frame(&png, &look, &d, 42).unwrap();
            let frame = match max {
                Some(m) => rawflow_core::geometry::resize(frame, m),
                None => frame,
            };
            let img = render::quantize8(&frame);
            let want = render::encode_jpeg(&img).unwrap();
            let got = std::fs::read(&out).unwrap();
            assert!(got == want, "{edits:?} max_size {max:?}: JPEG bytes differ");
            assert_eq!(
                (info.width, info.height),
                img.dimensions(),
                "{edits:?} {max:?}"
            );
        }
    }
}

// ---------- S02-A4 ----------

/// S02-A4: `PIPELINE_VERSION` is 6 (highlights, tone limit, `wb_preset`, stage 5 and resize; 5: wavelet `nr`; 4: float
/// stage 5, table maths on by default) and the S01 fixtures hash as recorded under it.
#[test]
fn s02_a4_edit_hash_v6() {
    assert_eq!(rawflow_core::index::PIPELINE_VERSION, 6);
    let lib = rawflow_core::library::Library::open_in(
        &common::tmp_dir("a4-lib"),
        &common::tmp_dir("a4-cache"),
    )
    .unwrap();
    let files = ["edit-empty.json", "edit-p1-flat.json", "edit-v1-full.json"];
    let got: Vec<Option<String>> = files
        .iter()
        .map(|file| {
            let text = std::fs::read_to_string(fixtures().join(file)).unwrap();
            let Loaded::Current(doc) = EditDoc::parse(&text).unwrap() else {
                panic!("{file}: newer");
            };
            lib.edit_hash_of(&doc)
        })
        .collect();
    let want: Vec<Option<String>> = [
        "1d96c0ec29e59f3616b69fd9f0f1340bb2b6e64d76bb978e8bdb194a976e23fd",
        "1007a33dbb3b11865dbde178bb77dddfd846179903f062c204f20875156e3cc3",
        "8ee26c70f54fe68ce45a2a17d10e9ef61314178456f500d68fbab2eed666f133",
    ]
    .iter()
    .map(|h| Some((*h).to_string()))
    .collect();
    // These literals are re-recorded only when the canonical JSON or `PIPELINE_VERSION` changes.
    assert_eq!(got, want, "{files:?}");
    // The version is part of the hash: the same document hashed with version 5 (formula of
    // edit_model.rs, a document with no preset) differs from the version 6 value.
    let bare = EditDoc::default();
    let hash_with = |version: u32| {
        let mut b = blake3::Hasher::new();
        b.update(bare.to_canonical_json().as_bytes());
        b.update(&[0]);
        b.update(&[0]);
        b.update(&version.to_le_bytes());
        Some(b.finalize().to_hex().to_string())
    };
    assert_eq!(lib.edit_hash_of(&bare), hash_with(6));
    assert_ne!(hash_with(5), hash_with(6));
}
