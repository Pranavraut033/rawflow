// SPDX-License-Identifier: GPL-3.0-or-later
//! v2 edit document (spec S01 §3.1–3.6): acceptance cases that concern the document only.
//! S01-A11 (preset validation) belongs to the preset loader; the pixel-hash half of S01-A8 and the
//! curve half of S01-A12 need the S02 pipeline and come later.
//! S01-A6 is only half tested here: the pixel half for `curve`, `detail.sharpen`, `detail.nr`,
//! `basic.wb_pick`, `basic.wb_preset`, `geometry.flip_h/flip_v` and `optics.distortion` waits for
//! Phase 2 (S02); Phase 1 does not render those fields, so only the document half (the v1 `Params`
//! and the canonical form) is checked.

mod common;

use rawflow_core::edit::{self, Curve, EditDoc, EditError, Loaded, Op, Optics};
use rawflow_core::look::{self, resolve};
use rawflow_core::presets;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn read(name: &str) -> String {
    std::fs::read_to_string(fixture(name)).unwrap()
}

fn cur(s: &str) -> EditDoc {
    match EditDoc::parse(s).unwrap() {
        Loaded::Current(d) => d,
        Loaded::Newer { .. } => panic!("newer: {s}"),
    }
}

fn code(s: &str) -> &'static str {
    EditDoc::parse(s).unwrap_err().code()
}

/// Resolved v1 `Params` of a document, as a string.
fn params(d: &EditDoc) -> String {
    let (look, v1) = edit::to_v1(d).unwrap();
    format!("{:?}", v1_resolve(&look.preset, &v1))
}

/// The v1 `Params` of a v1 document over a schema-2 preset: the document is read (and migrated) as v2.
fn v1_resolve(preset: &rawflow_core::preset::Preset, v1: &look::EditDoc) -> look::Params {
    let Loaded::Current(d) = EditDoc::parse(&v1.to_json()).unwrap() else {
        panic!("a v1 document is never newer");
    };
    edit::resolve(preset, &d)
}

struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
    /// A value in hundredths between `lo` and `hi`, never 0, as a two-decimal string.
    fn hundredths(&mut self, lo: i64, hi: i64) -> String {
        let mut n = lo + self.below((hi - lo + 1) as u64) as i64;
        if n == 0 {
            n = 1;
        }
        format!("{:.2}", n as f64 / 100.0)
    }
}

const BASIC: [&str; 11] = [
    "exposure_ev",
    "temp",
    "tint",
    "contrast",
    "skew",
    "highlights",
    "shadows",
    "whites",
    "blacks",
    "saturation",
    "vibrance",
];

/// Every numeric field set one by one: (path, lo, hi) in hundredths.
fn num_keys() -> Vec<(String, i64, i64)> {
    let mut k = Vec::new();
    for f in BASIC {
        let (lo, hi) = if f == "exposure_ev" {
            (-300, 300)
        } else {
            (-10000, 10000)
        };
        k.push((format!("basic.{f}"), lo, hi));
    }
    for h in look::HUES {
        for c in ["h", "s", "l"] {
            k.push((format!("basic.hsl.{h}.{c}"), -10000, 10000));
        }
    }
    let more: [(&str, i64, i64); 19] = [
        ("basic.split_tone.shadow_hue", 0, 36000),
        ("basic.split_tone.highlight_hue", 0, 36000),
        ("basic.split_tone.shadow_sat", 0, 10000),
        ("basic.split_tone.highlight_sat", 0, 10000),
        ("basic.split_tone.balance", -10000, 10000),
        ("basic.split_tone.midtone_hue", 0, 36000),
        ("basic.split_tone.midtone_sat", 0, 10000),
        ("optics.distortion_amount", -10000, 10000),
        ("detail.clarity", -10000, 10000),
        ("detail.sharpen.amount", 0, 10000),
        ("detail.sharpen.radius", 50, 300),
        ("detail.sharpen.masking", 0, 10000),
        ("detail.nr.luma", 0, 10000),
        ("detail.nr.color", 0, 10000),
        ("effects.vignette", -10000, 10000),
        ("effects.fade", 0, 10000),
        ("effects.grain.amount", 0, 10000),
        ("effects.grain.size", 50, 400),
        ("geometry.straighten", -4500, 4500),
    ];
    for (p, lo, hi) in more {
        k.push((p.to_string(), lo, hi));
    }
    k
}

// ---------- S01-A3 ----------

#[test]
fn s01_a3_implicit_document() {
    let d = edit::implicit();
    assert_eq!(edit::IMPLICIT_PRESET, "true-natural@1.0.0");
    assert_eq!(
        d.to_canonical_json(),
        r#"{"v":2,"preset":"true-natural@1.0.0"}"#
    );
    assert_eq!(cur(&d.to_canonical_json()), d);
    let (look, _) = edit::to_v1(&d).unwrap();
    // The installed version is the rewritten built-in's; the reference's version is informational (S06-A9).
    assert_eq!(look.preset.key(), "true-natural@1.0.1");

    // A different version than the installed one still finds the preset; an id that is not installed is missing.
    let mut other = d.clone();
    other.preset = Some("true-natural@9.9.9".into());
    assert_eq!(
        edit::to_v1(&other).unwrap().0.preset.key(),
        "true-natural@1.0.1"
    );
    other.preset = Some("no-such-look@1".into());
    let e = edit::to_v1(&other).unwrap_err();
    assert_eq!(e.code(), "E_PRESET_MISSING");
    assert_eq!(
        e.to_string(),
        "Preset no-such-look@1 is not installed. Shown without it."
    );
    assert_eq!(e.detail()["ref"], "no-such-look@1");
}

// ---------- S01-A4 ----------

#[test]
fn s01_a4_invalid_documents() {
    let curve = |pts: &str| format!(r#"{{"v":2,"ops":[{{"curve":{{"luma":{pts}}}}}]}}"#);
    let pts17: Vec<String> = (0..17)
        .map(|i| format!("[{},0.5]", f64::from(i) / 16.0))
        .collect();
    let pts16: Vec<String> = (0..16)
        .map(|i| format!("[{},0.5]", f64::from(i) / 15.0))
        .collect();
    let big = format!(r#"{{"v":2,"ops":[]}}{}"#, " ".repeat(70_000));
    let bad = [
        r#"{"v":2,"ops":[{"basic":{"temp":1}},{"basic":{"tint":2}}]}"#.to_string(),
        r#"{"v":2,"ops":[{"heal":{}}]}"#.to_string(),
        r#"{"v":2,"ops":[{"mask":{}}]}"#.to_string(),
        r#"{"v":2,"ops":[{"basic":{"temp":1},"geometry":{}}]}"#.to_string(),
        big,
        r#"{"v":2,"preset":"Bad Ref"}"#.to_string(),
        r#"{"v":2,"preset":"my_look@1"}"#.to_string(),
        r#"{"v":2,"preset":"x@../../a"}"#.to_string(),
        r#"{"v":2,"preset":"x@1 2"}"#.to_string(),
        r#"{"v":2,"preset":"no-version@"}"#.to_string(),
        format!(r#"{{"v":2,"preset":"{}@1"}}"#, "a".repeat(80)),
        curve("[[0,0]]"),
        curve(&format!("[{}]", pts17.join(","))),
        curve("[[0,0],[0.5,0.5],[0.5,0.6],[1,1]]"),
        curve("[[0,0],[0.5,0.5],[0.5005,0.5],[1,1]]"),
        curve("[[0.1,0],[1,1]]"),
        curve("[[0,0],[0.9,1]]"),
        r#"{"v":2,"ops":[{"geometry":{"crop":[0.5,0,0.6,1]}}]}"#.to_string(),
        r#"{"v":2,"ops":[{"geometry":{"rotate":45}}]}"#.to_string(),
    ];
    for s in &bad {
        assert_eq!(code(s), "E_DOC_INVALID", "{}", &s[..s.len().min(120)]);
    }
    // The limits themselves are accepted.
    for ok in [
        curve(&format!("[{}]", pts16.join(","))),
        curve("[[0,0],[0.0009765625,0.1],[1,1]]"),
        format!(r#"{{"v":2,"preset":"{}@1"}}"#, "a".repeat(78)),
    ] {
        cur(&ok);
    }
}

// ---------- S01-A5 ----------

#[test]
fn s01_a5_op_order_does_not_matter() {
    let ops = [
        r#"{"basic":{"temp":10,"hsl":{"red":{"h":5}}}}"#,
        r#"{"curve":{"luma":[[0,0],[0.5,0.6],[1,1]]}}"#,
        r#"{"detail":{"clarity":5}}"#,
        r#"{"effects":{"vignette":-10}}"#,
        r#"{"optics":{"distortion":false}}"#,
        r#"{"geometry":{"rotate":90}}"#,
    ];
    let doc = |o: &[&str]| format!(r#"{{"v":2,"ops":[{}]}}"#, o.join(","));
    let a = cur(&doc(&ops));
    let mut rev = ops;
    rev.reverse();
    let b = cur(&doc(&rev));
    assert_eq!(a.to_canonical_json(), b.to_canonical_json());
    assert_eq!(params(&a), params(&b));
    let s = a.to_canonical_json();
    let pos: Vec<usize> = ["basic", "curve", "detail", "effects", "optics", "geometry"]
        .iter()
        .map(|k| s.find(&format!("{{\"{k}\":")).unwrap())
        .collect();
    assert!(pos.windows(2).all(|w| w[0] < w[1]), "{s}");
}

// ---------- S01-A6 ----------

#[test]
fn s01_a6_neutral_values_change_nothing() {
    let base = params(&EditDoc::default());
    let mut neutral: Vec<(String, &str)> = Vec::new();
    for f in BASIC {
        neutral.push((format!("basic.{f}"), "0"));
    }
    for h in look::HUES {
        for c in ["h", "s", "l"] {
            neutral.push((format!("basic.hsl.{h}.{c}"), "0"));
        }
    }
    for (k, v) in [
        ("basic.split_tone.shadow_hue", "0"),
        ("basic.split_tone.shadow_hue", "200"), // any hue while the saturation is 0
        ("basic.split_tone.highlight_hue", "200"),
        ("basic.split_tone.midtone_hue", "200"),
        ("basic.split_tone.midtone_sat", "0"),
        ("basic.split_tone.shadow_sat", "0"),
        ("basic.split_tone.highlight_sat", "0"),
        ("basic.split_tone.balance", "0"),
        ("basic.monochrome", "false"),
        ("basic.wb_preset", "as_shot"),
        ("basic.wb_pick", "1,1"),
        ("curve.luma", "0,0;1,1"),
        ("curve.r", "0,0;1,1"),
        ("curve.g", "0,0;1,1"),
        ("curve.b", "0,0;1,1"),
        ("detail.clarity", "0"),
        ("detail.sharpen.amount", "0"),
        ("detail.sharpen.radius", "1"),
        ("detail.sharpen.masking", "40"), // any while the amount is 0
        ("detail.nr.luma", "0"),
        ("detail.nr.color", "0"),
        ("effects.vignette", "0"),
        ("effects.fade", "0"),
        ("effects.grain.amount", "0"),
        // effects.grain.size: v1 `resolve` copies a photo size into `Params` even at amount 0
        // (the pixels do not change), so its debug string differs; checked at its absent default.
        ("optics.distortion", "true"),
        ("optics.distortion_amount", "0"),
        ("geometry.rotate", "0"),
        ("geometry.flip_h", "false"),
        ("geometry.flip_v", "false"),
        ("geometry.straighten", "0"),
        ("geometry.crop", "0,0,1,1"),
    ] {
        neutral.push((k.to_string(), v));
    }
    for (k, v) in &neutral {
        let mut d = EditDoc::default();
        d.set(k, v).unwrap();
        assert_eq!(params(&d), base, "{k}={v}");
    }
    // NOTE: for curve, sharpen, nr, wb_pick, wb_preset, flips and distortion the loop above proves
    // only that Phase 1 drops them; their pixel half of A6 waits for Phase 2 (S02).
    // Absent grain.size is the default.
    let mut d = EditDoc::default();
    d.set("effects.grain.amount", "0").unwrap();
    assert_eq!(params(&d), base);

    // Every field at its default is left out of the canonical form, except the explicit ones.
    let kept = [
        "detail.sharpen.radius",
        "detail.sharpen.masking",
        "basic.split_tone.shadow_hue",
        "basic.split_tone.midtone_hue",
        "basic.split_tone.highlight_hue",
    ];
    // radius 1 and masking 40 are explicit values and kept; the hues are kept unless 0.
    for (k, v) in &neutral {
        if kept.contains(&k.as_str()) && *v != "0" {
            continue;
        }
        let mut d = EditDoc::default();
        d.set(k, v).unwrap();
        assert_eq!(d.to_canonical_json(), r#"{"v":2}"#, "{k}={v}");
    }
}

// ---------- S01-A7 ----------

#[test]
fn s01_a7_p1_flat_and_empty_parse_to_v2() {
    let d = cur(&read("edit-p1-flat.json"));
    assert_eq!(d.v, 2);
    assert_eq!(d.ops.len(), 1);
    match &d.ops[0] {
        Op::Basic(b) => assert_eq!(b.exposure_ev, Some(0.3)),
        o => panic!("{o:?}"),
    }
    assert_eq!(
        d.to_canonical_json(),
        r#"{"v":2,"ops":[{"basic":{"exposure_ev":0.3}}]}"#
    );
    let e = cur(&read("edit-empty.json"));
    assert_eq!(e, EditDoc::default());
    assert_eq!(e.to_canonical_json(), r#"{"v":2}"#);
}

// ---------- S01-A8 ----------

#[test]
fn s01_a8_v1_full_document_migrates() {
    let text = read("edit-v1-full.json");
    let d = cur(&text);
    assert_eq!(d.v, 2);
    // clarity -> detail, fade/vignette/grain -> effects, the rest unchanged.
    let kinds: Vec<&str> = d
        .ops
        .iter()
        .map(|o| match o {
            Op::Basic(b) => {
                assert_eq!(b.exposure_ev, Some(0.5));
                "basic"
            }
            Op::Detail(x) => {
                assert_eq!(x.clarity, Some(30.0));
                "detail"
            }
            Op::Effects(x) => {
                assert_eq!(x.fade, Some(15.0));
                assert_eq!(x.vignette, Some(-25.0));
                assert_eq!(x.grain.as_ref().and_then(|g| g.size), Some(2.0));
                "effects"
            }
            Op::Geometry(g) => {
                assert_eq!(g.rotate, Some(90));
                assert_eq!(g.crop, Some([0.1, 0.1, 0.8, 0.8]));
                "geometry"
            }
            o => panic!("{o:?}"),
        })
        .collect();
    assert_eq!(kinds, ["basic", "detail", "effects", "geometry"]);
    assert_eq!(d.strength, Some(0.8));

    let look = presets::load_checked(&fixture("preset-grain-split.json"), &[]).unwrap();
    let (_, v1) = edit::to_v1(&d).unwrap();
    let original = look::EditDoc::from_json(&text).unwrap();
    assert_eq!(
        format!("{:?}", v1_resolve(&look.preset, &v1)),
        format!("{:?}", v1_resolve(&look.preset, &original))
    );
    let s = d.to_canonical_json();
    assert_eq!(cur(&s).to_canonical_json(), s);
}

// ---------- S01-A9 ----------

#[test]
fn s01_a9_newer_document_is_kept_byte_for_byte() {
    let raw = "{\"v\":4, \"ops\":[{\"future\":{}}]}\n";
    match EditDoc::parse(raw).unwrap() {
        Loaded::Newer { v, raw: kept } => {
            assert_eq!(v, 4);
            assert_eq!(kept, raw);
        }
        l => panic!("{l:?}"),
    }
    assert!(matches!(
        EditDoc::parse(r#"{"v":99999999999}"#).unwrap(),
        Loaded::Newer { v: 99999999999, .. }
    ));
    let e = EditError::DocNewer { v: 4 };
    assert_eq!(e.code(), "E_DOC_NEWER");
    assert_eq!(e.detail()["v"], 4);
    assert_eq!(
        e.to_string(),
        "Edited in a newer rawflow. Update rawflow to edit or export this photo."
    );
}

// ---------- S01-A10 ----------

#[test]
fn s01_a10_bad_version_and_unknown_fields() {
    for v in [
        "0", "-1", "2.5", "\"2\"", "null", "true", "[]", "2.0", "1.5",
    ] {
        let s = format!(r#"{{"v":{v}}}"#);
        let e = EditDoc::parse(&s).unwrap_err();
        assert_eq!(e.code(), "E_DOC_INVALID", "{s}");
        assert_eq!(e.detail()["path"], "v", "{s}");
    }
    let e = EditDoc::parse(r#"{"v":2,"bogus":1}"#).unwrap_err();
    assert_eq!(e.code(), "E_DOC_INVALID");
    assert_eq!(e.detail()["path"], "bogus");
    let e = EditDoc::parse(r#"{"v":2,"ops":[{"basic":{"vibrancy":1}}]}"#).unwrap_err();
    assert_eq!(e.code(), "E_DOC_INVALID");
    assert_eq!(e.detail()["path"], "ops.basic.vibrancy");
    assert_eq!(e.detail()["why"], "unknown field");
    for (s, path, why) in [
        (
            r#"{"v":2,"ops":[{"basic":{"tempp":1}}]}"#,
            "ops.basic.tempp",
            "unknown field",
        ),
        (
            r#"{"v":2,"ops":[{"basic":{"temp":"x"}}]}"#,
            "ops.basic.temp",
            "wrong type",
        ),
        (
            r#"{"v":2,"ops":[{"basic":{"hsl":{"red":{"h":"x"}}}}]}"#,
            "ops.basic.hsl.red.h",
            "wrong type",
        ),
        (r#"{"v":2,"ops":[{"heal":{}}]}"#, "ops.heal", "unknown op"),
        (r#"{"v":2,"strength":"x"}"#, "strength", "wrong type"),
    ] {
        let e = EditDoc::parse(s).unwrap_err();
        assert_eq!(e.code(), "E_DOC_INVALID", "{s}");
        assert_eq!(e.detail()["path"], path, "{s}");
        assert_eq!(e.detail()["why"], why, "{s}");
    }
    assert_eq!(code(r#"{"v":1,"ops":[{"curve":{}}]}"#), "E_DOC_INVALID");
    assert_eq!(code(r#"{"bogus":1}"#), "E_DOC_INVALID");
    // Not JSON, or not an object.
    for s in ["not json", "", "[1]", "3", "null", r#""v""#] {
        assert_eq!(code(s), "E_DOC_PARSE", "{s:?}");
    }
    // v1 values are validated by the v2 rules.
    assert_eq!(code(r#"{"exposure_ev":99}"#), "E_DOC_RANGE");
    assert_eq!(code(r#"{"v":2,"strength":2}"#), "E_DOC_RANGE");
    assert_eq!(
        EditDoc::parse(r#"{"v":2,"strength":2}"#)
            .unwrap_err()
            .to_string(),
        "strength must be between 0 and 1.5."
    );
}

#[test]
fn s01_a10_error_codes_texts_and_details() {
    let s = || "x".to_string();
    let all = [
        (EditError::LibraryNewer { version: 2 }, "E_LIBRARY_NEWER"),
        (EditError::LibraryIo { cause: s() }, "E_LIBRARY_IO"),
        (EditError::LibraryBusy, "E_LIBRARY_BUSY"),
        (EditError::DocNewer { v: 3 }, "E_DOC_NEWER"),
        (EditError::DocParse, "E_DOC_PARSE"),
        (EditError::PresetMissing { r#ref: s() }, "E_PRESET_MISSING"),
        (
            EditError::DocInvalid {
                path: s(),
                why: s(),
            },
            "E_DOC_INVALID",
        ),
        (
            EditError::DocRange {
                path: s(),
                value: 1.0,
                lo: 0.0,
                hi: 1.0,
            },
            "E_DOC_RANGE",
        ),
        (
            EditError::Arg {
                name: s(),
                why: s(),
            },
            "E_ARG",
        ),
        (EditError::HistoryUnknown { seq: 4 }, "E_HISTORY_UNKNOWN"),
        (EditError::PhotoUnknown { hash: s() }, "E_PHOTO_UNKNOWN"),
        (
            EditError::MigrateRow {
                source: s(),
                id: s(),
                why: s(),
            },
            "E_MIGRATE_ROW",
        ),
        (EditError::FolderMissing { path: s() }, "E_FOLDER_MISSING"),
        (EditError::FolderDenied { path: s() }, "E_FOLDER_DENIED"),
        (
            EditError::FolderNested {
                path: s(),
                parent: "/a/Photos".into(),
            },
            "E_FOLDER_NESTED",
        ),
        (
            EditError::FileUnreadable {
                path: "/a/b.ARW".into(),
                cause: s(),
            },
            "E_FILE_UNREADABLE",
        ),
        (
            EditError::FormatUnsupported {
                path: "/a/b.xyz".into(),
            },
            "E_FORMAT_UNSUPPORTED",
        ),
        (EditError::BatchStale, "E_BATCH_STALE"),
    ];
    for (e, c) in &all {
        assert_eq!(e.code(), *c);
        assert!(e.detail().is_object(), "{c}");
        assert!(!e.to_string().is_empty(), "{c}");
    }
    assert_eq!(EditError::LibraryBusy.detail(), serde_json::json!({}));
    let range = EditError::DocRange {
        path: "basic.temp".into(),
        value: 101.0,
        lo: -100.0,
        hi: 100.0,
    };
    assert_eq!(
        range.detail(),
        serde_json::json!({"path":"basic.temp","value":101.0,"lo":-100.0,"hi":100.0})
    );
    assert_eq!(
        range.to_string(),
        "basic.temp must be between -100 and 100."
    );
    assert_eq!(
        all[14].0.to_string(),
        "This folder is already in the library, inside Photos."
    );
    assert_eq!(all[15].0.to_string(), "b.ARW could not be opened: x.");
    assert_eq!(
        all[16].0.to_string(),
        "b.xyz is not a supported photo format."
    );
    assert_eq!(all[17].0.to_string(), "Changed since; not undone.");
    let _: &dyn std::error::Error = &all[0].0;
}

// ---------- S01-A12 (the parts v1 can render) ----------

#[test]
fn s01_a12_strength_per_field() {
    let p: look::Preset = serde_json::from_str(
        r#"{"schema":1,"id":"t","name":"T","version":"1","adjust":{"contrast":40},
            "attribution":{"authors":[{"name":"x"}],"license":"CC0-1.0","verified":true}}"#,
    )
    .unwrap();
    let d = cur(r#"{"v":2,"strength":0.5,"ops":[{"basic":{"contrast":10}}]}"#);
    assert_eq!(resolve(&p, &edit::to_v1(&d).unwrap().1).contrast, 30.0);

    let look = presets::load_checked(&fixture("preset-grain-split.json"), &[]).unwrap();
    let go = |s: &str| {
        let d = cur(s);
        v1_resolve(&look.preset, &edit::to_v1(&d).unwrap().1)
    };
    // Photo grain.size with no amount over a preset with grain: the photo's size, the preset's amount.
    let r = go(r#"{"v":2,"ops":[{"effects":{"grain":{"size":2}}}]}"#);
    assert_eq!((r.grain_size, r.grain_amount), (2.0, 30.0));
    // Photo hue with its _sat 0: the preset's hue; with a _sat: the photo's.
    let r = go(r#"{"v":2,"ops":[{"basic":{"split_tone":{"shadow_hue":100}}}]}"#);
    assert_eq!(r.split[0], 200.0);
    let r = go(r#"{"v":2,"ops":[{"basic":{"split_tone":{"shadow_hue":100,"shadow_sat":10}}}]}"#);
    assert_eq!(r.split[0], 100.0);
}

// ---------- S01-A28 ----------

#[test]
fn s01_a28_canonical_json_property() {
    let keys = num_keys();
    let mut rng = Lcg(0x5eed);
    for round in 0..400 {
        let mut d = EditDoc::default();
        let put = |d: &mut EditDoc, k: &str, v: &str| d.set(k, v).unwrap();
        if rng.below(2) == 0 {
            let p = ["true-natural@1.0.0", "my-look@2"][rng.below(2) as usize];
            put(&mut d, "preset", p);
        }
        if rng.below(2) == 0 {
            let mut n = rng.below(151);
            if n == 100 {
                n = 101;
            }
            put(&mut d, "strength", &format!("{:.2}", n as f64 / 100.0));
        }
        if rng.below(3) == 0 {
            let v = rng.hundredths(-200, 200);
            put(&mut d, "normalize.exposure_target_ev", &v);
        }
        if rng.below(3) == 0 {
            let v = rng.hundredths(1, 150);
            put(&mut d, "normalize.subject_lift", &v);
        }
        if rng.below(2) == 0 {
            let w = ["off", "assist", "full"][rng.below(3) as usize];
            put(&mut d, "normalize.auto_wb", w);
        }
        for (k, lo, hi) in &keys {
            if rng.below(4) == 0 {
                let v = rng.hundredths(*lo, *hi);
                put(&mut d, k, &v);
            }
        }
        if rng.below(3) == 0 {
            put(&mut d, "basic.monochrome", "true");
        }
        if rng.below(3) == 0 {
            let w = [
                "daylight",
                "cloudy",
                "shade",
                "tungsten",
                "fluorescent",
                "flash",
            ][rng.below(6) as usize];
            put(&mut d, "basic.wb_preset", w);
        }
        if rng.below(3) == 0 {
            let (r, b) = (rng.hundredths(25, 99), rng.hundredths(25, 400));
            put(&mut d, "basic.wb_pick", &format!("{r},{b}"));
        }
        for c in ["luma", "r", "g", "b"] {
            if rng.below(4) == 0 {
                let (x, y) = (rng.hundredths(10, 90), rng.hundredths(5, 95));
                put(&mut d, &format!("curve.{c}"), &format!("0,0;{x},{y};1,1"));
            }
        }
        if rng.below(3) == 0 {
            put(&mut d, "optics.distortion", "false");
        }
        if rng.below(3) == 0 {
            put(
                &mut d,
                "geometry.rotate",
                ["90", "180", "270"][rng.below(3) as usize],
            );
        }
        for f in ["geometry.flip_h", "geometry.flip_v"] {
            if rng.below(4) == 0 {
                put(&mut d, f, "true");
            }
        }
        if rng.below(3) == 0 {
            let (x, w) = (rng.below(40), 5 + rng.below(50));
            let (y, h) = (rng.below(40), 5 + rng.below(50));
            let c = |n: u64| format!("{:.2}", n as f64 / 100.0);
            put(
                &mut d,
                "geometry.crop",
                &format!("{},{},{},{}", c(x), c(y), c(w), c(h)),
            );
        }

        let s = d.to_canonical_json();
        let p = cur(&s);
        assert_eq!(p, d, "round {round}: {s}");
        assert_eq!(p.to_canonical_json(), s, "round {round}");

        // Equal edits give equal bytes: other op order, explicit defaults, an empty op.
        let mut e = d.clone();
        e.ops.reverse();
        if !e.ops.iter().any(|o| matches!(o, Op::Optics(_))) {
            e.ops.push(Op::Optics(Optics {
                distortion: Some(true),
                ..Default::default()
            }));
        }
        if !e.ops.iter().any(|o| matches!(o, Op::Curve(_))) {
            e.ops.push(Op::Curve(Curve::default()));
        }
        e.strength = e.strength.or(Some(1.0));
        assert_eq!(e.to_canonical_json(), s, "round {round}");
    }
}

#[test]
fn s01_a28_explicit_values_survive() {
    let mut d = EditDoc::default();
    d.set("detail.sharpen.radius", "1.0").unwrap();
    d.set("normalize.auto_wb", "assist").unwrap();
    d.set("effects.grain.size", "1").unwrap();
    d.set("detail.sharpen.masking", "0").unwrap();
    let s = d.to_canonical_json();
    for want in [
        r#""radius":1.0"#,
        r#""auto_wb":"assist""#,
        r#""size":1.0"#,
        r#""masking":0.0"#,
    ] {
        assert!(s.contains(want), "{want} not in {s}");
    }
    assert_eq!(cur(&s), d);
    // Defaults are omitted: an op with only defaults, strength 1, an empty normalize.
    let e = cur(
        r#"{"v":2,"strength":1,"normalize":{"exposure_target_ev":0},"ops":[{"basic":{"temp":0,"hsl":{"red":{"h":0}}}},{"geometry":{"crop":[0,0,1,1],"rotate":0}}]}"#,
    );
    assert_eq!(e.to_canonical_json(), r#"{"v":2}"#);
}

#[test]
fn s01_a28_non_finite_and_out_of_range_give_e_doc_range() {
    let mut keys = num_keys();
    keys.push(("strength".into(), 0, 150));
    keys.push(("normalize.exposure_target_ev".into(), -200, 200));
    keys.push(("normalize.subject_lift".into(), 0, 150));
    for (k, _, _) in &keys {
        let mut d = EditDoc::default();
        d.set(k, "0.5").ok();
        let before = d.clone();
        for v in ["NaN", "inf", "-inf", "1000000", "-1000000"] {
            let e = d.set(k, v).unwrap_err();
            assert_eq!(e.code(), "E_DOC_RANGE", "{k}={v}");
            assert_eq!(e.detail()["path"], k.as_str());
            assert_eq!(d, before, "a failed set changes nothing");
        }
    }
    // Typed documents (public fields): NaN cannot be written in JSON.
    let mut docs = Vec::new();
    for f in [f64::NAN, f64::INFINITY, 1e9] {
        let with = |op: Op| EditDoc {
            ops: vec![op],
            ..Default::default()
        };
        docs.push(EditDoc {
            strength: Some(f),
            ..Default::default()
        });
        docs.push(with(Op::Geometry(edit::Geometry {
            crop: Some([0.0, 0.0, f, 1.0]),
            ..Default::default()
        })));
        docs.push(with(Op::Basic(edit::Basic {
            wb_pick: Some([1.0, f]),
            ..Default::default()
        })));
        docs.push(with(Op::Basic(edit::Basic {
            temp: Some(f),
            ..Default::default()
        })));
        docs.push(with(Op::Curve(Curve {
            luma: Some(vec![[0.0, 0.0], [0.5, f], [1.0, 1.0]]),
            ..Default::default()
        })));
    }
    for d in &docs {
        assert_eq!(d.validate().unwrap_err().code(), "E_DOC_RANGE", "{d:?}");
        assert_eq!(edit::to_v1(d).unwrap_err().code(), "E_DOC_RANGE");
    }
}

// ---------- S01-A33 and every v1 bare key of `set` ----------

#[test]
fn s01_a33_every_v1_bare_key_maps_to_its_v2_path() {
    let mut keys: Vec<(String, String, &str)> = Vec::new();
    for f in BASIC {
        let v = if f == "exposure_ev" { "0.3" } else { "10" };
        keys.push((f.into(), format!("basic.{f}"), v));
    }
    for h in look::HUES {
        for c in ["h", "s", "l"] {
            keys.push((format!("hsl.{h}.{c}"), format!("basic.hsl.{h}.{c}"), "-15"));
        }
    }
    for (k, v) in [
        ("shadow_hue", "200"),
        ("shadow_sat", "30"),
        ("highlight_hue", "40"),
        ("highlight_sat", "25"),
        ("balance", "-20"),
    ] {
        keys.push((
            format!("split_tone.{k}"),
            format!("basic.split_tone.{k}"),
            v,
        ));
    }
    for (bare, full, v) in [
        ("monochrome", "basic.monochrome", "true"),
        ("clarity", "detail.clarity", "30"),
        ("fade", "effects.fade", "15"),
        ("vignette", "effects.vignette", "-25"),
        ("grain.amount", "effects.grain.amount", "40"),
        ("grain.size", "effects.grain.size", "2"),
        ("rotate", "geometry.rotate", "90"),
        ("straighten", "geometry.straighten", "3.5"),
        ("crop", "geometry.crop", "0.1,0.1,0.8,0.8"),
        ("strength", "strength", "0.8"),
        ("auto_wb", "normalize.auto_wb", "full"),
        ("subject_lift", "normalize.subject_lift", "0.5"),
    ] {
        keys.push((bare.into(), full.into(), v));
    }
    assert_eq!(keys.len(), 11 + 24 + 5 + 12);
    for (bare, full, v) in &keys {
        let mut a = EditDoc::default();
        a.set(bare, v).unwrap();
        let mut b = EditDoc::default();
        b.set(full, v).unwrap();
        assert_eq!(a, b, "{bare} vs {full}");
        assert_ne!(
            a.to_canonical_json(),
            r#"{"v":2}"#,
            "{bare}={v} is not a default"
        );
        assert_eq!(cur(&a.to_canonical_json()), a, "{bare}");
        // And the v1 renderer sees it (a hue alone, with no saturation, and a strength with no preset change nothing).
        if !bare.ends_with("_hue") && bare != "strength" {
            assert_ne!(params(&a), params(&EditDoc::default()), "{bare}");
        }
    }
    // All keys together, in one document.
    let mut all = EditDoc::default();
    for (bare, _, v) in &keys {
        all.set(bare, v).unwrap();
    }
    assert_eq!(cur(&all.to_canonical_json()), all);

    let mut d = EditDoc::default();
    d.set("clarity", "10").unwrap();
    assert!(matches!(&d.ops[..], [Op::Detail(x)] if x.clarity == Some(10.0)));
    d.set("basic.temp", "5").unwrap();
    d.set("curve.luma", "0,0;0.5,0.6;1,1").unwrap();
    d.set("basic.wb_pick", "1.5,0.8").unwrap();
    d.set("preset", "true-natural@1.0.0").unwrap();
    let before = d.clone();
    for (k, v) in [
        ("vibrancy", "1"),
        ("basic.temp", "warm"),
        ("basic.hsl.teal.s", "1"),
        ("hsl.teal.s", "1"),
        ("basic.monochrome", "1"),
        ("basic.temp", "true"),
        ("geometry.rotate", "-90"),
        ("geometry.rotate", "90.5"),
        ("geometry.crop", "0.1,0.1,0.8"),
        ("curve.luma", "0,0;1"),
        ("normalize.auto_wb", "max"),
        ("basic.wb_preset", "moon"),
        ("", "1"),
        ("heal.x", "1"),
    ] {
        let e = d.set(k, v).unwrap_err();
        assert_eq!(e.code(), "E_ARG", "{k}={v}");
        assert_eq!(e.detail()["name"], k);
        assert_eq!(d, before);
    }
    assert_eq!(
        d.set("rotate", "-90").unwrap_err().detail()["why"],
        "must be 0, 90, 180 or 270"
    );
    // Valid text, invalid value: the document's own rules answer.
    for (k, v, c) in [
        ("basic.temp", "101", "E_DOC_RANGE"),
        ("rotate", "45", "E_DOC_INVALID"),
        ("crop", "0.5,0,0.6,1", "E_DOC_INVALID"),
        ("crop", "0,0,0.01,1", "E_DOC_RANGE"),
        ("curve.luma", "0,0;0.5,0.6;0.5,0.7;1,1", "E_DOC_INVALID"),
        ("preset", "Bad Ref", "E_DOC_INVALID"),
        ("basic.wb_pick", "5,1", "E_DOC_RANGE"),
    ] {
        assert_eq!(d.set(k, v).unwrap_err().code(), c, "{k}={v}");
        assert_eq!(d, before);
    }
}

// ---------- the library: history, revisions, state, open errors (S01 §3.4, §3.5, §4) ----------

use rawflow_core::export::{self, ExportSettings};
use rawflow_core::library::{Counts, Flag, HistoryEntry, ItemKey, Library, Origin, StateDoc};

/// A library under `<root>/data/library` (v1 indexes would sit in `<root>/data`) with an added
/// `<root>/photos` folder.
struct Rig {
    lib: Library,
    root: PathBuf,
}

fn rig(tag: &str) -> Rig {
    let root = common::tmp_dir(tag).canonicalize().unwrap();
    let lib = Library::open_in(&root.join("data/library"), &root.join("cache")).unwrap();
    std::fs::create_dir_all(root.join("photos")).unwrap();
    lib.add_folder(&root.join("photos")).unwrap();
    Rig { lib, root }
}

fn lib_jpeg(path: &Path, seed: u8) {
    let img = image::RgbImage::from_fn(8, 8, |x, y| {
        let s = seed.wrapping_mul(53);
        image::Rgb([
            s.wrapping_add((x as u8).wrapping_mul(7)),
            (y as u8).wrapping_mul(5) ^ s,
            s.wrapping_mul(3),
        ])
    });
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    img.save_with_format(path, image::ImageFormat::Jpeg)
        .unwrap();
}

impl Rig {
    fn db(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("data/library/library.db")).unwrap()
    }

    /// A new JPEG in the folder, hashed.
    fn photo(&self, name: &str, seed: u8) -> String {
        let p = self.root.join("photos").join(name);
        lib_jpeg(&p, seed);
        self.lib.ensure_hashed(&p).unwrap()
    }

    fn history(&self, h: &str) -> Vec<HistoryEntry> {
        self.lib.history(h).unwrap()
    }

    fn revs(&self, h: &str) -> (u64, u64, u64) {
        let s = self.lib.state(h).unwrap();
        (s.rev_edit, s.rev_rating, s.rev_flag)
    }

    /// The current document as canonical JSON.
    fn current(&self, h: &str) -> String {
        match self.lib.state(h).unwrap().document {
            StateDoc::Current(d) => d.to_canonical_json(),
            other => panic!("not a current document: {other:?}"),
        }
    }

    fn set_stored(&self, h: &str, text: &str) {
        self.db()
            .execute("UPDATE state SET doc_json = ?2 WHERE hash = ?1", [h, text])
            .unwrap();
    }
}

fn ev(x: f64) -> EditDoc {
    let mut d = EditDoc::default();
    d.set("exposure_ev", &x.to_string()).unwrap();
    d
}

fn canon_ev(x: f64) -> String {
    ev(x).to_canonical_json()
}

fn seqs(h: &[HistoryEntry]) -> Vec<u64> {
    h.iter().map(|e| e.seq).collect()
}

fn unpinned_seqs(h: &[HistoryEntry]) -> Vec<u64> {
    h.iter().filter(|e| !e.pinned).map(|e| e.seq).collect()
}

fn origins(h: &[HistoryEntry]) -> Vec<&str> {
    h.iter().map(|e| e.origin.as_str()).collect()
}

fn implicit_json() -> String {
    edit::implicit().to_canonical_json()
}

fn err_code<T: std::fmt::Debug>(r: Result<T, EditError>) -> &'static str {
    r.unwrap_err().code()
}

#[test]
fn s01_a1_equal_bytes_are_one_photo() {
    let r = rig("a1");
    let a = r.root.join("photos/a.jpg");
    let b = r.root.join("photos/copy/b.jpg");
    lib_jpeg(&a, 1);
    std::fs::create_dir_all(b.parent().unwrap()).unwrap();
    std::fs::copy(&a, &b).unwrap();
    let ha = r.lib.ensure_hashed(&a).unwrap();
    let hb = r.lib.ensure_hashed(&b).unwrap();
    assert_eq!(ha, hb);
    let rows: i64 = r
        .db()
        .query_row("SELECT COUNT(*) FROM state", [], |x| x.get(0))
        .unwrap();
    assert_eq!(rows, 1, "one state row");
    assert!(r.lib.commit(&hb, &ev(0.3), Origin::Edit, None).unwrap());
    for h in [&ha, &hb] {
        assert_eq!(r.current(h), canon_ev(0.3));
        assert_eq!(r.lib.state(h).unwrap().paths.len(), 2);
    }
}

#[test]
fn s01_a2_rating_is_outside_the_edit_history() {
    let r = rig("a2");
    let h = r.photo("a.jpg", 1);
    r.lib.commit(&h, &ev(0.3), Origin::Edit, None).unwrap();
    assert_eq!(r.revs(&h), (1, 0, 0));
    r.lib.set_rating(&h, 4).unwrap();
    assert_eq!(
        r.revs(&h),
        (1, 1, 0),
        "rev_rating rose by 1, rev_edit did not"
    );
    assert!(r.lib.undo(&h).unwrap());
    let st = r.lib.state(&h).unwrap();
    assert_eq!(st.rating, 4, "undo leaves the rating");
    assert_eq!((st.rev_edit, st.rev_rating), (2, 1));
    // the current value, and a rating out of range, write nothing
    let (revs, entries) = (r.revs(&h), r.history(&h).len());
    r.lib.set_rating(&h, 4).unwrap();
    assert_eq!(err_code(r.lib.set_rating(&h, 6)), "E_ARG");
    assert_eq!((r.revs(&h), r.history(&h).len()), (revs, entries));
    assert_eq!(r.lib.state(&h).unwrap().rating, 4);
    // the same for a flag
    r.lib.set_flag(&h, Flag::Pick).unwrap();
    let flagged = r.revs(&h);
    assert_eq!(flagged, (revs.0, revs.1, revs.2 + 1));
    r.lib.set_flag(&h, Flag::Pick).unwrap();
    assert_eq!(r.revs(&h), flagged);
}

#[test]
fn s01_a13_undo_reaches_the_unedited_state() {
    let r = rig("a13");
    let h = r.photo("a.jpg", 1);
    assert!(r.lib.commit(&h, &ev(0.1), Origin::Edit, None).unwrap());
    let hist = r.history(&h);
    assert_eq!(origins(&hist), ["edit", "initial"], "newest first");
    assert_eq!(hist[1].document, StateDoc::Current(edit::implicit()));
    assert!(r.lib.undo(&h).unwrap());
    assert_eq!(
        r.lib.state(&h).unwrap().document,
        StateDoc::Current(edit::implicit())
    );
    // three commits, two undos, one redo: the second commit
    let h2 = r.photo("b.jpg", 2);
    for x in [0.1, 0.2, 0.3] {
        r.lib.commit(&h2, &ev(x), Origin::Edit, None).unwrap();
    }
    assert!(r.lib.undo(&h2).unwrap());
    assert!(r.lib.undo(&h2).unwrap());
    assert!(r.lib.redo(&h2).unwrap());
    assert_eq!(r.current(&h2), canon_ev(0.2));
    assert_eq!(
        r.history(&h2)
            .iter()
            .filter(|e| e.is_cursor)
            .map(|e| e.document.clone())
            .collect::<Vec<_>>(),
        [StateDoc::Current(ev(0.2))]
    );
}

#[test]
fn s01_a14_commit_after_undo_drops_the_unpinned_tail() {
    let r = rig("a14");
    let h = r.photo("a.jpg", 1);
    for x in [0.1, 0.2, 0.3] {
        r.lib.commit(&h, &ev(x), Origin::Edit, None).unwrap();
    }
    r.lib.snapshot(&h, "keep").unwrap();
    assert_eq!(seqs(&r.history(&h)), [5, 4, 3, 2, 1]);
    assert!(r.lib.undo(&h).unwrap());
    assert!(r.lib.undo(&h).unwrap());
    assert!(r.lib.commit(&h, &ev(0.9), Origin::Edit, None).unwrap());
    let hist = r.history(&h);
    assert_eq!(seqs(&hist), [6, 5, 2, 1], "the pinned entry survives");
    assert!(hist[1].pinned && hist[1].origin == "snapshot");
    assert!(hist[0].seq > 4, "higher than any removed seq");
    assert!(hist[0].is_cursor);
    assert_eq!(r.current(&h), canon_ev(0.9));
}

#[test]
fn s01_a15_equal_commit_writes_nothing() {
    let r = rig("a15");
    let h = r.photo("a.jpg", 1);
    assert!(r.lib.commit(&h, &ev(0.4), Origin::Edit, None).unwrap());
    let (revs, hist) = (r.revs(&h), r.history(&h));
    assert!(!r.lib.commit(&h, &ev(0.4), Origin::Edit, None).unwrap());
    assert!(!r.lib.commit(&h, &ev(0.4), Origin::Auto, Some("x")).unwrap());
    assert_eq!(r.revs(&h), revs);
    assert_eq!(r.history(&h), hist);
    // A look chosen by `auto` is recorded even when the document is the same (round 2): the
    // source and the reason only, no entry and no revision.
    let st = r.lib.state(&h).unwrap();
    assert_eq!(
        (st.look_source.as_str(), st.reason.as_deref()),
        ("auto", Some("x"))
    );
}

#[test]
fn s01_a16_history_is_bounded_at_200_unpinned() {
    let r = rig("a16");
    let h = r.photo("a.jpg", 1);
    r.lib.snapshot(&h, "pinned").unwrap();
    for i in 1..=205 {
        assert!(r
            .lib
            .commit(&h, &ev(f64::from(i) / 100.0), Origin::Edit, None)
            .unwrap());
    }
    let hist = r.history(&h);
    // seq 1 is the snapshot, 2 the initial entry, 3..=207 the commits: the newest 200 stay
    assert_eq!(hist.iter().filter(|e| e.pinned).count(), 1);
    let mut want: Vec<u64> = (8..=207).collect();
    want.reverse();
    assert_eq!(unpinned_seqs(&hist), want);
    assert!(hist.iter().any(|e| e.pinned && e.seq == 1));
    assert_eq!(r.current(&h), canon_ev(2.05));
    assert!(hist.iter().any(|e| e.is_cursor && e.seq == 207));
}

#[test]
fn s01_a17_snapshot_survives_and_restore_appends() {
    let r = rig("a17");
    let h = r.photo("a.jpg", 1);
    r.lib.commit(&h, &ev(0.01), Origin::Edit, None).unwrap();
    r.lib.snapshot(&h, "first look").unwrap();
    let snap = r.history(&h).into_iter().find(|e| e.pinned).unwrap();
    assert_eq!(snap.label.as_deref(), Some("first look"));
    assert_eq!(snap.document, StateDoc::Current(ev(0.01)));
    assert_eq!(r.revs(&h).0, 1, "snapshot raises no revision");
    for i in 2..=301 {
        r.lib
            .commit(&h, &ev(f64::from(i) / 200.0), Origin::Edit, None)
            .unwrap();
    }
    let hist = r.history(&h);
    assert!(
        hist.iter().any(|e| e.seq == snap.seq && e.pinned),
        "the snapshot remains"
    );
    assert_eq!(hist.iter().filter(|e| !e.pinned).count(), 200);
    // restore: a copy is appended and the cursor moves to it
    let old = hist.iter().rev().find(|e| !e.pinned).unwrap().clone();
    let rev = r.revs(&h).0;
    assert!(r.lib.restore(&h, old.seq).unwrap());
    let hist = r.history(&h);
    let newest = &hist[0];
    assert_eq!(
        (newest.origin.as_str(), newest.is_cursor),
        ("restore", true)
    );
    assert_eq!(newest.document, old.document);
    assert!(newest.seq > old.seq);
    assert_eq!(r.revs(&h).0, rev + 1);
    // the entry the cursor is on writes nothing
    let before = r.history(&h);
    assert!(!r.lib.restore(&h, newest.seq).unwrap());
    assert_eq!(r.history(&h), before);
    assert_eq!(err_code(r.lib.restore(&h, 9999)), "E_HISTORY_UNKNOWN");
    // a label of 0 or 81 characters is E_ARG; 80 (counted in characters) is fine
    assert_eq!(err_code(r.lib.snapshot(&h, "")), "E_ARG");
    assert_eq!(err_code(r.lib.snapshot(&h, &"x".repeat(81))), "E_ARG");
    r.lib.snapshot(&h, &"é".repeat(80)).unwrap();
    assert_eq!(r.history(&h).len(), before.len() + 1);
}

#[test]
fn s01_a17_restore_drops_the_redo_tail_like_a_commit() {
    let r = rig("a17t");
    let h = r.photo("a.jpg", 1);
    r.lib.commit(&h, &ev(0.1), Origin::Edit, None).unwrap();
    r.lib.commit(&h, &ev(0.2), Origin::Edit, None).unwrap();
    assert!(r.lib.undo(&h).unwrap());
    let initial = r.history(&h).into_iter().find(|e| e.origin == "initial");
    assert!(r.lib.restore(&h, initial.unwrap().seq).unwrap());
    assert_eq!(r.current(&h), implicit_json());
    // undoing the restore goes back to the document it replaced
    assert!(r.lib.undo(&h).unwrap());
    assert_eq!(r.current(&h), canon_ev(0.1));
}

#[test]
fn s01_a18_undo_and_redo_at_the_ends_write_nothing() {
    let r = rig("a18");
    let h = r.photo("a.jpg", 1);
    assert!(!r.lib.undo(&h).unwrap(), "no history yet");
    assert!(!r.lib.redo(&h).unwrap());
    r.lib.commit(&h, &ev(0.1), Origin::Edit, None).unwrap();
    assert!(!r.lib.redo(&h).unwrap(), "redo at the last entry");
    assert!(r.lib.undo(&h).unwrap());
    let (revs, hist) = (r.revs(&h), r.history(&h));
    assert!(!r.lib.undo(&h).unwrap(), "undo at the first entry");
    assert_eq!((r.revs(&h), r.history(&h)), (revs, hist));
    assert!(r.lib.redo(&h).unwrap());
    let (revs, hist) = (r.revs(&h), r.history(&h));
    assert!(!r.lib.redo(&h).unwrap());
    assert_eq!((r.revs(&h), r.history(&h)), (revs, hist));
}

#[test]
fn s01_a19_a_moved_file_keeps_its_state() {
    let r = rig("a19");
    let old = r.root.join("photos/a.jpg");
    let h = r.photo("a.jpg", 1);
    r.lib.commit(&h, &ev(0.3), Origin::Edit, None).unwrap();
    r.lib.set_rating(&h, 3).unwrap();
    r.lib.set_flag(&h, Flag::Reject).unwrap();
    let new = r.root.join("photos/2026/renamed.jpg");
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::rename(&old, &new).unwrap();
    assert_eq!(r.lib.ensure_hashed(&new).unwrap(), h);
    let st = r.lib.state(&h).unwrap();
    assert_eq!(r.current(&h), canon_ev(0.3));
    assert_eq!((st.rating, st.flag), (3, Flag::Reject));
    assert!(!st.offline);
    assert!(st.paths.contains(&new));
}

#[test]
fn s01_a20_offline_state_stays_editable() {
    let r = rig("a20");
    let h = r.photo("a.jpg", 1);
    let count = |t: &str| -> i64 {
        r.db()
            .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |x| x.get(0))
            .unwrap()
    };
    let rows = || (count("photos"), count("paths"), count("state"));
    let before = rows();
    for p in r.lib.state(&h).unwrap().paths {
        std::fs::remove_file(p).unwrap();
    }
    r.db().execute("UPDATE paths SET present = 1", []).unwrap();
    assert!(r.lib.state(&h).unwrap().offline, "whatever `present` held");
    r.db().execute("UPDATE paths SET present = 0", []).unwrap();
    assert!(r.lib.state(&h).unwrap().offline);
    r.lib.set_rating(&h, 5).unwrap();
    assert!(r.lib.commit(&h, &ev(0.2), Origin::Edit, None).unwrap());
    assert_eq!(rows(), before, "no row is deleted");
    assert_eq!(r.lib.state(&h).unwrap().rating, 5);
}

#[test]
fn s01_a21_every_change_of_the_document_raises_rev_edit_by_one() {
    let r = rig("a21");
    let h = r.photo("a.jpg", 1);
    let rev = || r.revs(&h).0;
    assert_eq!(rev(), 0);
    assert!(r.lib.commit(&h, &ev(0.1), Origin::Edit, None).unwrap());
    assert_eq!(rev(), 1);
    assert!(r.lib.commit(&h, &ev(0.2), Origin::Edit, None).unwrap());
    assert_eq!(rev(), 2);
    assert!(r.lib.undo(&h).unwrap());
    assert_eq!(rev(), 3);
    assert!(r.lib.redo(&h).unwrap());
    assert_eq!(rev(), 4);
    let first = r
        .history(&h)
        .into_iter()
        .find(|e| e.document == StateDoc::Current(ev(0.1)))
        .unwrap();
    assert!(r.lib.restore(&h, first.seq).unwrap());
    assert_eq!(rev(), 5);
    r.lib.snapshot(&h, "s").unwrap();
    assert_eq!(rev(), 5, "snapshot does not raise it");
    assert!(r.lib.reset(&h).unwrap());
    assert_eq!(rev(), 6);
    assert_eq!(r.current(&h), implicit_json());
    // unedited: reset returns false and raises nothing
    assert!(!r.lib.reset(&h).unwrap());
    assert_eq!(rev(), 6);
    let fresh = r.photo("b.jpg", 2);
    assert!(!r.lib.reset(&fresh).unwrap());
    assert_eq!(r.revs(&fresh), (0, 0, 0));
    // the version vector and the writer follow the revision
    let vv: String = r
        .db()
        .query_row("SELECT vv_edit FROM state WHERE hash = ?1", [&h], |x| {
            x.get(0)
        })
        .unwrap();
    assert_eq!(vv, format!("{{\"{}\":6}}", r.lib.device_id()));
    // the device id survives a reopen
    let id = r.lib.device_id().to_string();
    let again = Library::open_in(&r.root.join("data/library"), &r.root.join("cache")).unwrap();
    assert_eq!(again.device_id(), id);
}

#[test]
fn s01_a9_newer_document_refuses_every_edit_call() {
    let r = rig("a9");
    let h = r.photo("a.jpg", 1);
    r.lib.commit(&h, &ev(0.1), Origin::Edit, None).unwrap();
    let newer = r#"{"v":4,"ops":[{"future":{}}]}"#;
    r.set_stored(&h, newer);
    let (revs, hist) = (r.revs(&h), r.history(&h));
    assert_eq!(
        err_code(r.lib.commit(&h, &ev(0.2), Origin::Edit, None)),
        "E_DOC_NEWER"
    );
    assert_eq!(err_code(r.lib.undo(&h)), "E_DOC_NEWER");
    assert_eq!(err_code(r.lib.redo(&h)), "E_DOC_NEWER");
    assert_eq!(err_code(r.lib.reset(&h)), "E_DOC_NEWER");
    assert_eq!(err_code(r.lib.restore(&h, 1)), "E_DOC_NEWER");
    assert_eq!(err_code(r.lib.snapshot(&h, "x")), "E_DOC_NEWER");
    // rating and flag work; nothing else moved, the bytes are kept
    r.lib.set_rating(&h, 2).unwrap();
    r.lib.set_flag(&h, Flag::Pick).unwrap();
    assert_eq!(r.history(&h), hist);
    assert_eq!(r.revs(&h).0, revs.0);
    let stored: String = r
        .db()
        .query_row("SELECT doc_json FROM state WHERE hash = ?1", [&h], |x| {
            x.get(0)
        })
        .unwrap();
    assert_eq!(stored, newer);
}

#[test]
fn s01_a31_unreadable_document_is_kept_until_reset() {
    let r = rig("a31");
    let h = r.photo("a.jpg", 1);
    r.lib.commit(&h, &ev(0.1), Origin::Edit, None).unwrap();
    for text in ["not json", r#"{"v":2,"bogus":1}"#] {
        r.set_stored(&h, text);
        assert!(matches!(
            r.lib.state(&h).unwrap().document,
            StateDoc::Unreadable { .. }
        ));
        let (revs, hist) = (r.revs(&h), r.history(&h));
        assert_eq!(
            err_code(r.lib.commit(&h, &ev(0.5), Origin::Edit, None)),
            "E_DOC_PARSE"
        );
        assert_eq!(err_code(r.lib.undo(&h)), "E_DOC_PARSE");
        assert_eq!(err_code(r.lib.redo(&h)), "E_DOC_PARSE");
        assert_eq!(err_code(r.lib.snapshot(&h, "x")), "E_DOC_PARSE");
        // restore does not overwrite the unreadable bytes either
        let good = hist.iter().find(|e| e.readable).unwrap().seq;
        assert_eq!(err_code(r.lib.restore(&h, good)), "E_DOC_PARSE");
        assert_eq!((r.revs(&h), r.history(&h)), (revs, hist), "nothing written");
        assert!(r.lib.reset(&h).unwrap());
        assert_eq!(r.current(&h), implicit_json());
        assert_eq!(r.revs(&h).0, revs.0 + 1);
        let kept = r
            .history(&h)
            .into_iter()
            .find(|e| {
                e.origin == "unreadable"
                    && e.document
                        == StateDoc::Unreadable {
                            text: text.to_string(),
                        }
            })
            .expect("a pinned unreadable entry holds the old text");
        assert!(kept.pinned && !kept.readable);
        // an unreadable entry cannot be restored
        assert_eq!(err_code(r.lib.restore(&h, kept.seq)), "E_DOC_PARSE");
        // the photo edits again
        assert!(r.lib.commit(&h, &ev(0.1), Origin::Edit, None).unwrap());
    }
}

#[test]
fn s01_a32_missing_preset_and_unknown_photo() {
    let r = rig("a32");
    let raw = r.root.join("photos/A.ARW");
    std::fs::write(&raw, [7u8; 64]).unwrap();
    let h = r.lib.ensure_hashed(&raw).unwrap();
    let mut doc = ev(0.3);
    doc.set("preset", "no-such-look@1.0.0").unwrap();
    assert!(r.lib.commit(&h, &doc, Origin::Preset, Some("x")).unwrap());
    let st = r.lib.state(&h).unwrap();
    assert_eq!(st.document, StateDoc::Current(doc.clone()));
    assert_eq!(
        err_code(edit::to_v1(&doc)),
        "E_PRESET_MISSING",
        "render looks the preset up"
    );
    let dest = r.root.join("dest");
    std::fs::create_dir_all(&dest).unwrap();
    let s = ExportSettings {
        dest,
        ..ExportSettings::default()
    };
    let key = ItemKey::Hash(h.clone());
    let plan = export::plan(&r.lib, std::slice::from_ref(&key), &s).unwrap();
    assert!(plan.items.is_empty());
    assert_eq!(plan.skipped, [(key, "E_PRESET_MISSING".to_string())]);
    assert_eq!(r.lib.edit_hash(&h).unwrap(), None);
    assert_eq!(r.lib.state(&h).unwrap().document, st.document, "unchanged");
    // an unknown hash
    let unknown = "0".repeat(64);
    assert_eq!(err_code(r.lib.state(&unknown)), "E_PHOTO_UNKNOWN");
    assert_eq!(
        err_code(r.lib.commit(&unknown, &ev(0.1), Origin::Edit, None)),
        "E_PHOTO_UNKNOWN"
    );
    assert_eq!(err_code(r.lib.undo(&unknown)), "E_PHOTO_UNKNOWN");
    assert_eq!(err_code(r.lib.reset(&unknown)), "E_PHOTO_UNKNOWN");
    assert_eq!(err_code(r.lib.history(&unknown)), "E_PHOTO_UNKNOWN");
    assert_eq!(err_code(r.lib.set_rating(&unknown, 1)), "E_PHOTO_UNKNOWN");
}

#[test]
fn s01_a35_export_state_follows_the_document() {
    let r = rig("a35");
    let h = r.photo("a.jpg", 1);
    let counts = |left, exported, changed| Counts {
        total: 1,
        left,
        exported,
        changed,
    };
    assert_eq!(r.lib.export_counts().unwrap(), counts(1, 0, 0));
    let first = r.lib.edit_hash(&h).unwrap().unwrap();
    r.lib
        .mark_exported(&h, &r.root.join("out/a.jpg"), &first)
        .unwrap();
    assert_eq!(r.lib.export_counts().unwrap(), counts(0, 1, 0));
    assert!(r.lib.commit(&h, &ev(0.2), Origin::Edit, None).unwrap());
    assert_eq!(r.lib.export_counts().unwrap(), counts(0, 0, 1));
    assert!(r.lib.undo(&h).unwrap());
    assert_eq!(r.lib.export_counts().unwrap(), counts(0, 1, 0));
    // a document with no preset has a defined hash: the fingerprint is the empty string
    let bare = EditDoc::default();
    let want = {
        let mut b = blake3::Hasher::new();
        b.update(bare.to_canonical_json().as_bytes());
        b.update(&[0]);
        b.update(&[0]);
        b.update(&rawflow_core::index::PIPELINE_VERSION.to_le_bytes());
        b.finalize().to_hex().to_string()
    };
    assert_eq!(r.lib.edit_hash_of(&bare), Some(want));
}

// ----- S01-A30: opening the library -----

#[test]
fn s01_a30_newer_library_is_left_unchanged() {
    let root = common::tmp_dir("a30n");
    let dir = root.join("library");
    drop(Library::open_in(&dir, &root.join("cache")).unwrap());
    let db = rusqlite::Connection::open(dir.join("library.db")).unwrap();
    db.execute(
        "UPDATE meta SET value = '2' WHERE key = 'schema_version'",
        [],
    )
    .unwrap();
    drop(db);
    let file = dir.join("library.db");
    let before = std::fs::read(&file).unwrap();
    let e = Library::open_in(&dir, &root.join("cache")).err().unwrap();
    assert_eq!(e.code(), "E_LIBRARY_NEWER");
    assert_eq!(e.detail()["version"], 2);
    assert_eq!(std::fs::read(&file).unwrap(), before, "file unchanged");
    let db = rusqlite::Connection::open(&file).unwrap();
    let v: String = db
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(v, "2");
}

#[test]
fn s01_a30_unreadable_database_is_a_library_io_error() {
    let root = common::tmp_dir("a30io");
    let dir = root.join("library");
    std::fs::create_dir_all(&dir).unwrap();
    let mut rng = Lcg(7);
    let junk: Vec<u8> = (0..4096).map(|_| rng.below(256) as u8).collect();
    std::fs::write(dir.join("library.db"), &junk).unwrap();
    let e = Library::open_in(&dir, &root.join("cache")).err().unwrap();
    assert_eq!(e.code(), "E_LIBRARY_IO");
    assert_eq!(std::fs::read(dir.join("library.db")).unwrap(), junk);
}

/// The second process of the S01-A30 tests: holds the write lock until the test writes `release` (at most 60 s).
/// A fixed hold raced SQLite's busy wait, which counts nominal sleeps and overran 6 s on a loaded CI runner.
#[test]
fn s01_a30_lock_holder() {
    let Some(dir) = std::env::var_os("RAWFLOW_LOCK_HOLDER").map(PathBuf::from) else {
        return;
    };
    let db = rusqlite::Connection::open(dir.join("library.db")).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    std::fs::write(dir.join("locked"), b"1").unwrap();
    let start = std::time::Instant::now();
    while !dir.join("release").exists() && start.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    db.execute_batch("COMMIT").unwrap();
}

#[test]
fn s01_a30_busy_library() {
    let root = common::tmp_dir("a30b");
    let dir = root.join("library");
    drop(Library::open_in(&dir, &root.join("cache")).unwrap());
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "s01_a30_lock_holder", "--test-threads=1"])
        .env("RAWFLOW_LOCK_HOLDER", &dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while !dir.join("locked").exists() {
        assert!(
            start.elapsed().as_secs() < 30,
            "the lock holder never started"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let t = std::time::Instant::now();
    let e = Library::open_in(&dir, &root.join("cache")).err().unwrap();
    let waited = t.elapsed();
    std::fs::write(dir.join("release"), b"1").unwrap();
    assert_eq!(e.code(), "E_LIBRARY_BUSY");
    // The holder keeps the lock until `release`, so the upper bound only allows for a loaded machine.
    assert!(
        waited >= std::time::Duration::from_secs(4) && waited < std::time::Duration::from_secs(30),
        "gave up after the 5 s timeout, not at once: {waited:?}"
    );
    assert!(child.wait().unwrap().success());
    // once the lock is gone the library opens
    Library::open_in(&dir, &root.join("cache")).unwrap();
}

#[test]
fn s01_a30_a_no_op_write_while_another_process_holds_the_lock_is_busy() {
    let r = rig("a30w");
    let h = r.photo("a.jpg", 1);
    let dir = r.root.join("data/library");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "s01_a30_lock_holder", "--test-threads=1"])
        .env("RAWFLOW_LOCK_HOLDER", &dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while !dir.join("locked").exists() {
        assert!(
            start.elapsed().as_secs() < 30,
            "the lock holder never started"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // the rating is already 0: nothing would be written, yet the lock is asked for first
    let code = err_code(r.lib.set_rating(&h, 0));
    std::fs::write(dir.join("release"), b"1").unwrap();
    assert_eq!(code, "E_LIBRARY_BUSY");
    assert!(child.wait().unwrap().success());
    assert_eq!(r.revs(&h), (0, 0, 0));
    assert_eq!(r.lib.state(&h).unwrap().rating, 0);
}

fn canon(s: &str, turns: i32) -> String {
    edit::rotate_by(&cur(s), turns).to_canonical_json()
}

/// S10-A34: the rotate buttons turn the stored rotation by quarter turns; 0° is stored absent.
#[test]
fn s10_a59_rotate_by_quarter_turns() {
    let v2 = r#"{"v":2}"#;
    assert_eq!(
        canon(v2, 1),
        r#"{"v":2,"ops":[{"geometry":{"rotate":90}}]}"#
    );
    assert_eq!(
        canon(v2, -1),
        r#"{"v":2,"ops":[{"geometry":{"rotate":270}}]}"#
    );
    assert_eq!(
        canon(r#"{"v":2,"ops":[{"geometry":{"rotate":90}}]}"#, -1),
        v2
    );
    assert_eq!(
        canon(r#"{"v":2,"ops":[{"geometry":{"rotate":270}}]}"#, 1),
        v2
    );
    assert_eq!(canon(v2, 5), canon(v2, 1));
    assert_eq!(
        canon(v2, -6),
        r#"{"v":2,"ops":[{"geometry":{"rotate":180}}]}"#
    );
    assert_eq!(canon(v2, i32::MIN), v2);
}

#[test]
fn s10_a59_rotate_by_keeps_other_geometry_and_orders_ops() {
    let d = cur(
        r#"{"v":2,"ops":[{"geometry":{"rotate":90,"flip_h":true,"crop":[0.1,0.1,0.5,0.5]}},{"basic":{"exposure_ev":1}}]}"#,
    );
    let out = edit::rotate_by(&d, -1);
    assert_eq!(
        out.to_canonical_json(),
        r#"{"v":2,"ops":[{"basic":{"exposure_ev":1.0}},{"geometry":{"rotate":180,"flip_h":true,"crop":[0.1,0.4,0.5,0.5]}}]}"#
    );
    assert!(matches!(
        out.ops.as_slice(),
        [Op::Basic(_), Op::Geometry(_)]
    ));
    assert!(out.validate().is_ok());
}

#[test]
fn s10_a58_crop_nudge_ports_tauri() {
    use edit::CropHandle::{Bottom, Left, Move, Right, Top};
    let cases = [
        ([0., 0., 1., 1.], Right, (-0.05, 0.), [0., 0., 0.95, 1.]),
        (
            [0.1, 0.1, 0.5, 0.5],
            Move,
            (0.01, -0.02),
            [0.11, 0.08, 0.5, 0.5],
        ),
        ([0.6, 0., 0.4, 0.5], Move, (0.1, -0.1), [0.6, 0., 0.4, 0.5]),
        (
            [0.2, 0.1, 0.5, 0.5],
            Left,
            (-0.05, 0.),
            [0.15, 0.1, 0.55, 0.5],
        ),
        (
            [0.2, 0.1, 0.5, 0.5],
            Left,
            (0.9, 0.),
            [0.65, 0.1, 0.05, 0.5],
        ),
        ([0.2, 0.1, 0.5, 0.5], Left, (-0.5, 0.), [0., 0.1, 0.7, 0.5]),
        ([0.2, 0.1, 0.5, 0.5], Left, (0., 0.3), [0.2, 0.1, 0.5, 0.5]),
        ([0.2, 0.1, 0.5, 0.5], Right, (0.5, 0.), [0.2, 0.1, 0.8, 0.5]),
        (
            [0.2, 0.1, 0.5, 0.5],
            Right,
            (-1., 0.),
            [0.2, 0.1, 0.05, 0.5],
        ),
        (
            [0.1, 0.2, 0.5, 0.5],
            Top,
            (0., -0.05),
            [0.1, 0.15, 0.5, 0.55],
        ),
        ([0.1, 0.2, 0.5, 0.5], Bottom, (0., 1.), [0.1, 0.2, 0.5, 0.8]),
        (
            [0., 0., 1., 1.],
            Right,
            (-0.123456, 0.),
            [0., 0., 0.8765, 1.],
        ),
    ];
    for (rect, handle, (dx, dy), want) in cases {
        assert_eq!(
            edit::crop_nudge(rect, handle, dx, dy).unwrap(),
            want,
            "{rect:?} {handle:?} ({dx}, {dy})"
        );
    }
}

fn crop_validates(c: [f64; 4]) -> bool {
    let s = format!(r#"{{"v":2,"ops":[{{"geometry":{{"crop":{c:?}}}}}]}}"#);
    matches!(EditDoc::parse(&s), Ok(Loaded::Current(_)))
}

#[test]
fn s10_a58_crop_nudge_output_always_validates() {
    use edit::CropHandle::{
        Bottom, BottomLeft, BottomRight, Left, Move, Right, Top, TopLeft, TopRight,
    };
    let r = edit::crop_nudge([0.33333, 0., 0.5, 1.], Right, 1., 0.).unwrap();
    assert_eq!(r[2], 0.6667);
    assert!(r[0] + r[2] <= 1. + 1e-9);
    let r = edit::crop_nudge([0.1, 0., 0.33333, 1.], Move, 1., 0.).unwrap();
    assert!(r[0] + r[2] <= 1. + 1e-9);
    assert_eq!(
        edit::crop_nudge([0.9500000005, 0., 0.05, 1.], Right, 0.01, 0.).unwrap(),
        [0.95, 0., 0.05, 1.]
    );
    let grid: Vec<f64> = (0..20).map(|i| f64::from(i) * 0.05).collect();
    let deltas = [0.01, -0.01, 0.05, -0.05, 1., -1., 0.123456];
    for (&x, &y) in grid.iter().flat_map(|x| grid.iter().map(move |y| (x, y))) {
        for w in [0.05, 0.3, 1.] {
            for h in [0.05, 0.3, 1.] {
                if x + w > 1. + 1e-9 || y + h > 1. + 1e-9 {
                    continue;
                }
                for handle in [
                    Move,
                    Left,
                    Right,
                    Top,
                    Bottom,
                    TopLeft,
                    TopRight,
                    BottomLeft,
                    BottomRight,
                ] {
                    for dx in deltas {
                        for dy in deltas {
                            let out = edit::crop_nudge([x, y, w, h], handle, dx, dy).unwrap();
                            assert!(
                                crop_validates(out),
                                "{:?} {handle:?} ({dx}, {dy}) -> {out:?}",
                                [x, y, w, h]
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn s10_a58_crop_nudge_rejects_invalid_rect() {
    let code = |r| {
        edit::crop_nudge(r, edit::CropHandle::Move, 0.1, 0.1)
            .unwrap_err()
            .code()
    };
    assert_eq!(code([0.5, 0., 0.6, 1.]), "E_DOC_INVALID");
    assert_eq!(code([0., 0., 0.01, 1.]), "E_DOC_RANGE");
}

// ---------- S10-A65..A67: crop corners, ratio lock, fit and swap ----------

#[test]
fn s10_a65_crop_corners() {
    use edit::CropHandle::{BottomLeft, BottomRight, TopLeft, TopRight};
    let r = [0.2, 0.1, 0.5, 0.5];
    let cases = [
        (TopLeft, (-0.05, -0.05), [0.15, 0.05, 0.55, 0.55]),
        (TopRight, (0.1, -0.05), [0.2, 0.05, 0.6, 0.55]),
        (BottomLeft, (-0.1, 0.2), [0.1, 0.1, 0.6, 0.7]),
        (BottomRight, (0.5, 1.), [0.2, 0.1, 0.8, 0.9]),
    ];
    for (handle, (dx, dy), want) in cases {
        assert_eq!(
            edit::crop_nudge(r, handle, dx, dy).unwrap(),
            want,
            "{handle:?}"
        );
    }
    // A corner is exactly its two edges: x and w from the left/right nudge by dx, y and h from top/bottom by dy.
    let grid: Vec<f64> = (0..20).map(|i| f64::from(i) * 0.05).collect();
    let deltas = [0.01, -0.01, 0.05, -0.05, 1., -1., 0.123456];
    for (&x, &y) in grid.iter().flat_map(|x| grid.iter().map(move |y| (x, y))) {
        for w in [0.05, 0.3, 1.] {
            for h in [0.05, 0.3, 1.] {
                if x + w > 1. + 1e-9 || y + h > 1. + 1e-9 {
                    continue;
                }
                let r = [x, y, w, h];
                for dx in deltas {
                    for dy in deltas {
                        let n = |handle, dx, dy| edit::crop_nudge(r, handle, dx, dy).unwrap();
                        let (l, rt) = (
                            n(edit::CropHandle::Left, dx, 0.),
                            n(edit::CropHandle::Right, dx, 0.),
                        );
                        let (t, b) = (
                            n(edit::CropHandle::Top, 0., dy),
                            n(edit::CropHandle::Bottom, 0., dy),
                        );
                        let msg = format!("{r:?} ({dx}, {dy})");
                        assert_eq!(n(TopLeft, dx, dy), [l[0], t[1], l[2], t[3]], "TL {msg}");
                        assert_eq!(n(TopRight, dx, dy), [rt[0], t[1], rt[2], t[3]], "TR {msg}");
                        assert_eq!(n(BottomLeft, dx, dy), [l[0], b[1], l[2], b[3]], "BL {msg}");
                        assert_eq!(
                            n(BottomRight, dx, dy),
                            [rt[0], b[1], rt[2], b[3]],
                            "BR {msg}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn s10_a66_crop_nudge_lock() {
    use edit::CropHandle::{
        Bottom, BottomLeft, BottomRight, Left, Move, Right, Top, TopLeft, TopRight,
    };
    let cases = [
        (
            [0., 0., 1., 1.],
            BottomRight,
            (-0.5, -0.5),
            1.,
            [0., 0., 0.5, 0.5],
        ),
        (
            [0.5, 0.5, 0.5, 0.5],
            TopLeft,
            (-0.25, 0.),
            1.,
            [0.25, 0.25, 0.75, 0.75],
        ),
        // The other axis of an edge handle keeps its centre.
        (
            [0.25, 0.25, 0.5, 0.5],
            Right,
            (0.5, 0.),
            1.,
            [0.25, 0.125, 0.75, 0.75],
        ),
        // Never below 0.05 on a side.
        (
            [0.25, 0.25, 0.5, 0.5],
            Left,
            (10., 0.),
            1.,
            [0.7, 0.475, 0.05, 0.05],
        ),
        (
            [0., 0., 0.6, 0.4],
            Bottom,
            (0., -0.2),
            1.5,
            [0.15, 0., 0.3, 0.2],
        ),
    ];
    for (rect, handle, (dx, dy), frac, want) in cases {
        assert_eq!(
            edit::crop_nudge_lock(rect, handle, dx, dy, frac).unwrap(),
            want,
            "{rect:?} {handle:?} ({dx}, {dy}) {frac}"
        );
    }
    // Move is the unlocked move.
    let r = [0.1, 0.1, 0.5, 0.5];
    assert_eq!(
        edit::crop_nudge_lock(r, Move, 0.01, -0.02, 1.).unwrap(),
        edit::crop_nudge(r, Move, 0.01, -0.02).unwrap()
    );
    // A rect off the ratio is fitted first.
    assert_eq!(
        edit::crop_nudge_lock([0., 0., 1., 0.5], Move, 0., 0., 1.).unwrap(),
        [0.25, 0., 0.5, 0.5]
    );
    let code = |rect, frac| {
        edit::crop_nudge_lock(rect, Left, 0.1, 0., frac)
            .unwrap_err()
            .code()
    };
    assert_eq!(code([0., 0., 1., 1.], 0.01), "E_DOC_RANGE");
    assert_eq!(code([0., 0., 1., 1.], 25.), "E_DOC_RANGE");
    assert_eq!(code([0.5, 0., 0.6, 1.], 1.), "E_DOC_INVALID");

    // 'n': the near edge moves (far edge fixed), 'f': the far edge moves (near edge fixed), 'c': centred.
    let handles = [
        (Left, 'n', 'c'),
        (Right, 'f', 'c'),
        (Top, 'c', 'n'),
        (Bottom, 'c', 'f'),
        (TopLeft, 'n', 'n'),
        (TopRight, 'f', 'n'),
        (BottomLeft, 'n', 'f'),
        (BottomRight, 'f', 'f'),
    ];
    let kept = |k: char, o: f64, s: f64, no: f64, ns: f64| match k {
        'n' => (no + ns - (o + s)).abs() <= 1e-4,
        'f' => (no - o).abs() <= 1e-4,
        _ => ((no + ns / 2.) - (o + s / 2.)).abs() <= 1e-4,
    };
    let grid = [0., 0.25, 0.3333, 0.5, 0.6667, 0.75];
    let deltas = [0.01, -0.01, 0.05, -0.05, 1., -1., 0.123456];
    let tol = 1e-3 + 1e-9;
    // (frac, rect): fitted rects on and off the grid, rects 1.4e-3 off the ratio (not snapped), rects far off (snapped).
    let mut sweep = Vec::new();
    for frac in [0.05, 0.375, 1., 1.5, 20.] {
        for (&x, &y) in grid.iter().flat_map(|x| grid.iter().map(move |y| (x, y))) {
            for (w, h) in [(0.05, 0.05), (0.3, 0.3), (1., 1.), (0.5, 0.2)] {
                if x + w > 1. + 1e-9 || y + h > 1. + 1e-9 {
                    continue;
                }
                sweep.push((frac, edit::crop_fit([x, y, w, h], frac).unwrap()));
            }
        }
    }
    sweep.push((1., [0.1, 0.1, 0.5, 0.4993]));
    sweep.push((1., [0.3333, 0.1, 0.6, 0.5994]));
    sweep.push((1., [0.5, 0.5, 0.5, 0.4993]));
    sweep.push((1., [0.1, 0.1, 0.8, 0.4]));
    sweep.push((1.5, [0.2, 0.3, 0.5, 0.5]));
    sweep.push((0.375, [0., 0.6667, 0.9, 0.3333]));
    for (frac, r) in sweep {
        // The rect the nudge starts from: a rect more than 2e-3 off is fitted first.
        let base = if ((r[2] / r[3]) / frac - 1.).abs() > 2e-3 {
            edit::crop_fit(r, frac).unwrap()
        } else {
            r
        };
        for dx in deltas {
            for dy in deltas {
                let msg = format!("{r:?} ({dx}, {dy}) frac {frac}");
                let out = edit::crop_nudge_lock(r, Move, dx, dy, frac).unwrap();
                assert!(crop_validates(out), "Move {msg} -> {out:?}");
                assert_eq!((out[2], out[3]), (base[2], base[3]), "Move {msg}");
                for (handle, kx, ky) in handles {
                    let out = edit::crop_nudge_lock(r, handle, dx, dy, frac).unwrap();
                    let msg = format!("{handle:?} {msg} -> {out:?}");
                    assert!(crop_validates(out), "{msg}");
                    assert!(out[2] >= 0.05 - 1e-12 && out[3] >= 0.05 - 1e-12, "{msg}");
                    assert!(((out[2] / out[3]) / frac - 1.).abs() <= tol, "ratio {msg}");
                    assert!(kept(kx, base[0], base[2], out[0], out[2]), "x anchor {msg}");
                    assert!(kept(ky, base[1], base[3], out[1], out[3]), "y anchor {msg}");
                }
            }
        }
    }

    // No drift: 50 nudges, each fed the previous output, keep the ratio.
    let all = [
        Move,
        Left,
        Right,
        Top,
        Bottom,
        TopLeft,
        TopRight,
        BottomLeft,
        BottomRight,
    ];
    for frac in [0.375, 1., 1.5, 20.] {
        let mut r = edit::crop_fit([0.1, 0.1, 0.8, 0.8], frac).unwrap();
        for i in 0..50_usize {
            let handle = all[(i * 7) % all.len()];
            let dx = [0.013, -0.021, 0.0071, -0.034][i % 4];
            let dy = [-0.017, 0.029, -0.0043, 0.011][(i / 2) % 4];
            r = edit::crop_nudge_lock(r, handle, dx, dy, frac).unwrap();
            assert!(
                ((r[2] / r[3]) / frac - 1.).abs() <= tol,
                "step {i} {handle:?} frac {frac} -> {r:?}"
            );
        }
    }
}

#[test]
fn s10_a67_crop_fit_swap() {
    // Fit: the largest rect at the ratio, centred.
    assert_eq!(
        edit::crop_fit([0.1, 0.1, 0.8, 0.6], 1.).unwrap(),
        [0.2, 0.1, 0.6, 0.6]
    );
    assert_eq!(
        edit::crop_fit([0., 0., 0.5, 0.5], 2.).unwrap(),
        [0., 0.125, 0.5, 0.25]
    );
    // A side under 0.05 grows about the centre to 0.05, then the rect shifts inside.
    assert_eq!(
        edit::crop_fit([0.4, 0.4, 0.05, 0.05], 20.).unwrap(),
        [0., 0.4, 1., 0.05]
    );
    let grid = [0., 0.25, 0.5, 0.75];
    for frac in [0.05, 0.375, 1., 1.5, 2., 20.] {
        for (&x, &y) in grid.iter().flat_map(|x| grid.iter().map(move |y| (x, y))) {
            for (w, h) in [(0.05, 0.05), (0.3, 0.3), (1., 1.), (0.5, 0.2), (0.2, 0.5)] {
                if x + w > 1. + 1e-9 || y + h > 1. + 1e-9 {
                    continue;
                }
                let out = edit::crop_fit([x, y, w, h], frac).unwrap();
                let msg = format!("{:?} frac {frac} -> {out:?}", [x, y, w, h]);
                assert!(crop_validates(out), "{msg}");
                assert!(
                    ((out[2] / out[3]) / frac - 1.).abs() <= 1e-3 + 1e-9,
                    "ratio {msg}"
                );
                if frac > 0.3 && frac < 3. && w >= 0.2 && h >= 0.2 {
                    // No growing here: one side is the bounding side and the frame is centred.
                    assert!(
                        (out[2] - w).abs() <= 1e-4 || (out[3] - h).abs() <= 1e-4,
                        "{msg}"
                    );
                    assert!(
                        ((out[0] + out[2] / 2.) - (x + w / 2.)).abs() <= 1e-4,
                        "{msg}"
                    );
                    assert!(
                        ((out[1] + out[3] / 2.) - (y + h / 2.)).abs() <= 1e-4,
                        "{msg}"
                    );
                }
            }
        }
    }
    let code = |frac| edit::crop_fit([0., 0., 1., 1.], frac).unwrap_err().code();
    assert_eq!(code(0.01), "E_DOC_RANGE");
    assert_eq!(code(21.), "E_DOC_RANGE");

    // Swap on a full frame of a 3:2 picture.
    let full = [0., 0., 1., 1.];
    let swap = |rect, id: &str| edit::crop_swap(rect, id, 1.5).unwrap();
    let s = swap(full, "3:2");
    assert_eq!(s.ratio, "2:3");
    assert!(
        (s.rect[2] / s.rect[3] - (2. / 3.) / 1.5).abs() <= 1e-3 + 1e-9,
        "{s:?}"
    );
    let back = swap(s.rect, "2:3");
    assert_eq!((back.rect, back.ratio.as_str()), (full, "3:2"));
    let s = swap(full, "4:5");
    assert_eq!(s.ratio, "5:4");
    assert!(
        (s.rect[2] / s.rect[3] - 1.25 / 1.5).abs() <= 1e-3 + 1e-9,
        "{s:?}"
    );
    assert_eq!(swap(s.rect, "5:4").ratio, "4:5");
    // Free inverts the pixel shape and stays free.
    let s = swap([0.1, 0.1, 0.6, 0.3], "free");
    assert_eq!(s.ratio, "free");
    assert!(
        (s.rect[2] / s.rect[3] - 1. / (2. * 1.5 * 1.5)).abs() <= 1e-3 + 1e-9,
        "{s:?}"
    );
    // Original and 1:1 are their own inverse.
    for id in ["original", "1:1"] {
        let s = swap([0.1, 0.1, 0.5, 0.5], id);
        assert_eq!((s.rect, s.ratio.as_str()), ([0.1, 0.1, 0.5, 0.5], id));
    }
    let code = |rect, id| edit::crop_swap(rect, id, 1.5).unwrap_err().code();
    assert_eq!(code(full, "7:3"), "E_DOC_INVALID");
    assert_eq!(code([0., 0., 1., 0.05], "free"), "E_DOC_RANGE");

    // The menu.
    let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
    let menu = edit::crop_ratios(1.5);
    let ids: Vec<&str> = menu.iter().map(|r| r.id.as_str()).collect();
    let want: Vec<&str> = edit::CROP_RATIOS.iter().map(|&(id, _)| id).collect();
    assert_eq!(ids, want);
    assert_eq!(
        menu.first().map(|r| (r.id.as_str(), r.frac)),
        Some(("free", None))
    );
    for (id, frac) in [
        ("original", 1.),
        ("1:1", 1. / 1.5),
        ("3:2", 1.),
        ("4:5", 0.8 / 1.5),
        ("16:9", (16. / 9.) / 1.5),
    ] {
        let got = menu.iter().find(|r| r.id == id).and_then(|r| r.frac);
        assert!(got.is_some_and(|g| near(g, frac)), "{id}: {got:?}");
    }
    // 9:16 on a 12:1 picture is 0.047: left out.
    let menu = edit::crop_ratios(12.);
    assert_eq!(menu.len(), 12);
    assert!(menu.iter().all(|r| r.id != "9:16"));
    // 16:9 on a 1:12 picture is 21.3: left out.
    let menu = edit::crop_ratios(1. / 12.);
    assert!(menu.iter().all(|r| r.id != "16:9"));
}

// ---------- S10-A61..A63: fine-tune values ----------

/// The 0..100 add-fields: a photo's own value may be −100..100; the total is floored at 0.
const ADD_FIELDS: [&str; 9] = [
    "basic.split_tone.shadow_sat",
    "basic.split_tone.midtone_sat",
    "basic.split_tone.highlight_sat",
    "detail.sharpen.amount",
    "detail.nr.luma",
    "detail.nr.color",
    "detail.dehaze",
    "effects.fade",
    "effects.grain.amount",
];

/// Own values of a random document as (path, value text); the eight go below zero too.
fn random_own(rng: &mut Lcg) -> Vec<(String, String)> {
    let mut keys = num_keys();
    keys.push(("detail.dehaze".to_string(), -10000, 10000));
    keys.push(("detail.nr.detail".to_string(), 0, 10000));
    let mut out = Vec::new();
    for (p, lo, hi) in keys {
        if p == "geometry.straighten" || rng.below(3) != 0 {
            continue;
        }
        let (lo, hi) = if ADD_FIELDS.contains(&p.as_str()) {
            (-10000, 10000)
        } else {
            (lo, hi)
        };
        out.push((p, rng.hundredths(lo, hi)));
    }
    if rng.below(4) == 0 {
        out.push(("basic.monochrome".to_string(), "true".to_string()));
    }
    out
}

fn doc_with(preset: Option<&str>, strength: f64, own: &[(String, String)]) -> EditDoc {
    let mut d = EditDoc {
        preset: preset.map(str::to_string),
        strength: Some(strength),
        ..Default::default()
    };
    for (p, v) in own {
        d.set(p, v).unwrap();
    }
    d
}

fn ref_of(p: &rawflow_core::preset::Preset) -> String {
    format!("{}@{}", p.id, p.version)
}

/// A resolved `Params` value by path, read by a table of its own (not `edit::param_of`).
fn pv(p: &look::Params, path: &str) -> f64 {
    let f = f64::from;
    if let Some((hue, c)) = path
        .strip_prefix("basic.hsl.")
        .and_then(|r| r.split_once('.'))
    {
        let i = look::HUES.iter().position(|h| *h == hue).unwrap();
        return f(p.hsl[i]["hsl".find(c).unwrap()]);
    }
    if let Some(k) = path.strip_prefix("basic.split_tone.") {
        let names = [
            "shadow_hue",
            "shadow_sat",
            "midtone_hue",
            "midtone_sat",
            "highlight_hue",
            "highlight_sat",
            "balance",
        ];
        return f(p.split[names.iter().position(|n| *n == k).unwrap()]);
    }
    f(match path {
        "basic.exposure_ev" => p.exposure_ev,
        "basic.temp" => p.temp,
        "basic.tint" => p.tint,
        "basic.contrast" => p.contrast,
        "basic.skew" => p.skew,
        "basic.highlights" => p.highlights,
        "basic.shadows" => p.shadows,
        "basic.whites" => p.whites,
        "basic.blacks" => p.blacks,
        "basic.saturation" => p.saturation,
        "basic.vibrance" => p.vibrance,
        "basic.monochrome" => p.mono,
        "detail.clarity" => p.clarity,
        "detail.dehaze" => p.dehaze,
        "detail.sharpen.amount" => p.sharpen_amount,
        "detail.sharpen.radius" => p.sharpen_radius,
        "detail.sharpen.masking" => p.sharpen_masking,
        "detail.nr.luma" => p.nr_luma,
        "detail.nr.color" => p.nr_color,
        "detail.nr.detail" => p.nr_detail,
        "effects.vignette" => p.vignette,
        "effects.fade" => p.fade,
        "effects.grain.amount" => p.grain_amount,
        "effects.grain.size" if p.grain_size > 0.0 => p.grain_size,
        "effects.grain.size" => 1.0,
        _ => panic!("no param for {path}"),
    })
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-3, "{what}: {a} vs {b}");
}

/// (lo, hi, step) of every slider of the panel, by path.
fn tracks() -> std::collections::HashMap<String, (f64, f64, f64)> {
    fn add(m: &mut std::collections::HashMap<String, (f64, f64, f64)>, c: &edit::PanelControl) {
        match &c.kind {
            edit::ControlKind::Slider { lo, hi, step, .. } => {
                m.insert(c.id.clone(), (*lo, *hi, *step));
            }
            edit::ControlKind::Hsl { tabs } => {
                tabs.iter()
                    .flat_map(|t| &t.controls)
                    .for_each(|c| add(m, c));
            }
            edit::ControlKind::SplitTone { controls } => controls.iter().for_each(|c| add(m, c)),
            _ => {}
        }
    }
    let mut m = std::collections::HashMap::new();
    edit::panel()
        .sections
        .iter()
        .flat_map(|s| &s.controls)
        .for_each(|c| add(&mut m, c));
    m
}

fn num_of(s: &str) -> f64 {
    if s == "true" {
        1.0
    } else {
        s.parse().unwrap()
    }
}

#[test]
fn s10_a61_fine_tune_is_the_render_value() {
    let mut rng = Lcg(0x61);
    // 40 random documents; each is tried over every preset and strength. For the first two own values of a
    // document, the document without that value gives `unset`.
    let docs: Vec<_> = (0..40)
        .map(|_| {
            let own = random_own(&mut rng);
            let without: Vec<_> = (0..2.min(own.len()))
                .map(|i| {
                    let rest: Vec<_> = own
                        .iter()
                        .filter(|(p, _)| *p != own[i].0)
                        .cloned()
                        .collect();
                    (own[i].0.clone(), doc_with(None, 1.0, &rest))
                })
                .collect();
            (doc_with(None, 1.0, &own), own, without)
        })
        .collect();
    let all = presets::cached();
    assert!(all.len() > 10);
    for look in all.values() {
        let p = &look.preset;
        let id = ref_of(p);
        for s in [0.0, 0.5, 1.0, 1.5] {
            let alone = EditDoc {
                strength: Some(s),
                ..Default::default()
            };
            let base_p = edit::resolve(p, &alone);
            for (d, own, without) in &docs {
                let mut d = d.clone();
                d.preset = Some(id.clone());
                d.strength = Some(s);
                let f = edit::fine_tune(&d).unwrap();
                assert!(!f.preset_missing);
                assert_eq!(f.preset.as_deref(), Some(id.as_str()));
                let shown_p = edit::resolve(p, &d);
                let owns: std::collections::HashMap<&str, f64> =
                    own.iter().map(|(k, v)| (k.as_str(), num_of(v))).collect();
                for x in &f.fields {
                    let what = format!("{} {} s={s} {:?}", p.id, x.path, x.blend);
                    let o = owns.get(x.path.as_str()).copied();
                    assert_eq!(x.own, o, "{what}: own");
                    let (base, shown) = (pv(&base_p, &x.path), pv(&shown_p, &x.path));
                    close(x.base, base, &what);
                    close(x.shown, shown, &what);
                    let on = o.unwrap_or(0.0);
                    let want = match x.blend {
                        edit::Blend::Add if ADD_FIELDS.contains(&x.path.as_str()) => {
                            close(x.base, x.offset.max(0.0), &what);
                            (x.offset + on).max(0.0)
                        }
                        edit::Blend::Add => {
                            close(x.offset, base, &what);
                            base + on
                        }
                        edit::Blend::Replace => o.unwrap_or(base),
                        edit::Blend::SplitHue => {
                            let sat = x.path.replace("_hue", "_sat");
                            if owns.get(sat.as_str()).is_some_and(|v| *v != 0.0) {
                                on
                            } else {
                                base
                            }
                        }
                        edit::Blend::Max => on.max(base),
                    };
                    close(x.shown, want, &what);
                    if o.is_none() {
                        close(x.shown, x.unset, &what);
                    }
                    if s == 1.0 {
                        if let Some((_, w)) = without.iter().find(|(path, _)| *path == x.path) {
                            let mut w = w.clone();
                            w.preset = Some(id.clone());
                            close(x.unset, pv(&edit::resolve(p, &w), &x.path), &what);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn s10_a62_fine_tune_covers_every_panel_field() {
    use edit::Blend::{Add, Max, Replace, SplitHue};
    let mut want: Vec<(String, edit::Blend)> = Vec::new();
    let mut add = |p: &str, b| want.push((p.to_string(), b));
    for p in [
        "basic.exposure_ev",
        "basic.contrast",
        "basic.highlights",
        "basic.shadows",
        "basic.whites",
        "basic.blacks",
        "basic.skew",
        "basic.temp",
        "basic.tint",
        "basic.vibrance",
        "basic.saturation",
    ] {
        add(p, Add);
    }
    for hue in look::HUES {
        for c in ["h", "s", "l"] {
            add(&format!("basic.hsl.{hue}.{c}"), Add);
        }
    }
    for (p, b) in [
        ("basic.split_tone.shadow_hue", SplitHue),
        ("basic.split_tone.shadow_sat", Add),
        ("basic.split_tone.midtone_hue", SplitHue),
        ("basic.split_tone.midtone_sat", Add),
        ("basic.split_tone.highlight_hue", SplitHue),
        ("basic.split_tone.highlight_sat", Add),
        ("basic.split_tone.balance", Add),
        ("basic.monochrome", Max),
        ("detail.sharpen.amount", Add),
        ("detail.sharpen.radius", Replace),
        ("detail.sharpen.masking", Replace),
        ("detail.nr.luma", Add),
        ("detail.nr.color", Add),
        ("detail.nr.detail", Replace),
        ("detail.clarity", Add),
        ("detail.dehaze", Add),
        ("effects.vignette", Add),
        ("effects.grain.amount", Add),
        ("effects.grain.size", Replace),
        ("effects.fade", Add),
    ] {
        add(p, b);
    }
    let panel = edit::panel();
    let paths: Vec<&String> = panel
        .sections
        .iter()
        .flat_map(|s| &s.controls)
        .flat_map(|c| &c.fields)
        .collect();
    // Each panel field is a fine-tune field with exactly its blend, a curve path, or photo-only; never two of them.
    let mut in_order = Vec::new();
    for p in &paths {
        let blend = edit::blend_of(p);
        let photo_only = edit::PHOTO_ONLY.contains(&p.as_str());
        let curve = p.starts_with("curve.");
        assert_eq!(
            usize::from(blend.is_some()) + usize::from(photo_only) + usize::from(curve),
            1,
            "{p}"
        );
        if let Some(b) = blend {
            assert!(want.contains(&((*p).clone(), b)), "{p}: {b:?}");
            in_order.push(((*p).clone(), b));
        }
    }
    assert_eq!(in_order.len(), want.len());
    for p in edit::PHOTO_ONLY {
        assert!(paths.iter().any(|x| *x == p), "{p}");
    }
    assert_eq!(edit::blend_of("strength"), None);
    let f = edit::fine_tune(&EditDoc::default()).unwrap();
    assert_eq!(
        f.fields
            .iter()
            .map(|x| (x.path.clone(), x.blend))
            .collect::<Vec<_>>(),
        in_order
    );
    assert!(f.fields.iter().all(|x| x.path != "strength"));
}

#[test]
fn s10_a63_fine_tune_drag_round_trip() {
    let tracks = tracks();
    let all = presets::cached();
    let snap = |v: f64, lo: f64, step: f64| lo + ((v - lo) / step).round() * step;
    for look in all.values().step_by(10) {
        let id = ref_of(&look.preset);
        for s in [0.5, 1.0, 1.5] {
            let f0 = edit::fine_tune(&doc_with(Some(&id), s, &[])).unwrap();
            // Removing own gives the tick.
            for x in &f0.fields {
                close(x.shown, x.base, &x.path);
            }
            // Drag every add field at once to a point of its track (the nearest reachable one).
            let mut writes = Vec::new();
            let mut targets = std::collections::HashMap::new();
            for x in f0.fields.iter().filter(|x| x.blend == edit::Blend::Add) {
                let (lo, hi, step) = tracks[&x.path];
                let (olo, ohi) = (x.own_lo, x.own_hi);
                let want = if ADD_FIELDS.contains(&x.path.as_str()) {
                    (-100.0, 100.0)
                } else {
                    (lo, hi)
                };
                assert_eq!((olo, ohi), want, "{}: own range", x.path);
                let t = (lo + (hi - lo) * 0.37).clamp(x.offset + olo, x.offset + ohi);
                let own = snap(t - x.offset, lo, step).clamp(olo, ohi);
                writes.push((x.path.clone(), format!("{own:.4}")));
                targets.insert(x.path.clone(), (t, step));
            }
            let d = doc_with(Some(&id), s, &writes);
            let f1 = edit::fine_tune(&d).unwrap();
            for x in f1.fields.iter().filter(|x| x.blend == edit::Blend::Add) {
                let (t, step) = targets[&x.path];
                assert!(
                    (x.shown - t).abs() <= step / 2.0 + 1e-3,
                    "{} s={s}: shown {} target {t}",
                    x.path,
                    x.shown
                );
            }
            // Another strength keeps own and moves shown by the change of base.
            let s2 = if s == 0.5 { 1.0 } else { 0.5 };
            let mut d2 = d.clone();
            d2.strength = Some(s2);
            let f2 = edit::fine_tune(&d2).unwrap();
            for (a, b) in f1.fields.iter().zip(&f2.fields) {
                assert_eq!(a.own, b.own, "{}", a.path);
                if a.blend != edit::Blend::Add {
                    continue;
                }
                if ADD_FIELDS.contains(&a.path.as_str()) {
                    close(b.shown, (b.offset + b.own.unwrap_or(0.0)).max(0.0), &a.path);
                } else {
                    close(b.shown - a.shown, b.base - a.base, &a.path);
                }
            }
        }
    }
}

#[test]
fn s10_a63_fine_tune_own_below_zero_and_base_past_the_track() {
    let ops = |v: serde_json::Value| -> Vec<edit::Op> { serde_json::from_value(v).unwrap() };
    let tune = |preset, d: &EditDoc| {
        edit::fine_tune_ops(
            &ops(preset),
            &rawflow_core::preset::Normalize::default(),
            0.0,
            d,
        )
    };
    let get = |f: &edit::FineTune, p: &str| f.fields.iter().find(|x| x.path == p).unwrap().clone();
    // A 0..100 add-field with base 40: a negative own lowers it, down to 0 and no further.
    let fade = serde_json::json!([{ "effects": { "fade": 40 } }]);
    let f = get(&tune(fade.clone(), &EditDoc::default()), "effects.fade");
    assert_eq!((f.base, f.offset, f.shown), (40.0, 40.0, 40.0));
    for (own, shown) in [("-15", 25.0), ("-40", 0.0), ("-100", 0.0), ("30", 70.0)] {
        let d = doc_with(None, 1.0, &[("effects.fade".to_string(), own.to_string())]);
        let f = get(&tune(fade.clone(), &d), "effects.fade");
        assert_eq!((f.own, f.shown), (Some(num_of(own)), shown), "{own}");
    }
    assert_eq!(
        code(r#"{"v":2,"ops":[{"effects":{"fade":-101}}]}"#),
        "E_DOC_RANGE"
    );
    // Base 150 on a −100..100 field: the total can pass the track; own stays in range.
    let contrast = serde_json::json!([{ "basic": { "contrast": 100 } }]);
    for (own, shown) in [(None, 150.0), (Some("100"), 250.0), (Some("-100"), 50.0)] {
        let own: Vec<_> = own
            .map(|o| ("basic.contrast".to_string(), o.to_string()))
            .into_iter()
            .collect();
        let d = doc_with(None, 1.5, &own);
        let f = get(&tune(contrast.clone(), &d), "basic.contrast");
        assert_eq!((f.base, f.offset, f.shown), (150.0, 150.0, shown));
    }
}

#[test]
fn s10_a63_from_edit_matches_fine_tune() {
    use edit::Group::{Colour, Detail, Effects, Light, Preset};
    let tracks = tracks();
    let mut rng = Lcg(0x63);
    let owns: Vec<_> = (0..3).map(|_| random_own(&mut rng)).collect();
    let all = presets::cached();
    for look in all.values().step_by(10) {
        let id = ref_of(&look.preset);
        for own in &owns {
            let d = doc_with(Some(&id), 0.7, own);
            let f = edit::fine_tune(&d).unwrap();
            let saved = rawflow_core::preset::from_edit(
                Some(&look.preset),
                &d,
                "Saved",
                &[Preset, Light, Colour, Detail, Effects],
                "t",
            );
            let p = edit::resolve(&saved, &EditDoc::default());
            for x in &f.fields {
                // Own temp and tint are the WB group (never saved).
                if ["basic.temp", "basic.tint"].contains(&x.path.as_str()) {
                    continue;
                }
                let total = x.offset + x.own.unwrap_or(0.0);
                let in_range = match x.blend {
                    edit::Blend::Add => {
                        let (lo, hi, _) = tracks[&x.path];
                        (lo..=hi).contains(&total)
                    }
                    edit::Blend::Replace => true,
                    _ => false,
                };
                if in_range {
                    close(
                        pv(&p, &x.path),
                        x.shown,
                        &format!("{} {}", look.preset.id, x.path),
                    );
                }
            }
        }
    }
}

fn crop_of(d: &EditDoc) -> Option<[f64; 4]> {
    d.ops.iter().find_map(|o| match o {
        Op::Geometry(g) => g.crop,
        _ => None,
    })
}

fn doc_with_crop(c: [f64; 4]) -> EditDoc {
    cur(&format!(
        r#"{{"v":2,"ops":[{{"geometry":{{"crop":[{},{},{},{}]}}}}]}}"#,
        c[0], c[1], c[2], c[3]
    ))
}

#[test]
fn crop_ratio_of_finds_the_menu_id() {
    for aspect in [0.6667, 0.75, 1.5] {
        let r = edit::crop_fit([0., 0., 1., 1.], 1. / aspect).unwrap();
        assert_eq!(edit::crop_ratio_of(r, aspect).as_deref(), Some("1:1"));
    }
    // "original" wins over an equal ratio (3:2 on a 3:2 picture); a free shape has none.
    assert_eq!(
        edit::crop_ratio_of([0., 0., 1., 1.], 1.5).as_deref(),
        Some("original")
    );
    assert_eq!(edit::crop_ratio_of([0.1, 0.1, 0.5, 0.3], 1.6), None);
}

#[test]
fn crop_nudge_snap_cases() {
    use edit::CropHandle::{
        Bottom, BottomLeft, BottomRight, Left, Move, Right, Top, TopLeft, TopRight,
    };
    // Aspect 1.6: 3:2 is a crop fraction of 0.9375 and no other menu entry is near it.
    let a = 1.6;
    let r = [0.1, 0.1, 0.5, 0.5];
    // 0.8% off 3:2 snaps: width from the height, left edge and the other axis untouched.
    let s = edit::crop_nudge_snap(r, Right, -0.0275, 0., a, true).unwrap();
    assert_eq!(s.ratio.as_deref(), Some("3:2"));
    assert!((s.rect[2] / s.rect[3] * a - 1.5).abs() < 1e-3, "{s:?}");
    assert_eq!((s.rect[0], s.rect[1], s.rect[3]), (0.1, 0.1, 0.5));
    // 2.9% off does not: the plain nudge, no ratio.
    let n = edit::crop_nudge(r, Right, -0.0175, 0.).unwrap();
    let s = edit::crop_nudge_snap(r, Right, -0.0175, 0., a, true).unwrap();
    assert_eq!((s.rect, s.ratio), (n, None));
    // Move never snaps (a 3:2 shape still reports its ratio); snap: false is crop_nudge.
    let m = [0.1, 0.1, 0.4688, 0.5];
    let s = edit::crop_nudge_snap(m, Move, 0.01, 0., a, true).unwrap();
    assert_eq!(s.rect, edit::crop_nudge(m, Move, 0.01, 0.).unwrap());
    assert_eq!(s.ratio.as_deref(), Some("3:2"));
    let s = edit::crop_nudge_snap(r, Right, -0.0275, 0., a, false).unwrap();
    assert_eq!(s.rect, edit::crop_nudge(r, Right, -0.0275, 0.).unwrap());
    // Every edge and corner keeps its far edge(s) within 1e-4.
    let r = [0.2, 0.2, 0.3, 0.32];
    for (h, dx, dy) in [
        (Left, 0.002, 0.),
        (Right, -0.002, 0.),
        (Top, 0., 0.002),
        (Bottom, 0., -0.002),
        (TopLeft, 0.002, 0.002),
        (TopRight, -0.002, 0.002),
        (BottomLeft, 0.002, -0.002),
        (BottomRight, -0.002, -0.002),
    ] {
        let s = edit::crop_nudge_snap(r, h, dx, dy, a, true).unwrap();
        assert_eq!(s.ratio.as_deref(), Some("3:2"), "{h:?}");
        let [x, y, w, hh] = s.rect;
        assert!((w / hh * a - 1.5).abs() < 2e-3, "{h:?} {:?}", s.rect);
        if matches!(h, Left | TopLeft | BottomLeft) {
            assert!((x + w - 0.5).abs() <= 1e-4, "{h:?} {:?}", s.rect);
        } else if matches!(h, Right | TopRight | BottomRight) {
            assert!((x - 0.2).abs() <= 1e-4, "{h:?} {:?}", s.rect);
        }
        if matches!(h, Top | TopLeft | TopRight) {
            assert!((y + hh - 0.52).abs() <= 1e-4, "{h:?} {:?}", s.rect);
        } else if matches!(h, Bottom | BottomLeft | BottomRight) {
            assert!((y - 0.2).abs() <= 1e-4, "{h:?} {:?}", s.rect);
        }
    }
    // A snap that would leave 0..1 is skipped.
    let r = [0.6, 0.1, 0.4, 0.43];
    let n = edit::crop_nudge(r, Right, 0.1, 0.).unwrap();
    let s = edit::crop_nudge_snap(r, Right, 0.1, 0., a, true).unwrap();
    assert_eq!((s.rect, s.ratio), (n, None));
}

/// A crop turns with the picture: still square in pixels after a quarter turn, and four turns are none.
#[test]
fn rotate_by_turns_the_crop() {
    use rawflow_core::geometry::{crop_space, Geometry};
    let g = |rotate| Geometry {
        rotate,
        straighten: 0.,
        crop: [0., 0., 1., 1.],
        flip_h: false,
        flip_v: false,
        vertical: 0.0,
        horizontal: 0.0,
        uncropped: false,
    };
    let full = (3000, 2000);
    let (_, a0) = crop_space(&g(0), 1, full);
    let sq = edit::crop_fit([0., 0., 1., 1.], 1. / a0).unwrap();
    let d = doc_with_crop([sq[0], sq[1], sq[2], sq[3]]);
    let turned = edit::rotate_by(&d, 1);
    let c = crop_of(&turned).unwrap();
    let (_, a1) = crop_space(&g(90), 1, full);
    assert!((c[2] / c[3] * a1 - 1.).abs() < 1e-3, "{c:?} {a1}");
    // Clockwise: the top-left corner goes to the top-right.
    let tl = crop_of(&edit::rotate_by(&doc_with_crop([0., 0., 0.2, 0.3]), 1)).unwrap();
    assert_eq!(tl, [0.7, 0., 0.3, 0.2]);
    let d = doc_with_crop([0.1, 0.2, 0.3, 0.4]);
    let mut t = d.clone();
    for _ in 0..4 {
        t = edit::rotate_by(&t, 1);
    }
    assert_eq!(crop_of(&t), Some([0.1, 0.2, 0.3, 0.4]));
    assert_eq!(
        edit::rotate_by(&d, -1),
        edit::rotate_by(&edit::rotate_by(&d, 1), 2)
    );
}

#[test]
fn flip_by_mirrors_the_crop() {
    let d = doc_with_crop([0.1, 0.2, 0.3, 0.4]);
    let h = edit::flip_by(&d, true);
    assert_eq!(crop_of(&h), Some([0.6, 0.2, 0.3, 0.4]));
    assert!(h.to_canonical_json().contains(r#""flip_h":true"#));
    let v = edit::flip_by(&d, false);
    assert_eq!(crop_of(&v), Some([0.1, 0.4, 0.3, 0.4]));
    assert_eq!(edit::flip_by(&h, true), d);
}

/// The resolved geometry of the document's geometry op.
fn geom_of(d: &EditDoc) -> rawflow_core::geometry::Geometry {
    d.ops
        .iter()
        .find_map(|o| match o {
            Op::Geometry(g) => Some(rawflow_core::geometry::Geometry {
                rotate: g.rotate.unwrap_or(0),
                straighten: g.straighten.unwrap_or(0.0),
                crop: g.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]),
                flip_h: g.flip_h.unwrap_or(false),
                flip_v: g.flip_v.unwrap_or(false),
                vertical: g.vertical.unwrap_or(0.0),
                horizontal: g.horizontal.unwrap_or(0.0),
                uncropped: false,
            }),
            _ => None,
        })
        .unwrap_or_default()
}

/// With one flip set the visible picture still turns the way asked: pixel (x, y) of the output before a clockwise turn is
/// pixel (h−1−y, x) after it and shows the same source position (crop included), also for negative turns.
#[test]
fn rotate_by_under_a_flip_turns_the_visible_picture() {
    use rawflow_core::geometry::{output_size, output_to_source};
    let full = (400, 300);
    for flips in [
        r#""flip_h":true"#,
        r#""flip_v":true"#,
        r#""flip_h":true,"flip_v":true"#,
    ] {
        for rotate in [0, 90] {
            for crop in ["[0,0,0.5,0.5]", "[0.25,0.5,0.5,0.25]"] {
                let d0 = cur(&format!(
                    r#"{{"v":2,"ops":[{{"geometry":{{"rotate":{rotate},{flips},"crop":{crop}}}}}]}}"#
                ));
                for q in [1, -1, 2, -3] {
                    let d1 = edit::rotate_by(&d0, q);
                    let (g0, g1) = (geom_of(&d0), geom_of(&d1));
                    let (w0, h0) = output_size(&g0, 1, full);
                    assert_eq!(
                        output_size(&g1, 1, full),
                        if q % 2 == 0 { (w0, h0) } else { (h0, w0) }
                    );
                    for (x, y) in [(0, 0), (w0 - 1, 0), (0, h0 - 1), (w0 / 2, h0 / 3)] {
                        let (mut px, mut py, mut w, mut h) = (x, y, w0, h0);
                        for _ in 0..q.rem_euclid(4) {
                            (px, py, w, h) = (h - 1 - py, px, h, w);
                        }
                        let a = output_to_source(x as f32, y as f32, &g0, 1, None, full);
                        let b = output_to_source(px as f32, py as f32, &g1, 1, None, full);
                        assert!(
                            (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01,
                            "{flips} {rotate} {crop} q={q} ({x},{y}): {a:?} {b:?}"
                        );
                    }
                }
            }
        }
    }
}

/// A flip mirrors the straighten angle too: the output turns into its mirror image on the same source content.
#[test]
fn flip_by_negates_straighten() {
    use rawflow_core::geometry::{output_size, output_to_source};
    let full = (400, 300);
    let d0 = cur(r#"{"v":2,"ops":[{"geometry":{"straighten":2,"crop":[0.1,0.2,0.5,0.4]}}]}"#);
    let d1 = edit::flip_by(&d0, true);
    let (g0, g1) = (geom_of(&d0), geom_of(&d1));
    assert_eq!(g1.straighten, -2.0);
    assert!(g1.flip_h);
    let (w, h) = output_size(&g0, 1, full);
    assert_eq!(output_size(&g1, 1, full), (w, h));
    for (x, y) in [
        (0, 0),
        (w - 1, 0),
        (0, h - 1),
        (w - 1, h - 1),
        (w / 2, h / 2),
    ] {
        let a = output_to_source(x as f32, y as f32, &g0, 1, None, full);
        let b = output_to_source((w - 1 - x) as f32, y as f32, &g1, 1, None, full);
        assert!(
            (a.0 - b.0).abs() < 1.5 && (a.1 - b.1).abs() < 1.5,
            "({x},{y}): {a:?} {b:?}"
        );
    }
    // No straighten stays absent; zero never turns into -0.
    assert!(!edit::flip_by(&doc_with_crop([0.1, 0.2, 0.3, 0.4]), true)
        .to_canonical_json()
        .contains("straighten"));
}

#[test]
fn geometry_perspective_round_trip_and_validation() {
    // Old document without vertical/horizontal round-trips unchanged.
    let old =
        r#"{"v":2,"ops":[{"geometry":{"rotate":90,"straighten":2.5,"crop":[0.1,0.1,0.8,0.8]}}]}"#;
    let d_old = cur(old);
    assert_eq!(d_old.to_canonical_json(), old);
    let g_old = geom_of(&d_old);
    assert_eq!((g_old.vertical, g_old.horizontal), (0.0, 0.0));

    // Explicit 0 values are pruned so canonical JSON matches the old document.
    let zero = r#"{"v":2,"ops":[{"geometry":{"rotate":90,"straighten":2.5,"crop":[0.1,0.1,0.8,0.8],"vertical":0,"horizontal":0}}]}"#;
    assert_eq!(cur(zero).to_canonical_json(), old);

    // Non-zero values in -100..=100 parse, canonicalise, resolve into Params, and pass to_v1.
    let mut d = EditDoc::default();
    d.set("geometry.vertical", "35").unwrap();
    d.set("geometry.horizontal", "-20").unwrap();
    let json = d.to_canonical_json();
    let back = cur(&json);
    assert_eq!(back.to_canonical_json(), json);
    let g = geom_of(&back);
    assert_eq!((g.vertical, g.horizontal), (35.0, -20.0));
    assert!(edit::to_v1(&back).is_ok());

    // Bounds: ±100 accepted, outside ±100 rejected with E_DOC_RANGE.
    for ok in [
        r#"{"v":2,"ops":[{"geometry":{"vertical":100,"horizontal":-100}}]}"#,
        r#"{"v":2,"ops":[{"geometry":{"vertical":-100,"horizontal":100}}]}"#,
    ] {
        cur(ok);
    }
    for bad in [
        r#"{"v":2,"ops":[{"geometry":{"vertical":100.5}}]}"#,
        r#"{"v":2,"ops":[{"geometry":{"vertical":-101}}]}"#,
        r#"{"v":2,"ops":[{"geometry":{"horizontal":101}}]}"#,
        r#"{"v":2,"ops":[{"geometry":{"horizontal":-100.1}}]}"#,
    ] {
        assert_eq!(code(bad), "E_DOC_RANGE", "{bad}");
    }
}

// ---------- S01-A40: retouch spots ----------

fn heal(x: f64) -> edit::Spot {
    edit::Spot {
        kind: edit::SpotKind::Heal,
        x,
        y: 0.4,
        r: 0.02,
        feather: 0.5,
        sx: Some(0.6),
        sy: Some(0.7),
    }
}

#[test]
fn s01_a40_retouch_round_trips_and_an_empty_list_is_no_edit() {
    let text = r#"{"v":2,"ops":[{"retouch":{"spots":[
{"kind":"heal","x":0.5,"y":0.4,"r":0.02,"sx":0.6,"sy":0.7},
{"kind":"red_eye","x":0.1,"y":0.2,"r":0.001,"feather":1}]}},{"geometry":{"rotate":90}}]}"#;
    let d = cur(text);
    assert_eq!(d.spots()[0], heal(0.5), "feather defaults to 0.5");
    let s = d.to_canonical_json();
    assert_eq!(cur(&s), {
        let mut d = d.clone();
        d.ops.rotate_left(1); // geometry, then retouch
        d
    });
    assert_eq!(cur(&s).to_canonical_json(), s);

    let mut empty = cur(r#"{"v":2,"ops":[{"retouch":{"spots":[]}}]}"#);
    assert_eq!(
        empty.to_canonical_json(),
        EditDoc::default().to_canonical_json()
    );
    empty.add_spot(heal(0.5)).unwrap();
    empty.add_spot(heal(0.3)).unwrap();
    assert_eq!(empty.remove_spot(0).unwrap(), heal(0.5));
    assert_eq!(empty.remove_spot(1).unwrap_err().code(), "E_ARG");
    assert_eq!(empty.remove_spot(0).unwrap(), heal(0.3));
    assert_eq!(empty, EditDoc::default());
    // The photo's spots reach the render as stored, at any strength; "before" has none.
    let mut d = d;
    d.strength = Some(0.5);
    let preset = presets::find("true-natural").unwrap().preset;
    assert_eq!(edit::resolve(&preset, &d).retouch, d.spots());
    assert!(edit::before_doc(&d).spots().is_empty());
}

#[test]
fn s01_a40_retouch_errors_name_the_spot() {
    let bad = |f: &dyn Fn(&mut edit::Spot)| {
        let mut d = EditDoc::default();
        for x in [0.1, 0.2, 0.3] {
            d.add_spot(heal(x)).unwrap();
        }
        let before = d.clone();
        let mut s = heal(0.5);
        f(&mut s);
        let e = d.add_spot(s).unwrap_err();
        assert_eq!(d, before, "nothing added");
        assert_eq!(e.code(), "E_DOC_INVALID");
        e.detail()["path"].as_str().unwrap().to_string()
    };
    assert_eq!(bad(&|s| s.x = -0.1), "retouch.spots[3].x");
    assert_eq!(bad(&|s| s.y = 1.1), "retouch.spots[3].y");
    assert_eq!(bad(&|s| s.r = 0.0009), "retouch.spots[3].r");
    assert_eq!(bad(&|s| s.r = 0.26), "retouch.spots[3].r");
    assert_eq!(bad(&|s| s.feather = 1.5), "retouch.spots[3].feather");
    assert_eq!(bad(&|s| s.sx = Some(2.0)), "retouch.spots[3].sx");
    assert_eq!(bad(&|s| s.x = f64::NAN), "retouch.spots[3].x");
    assert_eq!(bad(&|s| s.r = f64::INFINITY), "retouch.spots[3].r");
    assert_eq!(bad(&|s| s.sx = None), "retouch.spots[3].sx");
    assert_eq!(bad(&|s| s.sy = None), "retouch.spots[3].sy");
    assert_eq!(
        bad(&|s| s.kind = edit::SpotKind::RedEye),
        "retouch.spots[3].sx"
    );
    let mut d = EditDoc::default();
    for _ in 0..edit::MAX_SPOTS {
        d.add_spot(heal(0.5)).unwrap();
    }
    let e = d.add_spot(heal(0.5)).unwrap_err();
    assert_eq!(e.detail()["path"], "retouch.spots");
    // What serde refuses names the list.
    for spot in [
        r#"{"kind":"smudge","x":0.5,"y":0.5,"r":0.01}"#,
        r#"{"kind":"red_eye","x":0.5,"y":0.5}"#,
        r#"{"kind":"red_eye","x":0.5,"y":0.5,"r":0.01,"angle":3}"#,
    ] {
        let text = format!(r#"{{"v":2,"ops":[{{"retouch":{{"spots":[{spot}]}}}}]}}"#);
        let e = EditDoc::parse(&text).unwrap_err();
        assert_eq!(
            (e.code(), e.detail()["path"].as_str()),
            ("E_DOC_INVALID", Some("ops.retouch.spots"))
        );
    }
}

#[test]
fn s01_a40_retouch_is_pasted_only_when_asked_and_never_in_a_preset() {
    use edit::Group;
    let mut src = EditDoc::default();
    src.add_spot(heal(0.5)).unwrap();
    let to = EditDoc::default();
    let paste = rawflow_core::workflow::paste;
    assert!(paste(&to, &src, &Group::PASTE_DEFAULT).spots().is_empty());
    let only = [Group::parse("retouch").unwrap()];
    assert_eq!(paste(&to, &src, &only).spots(), src.spots());
    assert_eq!(edit::reset_group(&src, Group::Retouch), to);
    let e = edit::validate_preset_ops(&src.ops).unwrap_err();
    assert_eq!(e.detail()["path"], "retouch");
}
