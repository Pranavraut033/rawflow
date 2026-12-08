// SPDX-License-Identifier: GPL-3.0-or-later
//! v2 edit document (spec S01 §3.1–3.6): acceptance cases that concern the document only.
//! S01-A11 (preset validation) belongs to the preset loader; the pixel-hash half of S01-A8 and the
//! curve half of S01-A12 need the S02 pipeline and come later.
//! S01-A6 is only half tested here: the pixel half for `curve`, `detail.sharpen`, `detail.nr`,
//! `basic.wb_pick`, `basic.wb_preset`, `geometry.flip_h/flip_v` and `optics.distortion` waits for
//! Phase 2 (S02); Phase 1 does not render those fields, so only the document half (the v1 `Params`
//! and the canonical form) is checked.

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
    format!("{:?}", resolve(&look.preset, &v1))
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
    let more: [(&str, i64, i64); 16] = [
        ("basic.split_tone.shadow_hue", 0, 36000),
        ("basic.split_tone.highlight_hue", 0, 36000),
        ("basic.split_tone.shadow_sat", 0, 10000),
        ("basic.split_tone.highlight_sat", 0, 10000),
        ("basic.split_tone.balance", -10000, 10000),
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
    assert_eq!(look.preset.key(), "true-natural@1.0.0");

    // A different version than the installed one, or an id that is not installed, is missing.
    let mut other = d.clone();
    other.preset = Some("true-natural@9.9.9".into());
    assert_eq!(edit::to_v1(&other).unwrap_err().code(), "E_PRESET_MISSING");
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
        format!("{:?}", resolve(&look.preset, &v1)),
        format!("{:?}", resolve(&look.preset, &original))
    );
    let s = d.to_canonical_json();
    assert_eq!(cur(&s).to_canonical_json(), s);
}

// ---------- S01-A9 ----------

#[test]
fn s01_a9_newer_document_is_kept_byte_for_byte() {
    let raw = "{\"v\":3, \"ops\":[{\"future\":{}}]}\n";
    match EditDoc::parse(raw).unwrap() {
        Loaded::Newer { v, raw: kept } => {
            assert_eq!(v, 3);
            assert_eq!(kept, raw);
        }
        l => panic!("{l:?}"),
    }
    assert!(matches!(
        EditDoc::parse(r#"{"v":99999999999}"#).unwrap(),
        Loaded::Newer { v: 99999999999, .. }
    ));
    let e = EditError::DocNewer { v: 3 };
    assert_eq!(e.code(), "E_DOC_NEWER");
    assert_eq!(e.detail()["v"], 3);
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
        resolve(&look.preset, &edit::to_v1(&d).unwrap().1)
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
