// SPDX-License-Identifier: GPL-3.0-or-later
//! S06 preset schema 2 (cluster P1): parse, validate, canonical JSON, fingerprint, `same`, `slug`,
//! the built-in files and the id-only lookup. Test names start with the case id.

mod common;

use rawflow_core::edit::{self, EditDoc, Group, Loaded, Op};
use rawflow_core::library::{ExportState, Library, Origin, Setting, StateDoc};
use rawflow_core::look::{self, Params};
use rawflow_core::preset::{self, DerivedFrom, InstallOutcome, Preset, PresetError, PresetState};
use rawflow_core::presets;
use rawflow_core::render::{self, develop, quantize8, set_exact_math};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/presets")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(name)).unwrap()
}

/// The smallest valid schema-2 preset as JSON.
fn base() -> Value {
    json!({
        "schema": 2,
        "id": "t-one",
        "name": "Test One",
        "version": "1.0.0",
        "attribution": { "authors": [{ "name": "Tester" }] }
    })
}

/// `base` changed by `f`, parsed.
fn with(f: impl FnOnce(&mut Value)) -> Result<Preset, PresetError> {
    let mut v = base();
    f(&mut v);
    preset::parse(&v.to_string())
}

fn lut_ref() -> Value {
    json!({ "file": "x.cube", "input_space": "srgb_display", "strength": 1.0 })
}

#[track_caller]
fn invalid_at(r: Result<Preset, PresetError>, path: &str) {
    match r {
        Err(e @ PresetError::Invalid { .. }) => {
            assert_eq!(e.code(), "E_PRESET_INVALID");
            assert_eq!(e.detail()["path"], path, "{e}");
        }
        other => panic!("expected E_PRESET_INVALID at {path}, got {other:?}"),
    }
}

fn chars(n: usize) -> String {
    "x".repeat(n)
}

fn derived(n: usize) -> Value {
    json!((0..n)
        .map(|i| json!({ "id": "", "version": "", "name": format!("N{i}"), "authors": [] }))
        .collect::<Vec<_>>())
}

// ---------- S06-A1 ----------

#[test]
fn s06_a1_limits_parse_and_one_over_fails() {
    let at_limit = with(|v| {
        v["id"] = json!(chars(64));
        v["name"] = json!(chars(60));
        v["description"] = json!(chars(280));
        v["tags"] = json!(vec![chars(24); 8]);
        v["attribution"]["derived_from"] = derived(8);
    });
    let p = at_limit.unwrap();
    assert_eq!(p.id.len(), 64);
    assert_eq!(p.attribution.derived_from.len(), 8);

    invalid_at(with(|v| v["id"] = json!(chars(65))), "id");
    invalid_at(with(|v| v["name"] = json!(chars(61))), "name");
    invalid_at(
        with(|v| v["description"] = json!(chars(281))),
        "description",
    );
    invalid_at(with(|v| v["tags"] = json!(vec!["t"; 9])), "tags");
    invalid_at(with(|v| v["tags"] = json!([chars(25)])), "tags[0]");
    invalid_at(
        with(|v| v["attribution"]["derived_from"] = derived(9)),
        "attribution.derived_from",
    );
    // Characters, not bytes: 60 two-byte characters are a name.
    assert!(with(|v| v["name"] = json!("é".repeat(60))).is_ok());
}

// ---------- S06-A2 ----------

#[test]
fn s06_a2_ranges_and_grammar() {
    invalid_at(
        with(|v| v["normalize"] = json!({ "exposure_target_ev": 2.5 })),
        "normalize.exposure_target_ev",
    );
    invalid_at(
        with(|v| {
            v["lut"] = lut_ref();
            v["lut"]["strength"] = json!(1.6);
        }),
        "lut.strength",
    );
    invalid_at(
        with(|v| v["normalize"] = json!({ "auto_wb": "max" })),
        "normalize.auto_wb",
    );
    invalid_at(with(|v| v["category"] = json!("films")), "category");
    invalid_at(
        with(|v| {
            v["lut"] = lut_ref();
            v["lut"]["input_space"] = json!("linear");
        }),
        "lut.input_space",
    );
    invalid_at(with(|v| v["version"] = json!("1.0")), "version");
    invalid_at(with(|v| v["name"] = json!("A\u{7}B")), "name");
    invalid_at(with(|v| v["extra"] = json!(1)), "extra");
    invalid_at(with(|v| v["id"] = json!("My_Look")), "id");
    // The in-range edges parse; every category is accepted.
    assert!(
        with(|v| v["normalize"] = json!({ "exposure_target_ev": -2.0, "auto_wb": "off" })).is_ok()
    );
    for c in [
        "film-colour",
        "black-and-white",
        "portrait",
        "landscape",
        "cinematic",
        "vintage",
        "travel-street",
        "food-lifestyle",
        "night",
        "warm-cool",
        "utility",
    ] {
        let p = with(|v| v["category"] = json!(c)).unwrap();
        assert_eq!(p.category.id(), c);
    }
}

// ---------- S06-A3 ----------

#[test]
fn s06_a3_excluded_ops_are_refused_at_their_position() {
    for op in [
        json!({ "geometry": { "rotate": 90 } }),
        json!({ "optics": { "distortion": false } }),
        json!({ "retouch": { "spots": [{ "kind": "red_eye", "x": 0.5, "y": 0.5, "r": 0.01 }] } }),
        json!({ "retouch": { "spots": [] } }),
        json!({ "local": { "masks": [] } }),
        json!({ "local": { "masks": [{ "parts": [{ "shape": { "subject": { "model": "m" } } }] }] } }),
        json!({ "heal": {} }),
        json!({ "mask": {} }),
    ] {
        invalid_at(
            with(|v| v["look"] = json!({ "ops": [op.clone()] })),
            "look.ops[0]",
        );
    }
    // The four allowed kinds parse together.
    let p = with(|v| {
        v["look"] = json!({ "ops": [
            { "basic": { "contrast": 10 } },
            { "curve": { "luma": [[0, 0], [1, 1]] } },
            { "detail": { "clarity": 5 } },
            { "effects": { "vignette": -5 } },
        ] })
    })
    .unwrap();
    assert_eq!(p.look.ops.len(), 4);
}

// ---------- S06-A4 ----------

#[test]
fn s06_a4_excluded_fields_and_ranges_name_their_path() {
    fn ops(op: Value) -> impl FnOnce(&mut Value) {
        move |v| v["look"] = json!({ "ops": [op] })
    }
    invalid_at(
        with(ops(json!({ "basic": { "wb_preset": "daylight" } }))),
        "look.ops[0].basic.wb_preset",
    );
    invalid_at(
        with(ops(json!({ "basic": { "wb_pick": [1, 1] } }))),
        "look.ops[0].basic.wb_pick",
    );
    invalid_at(with(|v| v["strength"] = json!(1)), "strength");
    invalid_at(
        with(|v| v["normalize"] = json!({ "subject_lift": 0.5 })),
        "normalize.subject_lift",
    );
    invalid_at(
        with(|v| {
            v["look"] = json!({ "ops": [
                { "basic": { "contrast": 1 } },
                { "basic": { "contrast": 2 } },
            ] })
        }),
        "look.ops[1]",
    );
    invalid_at(
        with(ops(json!({ "curve": { "luma": [[0, 0]] } }))),
        "look.ops[0].curve.luma",
    );
    invalid_at(
        with(ops(json!({ "basic": { "exposure_ev": 3.5 } }))),
        "look.ops[0].basic.exposure_ev",
    );
    // S06-A49's path form for a range.
    invalid_at(
        with(ops(json!({ "basic": { "contrast": 101 } }))),
        "look.ops[0].basic.contrast",
    );
    // An unknown field inside an op names its kind and place.
    invalid_at(
        with(ops(json!({ "basic": { "bogus": 1 } }))),
        "look.ops[0].basic.bogus",
    );
    invalid_at(
        with(ops(json!({ "basic": { "hsl": { "red": { "z": 1 } } } }))),
        "look.ops[0].basic.hsl.red.z",
    );
    // A huge number gives a short reason.
    match with(ops(json!({ "basic": { "exposure_ev": 1e300 } }))) {
        Err(PresetError::Invalid { why, .. }) => assert!(why.len() < 40, "{why}"),
        other => panic!("{other:?}"),
    }
}

// ---------- S06-A5 ----------

/// A chart that is not flat: a ramp, a hue sweep and an over-range strip.
fn chart() -> (Vec<[f32; 3]>, usize, usize) {
    let (w, h) = (64usize, 32usize);
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = (
                (i % w) as f32 / (w - 1) as f32,
                (i / w) as f32 / (h - 1) as f32,
            );
            [
                0.02 + 1.6 * x * x,
                0.02 + 0.8 * y + 0.2 * x,
                0.01 + 0.5 * (1.0 - x) * (1.0 - y) + 0.3 * y,
            ]
        })
        .collect();
    (px, w, h)
}

fn render_bytes(p: &Params, lut: Option<&rawflow_core::lut::Lut>) -> Vec<u8> {
    let (mut px, w, h) = chart();
    quantize8(&develop(&mut px, w, h, 0.0, p, lut, 42, None, 1.0)).into_raw()
}

#[test]
fn s06_a5_schema_1_fixture_splits_and_renders_like_v1() {
    set_exact_math(true);
    let text = read("every-field-v1.json");
    let old: look::Preset = serde_json::from_str(&text).unwrap();
    let new = preset::parse_builtin(&text).unwrap();
    assert_eq!(new.schema, 2);
    assert_eq!(new.category, preset::Category::Utility);
    assert!(new.lut.is_some());

    // The split: clarity to detail; fade, vignette, grain to effects; the rest to basic.
    let kinds: Vec<&str> = new
        .look
        .ops
        .iter()
        .map(|o| match o {
            Op::Basic(b) => {
                assert_eq!(b.exposure_ev, Some(0.3));
                assert_eq!(b.contrast, Some(18.0));
                assert_eq!(b.monochrome, Some(true));
                assert_eq!(b.split_tone.as_ref().unwrap().balance, Some(-12.0));
                assert_eq!(
                    b.hsl.as_ref().unwrap().magenta.as_ref().unwrap().s,
                    Some(13.0)
                );
                "basic"
            }
            Op::Detail(d) => {
                assert_eq!(d.clarity, Some(24.0));
                "detail"
            }
            Op::Effects(e) => {
                assert_eq!((e.fade, e.vignette), (Some(14.0), Some(-26.0)));
                let g = e.grain.as_ref().unwrap();
                assert_eq!((g.amount, g.size), (Some(28.0), Some(1.8)));
                "effects"
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(kinds, ["basic", "detail", "effects"]);

    // The render: the same bytes, and the same resolved parameters (the chart does not use `auto_wb`).
    let dir = fixtures().join("every-field-v1.json");
    let look = presets::load_checked(&dir, &[]).unwrap();
    assert!(look.lut.is_some());
    assert_eq!(look.preset, new);
    for doc in [
        r#"{"v":1,"ops":[]}"#,
        r#"{"v":1,"strength":0.7,"ops":[{"basic":{"contrast":10,"grain":{"size":2.5},"clarity":15}}]}"#,
        r#"{"v":1,"strength":0,"ops":[{"basic":{"exposure_ev":0.2}}]}"#,
        r#"{"v":1,"strength":1.5,"normalize":{"auto_wb":"off","exposure_target_ev":0.3},"ops":[{"basic":{"monochrome":true}}]}"#,
    ] {
        let v1doc = look::EditDoc::from_json(doc).unwrap();
        let Loaded::Current(v2doc) = EditDoc::parse(doc).unwrap() else {
            panic!("newer");
        };
        let a = look::resolve(&old, &v1doc);
        let b = edit::resolve(&look.preset, &v2doc);
        assert_eq!(format!("{a:?}"), format!("{b:?}"), "{doc}");
        assert_eq!(
            render_bytes(&a, look.lut.as_ref()),
            render_bytes(&b, look.lut.as_ref()),
            "{doc}"
        );
    }
}

/// The category of each built-in (`docs/v2/preset-catalogue.md`).
const BUILTIN_CATEGORIES: [(&str, &str); 19] = [
    ("cool-negative", "film-colour"),
    ("film-soft-negative", "film-colour"),
    ("film-vivid-slide", "film-colour"),
    ("muted-slide", "film-colour"),
    ("warm-negative-400", "film-colour"),
    ("film-grain-mono", "black-and-white"),
    ("mono-classic", "black-and-white"),
    ("mono-hicon-street", "black-and-white"),
    ("street-mono-landscape", "black-and-white"),
    ("street-mono-standard", "black-and-white"),
    ("vivid-landscape", "landscape"),
    ("teal-amber", "cinematic"),
    ("moody-dark", "cinematic"),
    ("faded-retro", "vintage"),
    ("neon-coast", "travel-street"),
    ("night-city", "night"),
    ("golden-hour-boost", "warm-cool"),
    ("true-natural", "utility"),
    ("clean-bright", "utility"),
];

/// The 19 files are schema 2 with their category; they render as v1 recorded
/// (`golden.rs` `s02_a2_v1_hashes_exact`).
#[test]
fn s06_a5_builtin_files_are_schema_2_with_their_category() {
    // The folder holds more presets once the catalogue lands (R1); these are the 19 that existed.
    let files = presets::preset_files(&presets::presets_dir());
    let category_of = |id: &str| {
        BUILTIN_CATEGORIES
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, c)| *c)
    };
    let mut seen = 0;
    for f in &files {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
        let id = v["id"].as_str().unwrap();
        let Some(want) = category_of(id) else {
            continue;
        };
        seen += 1;
        assert_eq!(v["schema"], 2, "{id}");
        assert_eq!(v["category"], want, "{id}");
        assert_eq!(v["attribution"]["verified"], true, "{id}");
    }
    assert_eq!(seen, 19);
    let mut listed_seen = 0;
    for e in &presets::list() {
        let id = e.id.split('@').next().unwrap();
        assert!(e.builtin && e.state == presets::PresetState::Ok, "{id}");
        if let Some(want) = category_of(id) {
            listed_seen += 1;
            assert_eq!(e.category, want, "{id}");
        }
    }
    assert_eq!(listed_seen, 19);
}

// ---------- S06-A6, S06-A7 ----------

#[test]
fn s06_a6_newer_schema_is_never_partly_read() {
    let e = preset::parse(r#"{"schema":4,"future":1}"#).unwrap_err();
    assert_eq!(e, PresetError::Newer { schema: 4 });
    assert_eq!(e.code(), "E_PRESET_NEWER");
    assert_eq!(e.detail()["schema"], 4);
    assert_eq!(
        e.to_string(),
        "This preset was made by a newer rawflow. Update rawflow to use it."
    );
    // Even a file whose other fields are broken is just newer.
    assert_eq!(
        preset::parse(r#"{"schema":99,"id":5}"#).unwrap_err(),
        PresetError::Newer { schema: 99 }
    );
}

#[test]
fn s06_a7_absent_or_bad_schema_is_invalid() {
    for text in [
        r#"{"schema":0}"#,
        r#"{"schema":-1}"#,
        r#"{"schema":2.5}"#,
        r#"{"schema":"2"}"#,
        r#"{"schema":null}"#,
        r#"{"id":"a"}"#,
    ] {
        match preset::parse(text) {
            Err(e @ PresetError::Invalid { .. }) => {
                assert_eq!(e.detail()["path"], "schema", "{text}")
            }
            other => panic!("{text}: {other:?}"),
        }
    }
}

// ---------- S06-A9 ----------

#[test]
fn s06_a9_the_version_in_a_photos_reference_is_informational() {
    let mut doc = edit::implicit();
    let installed = edit::to_v1(&doc).unwrap().0.preset;
    doc.preset = Some("true-natural@0.9.0".to_string());
    let (look, _) = edit::to_v1(&doc).expect("no E_PRESET_MISSING for another version");
    assert_eq!(look.preset, installed);
    assert_eq!(
        format!("{:?}", edit::resolve(&look.preset, &doc)),
        format!("{:?}", edit::resolve(&installed, &edit::implicit()))
    );
    // An id that is not installed is still missing, whatever the version.
    doc.preset = Some("no-such-look@1.0.0".to_string());
    assert_eq!(edit::to_v1(&doc).unwrap_err().code(), "E_PRESET_MISSING");
}

// ---------- S06-A52 ----------

#[test]
fn s06_a52_schema_1_derived_from_moves_to_notes() {
    let v1 = |notes: &str| {
        format!(
            r#"{{"schema":1,"id":"d","name":"D","version":"1.0.0","attribution":{{"authors":[{{"name":"x"}}],{notes}
               "derived_from":[{{"name":"N","license":"L","source_url":"U","changes":"C"}}]}}}}"#
        )
    };
    let p = preset::parse(&v1("")).unwrap();
    assert_eq!(
        p.attribution.derived_from,
        [DerivedFrom {
            id: String::new(),
            version: String::new(),
            name: "N".into(),
            authors: vec![]
        }]
    );
    assert_eq!(p.attribution.notes.as_deref(), Some("L\nU\nC"));
    // With notes already there, three lines are added.
    let p = preset::parse(&v1(r#""notes":"keep","#)).unwrap();
    let notes = p.attribution.notes.unwrap();
    assert_eq!(notes.lines().collect::<Vec<_>>(), ["keep", "L", "U", "C"]);

    // A control character in a folded line becomes a space; the notes stay valid.
    let tabs = r#"{"schema":1,"id":"d","name":"D","version":"1.0.0","attribution":{"authors":[{"name":"x"}],
           "derived_from":[{"name":"N","changes":"a\tb\r\nc"}]}}"#;
    assert_eq!(
        preset::parse(tabs).unwrap().attribution.notes.as_deref(),
        Some("a b  c")
    );

    // An unknown field in `adjust` names it.
    invalid_at(
        preset::parse(
            r#"{"schema":1,"id":"d","name":"D","version":"1.0.0","adjust":{"bogus":1},"attribution":{"authors":[{"name":"x"}]}}"#,
        ),
        "adjust.bogus",
    );

    // A preset's own id of "" is invalid, in both schemas.
    invalid_at(with(|v| v["id"] = json!("")), "id");
    invalid_at(
        preset::parse(
            r#"{"schema":1,"id":"","name":"D","version":"1.0.0","attribution":{"authors":[{"name":"x"}]}}"#,
        ),
        "id",
    );
}

// ---------- S06-A53 (slug) ----------

#[test]
fn s06_a53_slug_rules() {
    assert_eq!(preset::slug("Warm Dusk"), "warm-dusk");
    assert_eq!(preset::slug("  Été --- 100%  "), "t-100");
    assert_eq!(preset::slug("日本"), "preset");
    assert_eq!(preset::slug(""), "preset");
    assert_eq!(preset::slug(&"a".repeat(80)).len(), 50);
    assert_eq!(preset::slug("A_b.C"), "a-b-c");
}

// ---------- S06-A54 ----------

fn lut_bytes(id: &str) -> Vec<u8> {
    std::fs::read(presets::presets_dir().join(format!("luts/{id}.cube"))).unwrap()
}

#[test]
fn s06_a54_a_schema_1_file_and_its_schema_2_rewrite_share_a_fingerprint() {
    let lut = lut_bytes("film-grain-mono");
    let old = preset::parse_builtin(&read("film-grain-mono-v1.json")).unwrap();
    // The rewrite that ships in presets/.
    let file = presets::presets_dir().join("film-grain-mono.json");
    let rewrite_text = std::fs::read_to_string(file).unwrap();
    assert!(rewrite_text.contains("\"schema\": 2"));
    let rewrite = preset::parse_builtin(&rewrite_text).unwrap();
    let fp = preset::fingerprint(&old, Some(&lut));
    assert_eq!(fp.len(), 16);
    assert!(fp
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    assert_eq!(fp, preset::fingerprint(&rewrite, Some(&lut)));
    assert_eq!(
        presets::fingerprints().get("film-grain-mono"),
        Some(&fp),
        "the folder's fingerprint is the content fingerprint"
    );
    // The canonical JSON of the migrated file is a schema-2 rewrite too.
    let canon = preset::parse_builtin(&preset::to_canonical_json(&old)).unwrap();
    assert_eq!(preset::fingerprint(&canon, Some(&lut)), fp);

    // One basic.contrast step, one LUT byte: the fingerprint moves. A new LUT name: it does not.
    let every = preset::parse_builtin(&read("every-field-v1.json")).unwrap();
    let cube = std::fs::read(fixtures().join("every-field.cube")).unwrap();
    let fp = preset::fingerprint(&every, Some(&cube));
    let mut nudged = every.clone();
    for op in &mut nudged.look.ops {
        if let Op::Basic(b) = op {
            b.contrast = b.contrast.map(|c| c + 1.0);
        }
    }
    assert_ne!(preset::fingerprint(&nudged, Some(&cube)), fp);
    let mut other_cube = cube.clone();
    other_cube[0] ^= 1;
    assert_ne!(preset::fingerprint(&every, Some(&other_cube)), fp);
    let mut renamed = every.clone();
    renamed.lut.as_mut().unwrap().file = "luts/b.cube".to_string();
    assert_eq!(preset::fingerprint(&renamed, Some(&cube)), fp);
    // Name, description and credit are not content.
    let mut credited = every.clone();
    credited.name = "Another name".to_string();
    credited.attribution.notes = Some("x".to_string());
    assert_eq!(preset::fingerprint(&credited, Some(&cube)), fp);
}

#[test]
fn s06_a54_canonical_json_has_the_table_order_and_leaves_defaults_out() {
    let neutral = with(|_| {}).unwrap();
    assert_eq!(
        preset::to_canonical_json(&neutral),
        r#"{"schema":2,"id":"t-one","name":"Test One","version":"1.0.0","attribution":{"authors":[{"name":"Tester"}]}}"#
    );
    // Explicit defaults vanish: an utility category, an assist/0 normalize, zero fields, an empty look.
    let explicit = with(|v| {
        v["category"] = json!("utility");
        v["tags"] = json!([]);
        v["normalize"] = json!({ "exposure_target_ev": 0.0, "auto_wb": "assist" });
        v["look"] = json!({ "ops": [{ "basic": { "contrast": 0 } }] });
    })
    .unwrap();
    assert_eq!(
        preset::to_canonical_json(&explicit),
        preset::to_canonical_json(&neutral)
    );

    let every = preset::parse_builtin(&read("every-field-v1.json")).unwrap();
    let json = preset::to_canonical_json(&every);
    let at = |k: &str| {
        json.find(&format!("\"{k}\":"))
            .unwrap_or_else(|| panic!("{k}"))
    };
    let order = [
        "schema",
        "id",
        "name",
        "version",
        "description",
        "tags",
        "normalize",
        "look",
        "lut",
        "attribution",
    ];
    for w in order.windows(2) {
        assert!(at(w[0]) < at(w[1]), "{} before {}", w[0], w[1]);
    }
    assert!(!json.contains("\": ") && !json.contains('\n'), "minified");
    // Idempotent, and it reads back to the same preset.
    let back = preset::parse_builtin(&json).unwrap();
    assert_eq!(back, every);
    assert_eq!(preset::to_canonical_json(&back), json);
    // Ops come out in S01's order whatever the file's.
    let shuffled = with(|v| {
        v["look"] = json!({ "ops": [
            { "effects": { "vignette": -5 } },
            { "basic": { "contrast": 10 } },
        ] })
    })
    .unwrap();
    assert!(preset::to_canonical_json(&shuffled)
        .contains(r#""ops":[{"basic":{"contrast":10.0}},{"effects":{"vignette":-5.0}}]"#));
}

#[test]
fn s06_a54_a_library_written_before_still_opens() {
    let root = common::tmp_dir("s06-old-library").canonicalize().unwrap();
    let (data, cache) = (root.join("data/library"), root.join("cache"));
    let photos = root.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    let jpg = photos.join("a.jpg");
    image::RgbImage::from_fn(8, 8, |x, y| image::Rgb([x as u8 * 9, y as u8 * 7, 40]))
        .save_with_format(&jpg, image::ImageFormat::Jpeg)
        .unwrap();

    // Written with the existing API: a document on the v1-era preset reference, exported once under a
    // hash that no fingerprint of this build produces.
    let mut doc = edit::implicit();
    doc.set("exposure_ev", "0.4").unwrap();
    let hash = {
        let lib = Library::open_in(&data, &cache).unwrap();
        lib.add_folder(&photos).unwrap();
        let h = lib.ensure_hashed(&jpg).unwrap();
        assert!(lib.commit(&h, &doc, Origin::Edit, None).unwrap());
        lib.mark_exported(&h, &root.join("out/a.jpg"), "edit-hash-of-the-old-build")
            .unwrap();
        h
    };

    let lib = Library::open_in(&data, &cache).unwrap();
    match lib.state(&hash).unwrap().document {
        StateDoc::Current(d) => assert_eq!(d, doc),
        other => panic!("{other:?}"),
    }
    let now = lib
        .edit_hash(&hash)
        .unwrap()
        .expect("the preset is installed");
    assert_eq!(Some(now.clone()), lib.edit_hash_of(&doc));
    assert_eq!(lib.export_state(&hash).unwrap(), ExportState::Changed);
    // Exporting again records the current hash and the photo is exported.
    lib.mark_exported(&hash, &root.join("out/a.jpg"), &now)
        .unwrap();
    assert_eq!(lib.export_state(&hash).unwrap(), ExportState::Exported);
}

// ---------- S06-A66 ----------

#[test]
fn s06_a66_version_grammar_and_length() {
    assert!(with(|v| v["version"] = json!("9999.9999.999")).is_ok());
    assert!(with(|v| v["version"] = json!("1.0.0")).is_ok());
    invalid_at(with(|v| v["version"] = json!("99999.99999.999")), "version");
    invalid_at(with(|v| v["version"] = json!("1.0.0-beta")), "version");
    for bad in ["", "1", "1.0", "1.0.0.0", "1..0", "a.b.c", "1.0.0 "] {
        invalid_at(with(|v| v["version"] = json!(bad)), "version");
    }
}

// ---------- S06-A69 ----------

#[test]
fn s06_a69_verified_is_kept_only_for_the_builtin_folder() {
    let mut v = base();
    v["attribution"]["verified"] = json!(true);
    v["attribution"]["verified_by"] = json!("V");
    let text = v.to_string();
    let user = preset::parse(&text).unwrap();
    let builtin = preset::parse_builtin(&text).unwrap();
    assert!(!user.attribution.verified);
    assert!(builtin.attribution.verified);
    assert_eq!(user.attribution.verified_by.as_deref(), Some("V"));

    // `same`: only `verified`, `verified_by` and `lut.file` may differ.
    let with_lut = |file: &str, verified: bool, by: Option<&str>| {
        let mut v = base();
        v["lut"] = json!({ "file": file, "input_space": "srgb_display", "strength": 0.5 });
        v["attribution"]["verified"] = json!(verified);
        if let Some(by) = by {
            v["attribution"]["verified_by"] = json!(by);
        }
        preset::parse_builtin(&v.to_string()).unwrap()
    };
    let (a, b) = (
        with_lut("luts/x.cube", true, Some("V")),
        with_lut("t-one.cube", false, None),
    );
    assert!(preset::same(&a, Some(b"LUT"), &b, Some(b"LUT")));
    assert!(!preset::same(&a, Some(b"LUT"), &b, Some(b"LUU")));
    assert!(!preset::same(&a, Some(b"LUT"), &b, None));
    assert!(preset::same(&user, None, &builtin, None));
    let mut changed = user.clone();
    changed.name = "Other".to_string();
    assert!(!preset::same(&user, None, &changed, None));
}

// ---------- S06-A76 ----------

#[test]
fn s06_a76_strings_lengths_and_characters() {
    fn notes(n: &str) -> impl FnOnce(&mut Value) {
        let n = n.to_string();
        move |v| v["attribution"]["notes"] = json!(n)
    }
    invalid_at(with(notes("a\u{7}b")), "attribution.notes");
    invalid_at(with(|v| v["name"] = json!("a\u{202E}b")), "name");
    invalid_at(with(notes(&chars(1001))), "attribution.notes");
    assert!(with(notes(&chars(1000))).is_ok());
    // A line break is how schema 1's migration writes the credit lines, so notes may hold one.
    assert!(with(notes("line one\nline two")).is_ok());
    invalid_at(with(|v| v["description"] = json!("a\nb")), "description");
    invalid_at(
        with(|v| v["attribution"]["authors"] = json!(vec![json!({ "name": "A" }); 9])),
        "attribution.authors",
    );
    invalid_at(
        with(|v| v["attribution"]["authors"] = json!([{ "name": chars(81) }])),
        "attribution.authors[0].name",
    );
    let links = |n: usize| {
        (0..n)
            .map(|i| (format!("k{i}"), json!("https://example.org")))
            .collect::<serde_json::Map<_, _>>()
    };
    invalid_at(
        with(|v| v["attribution"]["authors"] = json!([{ "name": "A", "links": links(9) }])),
        "attribution.authors[0].links",
    );
    assert!(
        with(|v| v["attribution"]["authors"] = json!([{ "name": "A", "links": links(8) }])).is_ok()
    );
    invalid_at(
        with(|v| {
            v["attribution"]["authors"] = json!([{ "name": "A", "links": { "k": chars(301) } }])
        }),
        "attribution.authors[0].links.k",
    );
    invalid_at(
        with(|v| v["attribution"]["source_url"] = json!(chars(301))),
        "attribution.source_url",
    );
    assert!(with(|v| v["attribution"]["source_url"] = json!(chars(300))).is_ok());
    invalid_at(
        with(|v| {
            v["attribution"]["derived_from"] =
                json!([{ "id": "", "version": "", "name": chars(61), "authors": [] }])
        }),
        "attribution.derived_from[0].name",
    );
    invalid_at(
        with(|v| v["attribution"]["license"] = json!(chars(65))),
        "attribution.license",
    );
    // Bidirectional isolates and the DEL character are refused in any string.
    invalid_at(
        with(|v| v["attribution"]["authors"] = json!([{ "name": "A\u{2067}B" }])),
        "attribution.authors[0].name",
    );
    invalid_at(with(|v| v["tags"] = json!(["a\u{7f}"])), "tags[0]");
    // Not blank: a name of spaces, an empty tag, an empty link key.
    invalid_at(with(|v| v["name"] = json!("   ")), "name");
    invalid_at(with(|v| v["tags"] = json!(["ok", ""])), "tags[1]");
    invalid_at(
        with(|v| v["attribution"]["authors"] = json!([{ "name": "A", "links": { "": "x" } }])),
        "attribution.authors[0].links",
    );
    // An unknown field in an author names it.
    invalid_at(
        with(|v| v["attribution"]["authors"] = json!([{ "name": "A", "extra": 1 }])),
        "attribution.authors[0].extra",
    );
}

// ======================================================================
// Cluster P2: user presets (install, update, delete, list, save as preset)
// ======================================================================

static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A temp data and cache dir for one test: `RAWFLOW_DATA_DIR` and `RAWFLOW_CACHE_DIR` point at it while
/// this lives, and no other `Env` of this binary exists meanwhile.
struct Env {
    _g: std::sync::MutexGuard<'static, ()>,
    root: PathBuf,
    old: [Option<std::ffi::OsString>; 2],
}

impl Env {
    fn new(tag: &str) -> Env {
        let g = ENV.lock().unwrap_or_else(|p| p.into_inner());
        let root = common::tmp_dir(tag).canonicalize().unwrap();
        let old = [
            std::env::var_os("RAWFLOW_DATA_DIR"),
            std::env::var_os("RAWFLOW_CACHE_DIR"),
        ];
        std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
        std::env::set_var("RAWFLOW_CACHE_DIR", root.join("cache"));
        presets::invalidate();
        Env { _g: g, root, old }
    }

    fn lib(&self) -> Library {
        Library::open_in(&self.root.join("data/library"), &self.root.join("cache")).unwrap()
    }

    /// `<data_dir>/presets`.
    fn user(&self) -> PathBuf {
        self.root.join("data/presets")
    }

    fn json(&self, id: &str) -> PathBuf {
        self.user().join(format!("{id}.json"))
    }

    fn installed(&self, id: &str) -> Preset {
        preset::parse(&std::fs::read_to_string(self.json(id)).unwrap()).unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        for (k, v) in ["RAWFLOW_DATA_DIR", "RAWFLOW_CACHE_DIR"]
            .iter()
            .zip(&self.old)
        {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        presets::invalidate();
    }
}

/// A valid preset with one `basic` op.
fn user_preset(id: &str, contrast: f64) -> Preset {
    preset::parse(
        &json!({
            "schema": 2, "id": id, "name": format!("Name {id}"), "version": "1.0.0",
            "look": { "ops": [{ "basic": { "contrast": contrast } }] },
            "attribution": { "authors": [{ "name": "Tester" }] }
        })
        .to_string(),
    )
    .unwrap()
}

fn with_lut(mut p: Preset, file: &str, strength: f64) -> Preset {
    p.lut = Some(preset::LutRef {
        file: file.to_string(),
        input_space: "srgb_display".to_string(),
        strength,
    });
    p
}

fn cube() -> Vec<u8> {
    rawflow_core::lut::Lut::identity(2).to_cube().into_bytes()
}

fn installed_id(o: InstallOutcome) -> String {
    match o {
        InstallOutcome::Installed { id } => id,
        other => panic!("expected Installed, got {other:?}"),
    }
}

fn contrast_of(p: &Preset) -> Option<f64> {
    p.look.ops.iter().find_map(|o| match o {
        Op::Basic(b) => b.contrast,
        _ => None,
    })
}

fn set_contrast(p: &mut Preset, v: f64) {
    for o in &mut p.look.ops {
        if let Op::Basic(b) = o {
            b.contrast = Some(v);
            return;
        }
    }
    p.look.ops.push(Op::Basic(edit::Basic {
        contrast: Some(v),
        ..Default::default()
    }));
}

/// `id` is `<base>-<6 lower-case hex>`, within 64 bytes.
#[track_caller]
fn assert_fresh(id: &str, base: &str) {
    let (stem, hex) = id.rsplit_once('-').unwrap();
    assert_eq!(stem, base, "{id}");
    assert_eq!(hex.len(), 6, "{id}");
    assert!(hex
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    assert!(id.len() <= 64);
}

fn builtin_file(id: &str) -> PathBuf {
    presets::preset_files(&presets::presets_dir())
        .into_iter()
        .find(|f| f.file_stem().is_some_and(|s| s == id))
        .unwrap()
}

/// A JPEG per seed in the env's photo folder, added to the library; the hash.
fn photo(env: &Env, lib: &Library, seed: u8) -> String {
    let dir = env.root.join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("p{seed}.jpg"));
    image::RgbImage::from_fn(8, 8, |x, y| {
        image::Rgb([x as u8 * 9 + seed, y as u8 * 7, seed.wrapping_mul(31)])
    })
    .save_with_format(&path, image::ImageFormat::Jpeg)
    .unwrap();
    lib.add_folder(&dir).unwrap();
    lib.ensure_hashed(&path).unwrap()
}

fn doc_of(preset_key: &str) -> EditDoc {
    EditDoc {
        preset: Some(preset_key.to_string()),
        ..Default::default()
    }
}

// ---------- S06-A8 ----------

#[test]
fn s06_a8_builtin_and_user_presets_are_listed_and_a_builtin_cannot_be_deleted() {
    let env = Env::new("s06-a8");
    let lib = env.lib();
    preset::install(&lib, user_preset("mine-a8", 20.0), None).unwrap();
    let rows = preset::list(&lib);
    assert!(rows
        .iter()
        .any(|e| e.builtin && e.id.starts_with("true-natural@") && e.state == PresetState::Ok));
    assert!(rows
        .iter()
        .any(|e| !e.builtin && e.id == "mine-a8@1.0.0" && e.state == PresetState::Ok));
    let file = builtin_file("true-natural");
    let before = blake3::hash(&std::fs::read(&file).unwrap());
    let err = preset::delete(&lib, "true-natural").unwrap_err();
    assert_eq!(err.code(), "E_PRESET_BUILTIN");
    assert_eq!(blake3::hash(&std::fs::read(&file).unwrap()), before);
}

// ---------- S06-A10, A11 ----------

#[test]
fn s06_a10_install_writes_the_file_under_the_same_id() {
    let env = Env::new("s06-a10");
    let lib = env.lib();
    let p = user_preset("mine-a10", 20.0);
    assert_eq!(
        preset::install(&lib, p.clone(), None).unwrap(),
        InstallOutcome::Installed {
            id: "mine-a10".to_string()
        }
    );
    assert!(env.json("mine-a10").is_file());
    assert_eq!(env.installed("mine-a10"), p);
    // The preset is at once usable by a photo (the cache was invalidated).
    assert!(edit::to_v1(&doc_of("mine-a10@1.0.0")).is_ok());
}

#[test]
fn s06_a11_installing_the_same_preset_again_touches_nothing() {
    let env = Env::new("s06-a11");
    let lib = env.lib();
    let p = with_lut(user_preset("mine-a11", 20.0), "luts/mine-a11.cube", 0.5);
    preset::install(&lib, p.clone(), Some(cube())).unwrap();
    let file = env.json("mine-a11");
    let (bytes, mtime) = (
        std::fs::read(&file).unwrap(),
        std::fs::metadata(&file).unwrap().modified().unwrap(),
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert_eq!(
        preset::install(&lib, p, Some(cube())).unwrap(),
        InstallOutcome::AlreadyInstalled {
            id: "mine-a11".to_string()
        }
    );
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), mtime);
}

// ---------- S06-A12 ----------

#[test]
fn s06_a12_a_different_preset_under_a_taken_id_gets_a_fresh_id() {
    let env = Env::new("s06-a12");
    let lib = env.lib();
    let original = user_preset("mine-a12", 20.0);
    preset::install(&lib, original.clone(), None).unwrap();
    let file = env.json("mine-a12");
    let before = std::fs::read(&file).unwrap();
    let id = installed_id(preset::install(&lib, user_preset("mine-a12", 25.0), None).unwrap());
    assert_ne!(id, "mine-a12");
    assert_fresh(&id, "name-mine-a12");
    let new = env.installed(&id);
    assert_eq!(new.id, id);
    assert_eq!(new.name, original.name);
    assert_eq!(contrast_of(&new), Some(25.0));
    assert_eq!(
        new.attribution.derived_from[0],
        DerivedFrom {
            id: "mine-a12".to_string(),
            version: "1.0.0".to_string(),
            name: original.name.clone(),
            authors: vec!["Tester".to_string()],
        }
    );
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the original is unchanged"
    );
}

// ---------- S06-A13 ----------

#[test]
fn s06_a13_a_user_file_with_a_builtin_id_is_a_problem_and_not_loaded() {
    let env = Env::new("s06-a13");
    let lib = env.lib();
    std::fs::create_dir_all(env.user()).unwrap();
    std::fs::write(
        env.json("true-natural"),
        preset::to_canonical_json(&user_preset("true-natural", 77.0)),
    )
    .unwrap();
    presets::invalidate();
    let rows = preset::list(&lib);
    let row = rows.iter().find(|e| e.id == "true-natural.json").unwrap();
    assert_eq!(
        row.state,
        PresetState::Problem("E_PRESET_RESERVED_ID".to_string())
    );
    assert!(!row.builtin);
    // The built-in is the one that is loaded, unchanged.
    let builtin =
        preset::parse_builtin(&std::fs::read_to_string(builtin_file("true-natural")).unwrap())
            .unwrap();
    assert_eq!(presets::find("true-natural").unwrap().preset, builtin);
    assert!(rows
        .iter()
        .any(|e| e.builtin && e.id.starts_with("true-natural@") && e.state == PresetState::Ok));
}

// ---------- S06-A14 (the kill half is in fp_presets.rs) ----------

#[test]
fn s06_a14_a_lut_and_its_bytes_go_together() {
    let env = Env::new("s06-a14");
    let lib = env.lib();
    let with = with_lut(user_preset("mine-a14", 5.0), "x.cube", 1.0);
    let err = preset::install(&lib, with.clone(), None).unwrap_err();
    assert_eq!(err.code(), "E_PRESET_INVALID");
    let err = preset::install(&lib, user_preset("mine-a14", 5.0), Some(cube())).unwrap_err();
    assert_eq!(err.code(), "E_PRESET_INVALID");
    // Bytes that are not a LUT.
    let err = preset::install(&lib, with, Some(b"not a cube".to_vec())).unwrap_err();
    assert_eq!(err.code(), "E_PRESET_INVALID");
    assert!(!env.json("mine-a14").exists());
}

// ---------- S06-A15, A16, A18, A19, A51 (from_edit) ----------

fn source_with(v: Value) -> Preset {
    let mut base = json!({
        "schema": 2, "id": "src", "name": "Source", "version": "2.1.0",
        "attribution": { "authors": [{ "name": "Ann" }, { "name": "Bob" }] }
    });
    for (k, x) in v.as_object().unwrap() {
        base[k] = x.clone();
    }
    preset::parse(&base.to_string()).unwrap()
}

fn photo_doc(strength: Option<f64>, contrast: Option<f64>) -> EditDoc {
    EditDoc {
        strength,
        ops: vec![Op::Basic(edit::Basic {
            contrast,
            ..Default::default()
        })],
        ..Default::default()
    }
}

const FOUR: [Group; 4] = [Group::Light, Group::Colour, Group::Detail, Group::Effects];

fn all_and_preset() -> Vec<Group> {
    let mut g = FOUR.to_vec();
    g.push(Group::Preset);
    g
}

#[test]
fn s06_a15_from_edit_blends_the_amounts_and_copies_normalize_with_the_preset_group() {
    let src = source_with(json!({
        "normalize": { "exposure_target_ev": 0.5 },
        "look": { "ops": [{ "basic": { "contrast": 40 } }] }
    }));
    let doc = photo_doc(Some(0.5), Some(10.0));
    let p = preset::from_edit(Some(&src), &doc, "Saved A15", &all_and_preset(), "Me");
    preset::validate(&p).unwrap();
    assert_eq!(contrast_of(&p), Some(30.0));
    assert_eq!(p.normalize.exposure_target_ev, 0.5);
    // Without the `preset` group the preset's look is left out: the photo's value, default normalize.
    let q = preset::from_edit(Some(&src), &doc, "Saved A15", &FOUR, "Me");
    preset::validate(&q).unwrap();
    assert_eq!(q.normalize, preset::Normalize::default());
    assert_eq!(contrast_of(&q), Some(10.0));
    assert!(q.attribution.derived_from.is_empty());
}

#[test]
fn s06_a16_from_edit_never_saves_wb_geometry_optics_or_subject_lift() {
    let doc = EditDoc {
        normalize: Some(edit::Normalize {
            subject_lift: Some(0.5),
            ..Default::default()
        }),
        ops: vec![
            Op::Basic(edit::Basic {
                contrast: Some(12.0),
                temp: Some(30.0),
                wb_pick: Some([2.0, 1.0]),
                ..Default::default()
            }),
            Op::Optics(edit::Optics {
                distortion: Some(false),
                ..Default::default()
            }),
            Op::Geometry(edit::Geometry {
                rotate: Some(90),
                ..Default::default()
            }),
        ],
        ..Default::default()
    };
    doc.validate().unwrap();
    let groups = [
        Group::Light,
        Group::Wb,
        Group::Colour,
        Group::Detail,
        Group::Effects,
        Group::Geometry,
        Group::Optics,
        Group::Normalize,
    ];
    let p = preset::from_edit(None, &doc, "Saved A16", &groups, "Me");
    preset::validate(&p).unwrap();
    assert_eq!(p.look.ops.len(), 1);
    let Op::Basic(b) = &p.look.ops[0] else {
        panic!("{:?}", p.look.ops)
    };
    assert_eq!(b.contrast, Some(12.0));
    assert_eq!((b.temp, b.wb_pick), (None, None));
    assert_eq!(p.normalize, preset::Normalize::default());
}

/// `y` of `luma` curve points as a `look::Curves`.
fn luma_curves(pts: &[[f32; 2]]) -> look::Curves {
    look::Curves {
        luma: pts.to_vec(),
        ..Default::default()
    }
}

fn luma_points(p: &Preset) -> Vec<[f64; 2]> {
    p.look
        .ops
        .iter()
        .find_map(|o| match o {
            Op::Curve(c) => c.luma.clone(),
            _ => None,
        })
        .unwrap()
}

#[test]
fn s06_a17_from_edit_composes_the_curves_at_sixteen_points() {
    let src = source_with(json!({
        "look": { "ops": [{ "curve": { "luma": [[0, 0], [0.5, 0.7], [1, 1]] } }] }
    }));
    let photo = EditDoc {
        ops: vec![Op::Curve(edit::Curve {
            luma: Some(vec![[0.0, 0.0], [0.5, 0.4], [1.0, 1.0]]),
            ..Default::default()
        })],
        ..Default::default()
    };
    let p = preset::from_edit(Some(&src), &photo, "Saved A17", &all_and_preset(), "Me");
    preset::validate(&p).unwrap();
    let pts = luma_points(&p);
    assert_eq!(pts.len(), 16);
    let (preset_c, photo_c) = (
        luma_curves(&[[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]]),
        luma_curves(&[[0.0, 0.0], [0.5, 0.4], [1.0, 1.0]]),
    );
    for (i, [x, y]) in pts.iter().enumerate() {
        let want_x = ((i as f64 / 15.0) * 1e4).round() / 1e4;
        assert_eq!(*x, want_x, "x of point {i}");
        // The photo curve evaluated on the preset curve's output, by S02's `apply_curves`.
        let want = render::apply_curves(&preset_c, &photo_c, [*x as f32; 3])[0];
        assert!(
            (*y - f64::from(want)).abs() <= 1e-4,
            "point {i}: {y} vs {want}"
        );
        assert_eq!(*y, (*y * 1e4).round() / 1e4, "rounded to 4 decimals");
    }
    // With an identity photo curve the saved curve is the blended preset curve.
    let none = EditDoc::default();
    let p = preset::from_edit(Some(&src), &none, "Saved A17", &all_and_preset(), "Me");
    assert_eq!(luma_points(&p), vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]]);
    let half = EditDoc {
        strength: Some(0.5),
        ..Default::default()
    };
    let p = preset::from_edit(Some(&src), &half, "Saved A17", &all_and_preset(), "Me");
    assert_eq!(luma_points(&p), vec![[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]]);
}

#[test]
fn s06_a18_from_edit_lineage_is_the_source_then_its_own_cut_to_eight() {
    let own: Vec<Value> = (0..8)
        .map(|i| {
            json!({ "id": format!("d{i}"), "version": "1.0.0", "name": format!("D{i}"),
                    "authors": [format!("A{i}")] })
        })
        .collect();
    let src = source_with(json!({}));
    let mut v: Value = serde_json::from_str(&preset::to_canonical_json(&src)).unwrap();
    v["attribution"]["derived_from"] = json!(own);
    let src = preset::parse(&v.to_string()).unwrap();
    let p = preset::from_edit(
        Some(&src),
        &EditDoc::default(),
        "Saved A18",
        &[Group::Preset],
        "Me",
    );
    preset::validate(&p).unwrap();
    let list = &p.attribution.derived_from;
    assert_eq!(list.len(), 8);
    assert_eq!(
        list[0],
        DerivedFrom {
            id: "src".to_string(),
            version: "2.1.0".to_string(),
            name: "Source".to_string(),
            authors: vec!["Ann".to_string(), "Bob".to_string()],
        }
    );
    assert_eq!(list[7], src.attribution.derived_from[6]);
}

#[test]
fn s06_a19_from_edit_defaults_and_the_lut_strength() {
    let src = with_lut(source_with(json!({})), "luts/src.cube", 0.8);
    let p = preset::from_edit(
        Some(&src),
        &EditDoc {
            strength: Some(0.5),
            ..Default::default()
        },
        "Saved A19",
        &[Group::Preset],
        "Me",
    );
    preset::validate(&p).unwrap();
    assert_eq!(p.version, "1.0.0");
    assert_eq!(p.attribution.authors.len(), 1);
    assert_eq!(p.attribution.authors[0].name, "Me");
    assert_eq!(p.attribution.authors[0].role, None);
    assert_eq!(p.attribution.license.as_deref(), Some("CC0-1.0"));
    assert!(!p.attribution.verified);
    assert_eq!(p.category, preset::Category::Utility);
    assert_eq!(p.lut.as_ref().map(|l| l.strength), Some(0.4));
    assert_fresh(&p.id, "saved-a19");
    // The author is the one given.
    let q = preset::from_edit(None, &EditDoc::default(), "Q", &FOUR, "Zed");
    assert_eq!(q.attribution.authors[0].name, "Zed");
}

#[test]
fn s06_a51_from_edit_clamps_to_the_s01_range() {
    let src = with_lut(
        source_with(json!({ "look": { "ops": [{ "basic": { "contrast": 80 } }] } })),
        "luts/src.cube",
        1.5,
    );
    let p = preset::from_edit(
        Some(&src),
        &photo_doc(Some(1.5), Some(20.0)),
        "Saved A51",
        &all_and_preset(),
        "Me",
    );
    preset::validate(&p).unwrap();
    assert_eq!(contrast_of(&p), Some(100.0));
    assert_eq!(p.lut.as_ref().map(|l| l.strength), Some(1.5));
}

// ---------- S06-A20, A21 (update) ----------

#[test]
fn s06_a20_update_raises_the_patch_number_in_the_same_file() {
    let env = Env::new("s06-a20");
    let lib = env.lib();
    let mut p = user_preset("mine-a20", 20.0);
    p.version = "1.2.3".to_string();
    preset::install(&lib, p.clone(), None).unwrap();
    let mut q = p.clone();
    set_contrast(&mut q, 30.0);
    preset::update(&lib, "mine-a20", q).unwrap();
    let now = env.installed("mine-a20");
    assert_eq!(
        (now.id.as_str(), now.version.as_str()),
        ("mine-a20", "1.2.4")
    );
    assert_eq!(contrast_of(&now), Some(30.0));
    // The stored version is raised, whatever version the caller holds.
    let mut stale = now.clone();
    stale.version = "1.0.0".to_string();
    preset::update(&lib, "mine-a20", stale).unwrap();
    assert_eq!(env.installed("mine-a20").version, "1.2.5");
    assert_eq!(
        preset::update(&lib, "true-natural", user_preset("true-natural", 1.0))
            .unwrap_err()
            .code(),
        "E_PRESET_BUILTIN"
    );
    assert_eq!(
        preset::update(&lib, "nope-a20", user_preset("nope-a20", 1.0))
            .unwrap_err()
            .code(),
        "E_PRESET_UNKNOWN"
    );
}

#[test]
fn s06_a21_an_update_moves_an_exported_photo_to_changed() {
    let env = Env::new("s06-a21");
    let lib = env.lib();
    let p = user_preset("mine-a21", 20.0);
    preset::install(&lib, p.clone(), None).unwrap();
    let h = photo(&env, &lib, 1);
    assert!(lib
        .commit(&h, &doc_of("mine-a21@1.0.0"), Origin::Edit, None)
        .unwrap());
    let eh = lib.edit_hash(&h).unwrap().expect("the preset is installed");
    lib.mark_exported(&h, &env.root.join("out/a.jpg"), &eh)
        .unwrap();
    let c = lib.export_counts().unwrap();
    assert_eq!((c.exported, c.changed), (1, 0));
    let mut q = p;
    set_contrast(&mut q, 35.0);
    preset::update(&lib, "mine-a21", q).unwrap();
    let c = lib.export_counts().unwrap();
    assert_eq!((c.exported, c.changed), (0, 1));
}

// ---------- S06-A22, A57 (usage, delete) ----------

#[test]
fn s06_a22_delete_leaves_the_photos_without_the_preset_and_state_still_works() {
    let env = Env::new("s06-a22");
    let lib = env.lib();
    preset::install(&lib, user_preset("mine-a22", 20.0), None).unwrap();
    let hs: Vec<String> = (1..=3).map(|i| photo(&env, &lib, i)).collect();
    for h in &hs {
        lib.commit(h, &doc_of("mine-a22@1.0.0"), Origin::Edit, None)
            .unwrap();
    }
    assert_eq!(lib.preset_usage("mine-a22").unwrap(), 3);
    assert!(env.json("mine-a22").is_file());
    preset::delete(&lib, "mine-a22").unwrap();
    assert!(!env.json("mine-a22").exists());
    assert_eq!(
        preset::delete(&lib, "mine-a22").unwrap_err().code(),
        "E_PRESET_UNKNOWN"
    );
    for h in &hs {
        let StateDoc::Current(d) = lib.state(h).unwrap().document else {
            panic!("a current document");
        };
        assert_eq!(edit::to_v1(&d).unwrap_err().code(), "E_PRESET_MISSING");
        assert_eq!(lib.edit_hash(h).unwrap(), None);
    }
}

#[test]
fn s06_a57_usage_counts_current_documents_only() {
    let env = Env::new("s06-a57");
    let lib = env.lib();
    preset::install(&lib, user_preset("mine-a57", 20.0), None).unwrap();
    let hs: Vec<String> = (1..=4).map(|i| photo(&env, &lib, i)).collect();
    for h in hs.iter().take(3) {
        lib.commit(h, &doc_of("mine-a57@1.0.0"), Origin::Edit, None)
            .unwrap();
    }
    // The fourth had it, then moved on: only its history holds the id.
    let fourth = hs.last().unwrap();
    lib.commit(fourth, &doc_of("mine-a57@1.0.0"), Origin::Edit, None)
        .unwrap();
    lib.commit(fourth, &doc_of("true-natural@1.0.0"), Origin::Edit, None)
        .unwrap();
    assert_eq!(lib.preset_usage("mine-a57").unwrap(), 3);
    assert_eq!(lib.preset_usage("no-such-a57").unwrap(), 0);
}

// ---------- S06-A23 ----------

#[test]
fn s06_a23_hiding_a_builtin_changes_a_setting_and_nothing_else() {
    let env = Env::new("s06-a23");
    let lib = env.lib();
    let file = builtin_file("true-natural");
    let before = std::fs::read(&file).unwrap();
    let rows = preset::list(&lib);
    lib.set_setting(Setting::HiddenPresets(vec!["true-natural".to_string()]))
        .unwrap();
    assert_eq!(
        lib.settings().unwrap()["hidden_presets"],
        json!(["true-natural"])
    );
    // The browse filtering is the UI's: the core list is unchanged and the file is untouched.
    assert_eq!(preset::list(&lib), rows);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(presets::find("true-natural").is_ok());
}

// ---------- S06-A53 (fresh ids) ----------

#[test]
fn s06_a53_a_fresh_id_is_drawn_again_while_taken() {
    let mut draws = ["aaaaaa", "bbbbbb", "cccccc"].into_iter();
    let id = preset::fresh_id(
        "Warm Dusk",
        &mut || draws.next().unwrap().to_string(),
        &|c| c == "warm-dusk-aaaaaa",
    );
    assert_eq!(id.as_deref(), Some("warm-dusk-bbbbbb"));
    // A real draw has the shape of S06 §3.4.
    let id = preset::fresh_id("Warm Dusk", &mut || "0a1b2c".to_string(), &|_| false).unwrap();
    assert_eq!(id, "warm-dusk-0a1b2c");
    // Never free: gives up.
    assert_eq!(
        preset::fresh_id("x", &mut || "000000".to_string(), &|_| true),
        None
    );
}

// ---------- S06-A55, A56, A78 ----------

#[test]
fn s06_a55_importing_a_builtin_is_already_installed_or_gets_a_fresh_id() {
    let env = Env::new("s06-a55");
    let lib = env.lib();
    let text = std::fs::read_to_string(builtin_file("true-natural")).unwrap();
    let builtin = preset::parse_builtin(&text).unwrap();
    assert!(builtin.lut.is_none(), "true-natural has no LUT");
    assert_eq!(
        preset::install(&lib, builtin.clone(), None).unwrap(),
        InstallOutcome::AlreadyInstalled {
            id: "true-natural".to_string()
        }
    );
    assert!(!env.json("true-natural").exists());
    let mut changed = builtin.clone();
    set_contrast(&mut changed, 33.0);
    let id = installed_id(preset::install(&lib, changed, None).unwrap());
    assert_ne!(id, "true-natural");
    assert_fresh(&id, &preset::slug(&builtin.name));
    assert_eq!(
        env.installed(&id).attribution.derived_from[0].id,
        "true-natural"
    );
}

fn with_lineage(mut p: Preset, ids: &[(&str, &str, &str)]) -> Preset {
    p.attribution.derived_from = ids
        .iter()
        .map(|(id, version, name)| DerivedFrom {
            id: id.to_string(),
            version: version.to_string(),
            name: name.to_string(),
            authors: vec![],
        })
        .collect();
    p
}

#[test]
fn s06_a56_the_new_lineage_is_the_original_then_the_imports_own() {
    let env = Env::new("s06-a56");
    let lib = env.lib();
    let p0 = user_preset("mine-a56", 20.0);
    preset::install(&lib, p0.clone(), None).unwrap();
    let p = with_lineage(
        user_preset("mine-a56", 21.0),
        &[("x", "1.0.0", "X"), ("y", "1.0.0", "Y")],
    );
    let id = installed_id(preset::install(&lib, p, None).unwrap());
    let ids: Vec<String> = env
        .installed(&id)
        .attribution
        .derived_from
        .iter()
        .map(|d| d.id.clone())
        .collect();
    assert_eq!(ids, ["mine-a56", "x", "y"]);
    // Eight of its own: the result is cut to eight.
    let eight: Vec<(String, String, String)> = (0..8)
        .map(|i| (format!("e{i}"), "1.0.0".to_string(), format!("E{i}")))
        .collect();
    let eight: Vec<(&str, &str, &str)> = eight
        .iter()
        .map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str()))
        .collect();
    let id = installed_id(
        preset::install(
            &lib,
            with_lineage(user_preset("mine-a56", 22.0), &eight),
            None,
        )
        .unwrap(),
    );
    let list = env.installed(&id).attribution.derived_from;
    assert_eq!(list.len(), 8);
    assert_eq!(list[0].id, "mine-a56");
    assert_eq!(list[7].id, "e6");
}

#[test]
fn s06_a78_a_lineage_list_drops_a_repeat() {
    let env = Env::new("s06-a78");
    let lib = env.lib();
    preset::install(&lib, user_preset("mine-a78", 20.0), None).unwrap();
    let p = with_lineage(
        user_preset("mine-a78", 21.0),
        &[
            ("a", "1.0.0", "A"),
            ("a", "1.0.0", "A again"),
            ("", "", "N"),
            ("", "", "N"),
            ("a", "1.0.1", "A"),
            // The original's own entry is a repeat too.
            ("mine-a78", "1.0.0", "Name mine-a78"),
        ],
    );
    let id = installed_id(preset::install(&lib, p, None).unwrap());
    let got: Vec<(String, String, String)> = env
        .installed(&id)
        .attribution
        .derived_from
        .into_iter()
        .map(|d| (d.id, d.version, d.name))
        .collect();
    let want = [
        ("mine-a78", "1.0.0", "Name mine-a78"),
        ("a", "1.0.0", "A"),
        ("", "", "N"),
        ("a", "1.0.1", "A"),
    ]
    .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
    assert_eq!(got, want);
    let merged = preset::merge_lineage(vec![
        DerivedFrom {
            id: "a".into(),
            version: "1.0.0".into(),
            name: "A".into(),
            authors: vec![],
        };
        2
    ]);
    assert_eq!(merged.len(), 1);
}

// ---------- S06-A58, A59, A60, A80, A81 ----------

#[test]
fn s06_a58_delete_writes_the_tombstone_and_keeps_a_lut_another_preset_uses() {
    let env = Env::new("s06-a58");
    let lib = env.lib();
    let a = with_lut(user_preset("mine-a58", 20.0), "x.cube", 0.5);
    preset::install(&lib, a, Some(cube())).unwrap();
    let lut = env.user().join("luts/mine-a58.cube");
    assert!(lut.is_file());
    // A second installed preset that names the same LUT file.
    let b = with_lut(user_preset("other-a58", 5.0), "luts/mine-a58.cube", 1.0);
    std::fs::write(env.json("other-a58"), preset::to_canonical_json(&b)).unwrap();
    presets::invalidate();
    preset::delete(&lib, "mine-a58").unwrap();
    assert!(!env.json("mine-a58").exists());
    assert!(lut.is_file(), "the LUT stays while another preset uses it");
    // The tombstone row: deleted, at the revision `preset_revs` reached with the same one raise.
    let db = rusqlite::Connection::open(env.root.join("data/library/library.db")).unwrap();
    let row: (i64, i64, String) = db
        .query_row(
            "SELECT deleted, rev, device FROM tombstones WHERE kind = 'preset' AND key = 'mine-a58'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let revs: (i64, String, String) = db
        .query_row(
            "SELECT rev, device, vv FROM preset_revs WHERE id = 'mine-a58'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        row,
        (1, 2, lib.device_id().to_string()),
        "install raised to 1, delete to 2"
    );
    assert_eq!((revs.0, revs.1.as_str()), (2, lib.device_id()));
    let mut vv = serde_json::Map::new();
    vv.insert(lib.device_id().to_string(), json!(2));
    assert_eq!(
        serde_json::from_str::<Value>(&revs.2).unwrap(),
        Value::Object(vv)
    );
    // The last user of the LUT goes: the LUT goes with it.
    preset::delete(&lib, "other-a58").unwrap();
    assert!(!lut.exists());
}

/// A copy made while a preset was deleted, restored after it was installed again: opening it must not finish that
/// old delete.
#[test]
fn s04_a77_a_restored_library_deletes_no_preset_installed_since() {
    use rawflow_core::library::restore_copy;
    let env = Env::new("s04-a77");
    let lib = env.lib();
    let dir = lib.dir().to_path_buf();
    let photo = env.root.join("a77.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([9, 9, 9]))
        .save(&photo)
        .unwrap();
    lib.add_folder(&env.root).unwrap();
    lib.ensure_hashed(&photo).unwrap();
    preset::install(&lib, user_preset("mine-a77", 20.0), None).unwrap();
    preset::install(&lib, user_preset("gone-a77", 20.0), None).unwrap();
    preset::delete(&lib, "mine-a77").unwrap();
    preset::delete(&lib, "gone-a77").unwrap();
    lib.copy_daily_on("2026-12-20").unwrap().unwrap();
    preset::install(&lib, user_preset("mine-a77", 30.0), None).unwrap();
    drop(lib);
    restore_copy(&dir, "library-2026-12-20").unwrap();
    let _lib = env.lib();
    assert!(env.json("mine-a77").exists());
    let db = rusqlite::Connection::open(dir.join("library.db")).unwrap();
    let left: String = db
        .query_row("SELECT group_concat(key) FROM tombstones", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, "gone-a77", "a delete still true stays known");
}

#[test]
fn s06_a59_a_newer_schema_file_is_listed_greyed_and_never_modified() {
    let env = Env::new("s06-a59");
    let lib = env.lib();
    std::fs::create_dir_all(env.user()).unwrap();
    let future = br#"{"schema":4,"id":"future-a59","future":true}"#;
    std::fs::write(env.json("future-a59"), future).unwrap();
    presets::invalidate();
    let rows = preset::list(&lib);
    let row = rows.iter().find(|e| e.id == "future-a59.json").unwrap();
    assert_eq!(row.state, PresetState::NeedsNewer);
    assert!(presets::find("future-a59").is_err(), "it cannot be applied");
    assert_eq!(
        preset::update(&lib, "future-a59", user_preset("future-a59", 1.0))
            .unwrap_err()
            .code(),
        "E_PRESET_NEWER"
    );
    assert_eq!(std::fs::read(env.json("future-a59")).unwrap(), future);
}

#[test]
fn s06_a60_a_lut_is_stored_under_the_id_whatever_its_incoming_name() {
    let env = Env::new("s06-a60");
    let lib = env.lib();
    let p = with_lut(user_preset("mine-a60", 20.0), "incoming-name.cube", 0.7);
    preset::install(&lib, p, Some(cube())).unwrap();
    assert_eq!(
        std::fs::read(env.user().join("luts/mine-a60.cube")).unwrap(),
        cube()
    );
    let stored = env.installed("mine-a60");
    assert_eq!(stored.lut.unwrap().file, "luts/mine-a60.cube");
    // And a photo using it renders with the LUT.
    let (look, _) = edit::to_v1(&doc_of("mine-a60@1.0.0")).unwrap();
    assert!(look.lut.is_some());
    // A clash renames both the JSON and the LUT.
    let id = installed_id(
        preset::install(
            &lib,
            with_lut(user_preset("mine-a60", 21.0), "other.cube", 0.7),
            Some(cube()),
        )
        .unwrap(),
    );
    assert_eq!(
        env.installed(&id).lut.unwrap().file,
        format!("luts/{id}.cube")
    );
    assert!(env.user().join(format!("luts/{id}.cube")).is_file());
}

#[test]
fn s06_install_never_replaces_a_lut_with_other_bytes_and_sweeps_old_tmp_files() {
    let env = Env::new("s06-install-lut");
    let lib = env.lib();
    let luts = env.user().join("luts");
    std::fs::create_dir_all(&luts).unwrap();
    // A LUT with other bytes is already at the id (no JSON): the preset takes a fresh id, the file stays.
    std::fs::write(luts.join("mine-lut.cube"), b"foreign").unwrap();
    // A stale temporary file (over an hour old) goes; a young one stays.
    let (old, young) = (luts.join("a.1-000000.tmp"), luts.join("b.1-000000.tmp"));
    std::fs::write(&old, b"x").unwrap();
    std::fs::write(&young, b"x").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(7200))
        .unwrap();
    let p = with_lut(user_preset("mine-lut", 20.0), "x.cube", 0.5);
    let id = installed_id(preset::install(&lib, p.clone(), Some(cube())).unwrap());
    assert_ne!(id, "mine-lut");
    assert_eq!(
        std::fs::read(luts.join("mine-lut.cube")).unwrap(),
        b"foreign"
    );
    assert_eq!(
        std::fs::read(luts.join(format!("{id}.cube"))).unwrap(),
        cube()
    );
    assert!(!old.exists() && young.exists());
    // The same bytes already there count as ours: an orphan LUT of a killed install is reused.
    std::fs::write(luts.join("mine-lut2.cube"), cube()).unwrap();
    let p2 = with_lut(user_preset("mine-lut2", 20.0), "x.cube", 0.5);
    assert_eq!(
        installed_id(preset::install(&lib, p2, Some(cube())).unwrap()),
        "mine-lut2"
    );
    // No temporary file of this call is left.
    let left: Vec<_> = std::fs::read_dir(env.user())
        .unwrap()
        .chain(std::fs::read_dir(&luts).unwrap())
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert_eq!(left.len(), 1, "only the young one: {left:?}");
}

#[test]
fn s06_a_running_process_sees_a_preset_another_process_installed() {
    let env = Env::new("s06-other-process");
    let lib = env.lib();
    assert!(presets::cached().get("outside-p2").is_none());
    // Written behind the library's back, as the CLI would: no `invalidate` call.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::create_dir_all(env.user()).unwrap();
    std::fs::write(
        env.json("outside-p2"),
        preset::to_canonical_json(&user_preset("outside-p2", 3.0)),
    )
    .unwrap();
    assert!(presets::cached().get("outside-p2").is_some());
    drop(lib);
}

#[test]
fn s06_a79_a_sync_loser_identity_fits_the_limits() {
    let mut loser = user_preset("x", 1.0);
    loser.id = "a".repeat(64);
    loser.name = "n".repeat(60);
    let device = "d".repeat(30);
    let (lid, lname) = preset::loser_identity(&loser, &device);
    let (stem, hex) = lid.split_at(55);
    assert_eq!(stem, "a".repeat(55));
    assert_eq!(lid.len(), 64);
    assert!(hex.starts_with('-') && hex[1..].bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(hex[1..].bytes().all(|b| !b.is_ascii_uppercase()));
    assert_eq!(hex.len(), 9);
    assert!(
        lname.ends_with(&format!(" (from {})", "d".repeat(20))),
        "{lname}"
    );
    assert!(lname.chars().count() <= 60);
    let mut p = user_preset("x", 1.0);
    p.id = lid;
    p.name = lname;
    preset::validate(&p).unwrap();
    // A short name keeps whole; the same inputs give the same identity.
    let mut warm = user_preset("abc", 1.0);
    warm.name = "Warm".to_string();
    let (_, short) = preset::loser_identity(&warm, "Mac");
    assert_eq!(short, "Warm (from Mac)");
    assert_eq!(
        preset::loser_identity(&warm, "Mac"),
        preset::loser_identity(&warm, "Mac")
    );
    // The hex follow the content (S07 §2.6): another look, another id.
    let mut other = warm.clone();
    set_contrast(&mut other, 99.0);
    assert_ne!(
        preset::loser_identity(&warm, "Mac").0,
        preset::loser_identity(&other, "Mac").0
    );
}

#[test]
fn s06_a80_list_states_and_update_with_another_id() {
    let env = Env::new("s06-a80");
    let lib = env.lib();
    preset::install(&lib, user_preset("a", 1.0), None).unwrap();
    std::fs::write(env.json("future"), br#"{"schema":4}"#).unwrap();
    std::fs::write(
        env.json("true-natural"),
        preset::to_canonical_json(&user_preset("true-natural", 5.0)),
    )
    .unwrap();
    std::fs::write(env.user().join("broken.json"), b"{").unwrap();
    presets::invalidate();
    let rows = preset::list(&lib);
    let state = |id: &str| rows.iter().find(|e| e.id == id).unwrap().state.clone();
    assert_eq!(state("a@1.0.0"), PresetState::Ok);
    assert_eq!(state("future.json"), PresetState::NeedsNewer);
    assert_eq!(
        state("true-natural.json"),
        PresetState::Problem("E_PRESET_RESERVED_ID".to_string())
    );
    assert_eq!(
        state("broken.json"),
        PresetState::Problem("E_PRESET_INVALID".to_string())
    );
    let err = preset::update(&lib, "a", user_preset("b", 1.0)).unwrap_err();
    assert_eq!(err.code(), "E_PRESET_INVALID");
    assert_eq!(err.detail()["path"], "id");
}

#[test]
fn s06_a81_two_installs_of_one_id_resolve_and_leave_no_tmp_file() {
    let env = Env::new("s06-a81");
    let lib = env.lib();
    let (a, b) = (user_preset("race-a81", 10.0), user_preset("race-a81", 20.0));
    let (ra, rb) = std::thread::scope(|s| {
        let ta = s.spawn(|| preset::install(&lib, a.clone(), None));
        let tb = s.spawn(|| preset::install(&lib, b.clone(), None));
        (ta.join().unwrap().unwrap(), tb.join().unwrap().unwrap())
    });
    let first = InstallOutcome::Installed {
        id: "race-a81".to_string(),
    };
    assert!(ra == first || rb == first, "{ra:?} {rb:?}");
    for r in [&ra, &rb] {
        if let InstallOutcome::Installed { id } = r {
            assert!(env.json(id).is_file());
        }
    }
    let other = if ra == first { &rb } else { &ra };
    match other {
        InstallOutcome::Installed { id } => assert_fresh(id, "name-race-a81"),
        InstallOutcome::AlreadyInstalled { id } => assert_eq!(id, "race-a81"),
    }
    let tmp: Vec<_> = std::fs::read_dir(env.user())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(tmp.is_empty(), "{tmp:?}");
}

// ---------- S06 Q1 (plan entry 117) ----------

/// The golden chart of `golden.rs` (256×128, linear).
fn golden_chart() -> (Vec<[f32; 3]>, usize, usize) {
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
    (px, w, h)
}

fn golden_bytes(doc: &EditDoc) -> Vec<u8> {
    let (look, _) = edit::to_v1(doc).unwrap();
    let p = edit::resolve(&look.preset, doc);
    let (mut px, w, h) = golden_chart();
    quantize8(&develop(
        &mut px,
        w,
        h,
        0.0,
        &p,
        look.lut.as_ref(),
        42,
        None,
        1.0,
    ))
    .into_raw()
}

/// The largest per-channel difference, in 8-bit codes, between rendering `source` at strength 1 and the
/// preset `from_edit` saves from that document.
fn q1_diff(env: &Env, lib: &Library, source: &Preset, lut: Option<Vec<u8>>) -> u8 {
    let _ = env;
    let doc = EditDoc {
        preset: Some(source.key()),
        strength: Some(1.0),
        ..Default::default()
    };
    let saved = preset::from_edit(Some(source), &doc, "Q1 saved", &all_and_preset(), "Me");
    preset::validate(&saved).unwrap();
    let id = installed_id(preset::install(lib, saved, lut).unwrap());
    let stored = presets::find(&id).unwrap().preset;
    let doc2 = EditDoc {
        preset: Some(stored.key()),
        strength: Some(1.0),
        ..Default::default()
    };
    let (a, b) = (golden_bytes(&doc), golden_bytes(&doc2));
    assert_eq!(a.len(), b.len());
    a.iter().zip(&b).map(|(x, y)| x.abs_diff(*y)).max().unwrap()
}

#[test]
fn s06_q1_a_saved_preset_renders_like_its_source() {
    set_exact_math(true);
    let env = Env::new("s06-q1");
    let lib = env.lib();
    // A built-in with a LUT, and a user preset with a curve, HSL, split tone, effects and a LUT.
    let film = presets::find("film-soft-negative").unwrap().preset;
    let film_lut =
        std::fs::read(presets::presets_dir().join(&film.lut.as_ref().unwrap().file)).unwrap();
    let custom = {
        let p = source_with(json!({
            "id": "q1-custom",
            "look": { "ops": [
                { "basic": { "exposure_ev": 0.3, "contrast": 25, "saturation": -10, "vibrance": 20,
                             "highlights": -30, "temp": 12,
                             "hsl": { "orange": { "h": 5, "s": 15, "l": -10 } },
                             "split_tone": { "shadow_hue": 220, "shadow_sat": 20, "highlight_hue": 40,
                                             "highlight_sat": 15, "balance": 10 } } },
                { "curve": { "luma": [[0, 0.02], [0.3, 0.25], [0.7, 0.8], [1, 1]],
                             "r": [[0, 0], [0.5, 0.55], [1, 1]] } },
                { "detail": { "clarity": 15 } },
                { "effects": { "vignette": -20, "fade": 10 } }
            ] }
        }));
        with_lut(p, "x.cube", 0.7)
    };
    preset::install(&lib, custom.clone(), Some(cube())).unwrap();
    let custom = env.installed("q1-custom");
    let d_film = q1_diff(&env, &lib, &film, Some(film_lut));
    let d_custom = q1_diff(&env, &lib, &custom, Some(cube()));
    let n = d_film.max(d_custom);
    println!("S06 Q1 film-soft-negative: {d_film}/255, custom: {d_custom}/255");
    println!("S06 Q1 max diff: {n}/255");
    assert!(
        n <= 2,
        "S06 Q1 max diff: {n}/255 (film {d_film}, custom {d_custom})"
    );
}

// ======================================================================
// S06-A47, A48: the bundled catalogue
// ======================================================================

/// The 19 presets that shipped before Phase 5; every other file in `presets/` is new.
const V1_PRESETS: [&str; 19] = [
    "clean-bright",
    "cool-negative",
    "faded-retro",
    "film-grain-mono",
    "film-soft-negative",
    "film-vivid-slide",
    "golden-hour-boost",
    "mono-classic",
    "mono-hicon-street",
    "moody-dark",
    "muted-slide",
    "neon-coast",
    "night-city",
    "street-mono-landscape",
    "street-mono-standard",
    "teal-amber",
    "true-natural",
    "vivid-landscape",
    "warm-negative-400",
];

fn bundled() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../presets")
}

#[test]
fn s06_a47_the_catalogue_counts_validates_and_has_goldens() {
    let dir = bundled();
    let problems = presets::validate(std::slice::from_ref(&dir));
    assert_eq!(problems.len(), 72, "{:?}", problems.keys());
    for (f, errs) in &problems {
        assert!(errs.is_empty(), "{f}: {errs:?}");
    }
    let mut counts = std::collections::BTreeMap::new();
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for f in presets::preset_files(&dir) {
        let p = preset::parse_builtin(&std::fs::read_to_string(&f).unwrap()).unwrap();
        *counts.entry(p.category.id()).or_insert(0) += 1;
        let png = golden.join(format!("preset-{}.png", p.id));
        assert!(png.is_file(), "no golden for {}", p.id);
    }
    let want = [
        ("film-colour", 13),
        ("black-and-white", 10),
        ("portrait", 6),
        ("landscape", 7),
        ("cinematic", 13),
        ("vintage", 5),
        ("travel-street", 5),
        ("food-lifestyle", 3),
        ("night", 3),
        ("warm-cool", 3),
        ("utility", 4),
    ];
    assert_eq!(counts, want.into_iter().collect());
    // Red Filter Sky: one `basic` op holding `monochrome` and `hsl`, nothing else.
    let v: Value = serde_json::from_str(&read_bundled("red-filter-sky")).unwrap();
    let ops = v["look"]["ops"].as_array().unwrap();
    let kinds: Vec<_> = ops
        .iter()
        .flat_map(|op| {
            let (kind, body) = op.as_object().unwrap().iter().next().unwrap();
            body.as_object()
                .unwrap()
                .keys()
                .map(move |k| format!("{kind}.{k}"))
        })
        .collect();
    assert_eq!(kinds, ["basic.hsl", "basic.monochrome"]);
}

fn read_bundled(id: &str) -> String {
    std::fs::read_to_string(bundled().join(format!("{id}.json"))).unwrap()
}

#[test]
fn s06_a48_new_presets_have_no_lut_are_cc0_and_share_as_a_code() {
    let mut n = 0;
    for f in presets::preset_files(&bundled()) {
        let p = preset::parse_builtin(&std::fs::read_to_string(&f).unwrap()).unwrap();
        if V1_PRESETS.contains(&p.id.as_str()) {
            continue;
        }
        n += 1;
        assert!(p.lut.is_none(), "{} has a lut", p.id);
        assert_eq!(
            p.attribution.license.as_deref(),
            Some("CC0-1.0"),
            "{}",
            p.id
        );
        rawflow_core::share::to_code(&p).unwrap_or_else(|e| panic!("{}: {e:?}", p.id));
    }
    assert_eq!(n, 53);
}
