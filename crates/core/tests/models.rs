// SPDX-License-Identifier: GPL-3.0-or-later
//! What the "Finding people" model's coming and going does to exports and thumbnails (S08 item 22, S04 item 25). One
//! test in a file of its own: the data folder is the whole process's.
#![cfg(feature = "clip")]

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::edit;
use rawflow_core::export::{plan, ExportPlan, ExportSettings, Scope};
use rawflow_core::library::*;
use rawflow_core::models;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const MISSING: &str = "E_MODEL_MISSING";

/// S08-A60 and S04-A81: a photo with Subject light is neither written nor counted as exported without the model; once
/// the model is there the photo is exported, and removing it again leaves that file as the current one.
#[test]
fn s08_a60_s04_a81_no_file_or_thumbnail_without_its_subject_light() {
    let root = std::env::temp_dir().join(format!("rawflow-core-models-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    temp::remove_at_end(&root);
    std::fs::create_dir_all(root.join("photos")).unwrap();
    std::fs::create_dir_all(root.join("dest")).unwrap();
    let root = root.canonicalize().unwrap();
    std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    lib.add_folder(&root.join("photos")).unwrap();
    let photo = |name: &str, grey: u8, key: &str, value: &str| {
        let p = root.join("photos").join(name);
        image::RgbImage::from_pixel(32, 24, image::Rgb([grey; 3]))
            .save(&p)
            .unwrap();
        let h = lib.ensure_hashed(&p).unwrap();
        let mut d = edit::implicit();
        d.set(key, value).unwrap();
        assert!(lib.commit(&h, &d, Origin::Edit, None).unwrap());
        h
    };
    let lit = photo("lit.png", 60, "subject_lift", "0.4");
    let plain = photo("plain.png", 90, "contrast", "20");
    let keys = [ItemKey::Hash(lit.clone()), ItemKey::Hash(plain.clone())];
    let s = ExportSettings {
        dest: root.join("dest"),
        scope: Scope::Pending,
        ..Default::default()
    };
    let checked = || {
        let mut p = plan(&lib, &keys, &s).unwrap();
        models::check_plan(&lib, &mut p);
        p
    };
    let run = |p: &ExportPlan| {
        models::run_export(&lib, p, None, &|_| {}, &AtomicBool::new(false)).unwrap()
    };
    let thumb = || {
        lib.thumbnail(&ItemKey::Hash(lit.clone()), ThumbKind::Edited)
            .unwrap()
    };
    let hashes =
        |p: &ExportPlan| -> Vec<String> { p.items.iter().map(|i| i.hash.clone()).collect() };
    let state = || lib.export_state(&lit).unwrap();
    let model = models::find("subject").unwrap();
    assert!(!model.present());

    // Without the model: refused in the plan, and in a run whose plan was made while it was there.
    let early = plan(&lib, &keys, &s).unwrap();
    assert_eq!(early.items.len(), 2);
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

    // With it (only its size is asked): the photo is still waiting, and is exported now.
    std::fs::create_dir_all(Path::new(&model.path).parent().unwrap()).unwrap();
    let f = std::fs::File::create(&model.path).unwrap();
    f.set_len(model.bytes).unwrap();
    drop(f);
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

    // Removed again: what was made with it stays the current file and thumbnail.
    models::remove(&model).unwrap();
    let p = checked();
    assert!(p.items.is_empty() && p.skipped.is_empty(), "{p:?}");
    assert_eq!(thumb(), right);
}
