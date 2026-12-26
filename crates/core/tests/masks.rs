// SPDX-License-Identifier: GPL-3.0-or-later
//! Masks in the CPU pipeline (S02 §3.3c). Their shapes are tested in `src/local.rs`, their looks in `golden.rs`, a
//! missing model in `models.rs`.

use rawflow_core::edit::{self, EditDoc, Loaded, Op};
use rawflow_core::render::{self, frame_from_linear, Frame32, Linear, Look};
use rawflow_core::{local, presets};
use serde_json::{json, Value};

const W: usize = 240;
const H: usize = 120;

/// Hues across, brightness from -9 to +5 EV down, saturation falling to grey in the last columns.
fn linear(raw: bool) -> Linear {
    let px = (0..W * H)
        .map(|i| {
            let (x, y) = ((i % W) as f32 / W as f32, (i / W) as f32 / H as f32);
            let l = 0.18 * (y * 14.0 - 9.0).exp2();
            let s = 0.8 * (1.0 - x);
            let hue =
                |o: f32| 1.0 - s * (0.5 + 0.5 * ((x * 3.0 + o) * std::f32::consts::TAU).cos());
            [l * hue(0.0), l * hue(0.33), l * hue(0.66)]
        })
        .collect();
    Linear {
        px,
        w: W,
        h: H,
        orientation: 1,
        raw,
        knots: None,
        cam: None,
    }
}

/// `edits` and `masks`, at preset strength 0.
fn doc(edits: &[(&str, &str)], masks: Value) -> EditDoc {
    let v = json!({ "v": 3, "strength": 0.0, "ops": [{ "local": { "masks": masks } }] });
    let Loaded::Current(mut d) = EditDoc::parse(&v.to_string()).unwrap() else {
        panic!("newer");
    };
    for (k, v) in edits {
        d.set(k, v).unwrap();
    }
    d
}

fn natural() -> Look {
    presets::load_all().remove("true-natural").unwrap()
}

fn frame(raw: bool, d: &EditDoc) -> Frame32 {
    frame_from_linear(linear(raw), &natural(), d, 1).0
}

fn bits(f: &Frame32) -> Vec<[u32; 3]> {
    f.px.iter().map(|p| p.map(f32::to_bits)).collect()
}

/// Weight 1 on the whole photo.
fn whole() -> Value {
    json!({ "linear": { "x0": 1.5, "y0": 0, "x1": 2, "y1": 0 } })
}

fn disc() -> Value {
    json!({ "radial": { "x": 0.4, "y": 0.5, "rx": 0.2, "ry": 0.15, "angle": 10, "feather": 0.5 } })
}

/// S02-A73: a pixel no mask reaches keeps every bit, the others change, and a mask without effect changes nothing.
#[test]
fn s02_a73_nothing_moves_where_no_mask_reaches() {
    let edits = [
        ("exposure_ev", "0.4"),
        ("shadows", "60"),
        ("contrast", "30"),
        ("temp", "20"),
    ];
    let adjust = json!({ "exposure_ev": 1, "contrast": 40, "highlights": -50, "temp": 30, "saturation": 20 });
    let mask = json!({ "parts": [{ "shape": disc() }], "adjust": adjust });
    let d = doc(&edits, json!([mask]));
    let (with, without) = (
        bits(&frame(true, &d)),
        bits(&frame(true, &doc(&edits, json!([])))),
    );
    let l = local::layers(d.masks(), &linear(true).px, W, H, 0.0, None);
    let (mut reached, mut free) = (0, 0);
    for (i, (a, b)) in with.iter().zip(&without).enumerate() {
        let (u, v) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5);
        if l.on[0].grid.at(u / W as f32, v / H as f32) > 0.0 {
            reached += usize::from(a != b);
        } else {
            free += 1;
            assert_eq!(a, b, "pixel {i}");
        }
    }
    assert!(reached > 1000 && free > 1000, "{reached} {free}");
    for idle in [
        json!({ "parts": [{ "shape": whole() }], "adjust": adjust, "off": true }),
        json!({ "parts": [{ "shape": whole() }], "adjust": adjust, "amount": 0 }),
        json!({ "parts": [{ "shape": whole() }] }),
    ] {
        assert_eq!(
            bits(&frame(true, &doc(&edits, json!([idle])))),
            without,
            "{idle}"
        );
    }
}

/// S02-A74: at weight 1 a mask's slider is the photo's slider: all of them on grey, all but contrast (which keeps the
/// colour here and not in the sigmoid) on colours; the two add up, and half the amount is half the slider.
#[test]
fn s02_a74_a_mask_over_everything_is_the_slider() {
    let near = |a: &Frame32, b: &Frame32, top: f32, what: &str| {
        let d = a.px.iter().flatten().zip(b.px.iter().flatten());
        let d = d.fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
        assert!(d <= top, "{what}: {d}");
    };
    let grey = |d: &EditDoc| {
        let mut l = linear(false);
        l.px.iter_mut().for_each(|p| *p = [p[1]; 3]);
        frame_from_linear(l, &natural(), d, 1).0
    };
    for (name, own, add) in [
        ("exposure_ev", 0.5, 1.5),
        ("contrast", -20.0, 70.0),
        ("highlights", 30.0, -90.0),
        ("shadows", 20.0, 60.0),
        ("whites", -10.0, 50.0),
        ("blacks", 10.0, -60.0),
        ("temp", 15.0, 50.0),
        ("tint", 15.0, -50.0),
        ("saturation", 10.0, -70.0),
    ] {
        let mask =
            json!([{ "parts": [{ "shape": whole() }], "amount": 0.5, "adjust": { name: add } }]);
        let (o, total) = (own.to_string(), (own + add * 0.5).to_string());
        let with = doc(&[(name, &o)], mask);
        let want = doc(&[(name, &total)], json!([]));
        near(&grey(&with), &grey(&want), 2e-4, name);
        if name != "contrast" {
            near(&frame(false, &with), &frame(false, &want), 2e-4, name);
        }
    }
}

/// S02-A75: the order of the masks changes no bit, and no mix of extreme masks and sliders gives a NaN or infinity.
#[test]
fn s02_a75_any_order_and_always_finite() {
    let sliders = |s: f64| {
        json!({ "exposure_ev": 3.0 * s, "contrast": 100.0 * s, "highlights": -100.0 * s, "shadows": 100.0 * s,
                "whites": 100.0 * s, "blacks": -100.0 * s, "temp": 100.0 * s, "tint": -100.0 * s,
                "saturation": 100.0 * s })
    };
    let mask =
        |shape: Value, s: f64| json!({ "parts": [{ "shape": shape }], "adjust": sliders(s) });
    let slant = json!({ "linear": { "x0": 0, "y0": 0, "x1": 1, "y1": 1 } });
    let mut masks = vec![
        mask(whole(), 0.37),
        mask(disc(), -0.61),
        mask(slant, 0.83),
        mask(disc(), 0.29),
    ];
    masks[0]["range"] = json!({ "luma": [0.1, 0.4, 0.6, 0.9] });
    masks[1]["range"] = json!({ "colour": { "hue": 200, "width": 40, "soft": 30 } });
    let there = bits(&frame(true, &doc(&[], json!(masks))));
    masks.reverse();
    assert_eq!(there, bits(&frame(true, &doc(&[], json!(masks)))));
    masks.swap(0, 2);
    assert_eq!(there, bits(&frame(true, &doc(&[], json!(masks)))));

    for (s, own) in [(1.0, "100"), (1.0, "-100"), (-1.0, "100"), (-1.0, "-100")] {
        let names = [
            "contrast",
            "highlights",
            "shadows",
            "whites",
            "blacks",
            "temp",
            "tint",
            "saturation",
        ];
        let mut edits = names.map(|n| (n, own)).to_vec();
        edits.push(("exposure_ev", if own == "100" { "3" } else { "-3" }));
        let d = doc(&edits, json!(vec![mask(whole(), s); 8]));
        let f = frame(true, &d);
        assert!(f.px.iter().flatten().all(|v| v.is_finite()), "{s} {own}");
    }
}

/// S02-A76: a brighter grey stays brighter under every bundled preset, extreme sliders and up to eight masks on top of
/// each other. The masks have one weight along each row, where the ramp runs (a brightness range may well invert).
#[test]
fn s02_a76_tones_never_invert_under_masks() {
    let (w, h) = (1051, 8);
    let ramp: Vec<[f32; 3]> = (0..w * h)
        .map(|i| [0.18 * ((i % w) as f32 * 0.02 - 12.0).exp2(); 3])
        .collect();
    let down = |y0: f64, y1: f64, adjust: Value| json!({ "parts": [{ "shape": { "linear": { "x0": 0, "y0": y0, "x1": 0, "y1": y1 } } }], "adjust": adjust });
    let sets = [
        json!([
            down(0.0, 1.0, json!({ "highlights": -100 })),
            down(1.0, 0.2, json!({ "shadows": 100 }))
        ]),
        json!([
            down(
                0.0,
                1.0,
                json!({ "highlights": -100, "whites": -100, "contrast": -100 })
            ),
            down(
                0.2,
                0.9,
                json!({ "shadows": 100, "blacks": 100, "exposure_ev": -3 })
            ),
            down(
                1.0,
                0.0,
                json!({ "whites": 100, "blacks": -100, "contrast": 100, "exposure_ev": 3 })
            ),
        ]),
        json!(vec![
            down(
                0.0,
                1.0,
                json!({ "highlights": -100, "shadows": 100, "contrast": -100 })
            );
            8
        ]),
    ];
    let own: [&[(&str, &str)]; 3] = [
        &[],
        &[
            ("highlights", "-100"),
            ("shadows", "100"),
            ("contrast", "-60"),
        ],
        &[("whites", "-100"), ("blacks", "100"), ("contrast", "100")],
    ];
    for (n, look) in presets::load_all().values().enumerate() {
        for (k, masks) in sets.iter().enumerate() {
            let edits = own[(n + k) % own.len()]; // each pair comes up under many presets
            let mut d = doc(edits, masks.clone());
            d.strength = Some(1.0);
            let mut p = edit::resolve(&look.preset, &d);
            // The LUT, curves and the rest after the tone curve are the preset's own, and no mask touches them.
            p.lut_strength = 0.0;
            (p.clarity, p.sharpen_amount, p.grain_amount, p.vignette) = (0.0, 0.0, 0.0, 0.0);
            (p.dehaze, p.nr_luma, p.nr_color) = (0.0, 0.0, 0.0);
            (p.split, p.curves_preset) = ([0.0; 7], Default::default());
            // A tint makes grey a colour, which the colour sliders then act on.
            p.hsl = [[0.0; 3]; 8];
            p.local_layers = local::layers(&p.local, &ramp, w, h, 0.0, None).on;
            assert_eq!(p.local_layers.len(), masks.as_array().unwrap().len());
            let mut px = ramp.clone();
            let f = render::develop(&mut px, w, h, 0.0, &p, None, 1, None, 1.0);
            for (y, row) in f.px.chunks(w).enumerate() {
                for (x, s) in row.windows(2).enumerate() {
                    let (a, b) = (s[0][1], s[1][1]);
                    assert!(
                        b >= a - 1e-6,
                        "{} row {y} at {x}: {a} then {b}",
                        look.preset.id
                    );
                }
            }
        }
    }
}

/// S02-A77: which pixels a mask reaches does not depend on exposure, white balance, the preset, its exposure target or
/// a retouch spot, on a RAW with a brightness and a colour range.
#[test]
fn s02_a77_a_mask_does_not_move_with_the_edit() {
    let mask = json!([{ "parts": [{ "shape": whole() }],
        "range": { "luma": [0.2, 0.3, 0.6, 0.7], "colour": { "hue": 210, "width": 60, "soft": 10 } },
        "adjust": { "exposure_ev": -2 } }]);
    let cam = Some(render::CamColor {
        xyz2cam: [
            [0.7374, -0.2389, -0.0551],
            [-0.5435, 1.3162, 0.2519],
            [-0.1006, 0.1795, 0.6552],
        ],
        wb: [2.6, 1.0, 1.8],
        top: [1.0; 3],
    });
    let lin = Linear {
        cam,
        ..linear(true)
    };
    let render = |look: &Look, masks: &Value, change: &dyn Fn(&mut EditDoc)| {
        let mut d = doc(&[], masks.clone());
        change(&mut d);
        let (f, info) = frame_from_linear(lin.clone(), look, &d, 1);
        (f.px, info.auto_ev)
    };
    // The weights at the exposure measured with no edit at all.
    let ev = render(&natural(), &json!([]), &|_| {}).1;
    let l = local::layers(doc(&[], mask.clone()).masks(), &lin.px, W, H, ev, None);
    let grid = &l.on[0].grid;
    let n = grid.px.iter().filter(|w| **w > 0.02).count();
    assert!(ev.abs() > 0.1 && n > 500 && n < W * H / 2, "{ev} {n}");
    let check = |look: &Look, change: &dyn Fn(&mut EditDoc)| {
        let (a, b) = (
            render(look, &mask, change).0,
            render(look, &json!([]), change).0,
        );
        for (i, ((a, b), w)) in a.iter().zip(&b).zip(&grid.px).enumerate() {
            let clipped = b.iter().all(|c| *c > 0.99 || *c < 1e-3);
            assert!(
                (a != b) == (*w > 0.0) || clipped || (*w > 0.0 && *w < 0.02),
                "pixel {i}: {w}"
            );
        }
    };
    let set = |k: &'static str, v: &'static str| move |d: &mut EditDoc| d.set(k, v).unwrap();
    check(&natural(), &|_| {});
    check(&natural(), &set("exposure_ev", "2"));
    check(&natural(), &set("exposure_ev", "-2"));
    check(&natural(), &set("temp", "80"));
    check(&natural(), &set("basic.wb_preset", "tungsten"));
    let spot = |d: &mut EditDoc| {
        let red = json!({ "retouch": { "spots": [
            { "kind": "red_eye", "x": 0.5, "y": 0.5, "r": 0.2 }] } });
        d.ops.push(serde_json::from_value::<Op>(red).unwrap());
    };
    check(&natural(), &spot);
    // Presets at full strength that read no neighbours, those with an exposure target among them.
    let full = |d: &mut EditDoc| d.strength = Some(1.0);
    let (mut seen, mut targets) = (0, 0);
    for look in presets::load_all().values() {
        let p = edit::resolve(&look.preset, &EditDoc::default());
        if p.clarity == 0.0
            && p.sharpen_amount == 0.0
            && p.nr_luma == 0.0
            && p.nr_color == 0.0
            && p.fade == 0.0
        {
            seen += 1;
            targets += usize::from(p.exposure_target_ev != 0.0);
            check(look, &full);
        }
    }
    assert!(
        seen > 3 && targets > 0,
        "{seen} presets, {targets} with a target"
    );
}
