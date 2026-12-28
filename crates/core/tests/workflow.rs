// SPDX-License-Identifier: GPL-3.0-or-later
//! The core halves of S05 (editing workflow): groups, paste, reset, history labels, batch commit
//! and undo, apply preset, auto, and the states of a photo that cannot be edited. Every test has its
//! own temp library with small generated JPEGs; auto-look cases need a RAW and read
//! `RAWFLOW_SAMPLES` (copies only, the sample folder is never written).

mod common;

use rawflow_core::auto::{self, AutoPartId, AutoScope};
use rawflow_core::edit::{
    self, AutoWb, Basic, Curve, Detail, EditDoc, EditError, Effects, Geometry, Grain, Group, Hsl,
    HslAdj, Local, LocalAdjust, LocalMask, MaskPart, MaskRange, MaskShape, Normalize, Nr, Op,
    Optics, PartOp, Retouch, Sharpen, SplitTone, Spot, SpotKind, WbPreset,
};
use rawflow_core::library::{
    BatchItem, BatchReport, HistoryEntry, ItemKey, Library, Origin, Progress, StateDoc,
};
use rawflow_core::preview::Engine;
use rawflow_core::workflow::{self, paste};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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

fn write_jpeg(path: &Path, seed: u8) {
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

/// The implicit document with `key=value` pairs set, as `edit set` would.
fn d(kv: &[(&str, &str)]) -> EditDoc {
    let mut doc = edit::implicit();
    for (k, v) in kv {
        doc.set(k, v).unwrap();
    }
    doc
}

fn canon(doc: &EditDoc) -> String {
    doc.to_canonical_json()
}

fn code<T: std::fmt::Debug>(r: Result<T, EditError>) -> &'static str {
    r.unwrap_err().code()
}

fn key(h: &str) -> ItemKey {
    ItemKey::Hash(h.to_string())
}

fn none(_: Progress) {}

fn no_cancel() -> AtomicBool {
    AtomicBool::new(false)
}

impl Rig {
    fn db(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("data/library/library.db")).unwrap()
    }

    fn photo(&self, name: &str, seed: u8) -> String {
        let p = self.pending(name, seed);
        self.lib.ensure_hashed(&p).unwrap()
    }

    /// A JPEG in the folder that nothing has hashed.
    fn pending(&self, name: &str, seed: u8) -> PathBuf {
        let p = self.root.join("photos").join(name);
        write_jpeg(&p, seed);
        p
    }

    fn set_stored(&self, h: &str, text: &str) {
        self.db()
            .execute("UPDATE state SET doc_json = ?2 WHERE hash = ?1", [h, text])
            .unwrap();
    }

    fn stored(&self, h: &str) -> Option<String> {
        self.db()
            .query_row("SELECT doc_json FROM state WHERE hash = ?1", [h], |r| {
                r.get(0)
            })
            .unwrap()
    }

    fn count(&self, table: &str) -> i64 {
        self.db()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    fn doc(&self, h: &str) -> EditDoc {
        workflow::current_doc(&self.lib, h).unwrap()
    }

    fn canon(&self, h: &str) -> String {
        canon(&self.doc(h))
    }

    fn rev(&self, h: &str) -> u64 {
        self.lib.state(h).unwrap().rev_edit
    }

    fn hist(&self, h: &str) -> Vec<HistoryEntry> {
        self.lib.history(h).unwrap()
    }

    fn cursor(&self, h: &str) -> Option<u64> {
        self.hist(h).iter().find(|e| e.is_cursor).map(|e| e.seq)
    }

    /// Commit the implicit document with `kv` set, origin `edit`.
    fn edit(&self, h: &str, kv: &[(&str, &str)]) -> bool {
        self.lib.commit(h, &d(kv), Origin::Edit, None).unwrap()
    }

    /// Everything a batch may not touch when it skips a photo.
    fn snapshot(&self, h: &str) -> (Option<String>, u64, usize) {
        (self.stored(h), self.rev(h), self.hist(h).len())
    }
}

fn item(h: &str, doc: &EditDoc) -> BatchItem {
    BatchItem {
        hash: h.to_string(),
        doc: doc.clone(),
        reason: None,
        expect_cursor: None,
    }
}

fn batch_of(hashes: &[&String], doc: &EditDoc) -> Vec<BatchItem> {
    hashes.iter().map(|h| item(h, doc)).collect()
}

// ---------- a document with every field set, in two versions ----------

/// Every field of S01 §3.1–3.2 at a non-default value; `k` = 1 or 2 gives two different documents.
/// Struct literals without `..`, so a new field stops this file from compiling until it is placed.
fn full(k: u32) -> EditDoc {
    let f = f64::from(k);
    let adj = |n: f64| {
        Some(HslAdj {
            h: Some(n * f),
            s: Some(n * f + 1.0),
            l: Some(-n * f),
        })
    };
    let pts = |m: f64| Some(vec![[0.0, 0.0], [0.5, 0.5 + m * 0.05 * f], [1.0, 1.0]]);
    EditDoc {
        v: 2,
        preset: Some(format!("look-{k}@1.0.0")),
        strength: Some(0.4 * f),
        normalize: Some(Normalize {
            exposure_target_ev: Some(0.3 * f),
            auto_wb: Some(if k == 1 { AutoWb::Full } else { AutoWb::Assist }),
            subject_lift: Some(0.2 * f),
        }),
        ops: vec![
            Op::Basic(Basic {
                exposure_ev: Some(0.5 * f),
                temp: Some(5.0 * f),
                tint: Some(-3.0 * f),
                contrast: Some(10.0 * f),
                skew: Some(2.0 * f),
                highlights: Some(-10.0 * f),
                shadows: Some(11.0 * f),
                whites: Some(4.0 * f),
                blacks: Some(-4.0 * f),
                saturation: Some(7.0 * f),
                vibrance: Some(8.0 * f),
                hsl: Some(Hsl {
                    red: adj(1.0),
                    orange: adj(2.0),
                    yellow: adj(3.0),
                    green: adj(4.0),
                    aqua: adj(5.0),
                    blue: adj(6.0),
                    purple: adj(7.0),
                    magenta: adj(8.0),
                }),
                split_tone: Some(SplitTone {
                    shadow_hue: Some(30.0 * f),
                    shadow_sat: Some(10.0 * f),
                    highlight_hue: Some(200.0 / f),
                    highlight_sat: Some(20.0 * f),
                    balance: Some(5.0 * f),
                    midtone_hue: Some(60.0 * f),
                    midtone_sat: Some(15.0 * f),
                }),
                monochrome: Some(k == 1),
                wb_preset: Some(if k == 1 {
                    WbPreset::Daylight
                } else {
                    WbPreset::Tungsten
                }),
                wb_pick: Some([1.0 + 0.1 * f, 1.0 - 0.1 * f]),
            }),
            Op::Curve(Curve {
                luma: pts(1.0),
                r: pts(2.0),
                g: pts(3.0),
                b: pts(4.0),
            }),
            Op::Detail(Detail {
                clarity: Some(5.0 * f),
                clarity_edge_aware: None,
                dehaze: Some(3.0 * f),
                sharpen: Some(Sharpen {
                    amount: Some(20.0 * f),
                    radius: Some(f),
                    masking: Some(10.0 * f),
                }),
                nr: Some(Nr {
                    luma: Some(10.0 * f),
                    color: Some(5.0 * f),
                    detail: Some(4.0 * f),
                }),
            }),
            Op::Effects(Effects {
                vignette: Some(-10.0 * f),
                fade: Some(6.0 * f),
                grain: Some(Grain {
                    amount: Some(12.0 * f),
                    size: Some(f),
                }),
            }),
            Op::Optics(Optics {
                distortion: Some(k != 1),
                distortion_amount: Some(12.0 * f),
            }),
            Op::Geometry(Geometry {
                rotate: Some(90 * k),
                flip_h: Some(k == 1),
                flip_v: Some(k == 1),
                straighten: Some(2.0 * f),
                crop: Some([0.1 * f, 0.1 * f, 0.5, 0.5]),
                vertical: None,
                horizontal: None,
            }),
            Op::Retouch(Retouch {
                spots: vec![Spot {
                    kind: SpotKind::RedEye,
                    x: 0.2 * f,
                    y: 0.3,
                    r: 0.01 * f,
                    feather: 0.5,
                    sx: None,
                    sy: None,
                }],
            }),
            Op::Local(Local {
                masks: vec![LocalMask {
                    parts: vec![MaskPart {
                        op: PartOp::Add,
                        invert: k == 1,
                        shape: MaskShape::Subject {
                            model: format!("model-{k}"),
                        },
                    }],
                    invert: false,
                    off: false,
                    amount: 0.25 * f,
                    range: MaskRange::default(),
                    adjust: LocalAdjust {
                        exposure_ev: 0.5 * f,
                        ..Default::default()
                    },
                }],
            }),
        ],
    }
}

const ALL: [Group; 11] = [
    Group::Preset,
    Group::Light,
    Group::Wb,
    Group::Colour,
    Group::Detail,
    Group::Effects,
    Group::Geometry,
    Group::Optics,
    Group::Normalize,
    Group::Retouch,
    Group::Local,
];

/// The values of the fields of group `g`, from the S05 §3.2 table written out again here
/// (null = absent), so a wrong table in the core shows up as a difference.
fn view(doc: &EditDoc, g: Group) -> Value {
    let root = serde_json::to_value(doc).unwrap();
    let op = |name: &str| {
        root["ops"]
            .as_array()
            .and_then(|a| a.iter().find_map(|o| o.get(name)))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let pick = |v: &Value, keys: &[&str]| {
        Value::Array(
            keys.iter()
                .map(|k| v.get(*k).cloned().unwrap_or(Value::Null))
                .collect(),
        )
    };
    let norm = root.get("normalize").cloned().unwrap_or(Value::Null);
    let basic = op("basic");
    match g {
        Group::Preset => pick(&root, &["preset", "strength"]),
        Group::Light => json!([
            pick(
                &basic,
                &[
                    "exposure_ev",
                    "contrast",
                    "skew",
                    "highlights",
                    "shadows",
                    "whites",
                    "blacks"
                ]
            ),
            op("curve")
        ]),
        Group::Wb => json!([
            pick(&basic, &["temp", "tint", "wb_preset", "wb_pick"]),
            pick(&norm, &["auto_wb"])
        ]),
        Group::Colour => pick(
            &basic,
            &["saturation", "vibrance", "hsl", "split_tone", "monochrome"],
        ),
        Group::Detail => op("detail"),
        Group::Effects => op("effects"),
        Group::Geometry => op("geometry"),
        Group::Optics => op("optics"),
        Group::Normalize => pick(&norm, &["exposure_target_ev", "subject_lift"]),
        Group::Retouch => op("retouch"),
        Group::Local => op("local"),
    }
}

fn basic(doc: &EditDoc) -> Basic {
    doc.ops
        .iter()
        .find_map(|o| match o {
            Op::Basic(b) => Some(b.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn kinds(doc: &EditDoc) -> Vec<&'static str> {
    doc.ops
        .iter()
        .map(|o| match o {
            Op::Basic(_) => "basic",
            Op::Curve(_) => "curve",
            Op::Detail(_) => "detail",
            Op::Effects(_) => "effects",
            Op::Optics(_) => "optics",
            Op::Geometry(_) => "geometry",
            Op::Retouch(_) => "retouch",
            Op::Local(_) => "local",
        })
        .collect()
}

// ---------- S05-A6, A7 ----------

#[test]
fn s05_a6_undo_redo_keep_rating() {
    let r = rig("a6");
    let h = r.photo("a.jpg", 1);
    for v in ["0.1", "0.2", "0.3"] {
        assert!(r.edit(&h, &[("exposure_ev", v)]));
    }
    r.lib.set_rating(&h, 4).unwrap();
    let rev_rating = r.lib.state(&h).unwrap().rev_rating;
    assert!(r.lib.undo(&h).unwrap());
    assert!(r.lib.undo(&h).unwrap());
    assert!(r.lib.redo(&h).unwrap());
    assert_eq!(r.canon(&h), canon(&d(&[("exposure_ev", "0.2")])));
    let st = r.lib.state(&h).unwrap();
    assert_eq!((st.rating, st.rev_rating), (4, rev_rating));
}

#[test]
fn s05_a7_undo_redo_at_the_ends_write_nothing() {
    let r = rig("a7");
    let h = r.photo("a.jpg", 1);
    let before = (r.snapshot(&h), r.count("history"));
    assert!(!r.lib.undo(&h).unwrap());
    assert!(!r.lib.redo(&h).unwrap());
    assert_eq!((r.snapshot(&h), r.count("history")), before);
    assert!(r.edit(&h, &[("exposure_ev", "0.1")]));
    let before = r.snapshot(&h);
    assert!(!r.lib.redo(&h).unwrap(), "at the newest entry");
    assert_eq!(r.snapshot(&h), before);
}

// ---------- S05-A8, A9, A10, A37 ----------

#[test]
fn s05_a8_a10_field_reset_and_reset_all() {
    let r = rig("a8");
    let h = r.photo("a.jpg", 1);
    assert!(r.edit(&h, &[("contrast", "25")]));
    // double-click on the control: the field is absent after one commit, origin edit
    let n = r.hist(&h).len();
    assert!(r
        .lib
        .commit(&h, &edit::implicit(), Origin::Edit, None)
        .unwrap());
    let hist = r.hist(&h);
    assert_eq!((hist.len(), hist[0].origin.as_str()), (n + 1, "edit"));
    assert_eq!(basic(&r.doc(&h)).contrast, None);
    assert!(!r
        .lib
        .commit(&h, &edit::implicit(), Origin::Edit, None)
        .unwrap());
    assert_eq!(r.hist(&h).len(), n + 1);

    // reset all: the implicit document, origin reset; on an unedited photo nothing
    assert!(r.edit(&h, &[("contrast", "25")]));
    let rev = r.rev(&h);
    assert!(r.lib.reset(&h).unwrap());
    assert_eq!(r.canon(&h), canon(&edit::implicit()));
    assert_eq!(r.hist(&h)[0].origin, "reset");
    assert_eq!(r.rev(&h), rev + 1);
    let fresh = r.photo("b.jpg", 2);
    let before = (r.snapshot(&fresh), r.count("history"));
    assert!(!r.lib.reset(&fresh).unwrap());
    assert_eq!((r.snapshot(&fresh), r.count("history")), before);
}

#[test]
fn s05_a9_a37_reset_group() {
    let r = rig("a9");
    let h = r.photo("a.jpg", 1);
    let doc = d(&[
        ("exposure_ev", "1"),
        ("contrast", "20"),
        ("curve.luma", "0,0;0.5,0.6;1,1"),
        ("clarity", "10"),
        ("subject_lift", "0.4"),
    ]);
    assert!(r.lib.commit(&h, &doc, Origin::Edit, None).unwrap());
    // Light's Reset takes subject light too; pasting Light leaves the target's alone (`normalize`, not `light`).
    let pasted = paste(&doc, &edit::implicit(), &[Group::Light]);
    assert_eq!(pasted.normalize.unwrap().subject_lift, Some(0.4));
    let after = edit::reset_group(&doc, Group::Light);
    after.validate().unwrap();
    assert_eq!(canon(&after), canon(&d(&[("clarity", "10")])));
    assert_eq!(kinds(&after), ["detail"], "only detail.clarity is left");
    let n = r.hist(&h).len();
    assert!(r.lib.commit(&h, &after, Origin::Edit, None).unwrap());
    let hist = r.hist(&h);
    assert_eq!((hist.len(), hist[0].origin.as_str()), (n + 1, "edit"));
    assert_eq!(r.canon(&h), canon(&after));

    // A37: Colour is wb and colour together; Light leaves temp; preset stays
    let doc = d(&[
        ("preset", "moody-dark@1.0.0"),
        ("temp", "10"),
        ("saturation", "20"),
        ("exposure_ev", "1"),
        ("auto_wb", "full"),
    ]);
    let colour = edit::reset_group(&doc, Group::Colour);
    colour.validate().unwrap();
    let keep = d(&[("preset", "moody-dark@1.0.0"), ("exposure_ev", "1")]);
    assert_eq!(canon(&colour), canon(&keep));
    // The panel's two headers each reset their own part; the other headers are their group's reset.
    let header = edit::reset_section(&doc, Group::Colour);
    let mut keep = doc.clone();
    keep.set("saturation", "0").unwrap();
    assert_eq!(canon(&header), canon(&keep));
    let wb = edit::reset_section(&doc, Group::Wb);
    let keep = d(&[
        ("preset", "moody-dark@1.0.0"),
        ("saturation", "20"),
        ("exposure_ev", "1"),
        ("auto_wb", "full"),
    ]);
    assert_eq!(canon(&wb), canon(&keep), "Auto's `auto_wb` has no control");
    assert_eq!(
        edit::reset_section(&doc, Group::Light),
        edit::reset_group(&doc, Group::Light)
    );
    let light = edit::reset_group(&doc, Group::Light);
    assert_eq!(basic(&light).temp, Some(10.0));
    assert_eq!(basic(&light).exposure_ev, None);
    assert_eq!(light.preset.as_deref(), Some("moody-dark@1.0.0"));
    assert_eq!(edit::reset_group(&doc, Group::Preset), doc);
    assert_eq!(edit::reset_group(&doc, Group::Normalize), doc);
    let h2 = r.photo("b.jpg", 2);
    assert!(r.lib.commit(&h2, &doc, Origin::Edit, None).unwrap());
    let n = r.hist(&h2).len();
    assert!(r.lib.commit(&h2, &colour, Origin::Edit, None).unwrap());
    assert_eq!(r.hist(&h2).len(), n + 1, "one entry");
}

// ---------- S05-A11, A12, A13, A14 ----------

#[test]
fn s05_a11_paste_takes_every_field_of_the_group() {
    let (a, b) = (full(1), full(2));
    a.validate().unwrap();
    b.validate().unwrap();
    for g in ALL {
        assert_ne!(view(&a, g), view(&b, g), "{g:?}: the two documents differ");
        let out = paste(&b, &a, &[g]);
        out.validate().unwrap();
        assert_eq!(view(&out, g), view(&a, g), "{g:?}");
    }
    // every field is in some group: all nine together give the source, and none gives the target
    assert_eq!(canon(&paste(&b, &a, &ALL)), canon(&a));
    assert_eq!(canon(&paste(&a, &b, &ALL)), canon(&b));
    assert_eq!(paste(&b, &a, &[]), b);
}

#[test]
fn s05_a12_paste_of_other_groups_leaves_the_group() {
    let (a, b) = (full(1), full(2));
    for g in ALL {
        let others: Vec<Group> = ALL.into_iter().filter(|x| *x != g).collect();
        let out = paste(&b, &a, &others);
        out.validate().unwrap();
        assert_eq!(view(&out, g), view(&b, g), "{g:?}");
        for o in others {
            assert_eq!(view(&out, o), view(&a, o), "{o:?}");
        }
    }
}

#[test]
fn s05_a13_first_paste_takes_the_default_groups() {
    assert_eq!(
        Group::PASTE_DEFAULT,
        [
            Group::Preset,
            Group::Light,
            Group::Wb,
            Group::Colour,
            Group::Detail,
            Group::Effects
        ]
    );
    let (a, b) = (full(1), full(2));
    let out = paste(&b, &a, &Group::PASTE_DEFAULT);
    for g in Group::PASTE_DEFAULT {
        assert_eq!(view(&out, g), view(&a, g), "{g:?}");
    }
    for g in [
        Group::Geometry,
        Group::Optics,
        Group::Normalize,
        Group::Retouch,
        Group::Local,
    ] {
        assert_eq!(view(&out, g), view(&b, g), "{g:?}");
    }
    let (n, bn) = (out.normalize.unwrap(), b.normalize.unwrap());
    assert_eq!(n.auto_wb, a.normalize.unwrap().auto_wb);
    assert_eq!(n.exposure_target_ev, bn.exposure_target_ev);
    assert_eq!(n.subject_lift, bn.subject_lift);
}

#[test]
fn s05_a14_an_absent_source_field_removes_the_target_field() {
    let target = d(&[("contrast", "30"), ("exposure_ev", "0.5")]);
    let source = d(&[("exposure_ev", "1")]);
    let out = paste(&target, &source, &[Group::Light]);
    assert_eq!(basic(&out).contrast, None);
    assert_eq!(basic(&out).exposure_ev, Some(1.0));
    let target = d(&[("crop", "0.1,0.1,0.5,0.5"), ("contrast", "30")]);
    let out = paste(&target, &d(&[]), &[Group::Geometry]);
    assert!(!kinds(&out).contains(&"geometry"), "the crop is gone");
    assert_eq!(basic(&out).contrast, Some(30.0), "other groups stay");
    out.validate().unwrap();
}

// ---------- S05-A17, A18 ----------

#[test]
fn s05_a17_paste_uses_the_copy_not_the_source() {
    let r = rig("a17");
    let (src, b, c) = (
        r.photo("s.jpg", 1),
        r.photo("b.jpg", 2),
        r.photo("c.jpg", 3),
    );
    assert!(r.edit(&src, &[("contrast", "10")]));
    let copy = workflow::current_doc(&r.lib, &src).unwrap();
    assert!(r.edit(&src, &[("contrast", "50")]));
    let single = paste(&r.doc(&b), &copy, &[Group::Light]);
    assert_eq!(basic(&single).contrast, Some(10.0));
    let rep = workflow::paste_batch(
        &r.lib,
        &copy,
        None,
        &[Group::Light],
        &[key(&b), key(&c)],
        &none,
        &no_cancel(),
    )
    .unwrap();
    assert_eq!(rep.changed.len(), 2);
    for h in [&b, &c] {
        assert_eq!(basic(&r.doc(h)).contrast, Some(10.0));
    }
}

#[test]
fn s05_a18_paste_on_the_active_photo_is_one_commit() {
    let r = rig("a18");
    let (src, h) = (r.photo("s.jpg", 1), r.photo("t.jpg", 2));
    assert!(r.edit(&src, &[("contrast", "10")]));
    let new = paste(&r.doc(&h), &r.doc(&src), &[Group::Light]);
    assert!(r.lib.commit(&h, &new, Origin::Paste, None).unwrap());
    let n = r.hist(&h).len();
    assert_eq!(r.hist(&h)[0].origin, "paste");
    // pasting a document equal to its own adds none
    let again = paste(&r.doc(&h), &r.doc(&src), &[Group::Light]);
    assert!(!r.lib.commit(&h, &again, Origin::Paste, None).unwrap());
    assert_eq!(r.hist(&h).len(), n);
}

// ---------- S05-A19 – A21, A47 – A49: commit_batch ----------

#[test]
fn s05_a19_commit_batch_counts() {
    let r = rig("a19");
    let hs: Vec<String> = (1..=3).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let x = d(&[("contrast", "20")]);
    assert!(r.lib.commit(&hs[2], &x, Origin::Edit, None).unwrap());
    let revs: Vec<u64> = hs.iter().map(|h| r.rev(h)).collect();
    let items = batch_of(&hs.iter().collect::<Vec<_>>(), &x);
    let rep = r.lib.commit_batch(&items, Origin::Paste).unwrap();
    let want = |i: usize| (hs[i].clone(), r.cursor(&hs[i]).unwrap());
    assert_eq!(rep.changed, [want(0), want(1)]);
    assert_eq!(rep.unchanged, [hs[2].clone()]);
    assert!(rep.skipped.is_empty() && !rep.cancelled);
    for i in 0..2 {
        assert_eq!(r.hist(&hs[i])[0].origin, "paste");
        assert_eq!(r.rev(&hs[i]), revs[i] + 1);
    }
    assert_eq!(r.rev(&hs[2]), revs[2], "the equal one did not move");
    // the report is the JSON the CLI and the app return
    let v = serde_json::to_value(&rep).unwrap();
    assert_eq!(serde_json::from_value::<BatchReport>(v).unwrap(), rep);
}

#[test]
fn s05_a20_newer_and_unreadable_are_skipped() {
    let r = rig("a20");
    let hs: Vec<String> = (1..=5).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let newer = r#"{"v":4,"ops":[{"future":{}}]}"#;
    r.set_stored(&hs[3], newer);
    r.set_stored(&hs[4], "not json");
    let items = batch_of(&hs.iter().collect::<Vec<_>>(), &d(&[("contrast", "20")]));
    let rep = r.lib.commit_batch(&items, Origin::Paste).unwrap();
    assert_eq!(rep.changed.len(), 3);
    assert_eq!(
        rep.skipped,
        [
            (key(&hs[3]), "E_DOC_NEWER".to_string()),
            (key(&hs[4]), "E_DOC_PARSE".to_string())
        ]
    );
    assert_eq!(r.stored(&hs[3]).as_deref(), Some(newer));
    assert_eq!(r.stored(&hs[4]).as_deref(), Some("not json"));
}

#[test]
fn s05_a21_batch_of_5000_and_5001() {
    let r = rig("a21");
    let real = r.photo("a.jpg", 1);
    let doc = d(&[("contrast", "20")]);
    let ghost = |i: usize| blake3::hash(i.to_string().as_bytes()).to_hex().to_string();
    let mut items = vec![item(&real, &doc)];
    items.extend((1..5000).map(|i| item(&ghost(i), &doc)));
    assert_eq!(items.len(), 5000);
    let rep = r.lib.commit_batch(&items, Origin::Paste).unwrap();
    assert_eq!(rep.changed.len(), 1);
    assert_eq!(rep.skipped.len(), 4999, "unknown photos are skipped");
    assert!(rep.skipped.iter().all(|(_, c)| c == "E_PHOTO_UNKNOWN"));
    // 5,001: E_ARG, and the real photo is not changed
    let other = r.photo("b.jpg", 2);
    items[0] = item(&other, &doc);
    items.push(item(&ghost(5000), &doc));
    assert_eq!(code(r.lib.commit_batch(&items, Origin::Paste)), "E_ARG");
    assert_eq!(r.stored(&other), None);
    assert!(r.hist(&other).is_empty());
}

#[test]
fn s05_a39_empty_batch_is_refused() {
    let r = rig("a39");
    let h = r.photo("a.jpg", 1);
    let before = (r.snapshot(&h), r.count("history"));
    assert_eq!(code(r.lib.commit_batch(&[], Origin::Paste)), "E_ARG");
    assert_eq!(code(r.lib.undo_batch(&[])), "E_ARG");
    let c = no_cancel();
    let paste = workflow::paste_batch(&r.lib, &d(&[]), None, &[Group::Light], &[], &none, &c);
    assert_eq!(code(paste), "E_ARG");
    assert_eq!((r.snapshot(&h), r.count("history")), before);
}

#[test]
fn s05_a47_a48_repeated_hash_and_invalid_item() {
    let r = rig("a47");
    let hs: Vec<String> = (1..=3).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let doc = d(&[("contrast", "20")]);
    let before: Vec<_> = hs.iter().map(|h| r.snapshot(h)).collect();
    let twice = [item(&hs[0], &doc), item(&hs[1], &doc), item(&hs[0], &doc)];
    assert_eq!(code(r.lib.commit_batch(&twice, Origin::Paste)), "E_ARG");
    // A48: the second item's contrast is 150
    let bad = EditDoc {
        ops: vec![Op::Basic(Basic {
            contrast: Some(150.0),
            ..Default::default()
        })],
        ..Default::default()
    };
    let items = [item(&hs[0], &doc), item(&hs[1], &bad), item(&hs[2], &doc)];
    assert_eq!(
        code(r.lib.commit_batch(&items, Origin::Paste)),
        "E_DOC_RANGE"
    );
    let after: Vec<_> = hs.iter().map(|h| r.snapshot(h)).collect();
    assert_eq!(after, before, "no photo changed");

    // resolve_keys keeps the first of a repeated key
    let p = r.pending("p.jpg", 9);
    let keys = [key(&hs[0]), ItemKey::Pending(p.clone()), key(&hs[0])];
    let (got, skipped) = workflow::resolve_keys(&r.lib, &keys, &none, &no_cancel()).unwrap();
    assert!(skipped.is_empty());
    assert_eq!(got, [hs[0].clone(), r.lib.ensure_hashed(&p).unwrap()]);
}

#[test]
fn s05_a49_expect_cursor_skips_a_changed_photo() {
    let r = rig("a49");
    let hs: Vec<String> = (1..=4).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    for v in ["0.1", "0.2", "0.3", "0.4", "0.5"] {
        r.edit(&hs[1], &[("exposure_ev", v)]);
    }
    assert_eq!(r.cursor(&hs[1]), Some(6));
    let doc = d(&[("contrast", "20")]);
    let mut items = batch_of(&hs.iter().collect::<Vec<_>>(), &doc);
    items[1].expect_cursor = Some(5);
    items[2].expect_cursor = Some(0); // a photo with no history yet
    items[3].expect_cursor = None;
    let rep = r.lib.commit_batch(&items, Origin::Paste).unwrap();
    assert_eq!(rep.skipped, [(key(&hs[1]), "E_BATCH_STALE".to_string())]);
    let changed: Vec<&String> = rep.changed.iter().map(|c| &c.0).collect();
    assert_eq!(changed, [&hs[0], &hs[2], &hs[3]]);
    assert_eq!(r.cursor(&hs[1]), Some(6), "the skipped photo is untouched");
    // Some(0) on a photo that has history is stale too; the right cursor passes
    items[0].expect_cursor = Some(0);
    items[1].expect_cursor = Some(6);
    let rep = r.lib.commit_batch(&items[..2], Origin::Paste).unwrap();
    assert_eq!(rep.skipped, [(key(&hs[0]), "E_BATCH_STALE".to_string())]);
    assert_eq!(rep.changed.len(), 1);
    assert_eq!(
        EditError::BatchStale.to_string(),
        "Changed since; not undone."
    );
}

// ---------- S05-A23, A53 – A55: undo_batch ----------

#[test]
fn s05_a23_undo_batch_skips_a_photo_edited_since() {
    let r = rig("a23");
    let hs: Vec<String> = (1..=4).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let before: Vec<String> = hs
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let v = format!("0.{}", i + 1);
            r.edit(h, &[("exposure_ev", v.as_str())]);
            r.canon(h)
        })
        .collect();
    let rep = r
        .lib
        .commit_batch(
            &batch_of(&hs.iter().collect::<Vec<_>>(), &d(&[("contrast", "20")])),
            Origin::Paste,
        )
        .unwrap();
    assert_eq!(rep.changed.len(), 4);
    r.edit(&hs[2], &[("contrast", "40")]);
    let newer = r.canon(&hs[2]);
    let undone = r.lib.undo_batch(&rep.changed).unwrap();
    assert_eq!(undone.skipped, [(key(&hs[2]), "E_BATCH_STALE".to_string())]);
    assert_eq!(undone.changed.len(), 3);
    for i in [0, 1, 3] {
        assert_eq!(r.canon(&hs[i]), before[i]);
    }
    assert_eq!(r.canon(&hs[2]), newer, "keeps its newer edit");
}

#[test]
fn s05_a53_undo_batch_report() {
    let r = rig("a53");
    let hs: Vec<String> = (1..=3).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let revs: Vec<u64> = hs.iter().map(|h| r.rev(h)).collect();
    let rep = r
        .lib
        .commit_batch(
            &batch_of(&hs.iter().collect::<Vec<_>>(), &d(&[("contrast", "20")])),
            Origin::Paste,
        )
        .unwrap();
    // a photo twice: E_ARG, nothing undone
    let mut twice = rep.changed.clone();
    twice.push(rep.changed[0].clone());
    let before = r.snapshot(&hs[0]);
    assert_eq!(code(r.lib.undo_batch(&twice)), "E_ARG");
    assert_eq!(r.snapshot(&hs[0]), before);
    let undone = r.lib.undo_batch(&rep.changed).unwrap();
    assert_eq!(undone.changed.len(), 3);
    assert!(undone.unchanged.is_empty() && undone.skipped.is_empty());
    for (i, h) in hs.iter().enumerate() {
        assert_eq!(undone.changed[i], (h.clone(), r.cursor(h).unwrap()));
        assert_eq!(r.rev(h), revs[i] + 2, "the batch, then its undo");
        assert_eq!(r.canon(h), canon(&edit::implicit()));
    }
}

#[test]
fn s05_a54_undo_batch_skips_a_newer_and_an_unreadable_document() {
    let r = rig("a54");
    let hs: Vec<String> = (1..=3).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let rep = r
        .lib
        .commit_batch(
            &batch_of(&hs.iter().collect::<Vec<_>>(), &d(&[("contrast", "20")])),
            Origin::Paste,
        )
        .unwrap();
    r.set_stored(&hs[0], r#"{"v":4,"ops":[]}"#);
    r.set_stored(&hs[1], "not json");
    let undone = r.lib.undo_batch(&rep.changed).unwrap();
    assert_eq!(
        undone.skipped,
        [
            (key(&hs[0]), "E_DOC_NEWER".to_string()),
            (key(&hs[1]), "E_DOC_PARSE".to_string())
        ]
    );
    assert_eq!(undone.changed.len(), 1);
    assert_eq!(r.canon(&hs[2]), canon(&edit::implicit()));
    assert_eq!(r.stored(&hs[1]).as_deref(), Some("not json"));
}

#[test]
fn s05_a55_undo_batch_does_not_bring_back_the_redo_tail() {
    let r = rig("a55");
    let h = r.photo("a.jpg", 1);
    r.edit(&h, &[("exposure_ev", "0.1")]);
    r.edit(&h, &[("exposure_ev", "0.2")]);
    assert!(r.lib.undo(&h).unwrap());
    let c1 = r.cursor(&h).unwrap();
    let rep = r
        .lib
        .commit_batch(&[item(&h, &d(&[("contrast", "20")]))], Origin::Paste)
        .unwrap();
    let batch_seq = rep.changed[0].1;
    r.lib.undo_batch(&rep.changed).unwrap();
    assert_eq!(r.cursor(&h), Some(c1));
    assert!(r.lib.redo(&h).unwrap());
    assert_eq!(r.cursor(&h), Some(batch_seq));
    assert!(!r.lib.redo(&h).unwrap(), "c2 is gone");
}

// ---------- S05-A24: apply preset ----------

#[test]
fn s05_a24_apply_preset_batch() {
    let r = rig("a24");
    let hs: Vec<String> = (1..=3).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    for (i, h) in hs.iter().enumerate() {
        let v = (10 + i).to_string();
        r.edit(h, &[("contrast", v.as_str())]);
    }
    let keys: Vec<ItemKey> = hs.iter().map(|h| key(h)).collect();
    let ops: Vec<_> = hs.iter().map(|h| r.doc(h).ops).collect();
    // The installed version of the rewritten built-in (S06 §2.15: patch version 1.0.1).
    let rep = workflow::apply_preset_batch(&r.lib, "moody-dark@1.0.1", &keys, &none, &no_cancel())
        .unwrap();
    assert_eq!(rep.changed.len(), 3);
    for (i, h) in hs.iter().enumerate() {
        let doc = r.doc(h);
        assert_eq!(doc.preset.as_deref(), Some("moody-dark@1.0.1"));
        assert_eq!(doc.strength.unwrap_or(1.0), 1.0);
        assert_eq!(doc.ops, ops[i], "ops untouched");
        assert_eq!(r.hist(h)[0].origin, "preset");
        let st = r.lib.state(h).unwrap();
        assert_eq!(st.look_source, "manual");
        assert_eq!(st.reason.as_deref(), Some("Moody Dark — chosen by you"));
    }
    // an id that is not installed, or not given as `id@version`: nothing is written
    let before: Vec<_> = hs.iter().map(|h| r.snapshot(h)).collect();
    for missing in ["ghost@1.0.0", "moody-dark"] {
        let rep = workflow::apply_preset_batch(&r.lib, missing, &keys, &none, &no_cancel());
        assert_eq!(code(rep), "E_PRESET_MISSING", "{missing}");
    }
    assert_eq!(hs.iter().map(|h| r.snapshot(h)).collect::<Vec<_>>(), before);
}

/// S06-A9: the version in the key is informational; a batch with an older version applies the
/// installed preset and stores its installed `id@version`.
#[test]
fn s06_a9_apply_preset_batch_with_an_older_version_key_applies() {
    let r = rig("s06-a9");
    let h = r.photo("1.jpg", 1);
    let rep =
        workflow::apply_preset_batch(&r.lib, "moody-dark@0.9.0", &[key(&h)], &none, &no_cancel())
            .unwrap();
    assert_eq!(rep.changed.len(), 1);
    assert_eq!(r.doc(&h).preset.as_deref(), Some("moody-dark@1.0.1"));
}

// ---------- S05-A25, A41, A51: auto (needs a RAW) ----------

/// `n` RAW files of the sample set, copied into the rig's folder and hashed; `None` (skipped) when
/// `RAWFLOW_SAMPLES` is unset or holds fewer.
fn raws(r: &Rig, n: usize) -> Option<Vec<String>> {
    let dir = match common::samples_dir() {
        Ok(Some(d)) => d,
        Ok(None) => {
            common::skip("samples", "RAWFLOW_SAMPLES is not set");
            return None;
        }
        Err(e) => panic!("{e}"),
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("arw"))
                && !p.file_name().unwrap().to_string_lossy().starts_with('.')
        })
        .collect();
    files.sort();
    if files.len() < n {
        common::skip("samples", "fewer RAW files than the case needs");
        return None;
    }
    Some(
        files
            .iter()
            .take(n)
            .map(|f| {
                let to = r.root.join("photos").join(f.file_name().unwrap());
                std::fs::copy(f, &to).unwrap();
                r.lib.ensure_hashed(&to).unwrap()
            })
            .collect(),
    )
}

#[test]
fn s05_a25_auto_on_one_photo() {
    let r = rig("a25");
    // a photo the auto-look cannot read is refused and nothing is written
    let j = r.photo("j.jpg", 1);
    let before = r.snapshot(&j);
    let e = workflow::auto_one(&r.lib, &j).unwrap_err();
    assert_eq!(e.code(), "E_DECODE_UNSUPPORTED");
    assert_eq!(r.snapshot(&j), before);
    let e = workflow::auto_one(&r.lib, "nope").unwrap_err();
    assert_eq!(e.code(), "E_PHOTO_UNKNOWN");

    let Some(hs) = raws(&r, 1) else { return };
    let h = &hs[0];
    r.edit(h, &[("contrast", "10")]);
    let ops = r.doc(h).ops;
    let before = r.snapshot(h);
    let auto = workflow::auto_one(&r.lib, h).unwrap();
    assert_eq!(r.snapshot(h), before, "auto_one writes nothing");
    assert_eq!(auto.doc.ops, ops, "ops kept");
    assert!(auto.doc.preset.is_some() && !auto.reason.is_empty());
    assert_eq!(auto.expect_cursor, r.cursor(h));
    // Auto may pick the look the photo already has (rules only, no scene model): then the commit is a
    // no-op for history but still records the look source and reason.
    let current = r.doc(h);
    let changed = r
        .lib
        .commit(h, &auto.doc, Origin::Auto, Some(&auto.reason))
        .unwrap();
    assert_eq!(changed, auto.doc != current);
    let st = r.lib.state(h).unwrap();
    assert_eq!(st.look_source, "auto");
    assert_eq!(st.reason.as_deref(), Some(auto.reason.as_str()));
    if changed {
        assert_eq!(r.hist(h)[0].origin, "auto");
    }
}

#[test]
fn s05_a41_a51_auto_batch() {
    let r = rig("a41");
    let Some(hs) = raws(&r, 3) else { return };
    for h in &hs {
        r.edit(h, &[("contrast", "10")]);
    }
    let ops: Vec<_> = hs.iter().map(|h| r.doc(h).ops).collect();
    let keys: Vec<ItemKey> = hs.iter().map(|h| key(h)).collect();
    let steps = RefCell::new(Vec::new());
    let rep = workflow::auto_batch(
        &r.lib,
        &keys,
        &|p| steps.borrow_mut().push((p.done, p.total)),
        &no_cancel(),
    )
    .unwrap();
    // A photo whose auto look is the one it already has is `unchanged` (S05 §2.10); its reason is still stored.
    assert_eq!(rep.changed.len() + rep.unchanged.len(), 3, "{rep:?}");
    assert!(rep.skipped.is_empty(), "{rep:?}");
    assert_eq!(*steps.borrow(), [(1, 3), (2, 3), (3, 3)]);
    let mut reasons = Vec::new();
    for (i, h) in hs.iter().enumerate() {
        let st = r.lib.state(h).unwrap();
        assert_eq!(st.look_source, "auto");
        reasons.push(st.reason.clone().unwrap());
        let StateDoc::Current(doc) = st.document else {
            panic!()
        };
        assert!(doc.preset.is_some());
        assert_eq!(doc.ops, ops[i], "ops unchanged");
        if rep.changed.iter().any(|(c, _)| c == h) {
            assert_eq!(r.hist(h)[0].origin, "auto");
        }
    }
    assert!(reasons.iter().all(|s| !s.is_empty()));

    // A51: a photo edited by another commit while the others are computed is skipped
    let seen = RefCell::new(false);
    let edit_first = |p: Progress| {
        if p.done == p.total && !*seen.borrow() {
            *seen.borrow_mut() = true;
            r.edit(&hs[0], &[("contrast", "33")]);
        }
    };
    let newer = (r.canon(&hs[0]), r.canon(&hs[1]));
    let rep = workflow::auto_batch(&r.lib, &keys, &edit_first, &no_cancel()).unwrap();
    let stale = rep
        .skipped
        .iter()
        .any(|(k, c)| *k == key(&hs[0]) && c == "E_BATCH_STALE");
    assert!(stale, "{rep:?}");
    assert_ne!(r.canon(&hs[0]), newer.0, "the other commit stays");
    assert!(rep.changed.len() + rep.unchanged.len() == 2);
}

// ---------- S05-A26, A42: before ----------

#[test]
fn s05_a26_a42_before_doc() {
    let r = rig("a26");
    let h = r.photo("a.jpg", 1);
    let doc = d(&[
        ("crop", "0.1,0.1,0.5,0.5"),
        ("rotate", "90"),
        ("optics.distortion", "false"),
        ("exposure_ev", "1"),
    ]);
    assert!(r.lib.commit(&h, &doc, Origin::Edit, None).unwrap());
    let (rev, n) = (r.rev(&h), r.hist(&h).len());
    let before = edit::before_doc(&doc);
    before.validate().unwrap();
    assert_eq!(kinds(&before), ["optics", "geometry"], "no basic op");
    assert_eq!(before.preset, edit::implicit().preset);
    let (a, b) = (edit::to_v1(&doc).unwrap(), edit::to_v1(&before).unwrap());
    let (pa, pb) = (
        edit::resolve(&a.0.preset, &doc),
        edit::resolve(&b.0.preset, &before),
    );
    assert_eq!(
        (pa.geometry.rotate, pa.geometry.crop),
        (90, [0.1, 0.1, 0.5, 0.5])
    );
    assert_eq!(pb.geometry, pa.geometry);
    assert!(!pb.distortion);
    let size = |p: &rawflow_core::look::Params| {
        rawflow_core::geometry::output_size(&p.geometry, 1, (200, 120))
    };
    assert_eq!(size(&pa), size(&pb), "renders at the same size");
    assert_eq!((r.rev(&h), r.hist(&h).len()), (rev, n), "writes nothing");

    // A42: a document that is not current has no geometry to keep; a valid one keeps two ops
    let plain = edit::before_doc(&edit::implicit());
    assert_eq!(plain, edit::implicit());
    assert!(plain.ops.is_empty());
    let busy = d(&[("exposure_ev", "1"), ("clarity", "5"), ("rotate", "180")]);
    assert_eq!(kinds(&edit::before_doc(&busy)), ["geometry"]);
}

// ---------- S05-A28 – A30, A43, A44: history ----------

#[test]
fn s05_a28_history_labels() {
    let r = rig("a28");
    let h = r.photo("a.jpg", 1);
    r.edit(&h, &[("exposure_ev", "0.1")]);
    let c = |origin, n: &str, why: Option<&str>| {
        let doc = d(&[("exposure_ev", n)]);
        r.lib.commit(&h, &doc, origin, why).unwrap();
    };
    c(Origin::Preset, "0.2", Some("Moody — chosen by you"));
    c(Origin::Paste, "0.3", None);
    c(Origin::Auto, "0.4", Some("Auto"));
    assert!(r.lib.reset(&h).unwrap());
    let hist = r.hist(&h);
    let labels: Vec<String> = hist
        .iter()
        .map(|e| edit::origin_label(&e.origin, e.label.as_deref(), Some("Moody"), None))
        .collect();
    assert_eq!(
        labels,
        [
            "Reset",
            "Auto",
            "Paste",
            "Preset: Moody",
            "Edit",
            "Original"
        ]
    );
    let cursors: Vec<bool> = hist.iter().map(|e| e.is_cursor).collect();
    assert_eq!(cursors, [true, false, false, false, false, false]);
    assert!(hist.iter().all(|e| e.readable));
    assert!(hist.windows(2).all(|w| w[0].seq > w[1].seq), "newest first");

    // a pinned unreadable entry
    let u = r.photo("b.jpg", 2);
    r.set_stored(&u, "not json");
    assert!(r.lib.reset(&u).unwrap());
    let entry = r.hist(&u).into_iter().find(|e| e.pinned).unwrap();
    assert!(!entry.readable);
    assert_eq!(
        edit::origin_label(&entry.origin, entry.label.as_deref(), None, None),
        "Unreadable edit"
    );
}

#[test]
fn s05_a29_restore_appends_a_copy() {
    let r = rig("a29");
    let h = r.photo("a.jpg", 1);
    r.edit(&h, &[("exposure_ev", "0.1")]);
    r.edit(&h, &[("exposure_ev", "0.2")]);
    let hist = r.hist(&h);
    assert_eq!(hist.len(), 3);
    let second = hist.iter().find(|e| e.seq == 2).unwrap().document.clone();
    assert!(r.lib.restore(&h, 2).unwrap());
    let hist = r.hist(&h);
    assert_eq!(hist.len(), 4);
    assert_eq!(
        (hist[0].origin.as_str(), hist[0].is_cursor),
        ("restore", true)
    );
    assert_eq!(hist[0].document, second);
    assert_eq!(r.canon(&h), canon(&d(&[("exposure_ev", "0.1")])));
    assert_eq!(edit::origin_label("restore", None, None, None), "Restored");
}

#[test]
fn s05_a30_a44_unreadable_entry_and_unknown_seq() {
    let r = rig("a30");
    let h = r.photo("a.jpg", 1);
    r.set_stored(&h, "not json");
    assert!(r.lib.reset(&h).unwrap());
    let u = r.hist(&h).into_iter().find(|e| !e.readable).unwrap();
    assert!(u.pinned && u.origin == "unreadable");
    let before = (r.snapshot(&h), r.count("history"));
    assert_eq!(code(r.lib.restore(&h, u.seq)), "E_DOC_PARSE");
    assert_eq!((r.snapshot(&h), r.count("history")), before);

    // an entry removed since the list was drawn
    let g = r.photo("b.jpg", 2);
    r.edit(&g, &[("exposure_ev", "0.1")]);
    r.edit(&g, &[("exposure_ev", "0.2")]);
    let gone = r.cursor(&g).unwrap();
    assert!(r.lib.undo(&g).unwrap());
    r.edit(&g, &[("exposure_ev", "0.3")]);
    assert!(!r.hist(&g).iter().any(|e| e.seq == gone));
    let before = r.snapshot(&g);
    let e = r.lib.restore(&g, gone).unwrap_err();
    assert_eq!(e.code(), "E_HISTORY_UNKNOWN");
    assert_eq!(e.to_string(), "That history entry no longer exists.");
    assert_eq!(r.snapshot(&g), before);
}

#[test]
fn s05_a43_restore_of_the_cursor_writes_nothing() {
    let r = rig("a43");
    let h = r.photo("a.jpg", 1);
    r.edit(&h, &[("exposure_ev", "0.1")]);
    let at = r.cursor(&h).unwrap();
    let before = r.snapshot(&h);
    assert!(!r.lib.restore(&h, at).unwrap());
    assert_eq!(r.snapshot(&h), before);
}

// ---------- S05-A31 – A35: photos that cannot be edited ----------

#[test]
fn s05_a31_newer_document() {
    let r = rig("a31");
    let h = r.photo("a.jpg", 1);
    let newer = r#"{"v":4,"ops":[]}"#;
    r.set_stored(&h, newer);
    assert_eq!(
        code(r.lib.commit(&h, &d(&[]), Origin::Edit, None)),
        "E_DOC_NEWER"
    );
    assert_eq!(code(r.lib.undo(&h)), "E_DOC_NEWER");
    r.lib.set_rating(&h, 3).unwrap();
    assert_eq!(r.lib.state(&h).unwrap().rating, 3);
    assert_eq!(r.stored(&h).as_deref(), Some(newer));
}

#[test]
fn s05_a32_unreadable_document() {
    let r = rig("a32");
    let h = r.photo("a.jpg", 1);
    r.set_stored(&h, "not json");
    assert_eq!(
        code(r.lib.commit(&h, &d(&[]), Origin::Edit, None)),
        "E_DOC_PARSE"
    );
    assert_eq!(r.stored(&h).as_deref(), Some("not json"));
    assert!(r.lib.reset(&h).unwrap());
    assert!(r
        .hist(&h)
        .iter()
        .any(|e| e.pinned && e.origin == "unreadable"));
    assert!(r.edit(&h, &[("contrast", "20")]), "controls work again");
}

#[test]
fn s05_a34_offline_photo_still_commits() {
    let r = rig("a34");
    let h = r.photo("a.jpg", 1);
    std::fs::remove_file(r.root.join("photos/a.jpg")).unwrap();
    assert!(r.lib.state(&h).unwrap().offline);
    let rows = (r.count("photos"), r.count("paths"), r.count("state"));
    assert!(r.edit(&h, &[("contrast", "20")]));
    assert_eq!(
        (r.count("photos"), r.count("paths"), r.count("state")),
        rows
    );
    assert_eq!(basic(&r.doc(&h)).contrast, Some(20.0));
    assert!(r.lib.undo(&h).unwrap());
}

#[test]
fn s05_a35_pending_photo_is_hashed_by_its_first_commit() {
    let r = rig("a35");
    let p = r.pending("a.jpg", 1);
    assert_eq!((r.count("photos"), r.count("history")), (0, 0));
    let h = r.lib.ensure_hashed(&p).unwrap();
    assert!(r
        .lib
        .commit(&h, &d(&[("contrast", "20")]), Origin::Edit, None)
        .unwrap());
    let hist = r.hist(&h);
    assert_eq!(hist.iter().filter(|e| e.origin == "edit").count(), 1);
    let other: i64 = r
        .db()
        .query_row("SELECT COUNT(*) FROM history WHERE hash != ?1", [&h], |x| {
            x.get(0)
        })
        .unwrap();
    assert_eq!(other, 0, "every entry is under that hash");
}

#[test]
fn s05_a56_pending_file_that_cannot_be_hashed() {
    use std::os::unix::fs::PermissionsExt;
    let r = rig("a56");
    let p = r.pending("a.jpg", 1);
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
    let e = r.lib.ensure_hashed(&p);
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(code(e), "E_FILE_UNREADABLE");
    assert_eq!((r.count("photos"), r.count("history")), (0, 0));
}

#[test]
fn s05_a57_paste_onto_a_newer_document() {
    let r = rig("a57");
    let (src, h) = (r.photo("s.jpg", 1), r.photo("t.jpg", 2));
    r.edit(&src, &[("contrast", "10")]);
    let newer = r#"{"v":4,"ops":[]}"#;
    r.set_stored(&h, newer);
    // the single-photo path reads the target first, then commits
    assert_eq!(code(workflow::current_doc(&r.lib, &h)), "E_DOC_NEWER");
    assert_eq!(
        code(r.lib.commit(&h, &r.doc(&src), Origin::Paste, None)),
        "E_DOC_NEWER"
    );
    // paste_batch with one target is the single-photo paste: the error comes back
    let one = workflow::paste_batch(
        &r.lib,
        &r.doc(&src),
        None,
        &[Group::Light],
        &[key(&h)],
        &none,
        &no_cancel(),
    );
    assert_eq!(code(one), "E_DOC_NEWER");
    // with several targets it is skipped and the others are committed
    let other = r.photo("u.jpg", 3);
    let rep = workflow::paste_batch(
        &r.lib,
        &r.doc(&src),
        None,
        &[Group::Light],
        &[key(&h), key(&other)],
        &none,
        &no_cancel(),
    )
    .unwrap();
    assert_eq!(rep.skipped, [(key(&h), "E_DOC_NEWER".to_string())]);
    assert_eq!(rep.changed.len(), 1);
    assert_eq!(r.stored(&h).as_deref(), Some(newer));
}

#[test]
fn s05_a38_copy_is_refused_for_a_newer_or_unreadable_photo() {
    let r = rig("a38");
    let (a, b, ok) = (
        r.photo("a.jpg", 1),
        r.photo("b.jpg", 2),
        r.photo("c.jpg", 3),
    );
    r.set_stored(&a, r#"{"v":4,"ops":[]}"#);
    r.set_stored(&b, "not json");
    r.edit(&ok, &[("contrast", "10")]);
    let clipboard = workflow::current_doc(&r.lib, &ok).unwrap();
    let e = workflow::current_doc(&r.lib, &a).unwrap_err();
    assert_eq!((e.code(), e.detail()), ("E_DOC_NEWER", json!({ "v": 4 })));
    assert_eq!(code(workflow::current_doc(&r.lib, &b)), "E_DOC_PARSE");
    assert_eq!(clipboard, r.doc(&ok), "the earlier copy is unchanged");
}

// ---------- S05-A40, A50, A52: batch entry points ----------

#[test]
fn s05_a40_pending_keys_are_hashed_first() {
    use std::os::unix::fs::PermissionsExt;
    let r = rig("a40");
    let (a, b) = (r.photo("a.jpg", 1), r.photo("b.jpg", 2));
    let p = r.pending("p.jpg", 3);
    let keys = [key(&a), key(&b), ItemKey::Pending(p.clone())];
    let steps = RefCell::new(Vec::new());
    let (hashes, skipped) = workflow::resolve_keys(
        &r.lib,
        &keys,
        &|p| steps.borrow_mut().push((p.done, p.total)),
        &no_cancel(),
    )
    .unwrap();
    assert!(skipped.is_empty());
    assert_eq!(hashes.len(), 3);
    assert_eq!(*steps.borrow(), [(1, 1)], "one step per pending key");
    let doc = d(&[("contrast", "20")]);
    let rep = workflow::paste_batch(
        &r.lib,
        &doc,
        None,
        &[Group::Light],
        &keys,
        &none,
        &no_cancel(),
    )
    .unwrap();
    assert_eq!((rep.changed.len(), rep.skipped.len()), (3, 0));

    // a pending file that cannot be read is skipped; the other two are committed
    let bad = r.pending("bad.jpg", 4);
    std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o000)).unwrap();
    let (c, e) = (r.photo("c.jpg", 5), r.photo("e.jpg", 6));
    let keys = [key(&c), ItemKey::Pending(bad.clone()), key(&e)];
    let rep = workflow::paste_batch(
        &r.lib,
        &doc,
        None,
        &[Group::Light],
        &keys,
        &none,
        &no_cancel(),
    );
    std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o644)).unwrap();
    let rep = rep.unwrap();
    assert_eq!(
        rep.skipped,
        [(ItemKey::Pending(bad), "E_FILE_UNREADABLE".to_string())]
    );
    assert_eq!(rep.changed.len(), 2);
}

#[test]
fn s05_a50_paste_batch_equals_paste() {
    let r = rig("a50");
    let hs: Vec<String> = (1..=4).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    r.edit(&hs[0], &[("contrast", "10"), ("exposure_ev", "1")]);
    r.edit(&hs[1], &[("contrast", "30")]);
    r.edit(&hs[3], &[("saturation", "5")]);
    let source = r.doc(&hs[0]);
    let want: Vec<String> = hs[1..]
        .iter()
        .map(|h| canon(&paste(&r.doc(h), &source, &[Group::Light])))
        .collect();
    let keys: Vec<ItemKey> = hs[1..].iter().map(|h| key(h)).collect();
    let rep = workflow::paste_batch(
        &r.lib,
        &source,
        None,
        &[Group::Light],
        &keys,
        &none,
        &no_cancel(),
    )
    .unwrap();
    assert_eq!(rep.changed.len(), 3);
    for (h, w) in hs[1..].iter().zip(&want) {
        assert_eq!(&r.canon(h), w);
        assert_eq!(r.hist(h)[0].origin, "paste");
    }
    // with the source itself among the targets it is unchanged
    let keys: Vec<ItemKey> = hs.iter().map(|h| key(h)).collect();
    let rep = workflow::paste_batch(
        &r.lib,
        &source,
        None,
        &[Group::Light],
        &keys,
        &none,
        &no_cancel(),
    )
    .unwrap();
    assert_eq!(
        rep.unchanged,
        [hs[0].clone(), hs[1].clone(), hs[2].clone(), hs[3].clone()]
    );
}

#[test]
fn s05_a52_cancel_before_the_commit_writes_nothing() {
    let r = rig("a52");
    let hs: Vec<String> = (1..=2).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let (p1, p2) = (r.pending("p1.jpg", 7), r.pending("p2.jpg", 8));
    let keys = [
        key(&hs[0]),
        ItemKey::Pending(p1),
        ItemKey::Pending(p2),
        key(&hs[1]),
    ];
    let before: Vec<_> = hs.iter().map(|h| r.snapshot(h)).collect();
    let doc = d(&[("contrast", "20")]);
    // the flag is set from the first progress step of the hashing
    let flag = AtomicBool::new(false);
    let set = |_: Progress| flag.store(true, Ordering::SeqCst);
    let rep = workflow::auto_batch(&r.lib, &keys, &set, &flag).unwrap();
    assert!(rep.cancelled && rep.changed.is_empty() && rep.unchanged.is_empty());
    let flag = AtomicBool::new(false);
    let set = |_: Progress| flag.store(true, Ordering::SeqCst);
    let rep =
        workflow::paste_batch(&r.lib, &doc, None, &[Group::Light], &keys, &set, &flag).unwrap();
    assert!(rep.cancelled && rep.changed.is_empty());
    let set_already = AtomicBool::new(true);
    let rep = workflow::apply_preset_batch(&r.lib, "moody-dark@1.0.1", &keys, &none, &set_already)
        .unwrap();
    assert!(rep.cancelled && rep.changed.is_empty());
    assert_eq!(hs.iter().map(|h| r.snapshot(h)).collect::<Vec<_>>(), before);
    assert_eq!(r.count("history"), 0);

    // a photo the auto-look cannot decode is skipped with its S02 code; the report is complete
    let rep = workflow::auto_batch(&r.lib, &[key(&hs[0])], &none, &no_cancel()).unwrap();
    assert_eq!(
        rep.skipped,
        [(key(&hs[0]), "E_DECODE_UNSUPPORTED".to_string())]
    );
    assert!(rep.changed.is_empty() && !rep.cancelled);
}

// ---------- S05-A58 ----------

#[test]
fn s05_a58_origin_labels() {
    let l = edit::origin_label;
    assert_eq!(
        l("sync", None, None, Some("Studio Mac")),
        "Synced from Studio Mac"
    );
    assert_eq!(
        l("sync", Some("Laptop"), None, Some("Studio Mac")),
        "Synced from Laptop"
    );
    assert_eq!(l("sync_loser", Some("Laptop"), None, None), "From Laptop");
    assert_eq!(l("snapshot", None, None, None), "Snapshot");
    assert_eq!(l("snapshot", Some("Pre-crop"), None, None), "Pre-crop");
    assert_eq!(l("migrate", None, None, None), "Imported from v1");
    assert_eq!(
        l("migrate_other", Some("Wedding"), None, None),
        "From shoot Wedding"
    );
    assert_eq!(l("preset", None, Some("Moody"), None), "Preset: Moody");
}

// ---------- S15: Auto in three sizes, quick edit, paste on many ----------

fn labels(r: &Rig, e: &Engine, hs: &[String]) -> (u32, Vec<String>) {
    let a = auto::auto_replaces(&r.lib, e, hs, AutoScope::All).unwrap();
    (a.photos, a.values.into_iter().map(|v| v.label).collect())
}

#[test]
fn s15_e5_auto_replaces_a_hand_value_and_undo_brings_it_back() {
    let r = rig("s15e5");
    let e = Engine::new(false);
    let h = r.photo("a.jpg", 1);
    let one = std::slice::from_ref(&h);
    assert_eq!(labels(&r, &e, one), (0, vec![]));
    r.lib
        .commit(&h, &d(&[]), Origin::Auto, Some("a look"))
        .unwrap();
    r.edit(&h, &[("exposure_ev", "-2.75"), ("contrast", "7")]);
    let by_hand = (1, vec!["Exposure".to_string()]);
    assert_eq!(labels(&r, &e, one), by_hand);

    let of = |s| auto::auto_replaces(&r.lib, &e, one, s).unwrap().photos;
    assert_eq!((of(AutoScope::Light), of(AutoScope::Wb)), (1, 0));

    let done = auto::fix(&r.lib, &e, &h, AutoScope::All).unwrap();
    assert!(done.wrote);
    assert_eq!(r.hist(&h)[0].origin, "auto");
    let st = r.lib.state(&h).unwrap();
    let look = (st.look_source.as_str(), st.reason.as_deref());
    assert_eq!(look, ("auto", Some("a look")), "the look's reason stays");
    assert_eq!(labels(&r, &e, one), (0, vec![]), "Auto's own values");
    let seq = r.cursor(&h);
    let again = auto::fix(&r.lib, &e, &h, AutoScope::All).unwrap();
    assert!(!again.wrote && r.cursor(&h) == seq, "twice is once");

    // One part back: the hand value returns, the other parts and the contrast stay, and one undo takes that back.
    let after = r.canon(&h);
    let (doc, wrote) = auto::take_back(&r.lib, &h, AutoPartId::Light).unwrap();
    assert!(wrote);
    let mut want = r.doc(&h);
    want.set("exposure_ev", "-2.75").unwrap();
    assert_eq!(canon(&doc), canon(&want));
    assert_eq!(labels(&r, &e, one), by_hand);
    assert!(r.lib.undo(&h).unwrap());
    assert_eq!(r.canon(&h), after);

    assert!(r.lib.undo(&h).unwrap());
    assert_eq!(labels(&r, &e, one), by_hand);
    let e = auto::take_back(&r.lib, &h, AutoPartId::Light).unwrap_err();
    assert_eq!(e.code(), "E_ARG");
}

/// Take-back finds the Auto that changed the part last, also when only the look's own correction went off, and never
/// a suggested look.
#[test]
fn s15_e4_take_back_skips_a_suggested_look() {
    let r = rig("s15e4");
    let h = r.photo("a.jpg", 1);
    let (own, auto1) = (d(&[("temp", "40")]), d(&[("temp", "-9")]));
    let look = d(&[
        ("temp", "-9"),
        ("strength", "0.8"),
        ("normalize.auto_wb", "assist"),
    ]);
    let mut auto2 = look.clone();
    auto2.set("normalize.auto_wb", "off").unwrap();
    r.lib.commit(&h, &own, Origin::Edit, None).unwrap();
    r.lib.commit(&h, &auto1, Origin::Auto, None).unwrap();
    r.lib.commit(&h, &look, Origin::Auto, Some("why")).unwrap();
    // Only a look since the first Auto: that Auto is the one taken back.
    let (doc, _) = auto::take_back(&r.lib, &h, AutoPartId::Wb).unwrap();
    assert!(canon(&doc).contains("\"temp\":40.0"), "{}", canon(&doc));
    assert!(r.lib.undo(&h).unwrap());
    r.lib.commit(&h, &auto2, Origin::Auto, None).unwrap();
    let (doc, _) = auto::take_back(&r.lib, &h, AutoPartId::Wb).unwrap();
    assert_eq!(canon(&doc), canon(&look));
}

/// Each version has its own Auto to take back; a copy made after an Auto has that one.
#[test]
fn s15_e4_take_back_stays_in_the_open_version() {
    let r = rig("s15e4v");
    let h = r.photo("a.jpg", 1);
    let wb = |v: &str| d(&[("temp", v)]);
    let has = |doc: &EditDoc, v: &str| canon(doc).contains(&format!("\"temp\":{v}.0"));
    let back = || auto::take_back(&r.lib, &h, AutoPartId::Wb);
    r.lib.commit(&h, &wb("40"), Origin::Edit, None).unwrap();
    r.lib.version_add(&h, None).unwrap();
    r.lib.commit(&h, &wb("25"), Origin::Edit, None).unwrap();
    r.lib.version_switch(&h, 1).unwrap();
    r.lib.commit(&h, &wb("-9"), Origin::Auto, None).unwrap();
    r.lib.version_switch(&h, 2).unwrap();
    assert_eq!(back().unwrap_err().code(), "E_ARG");
    r.lib.version_switch(&h, 1).unwrap();
    assert!(has(&back().unwrap().0, "40"));
    assert!(r.lib.undo(&h).unwrap());
    r.lib.version_add(&h, None).unwrap();
    assert!(has(&back().unwrap().0, "40"));
}

#[test]
fn s15_e7_quick_edit_drag_is_one_undo_and_leaves_others() {
    let r = rig("s15e7");
    let hs: Vec<String> = (0..12).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let other = r.photo("other.jpg", 99);
    r.edit(&hs[0], &[("exposure_ev", "0.5"), ("rotate", "90")]);
    let before: Vec<_> = hs.iter().map(|h| r.canon(h)).collect();
    let untouched = r.snapshot(&other);
    let keys: Vec<ItemKey> = hs.iter().map(|h| key(h)).collect();
    let mut last = Vec::new();
    for ev in [0.1, 0.0, 0.3, 0.2] {
        let q = edit::QuickEdit {
            add: true,
            exposure_ev: Some(ev),
            temp: Some(ev * 50.0),
            ..Default::default()
        };
        let rep = workflow::quick_batch(&r.lib, &q, &keys, &last).unwrap();
        assert!(rep.skipped.is_empty(), "{rep:?}");
        last = rep.changed;
    }
    assert_eq!(last.len(), 12);
    assert!(r
        .canon(&hs[0])
        .contains("\"exposure_ev\":0.7,\"temp\":10.0"));
    assert!(r
        .canon(&hs[1])
        .contains("\"exposure_ev\":0.2,\"temp\":10.0"));
    assert_eq!(r.hist(&hs[1]).len(), 2, "the drag left one step");
    r.lib.undo_batch(&last).unwrap();
    assert_eq!(hs.iter().map(|h| r.canon(h)).collect::<Vec<_>>(), before);
    assert_eq!(r.snapshot(&other), untouched);

    // A drag that ends where it started leaves nothing behind Redo.
    last = Vec::new();
    for ev in [0.4, 0.0] {
        let q = edit::QuickEdit {
            add: true,
            exposure_ev: Some(ev),
            ..Default::default()
        };
        last = workflow::quick_batch(&r.lib, &q, &keys, &last)
            .unwrap()
            .changed;
    }
    assert!(last.is_empty() && !r.lib.redo(&hs[1]).unwrap());
    assert_eq!(hs.iter().map(|h| r.canon(h)).collect::<Vec<_>>(), before);

    // Auto on the same photos: one batch, one undo.
    let auto = |stop: bool| {
        let stop = AtomicBool::new(stop);
        workflow::auto_fix_batch(&r.lib, AutoScope::All, &keys, &none, &stop).unwrap()
    };
    let rep = auto(true);
    assert!(rep.cancelled && rep.changed.is_empty());
    let rep = auto(false);
    assert!(!rep.changed.is_empty() && rep.skipped.is_empty(), "{rep:?}");
    assert!(auto(false).changed.is_empty(), "twice is once");
    r.lib.undo_batch(&rep.changed).unwrap();
    assert_eq!(hs.iter().map(|h| r.canon(h)).collect::<Vec<_>>(), before);
    assert_eq!(r.snapshot(&other), untouched);
}

#[test]
fn s15_e8_default_paste_leaves_crop_and_straighten() {
    let r = rig("s15e8");
    let hs: Vec<String> = (0..12).map(|i| r.photo(&format!("{i}.jpg"), i)).collect();
    let own = [("crop", "0.1,0.1,0.5,0.5"), ("straighten", "3")];
    r.edit(&hs[0], &own);
    let src = d(&[
        ("exposure_ev", "0.4"),
        ("temp", "9"),
        ("straighten", "-5"),
        ("crop", "0,0,0.9,0.9"),
    ]);
    let keys: Vec<ItemKey> = hs.iter().map(|h| key(h)).collect();
    let groups = Group::PASTE_DEFAULT;
    let rep =
        workflow::paste_batch(&r.lib, &src, None, &groups, &keys, &none, &no_cancel()).unwrap();
    assert_eq!(rep.changed.len(), 12);
    let vals = [("exposure_ev", "0.4"), ("temp", "9")];
    assert_eq!(r.canon(&hs[0]), canon(&d(&[own, vals].concat())));
    assert_eq!(r.canon(&hs[11]), canon(&d(&vals)));
    r.lib.undo_batch(&rep.changed).unwrap();
    assert_eq!(r.canon(&hs[0]), canon(&d(&own)));
}
