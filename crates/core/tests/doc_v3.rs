// SPDX-License-Identifier: GPL-3.0-or-later
//! Document version 3 (S01 §2.7, §3.2.1) and preset schema 3 (S06 §2.3): local masks, split-tone midtones, manual
//! distortion and clone spots. Only the format.

use rawflow_core::edit::{self, local, EditDoc, Group, Loaded, Op, SpotKind};
use rawflow_core::preset::{self, PresetError};
use rawflow_core::{presets, share, workflow};
use serde_json::{json, Value};

fn load(text: &str) -> EditDoc {
    match EditDoc::parse(text).unwrap() {
        Loaded::Current(d) => d,
        Loaded::Newer { .. } => panic!("newer: {text}"),
    }
}

fn err(ops: Value) -> (String, String) {
    let e = EditDoc::parse(&json!({ "v": 3, "ops": ops }).to_string()).unwrap_err();
    let path = e.detail()["path"].as_str().unwrap_or("").to_string();
    (e.code().to_string(), path)
}

fn blake(s: &str) -> String {
    blake3::hash(s.as_bytes()).to_hex().to_string()
}

fn fixture(name: &str) -> String {
    let p = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(p).unwrap()
}

/// One mask of every shape, both ranges and every slider.
fn every_mask() -> Value {
    json!({ "local": { "masks": [
        { "parts": [
            { "shape": { "linear": { "x0": 0.0, "y0": -0.5, "x1": 1.0, "y1": 2.0 } } },
            { "op": "subtract", "invert": true, "shape": { "radial":
                { "x": 0.5, "y": 0.5, "rx": 0.2, "ry": 0.1, "angle": -30.0, "feather": 0.5 } } },
            { "shape": { "brush": { "strokes": [
                { "r": 0.02, "soft": 0.5, "pts": [0, 0, 4095, 4095] },
                { "r": 0.01, "soft": 0.0, "erase": true, "pts": [7, 8] } ] } } }
          ],
          "invert": true, "off": true, "amount": 0.5,
          "range": { "luma": [0.0, 0.25, 0.75, 1.0], "colour": { "hue": 210.0, "width": 30.0, "soft": 15.0 } },
          "adjust": { "exposure_ev": -1.5, "contrast": 1.0, "highlights": 2.0, "shadows": 3.0, "whites": 4.0,
                      "blacks": 5.0, "temp": 6.0, "tint": 7.0, "saturation": 8.0 } },
        { "parts": [{ "shape": { "subject": { "model": "u2net-human-seg" } } }] },
        { "parts": [{ "shape": { "sky": { "model": "sky.v1" } } }] }
    ] } })
}

/// Each field or value that came with version 3, alone.
fn each_new() -> Vec<(&'static str, Value)> {
    let spot = json!({ "kind": "clone", "x": 0.5, "y": 0.4, "r": 0.02, "sx": 0.6, "sy": 0.7 });
    vec![
        (
            "midtone_hue",
            json!({ "basic": { "split_tone": { "midtone_hue": 120 } } }),
        ),
        (
            "midtone_sat",
            json!({ "basic": { "split_tone": { "midtone_sat": -5 } } }),
        ),
        (
            "distortion_amount",
            json!({ "optics": { "distortion_amount": -20 } }),
        ),
        ("clone", json!({ "retouch": { "spots": [spot] } })),
        ("local", every_mask()),
    ]
}

fn doc_of(op: &Value, v: u32) -> EditDoc {
    load(&json!({ "v": v, "ops": [op] }).to_string())
}

// ---------- S01-A41 ----------

/// The hashes were recorded from the build before version 3.
#[test]
fn s01_a41_documents_without_a_new_field_keep_their_bytes() {
    let hashes = [
        (
            "edit-v2-full.json",
            "4e1dcbead85bfd49c7bfa117079bc77d7cc426119730cba51e99d1907ea4534d",
        ),
        (
            "edit-v1-full.json",
            "d1a593e08d82d3bf6601fe4a94c62679f6922b531ea26336c33f6f9e5a0c23b7",
        ),
        (
            "edit-p1-flat.json",
            "eb84b77cc37f9c954d23aeb9955b8e82c5525661a7909592b8a68e02781480f8",
        ),
        (
            "edit-empty.json",
            "758f15a271c83fb0c65fc9ebdf7d76dbb212a74b12f2e147ae9af47469fd0b2c",
        ),
    ];
    for (name, want) in hashes {
        assert_eq!(
            blake(&load(&fixture(name)).to_canonical_json()),
            want,
            "{name}"
        );
    }
    assert_eq!(
        blake(&edit::implicit().to_canonical_json()),
        "61ee0afb7eb45516c681a3f880f5059a2991dc45774f3f3b4e5b374b5585ea60"
    );
}

#[test]
fn s01_a41_each_new_field_alone_writes_v3_and_removing_it_gives_v2_again() {
    let base = load(&fixture("edit-v2-full.json"));
    let v2 = base.to_canonical_json();
    assert!(v2.starts_with(r#"{"v":2,"#));
    for (name, op) in each_new() {
        // Alone, and read from a document that says 2: both are the same version 3 document.
        let alone = doc_of(&op, 3);
        let text = alone.to_canonical_json();
        assert!(text.starts_with(r#"{"v":3,"#), "{name}: {text}");
        assert_eq!(load(&text).to_canonical_json(), text, "{name}");
        assert_eq!(doc_of(&op, 2), alone, "{name}");

        // On top of a full version 2 document, and taken out again.
        let (kind, inner) = op.as_object().unwrap().iter().next().unwrap();
        let mut root: Value = serde_json::from_str(&v2).unwrap();
        let ops = root["ops"].as_array_mut().unwrap();
        match ops.iter_mut().find_map(|o| o.get_mut(kind)) {
            Some(held) => match name {
                "clone" => held["spots"]
                    .as_array_mut()
                    .unwrap()
                    .push(inner["spots"][0].clone()),
                "distortion_amount" => held[name] = inner[name].clone(),
                _ => held["split_tone"][name] = inner["split_tone"][name].clone(),
            },
            None => ops.push(op.clone()),
        }
        let mut with = load(&root.to_string());
        assert!(with.to_canonical_json().starts_with(r#"{"v":3,"#), "{name}");
        match name {
            "clone" => drop(with.remove_spot(1).unwrap()),
            "local" => with = edit::reset_group(&with, Group::Local),
            "distortion_amount" => with.set("optics.distortion_amount", "0").unwrap(),
            _ => with.set(&format!("basic.split_tone.{name}"), "0").unwrap(),
        }
        assert_eq!(with.v, 2, "{name}");
        assert_eq!(with.to_canonical_json(), v2, "{name}");
    }
    // A 3 that needs no 3 is written as 2; the empty op is no edit.
    for text in [
        r#"{"v":3}"#,
        r#"{"v":3,"ops":[{"local":{"masks":[]}}]}"#,
        r#"{"v":3,"ops":[{"optics":{"distortion_amount":0}}]}"#,
    ] {
        assert_eq!(load(text).to_canonical_json(), r#"{"v":2}"#, "{text}");
    }
    assert!(matches!(
        EditDoc::parse(r#"{"v":4,"ops":[{"local":{"masks":[]}}]}"#).unwrap(),
        Loaded::Newer { v: 4, .. }
    ));
}

#[test]
fn s01_a41_ranges_of_the_new_numbers() {
    let mut d = EditDoc::default();
    for (key, ok, bad) in [
        ("optics.distortion_amount", ["-100", "100"], ["-101", "101"]),
        ("split_tone.midtone_hue", ["0", "360"], ["-1", "361"]),
        ("split_tone.midtone_sat", ["-100", "100"], ["-101", "101"]),
    ] {
        for v in ok {
            d.set(key, v).unwrap();
        }
        for v in bad {
            assert_eq!(
                d.set(key, v).unwrap_err().code(),
                "E_DOC_RANGE",
                "{key}={v}"
            );
        }
    }
    let spot = |x: Value| json!([{ "retouch": { "spots": [x] } }]);
    let clone = json!({ "kind": "clone", "x": 0.5, "y": 0.5, "r": 0.01 });
    assert_eq!(err(spot(clone)).1, "retouch.spots[0].sx");
}

// ---------- S01-A42 ----------

#[test]
fn s01_a42_a_local_op_round_trips_with_defaults_left_out() {
    let d = doc_of(&every_mask(), 3);
    let back: Value = serde_json::from_str(&d.to_canonical_json()).unwrap();
    assert_eq!(back["ops"][0], every_mask());
    // Spelled-out defaults, more digits than the grid and −0 give the bytes of the short form.
    let part =
        |x: f64| json!({ "shape": { "linear": { "x0": x, "y0": 0.0, "x1": 1.0, "y1": 1.0 } } });
    let short = json!({ "local": { "masks": [{ "parts": [part(0.1234)] }] } });
    let mut long = part(0.123_44);
    long["op"] = json!("add");
    long["invert"] = json!(false);
    long["shape"]["linear"]["y0"] = json!(-0.000_01);
    let long = json!({ "local": { "masks": [{
        "parts": [long], "invert": false, "off": false, "amount": 1, "range": {},
        "adjust": { "exposure_ev": 0, "tint": -0.000_01 } }] } });
    assert_eq!(
        doc_of(&long, 3).to_canonical_json(),
        doc_of(&short, 3).to_canonical_json()
    );
}

#[test]
fn s01_a42_a_bad_mask_is_refused_and_named() {
    let linear = json!({ "shape": { "linear": { "x0": 0, "y0": 0, "x1": 1, "y1": 1 } } });
    let mask = json!({ "parts": [linear] });
    let one = |edit: &dyn Fn(&mut Value)| {
        let mut m = mask.clone();
        edit(&mut m);
        let (code, path) = err(json!([{ "local": { "masks": [mask, m] } }]));
        assert_eq!(code, "E_DOC_INVALID", "{path}");
        path.strip_prefix("local.masks[1].")
            .unwrap_or(&path)
            .to_string()
    };
    let shape = |s: Value| one(&move |m| m["parts"][0]["shape"] = s.clone());
    let stroke = |s: Value| shape(json!({ "brush": { "strokes": [s] } }));
    assert_eq!(one(&|m| m["amount"] = json!(1.1)), "amount");
    assert_eq!(
        one(&|m| m["adjust"] = json!({ "exposure_ev": 3.1 })),
        "adjust.exposure_ev"
    );
    assert_eq!(
        one(&|m| m["adjust"] = json!({ "tint": -101 })),
        "adjust.tint"
    );
    assert_eq!(
        one(&|m| m["range"] = json!({ "luma": [0, 0.5, 0.4, 1] })),
        "range.luma"
    );
    assert_eq!(
        one(&|m| m["range"] = json!({ "colour": { "hue": 361, "width": 1, "soft": 1 } })),
        "range.colour.hue"
    );
    assert_eq!(one(&|m| m["parts"] = json!([])), "parts");
    assert_eq!(one(&|m| m["parts"] = json!(vec![&linear; 7])), "parts");
    assert_eq!(
        one(&|m| m["parts"][0]["op"] = json!("subtract")),
        "parts[0].op"
    );
    assert_eq!(
        shape(json!({ "linear": { "x0": 0, "y0": 0, "x1": 0.000_01, "y1": 0 } })),
        "parts[0].shape.linear"
    );
    assert_eq!(
        shape(json!({ "linear": { "x0": 0, "y0": 2.1, "x1": 1, "y1": 0 } })),
        "parts[0].shape.linear.y0"
    );
    let radial = json!({ "x": 0, "y": 0, "rx": 0, "ry": 1, "angle": 0, "feather": 0 });
    assert_eq!(
        shape(json!({ "radial": radial })),
        "parts[0].shape.radial.rx"
    );
    for model in ["", "A", "a b", &"m".repeat(65)] {
        assert_eq!(
            shape(json!({ "sky": { "model": model } })),
            "parts[0].shape.sky.model"
        );
    }
    for (s, field) in [
        (json!({ "r": 0.3, "soft": 0, "pts": [1, 1] }), "r"),
        (json!({ "r": 0.1, "soft": 2, "pts": [1, 1] }), "soft"),
        (json!({ "r": 0.1, "soft": 0, "pts": [] }), "pts"),
        (json!({ "r": 0.1, "soft": 0, "pts": [1, 1, 1] }), "pts"),
        (json!({ "r": 0.1, "soft": 0, "pts": [1, 4096] }), "pts"),
    ] {
        assert_eq!(
            stroke(s),
            format!("parts[0].shape.brush.strokes[0].{field}")
        );
    }
    // What serde refuses names the list: an unknown field at any depth, a missing one, an unknown shape.
    for s in [
        json!({ "linear": { "x0": 0, "y0": 0, "x1": 1, "y1": 1, "z": 1 } }),
        json!({ "subject": { "model": "m", "raster": "AAAA" } }),
        json!({ "subject": {} }),
        json!("subject"),
        json!({ "polygon": {} }),
    ] {
        assert_eq!(shape(s), "ops.local.masks");
    }
    assert_eq!(one(&|m| m["name"] = json!("Sky")), "ops.local.masks");
    // The counts.
    let masks = |m: Vec<Value>| err(json!([{ "local": { "masks": m } }]));
    let brush = |strokes: usize, points: usize| {
        let s = json!({ "r": 0.1, "soft": 0, "pts": vec![1; points * 2] });
        json!({ "parts": [{ "shape": { "brush": { "strokes": vec![s; strokes] } } }] })
    };
    let many = ("E_DOC_INVALID".to_string(), "local.masks".to_string());
    assert_eq!(masks(vec![mask.clone(); local::MAX_MASKS + 1]), many);
    let half = local::MAX_STROKES / 2;
    assert_eq!(masks(vec![brush(half, 1), brush(half + 1, 1)]), many);
    assert_eq!(
        masks(vec![brush(1, local::MAX_STROKE_POINTS / 2), brush(2, 2001)]),
        many
    );
}

// ---------- S15-E20 ----------

/// A document written before the lasso came, as its bytes were stored.
const BEFORE_LASSO: &str = r#"{"v":3,"ops":[{"local":{"masks":[{"parts":[{"shape":{"linear":{"x0":0.5,"y0":0.0,"x1":0.5,"y1":0.5}}},{"op":"subtract","shape":{"brush":{"strokes":[{"r":0.02,"soft":0.5,"pts":[0,0,4095,4095]}]}}}],"adjust":{"exposure_ev":-1.5}}]}}]}"#;

#[test]
fn s15_e20_a_document_from_before_the_lasso_keeps_its_bytes() {
    assert_eq!(load(BEFORE_LASSO).to_canonical_json(), BEFORE_LASSO);
}

#[test]
fn s15_e20_a_bad_loop_is_refused_by_its_path() {
    let lasso = |pts: Value| {
        let shape = json!({ "lasso": { "loops": [{ "pts": pts }] } });
        json!([{ "local": { "masks": [{ "parts": [{ "shape": shape }] }] } }])
    };
    let doc = |ops: Value| EditDoc::parse(&json!({ "v": 3, "ops": ops }).to_string());
    doc(lasso(json!([0, 0, 4095, 0, 9, 4095]))).unwrap();
    for bad in [
        json!([]),
        json!([0, 0, 9, 9]),
        json!([0, 0, 9, 0, 9, 9, 1]),
        json!([0, 0, 9, 0, 9, 4096]),
    ] {
        let e = doc(lasso(bad)).unwrap_err();
        assert_eq!(
            e.detail()["path"],
            "local.masks[0].parts[0].shape.lasso.loops[0].pts"
        );
    }
    let many = json!({ "parts": [{ "shape": { "lasso": { "loops":
        vec![json!({ "pts": [0, 0, 9, 0, 9, 9] }); local::MAX_STROKES + 1] } } }] });
    assert!(doc(json!([{ "local": { "masks": [many] } }])).is_err());
}

// ---------- S01-A43 ----------

/// Every limit reached at once, with the longest number each field can hold.
fn worst() -> Value {
    // 0.1 + 0.2 and its like: 17 digits, as front ends that do sums write them.
    let long = |scale: f64| -(0.123_456_789_012_345_67 * scale);
    let pos = 0.123_456_789_012_345_67;
    let hues = [
        "red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta",
    ];
    let hsl: serde_json::Map<_, _> = hues
        .iter()
        .map(|h| {
            let v = json!({ "h": long(100.0), "s": long(100.0), "l": long(100.0) });
            (h.to_string(), v)
        })
        .collect();
    let curve: Vec<[f64; 2]> = (0..16)
        .map(|i| match i {
            0 => [0.0, pos],
            15 => [1.0, pos],
            _ => [f64::from(i) / 15.0, pos],
        })
        .collect();
    let spot = json!({ "kind": "clone", "x": pos, "y": pos, "r": pos, "feather": pos, "sx": pos, "sy": pos });
    // The points go into one stroke more than they need, so strokes and points are both at their limit.
    let each = local::MAX_STROKE_POINTS / local::MAX_STROKES;
    let stroke = json!({ "r": 0.1234, "soft": 0.1234, "erase": true, "pts": vec![4095; each * 2] });
    let radial = json!({ "op": "subtract", "invert": true, "shape": { "radial": {
        "x": -0.1234, "y": -0.1234, "rx": 0.1234, "ry": 0.1234, "angle": -123.1234, "feather": 0.1234 } } });
    let adjust = json!({ "exposure_ev": -1.1234, "contrast": -12.1234, "highlights": -12.1234,
        "shadows": -12.1234, "whites": -12.1234, "blacks": -12.1234, "temp": -12.1234, "tint": -12.1234,
        "saturation": -12.1234 });
    let per_mask = local::MAX_STROKES / local::MAX_MASKS;
    let mask = json!({
        "parts": [
            { "invert": true, "shape": { "brush": { "strokes": vec![stroke; per_mask] } } },
            radial, radial, radial, radial, radial,
        ],
        "invert": true, "off": true, "amount": 0.1234,
        "range": { "luma": [0.1234, 0.1234, 0.1234, 0.1234],
                   "colour": { "hue": 123.1234, "width": 123.1234, "soft": 123.1234 } },
        "adjust": adjust
    });
    json!({ "v": 3, "preset": format!("{}@1", "a".repeat(78)), "strength": pos,
        "normalize": { "exposure_target_ev": long(1.0), "auto_wb": "assist", "subject_lift": long(1.0) },
        "ops": [
            { "basic": { "exposure_ev": long(1.0), "temp": long(100.0), "tint": long(100.0),
                "contrast": long(100.0), "skew": long(100.0), "highlights": long(100.0), "shadows": long(100.0),
                "whites": long(100.0), "blacks": long(100.0), "saturation": long(100.0), "vibrance": long(100.0),
                "hsl": hsl, "monochrome": true, "wb_preset": "fluorescent", "wb_pick": [1.0 + pos, 1.0 + pos],
                "split_tone": { "shadow_hue": -long(1000.0), "shadow_sat": long(100.0),
                    "highlight_hue": -long(1000.0), "highlight_sat": long(100.0), "balance": long(100.0),
                    "midtone_hue": -long(1000.0), "midtone_sat": long(100.0) } } },
            { "curve": { "luma": curve, "r": curve, "g": curve, "b": curve } },
            { "detail": { "clarity": long(100.0), "clarity_edge_aware": true, "dehaze": long(100.0),
                "sharpen": { "amount": long(100.0), "radius": 1.0 + pos, "masking": -long(100.0) },
                "nr": { "luma": long(100.0), "color": long(100.0), "detail": -long(100.0) } } },
            { "effects": { "vignette": long(100.0), "fade": long(100.0),
                "grain": { "amount": long(100.0), "size": 1.0 + pos } } },
            { "optics": { "distortion": false, "distortion_amount": long(100.0) } },
            { "geometry": { "rotate": 270, "flip_h": true, "flip_v": true, "straighten": long(100.0),
                "crop": [pos, pos, pos, pos], "vertical": -12.5, "horizontal": -12.5 } },
            { "retouch": { "spots": vec![spot; edit::MAX_SPOTS] } },
            { "local": { "masks": vec![mask; local::MAX_MASKS] } },
        ] })
}

#[test]
fn s01_a43_a_full_document_fits_and_only_v3_gets_the_larger_limit() {
    let d = load(&worst().to_string());
    d.validate().unwrap();
    let len = d.to_canonical_json().len();
    println!("worst case: {len} of {} bytes", edit::MAX_BYTES_V3);
    assert!(len > edit::MAX_BYTES, "the version 2 limit is too small");
    assert!(len <= edit::MAX_BYTES_V3);
    // Masks are full: one more point is refused by the count, not by the size.
    let Some(Op::Local(l)) = d.ops.last() else {
        panic!("local is last")
    };
    let mut more = d.clone();
    let mut l = l.clone();
    let edit::MaskShape::Brush { strokes } = &mut l.masks[0].parts[0].shape else {
        panic!("a brush")
    };
    strokes[0].pts.extend([1, 1]);
    *more.ops.last_mut().unwrap() = Op::Local(l);
    assert_eq!(
        more.validate().unwrap_err().detail()["why"],
        "at most 8000 brush and lasso points"
    );

    // The raw text: 64 KiB for version 2, `MAX_BYTES_V3` for version 3.
    let padded = |v: u32, n: usize| format!(r#"{{"v":{v}}}{}"#, " ".repeat(n - 7));
    let why = |s: &str| EditDoc::parse(s).unwrap_err().detail()["why"].clone();
    load(&padded(2, edit::MAX_BYTES));
    assert_eq!(why(&padded(2, edit::MAX_BYTES + 1)), "over 64 KiB");
    load(&padded(3, edit::MAX_BYTES_V3));
    assert_eq!(why(&padded(3, edit::MAX_BYTES_V3 + 1)), "over 160 KiB");
}

// ---------- S01-A44 ----------

#[test]
fn s01_a44_local_is_the_photos_own() {
    let src = doc_of(&every_mask(), 3);
    let to = EditDoc::default();
    assert!(!Group::PASTE_DEFAULT.contains(&Group::Local));
    assert_eq!(workflow::paste(&to, &src, &Group::PASTE_DEFAULT), to);
    let only = [Group::parse("local").unwrap()];
    assert_eq!(workflow::paste(&to, &src, &only), src);
    assert_eq!(workflow::paste(&src, &to, &only), to);
    assert_eq!(edit::reset_group(&src, Group::Local), to);
    assert_eq!(edit::before_doc(&src), edit::implicit());
    let e = edit::validate_preset_ops(&src.ops).unwrap_err();
    assert_eq!(
        (e.code(), &e.detail()["path"]),
        ("E_DOC_INVALID", &json!("local"))
    );
    // The masks reach the render as they are, whatever the strength. Of the rest, a midtone hue without strength and
    // a strength below 0 draw nothing. Clone and distortion are drawn: strength does not scale them.
    let look = presets::find("true-natural").unwrap().preset;
    for (name, op) in each_new() {
        if ["clone", "distortion_amount"].contains(&name) {
            continue;
        }
        let mut d = doc_of(&op, 3);
        d.strength = Some(0.5);
        let plain = EditDoc {
            strength: Some(0.5),
            ..Default::default()
        };
        let show = |d: &EditDoc| {
            let mut p = edit::resolve(&look, d);
            (std::mem::take(&mut p.local), format!("{p:?}"))
        };
        let (masks, rest) = show(&d);
        assert_eq!(
            (masks.as_slice(), rest),
            (d.masks(), show(&plain).1),
            "{name}"
        );
        assert_eq!(masks.len(), if name == "local" { 3 } else { 0 });
        edit::to_v1(&d).unwrap();
    }
    let mut bent = doc_of(&each_new()[2].1, 3);
    bent.strength = Some(0.5);
    assert_eq!(edit::resolve(&look, &bent).distortion_amount, -20.0);
    let clone = doc_of(&each_new()[3].1, 3);
    assert_eq!(clone.spots()[0].kind, SpotKind::Clone);
}

// ---------- S06-A82 ----------

fn preset_json(schema: u32, split: Value) -> String {
    json!({ "schema": schema, "id": "mid", "name": "Mid", "version": "1.0.0",
        "look": { "ops": [{ "basic": { "contrast": 5.0, "split_tone": split } }] },
        "attribution": { "authors": [{ "name": "A" }] } })
    .to_string()
}

#[test]
fn s06_a82_a_preset_is_schema_3_only_with_a_new_field() {
    let mid = json!({ "midtone_hue": 40.0, "midtone_sat": 20.0 });
    let p = preset::parse(&preset_json(3, mid.clone())).unwrap();
    let text = preset::to_canonical_json(&p);
    assert!(text.starts_with(r#"{"schema":3,"#), "{text}");
    assert_eq!(preset::parse(&preset_json(2, mid)).unwrap(), p);
    // A file and a code carry it; without the field the preset is schema 2 again.
    let file = share::to_file(&p, None).unwrap();
    assert_eq!(share::from_file(&file).unwrap().preset, p);
    assert_eq!(share::from_code(&share::to_code(&p).unwrap()).unwrap(), p);
    let old = preset::parse(&preset_json(3, json!({ "balance": 5.0 }))).unwrap();
    assert!(preset::to_canonical_json(&old).starts_with(r#"{"schema":2,"#));
    assert_ne!(
        preset::fingerprint(&p, None),
        preset::fingerprint(&old, None)
    );
    // Saved from a photo: the photo's own midtones over the preset's.
    let mut d = EditDoc::default();
    d.set("split_tone.midtone_hue", "200").unwrap();
    d.set("split_tone.midtone_sat", "30").unwrap();
    let saved = preset::from_edit(Some(&p), &d, "S", &[Group::Preset, Group::Colour], "Me");
    preset::validate(&saved).unwrap();
    assert_eq!(saved.schema, 3);
    let Op::Basic(b) = &saved.look.ops[0] else {
        panic!("{:?}", saved.look.ops)
    };
    let split = b.split_tone.as_ref().unwrap();
    // The render has the same values: the photo's hue, the two strengths added.
    assert_eq!(edit::resolve(&p, &d).split[2..4], [200.0, 50.0]);
    assert_eq!(
        (split.midtone_hue, split.midtone_sat),
        (Some(200.0), Some(50.0))
    );
    // A preset keeps 0..100; above 3 is newer.
    let e = preset::parse(&preset_json(3, json!({ "midtone_sat": -1 }))).unwrap_err();
    assert_eq!(
        e.detail()["path"],
        "look.ops[0].basic.split_tone.midtone_sat"
    );
    assert_eq!(
        preset::parse(&preset_json(4, json!({}))).unwrap_err(),
        PresetError::Newer { schema: 4 }
    );
}
