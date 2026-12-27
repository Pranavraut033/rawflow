// SPDX-License-Identifier: GPL-3.0-or-later
//! What the "Finding people" model's coming and going does to exports and thumbnails (S08 items 22 and 23, S04 item 25). One
//! test in a file of its own: the data folder is the whole process's.
#![cfg(feature = "clip")]

mod common;

use rawflow_core::edit::{self, EditDoc, Loaded};
use rawflow_core::export::{plan, run_locked, ExportPlan, ExportSettings, Scope};
use rawflow_core::library::*;
use rawflow_core::models;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const MISSING: &str = "E_MODEL_MISSING";

/// S08-A61: likewise for a mask. Its people model gone, a model that gives no answer, or a sky mask, which no build can
/// find: no file, no row, no edited thumbnail. A mask without effect asks for nothing.
/// S08-A60 and S04-A81: a photo with Subject light is neither written nor counted as exported without the model; once
/// the model is there the photo is exported, and removing it again leaves that file as the current one.
#[test]
fn s08_a60_s04_a81_no_file_or_thumbnail_without_its_subject_light() {
    let root = std::env::temp_dir().join(format!("rawflow-core-models-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    common::remove_at_end(&root);
    std::fs::create_dir_all(root.join("photos")).unwrap();
    std::fs::create_dir_all(root.join("dest")).unwrap();
    let root = root.canonicalize().unwrap();
    let real = rawflow_core::subject::model_path(); // before the data folder moves
    std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    lib.add_folder(&root.join("photos")).unwrap();
    let commit = |name: &str, grey: u8, d: &EditDoc| {
        let p = root.join("photos").join(name);
        image::RgbImage::from_pixel(32, 24, image::Rgb([grey; 3]))
            .save(&p)
            .unwrap();
        let h = lib.ensure_hashed(&p).unwrap();
        assert!(lib.commit(&h, d, Origin::Edit, None).unwrap());
        h
    };
    let photo = |name: &str, grey: u8, key: &str, value: &str| {
        let mut d = edit::implicit();
        d.set(key, value).unwrap();
        commit(name, grey, &d)
    };
    let masked = |name: &str, grey: u8, shape: &str, more: &str| {
        let json = format!(
            r#"{{"v":3,"ops":[{{"local":{{"masks":[{{"parts":[{{"shape":{{{shape}}}}}],
                "invert":true,"adjust":{{"exposure_ev":1}}{more}}}]}}}}]}}"#
        );
        let Loaded::Current(d) = EditDoc::parse(&json).unwrap() else {
            panic!("newer");
        };
        commit(name, grey, &d)
    };
    let lit = photo("lit.png", 60, "subject_lift", "0.4");
    let plain = photo("plain.png", 90, "contrast", "20");
    let keys = [ItemKey::Hash(lit.clone()), ItemKey::Hash(plain.clone())];
    let s = ExportSettings {
        dest: root.join("dest"),
        scope: Scope::Pending,
        ..Default::default()
    };
    let checked = || plan(&lib, &keys, &s).unwrap();
    let run = |p: &ExportPlan| run_locked(&lib, p, None, &|_| {}, &AtomicBool::new(false)).unwrap();
    let thumb = || {
        lib.thumbnail(&ItemKey::Hash(lit.clone()), ThumbKind::Edited)
            .unwrap()
    };
    let hashes =
        |p: &ExportPlan| -> Vec<String> { p.items.iter().map(|i| i.hash.clone()).collect() };
    let state = || lib.export_state(&lit).unwrap();
    let model = models::find("subject").unwrap();
    assert!(!model.present());
    // Only its size is asked.
    let install = || {
        std::fs::create_dir_all(Path::new(&model.path).parent().unwrap()).unwrap();
        let f = std::fs::File::create(&model.path).unwrap();
        f.set_len(model.bytes).unwrap();
    };

    // Without the model: refused in the plan, and in a run whose plan was made while it was there.
    install();
    let early = checked();
    assert_eq!(early.items.len(), 2);
    models::remove(&model).unwrap();
    let p = checked();
    assert_eq!(hashes(&p), std::slice::from_ref(&plain));
    assert_eq!(p.skipped, [(keys[0].clone(), MISSING.to_string())]);
    let rep = run(&early);
    assert_eq!(rep.written, std::slice::from_ref(&plain));
    assert_eq!(rep.failed, [(lit.clone(), MISSING.to_string())]);
    assert!(!root.join("dest/lit.jpg").exists());
    assert_eq!(state(), ExportState::Left);
    let unlit = thumb();
    assert_eq!(thumb(), unlit);

    // With it: the photo is still waiting, and is exported now.
    install();
    let p = checked();
    assert_eq!((hashes(&p), p.skipped.len()), (vec![lit.clone()], 0));
    // A removal that runs has the lock while the file is still there: the run does not count on it.
    let removal = std::fs::File::create(model.path.with_extension("lock")).unwrap();
    removal.lock().unwrap();
    let rep = run(&p);
    assert_eq!(
        (rep.written.len(), rep.failed),
        (0, vec![(lit.clone(), MISSING.to_string())])
    );
    assert_eq!(state(), ExportState::Left);
    drop(removal);
    let rep = run(&p);
    assert_eq!((rep.written, rep.failed.len()), (vec![lit.clone()], 0));
    assert_eq!(state(), ExportState::Exported);
    let right = thumb();
    assert_ne!(right, unlit, "the picture without the light is not kept");

    // Masks. The file with the model's size gives no answer: found out in the render, and no less missing.
    let people = r#""subject":{"model":"u2net-human-seg"}"#;
    let mask = masked("mask.png", 70, people, "");
    let sky = masked("sky.png", 80, r#""sky":{"model":"sky.v1"}"#, "");
    let off = masked("off.png", 100, people, r#","off":true"#);
    let keys = [&mask, &sky, &off].map(|h| ItemKey::Hash(h.clone()));
    let planned = |keys: &[ItemKey]| plan(&lib, keys, &s).unwrap();
    let missing = |h: &String| (h.clone(), MISSING.to_string());
    let left = |h: &String| {
        assert_eq!(lib.export_state(h).unwrap(), ExportState::Left);
        let t = |kind| lib.thumbnail(&ItemKey::Hash(h.clone()), kind).unwrap();
        assert_eq!(t(ThumbKind::Edited), t(ThumbKind::Base));
    };
    let with_file = planned(&keys);
    assert_eq!(hashes(&with_file), [mask.clone(), off.clone()]);
    assert_eq!(with_file.skipped, [(keys[1].clone(), MISSING.to_string())]);
    let rep = run(&with_file);
    assert_eq!(
        (rep.written, rep.failed),
        (vec![off.clone()], vec![missing(&mask)])
    );
    assert!(!root.join("dest/mask.jpg").exists());
    left(&mask);
    left(&sky);

    // Without the file: refused in the plan, and in a run whose plan was made while it was there.
    models::remove(&model).unwrap();
    let p = planned(&keys);
    assert_eq!((p.items.len(), p.skipped.len()), (0, 2));
    let rep = run(&with_file);
    assert_eq!((rep.written.len(), rep.failed), (0, vec![missing(&mask)]));
    left(&mask);

    // With the real model the same export works (nobody is in this picture, so the mask has nothing to do).
    if std::fs::metadata(&real).is_ok_and(|m| m.len() == model.bytes) {
        std::fs::copy(&real, &model.path).unwrap();
        let rep = run(&planned(&keys));
        assert_eq!((rep.written, rep.failed.len()), (vec![mask.clone()], 0));
        assert_eq!(lib.export_state(&mask).unwrap(), ExportState::Exported);
        models::remove(&model).unwrap();
    } else {
        common::skip(
            "model",
            "subject model not installed; the last part of S08-A61",
        );
    }

    // Removed again: what was made with it stays the current file and thumbnail.
    let p = checked();
    assert!(p.items.is_empty() && p.skipped.is_empty(), "{p:?}");
    assert_eq!(thumb(), right);
}
