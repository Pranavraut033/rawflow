// SPDX-License-Identifier: GPL-3.0-or-later
//! The `photo_checks` cache: get, put, overwrite, many at once.

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::cull::{FaceNote, Suggestion};
use rawflow_core::library::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!(
        "rawflow-checks-{}-{}-{tag}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    temp::remove_at_end(&p);
    p.canonicalize().unwrap()
}

fn open(root: &std::path::Path) -> Library {
    Library::open_in(&root.join("data"), &root.join("cache")).unwrap()
}

fn sug(tag: &str) -> Suggestion {
    Suggestion {
        tag: tag.into(),
        basis: "faces".into(),
        faces: vec![FaceNote {
            bbox: [0.1, 0.2, 0.3, 0.4],
            main: true,
            sharpness: Some(2.5),
            ear: None,
            eyes_closed: true,
            soft: false,
        }],
        ..Default::default()
    }
}

#[test]
fn unknown_hash_has_no_check() {
    let lib = open(&tmp("none"));
    assert!(lib.photo_check("nope").unwrap().is_none());
}

#[test]
fn put_then_get_round_trips_and_second_put_wins() {
    let lib = open(&tmp("put"));
    lib.put_photo_check("h1", &sug("blurry")).unwrap();
    let s = lib.photo_check("h1").unwrap().unwrap();
    assert_eq!(s.tag, "blurry");
    assert_eq!(s.basis, "faces");
    assert_eq!(s.faces.len(), 1);
    assert!(s.faces[0].main && s.faces[0].eyes_closed);
    assert_eq!(s.faces[0].bbox, [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(s.faces[0].sharpness, Some(2.5));
    lib.put_photo_check("h1", &sug("ok")).unwrap();
    assert_eq!(lib.photo_check("h1").unwrap().unwrap().tag, "ok");
}

#[test]
fn photo_checks_returns_only_stored_hashes() {
    let lib = open(&tmp("many"));
    lib.put_photo_check("a", &sug("ok")).unwrap();
    lib.put_photo_check("c", &sug("blurry")).unwrap();
    let hashes = ["a", "b", "c"].map(String::from);
    let m = lib.photo_checks(&hashes).unwrap();
    assert_eq!(m.keys().collect::<Vec<_>>(), ["a", "c"]);
    assert_eq!(m["c"].tag, "blurry");
}

#[test]
fn measure_photo_keeps_a_stored_check() {
    // A cull result (burst context) is never replaced by a one-frame measurement; the photo has
    // no file at all, so a measurement would fail.
    let root = tmp("keep");
    let lib = open(&root);
    lib.put_photo_check("h1", &sug("softer")).unwrap();
    assert_eq!(lib.measure_photo("h1").unwrap().unwrap().tag, "softer");
}

#[test]
fn put_photo_checks_stores_a_batch_and_an_old_version_reads_as_unchecked() {
    let root = tmp("batch");
    let lib = open(&root);
    let (a, b) = (sug("ok"), sug("blurry"));
    lib.put_photo_checks(&[("h1", &a), ("h2", &b)]).unwrap();
    let got = lib.photo_checks(&["h1".into(), "h2".into()]).unwrap();
    assert_eq!(got.len(), 2);
    drop(lib);
    let db = rusqlite::Connection::open(root.join("data").join("library.db")).unwrap();
    db.execute("UPDATE photo_checks SET v = v - 1 WHERE hash = 'h1'", [])
        .unwrap();
    drop(db);
    let lib = open(&root);
    assert!(lib.photo_check("h1").unwrap().is_none());
    assert!(lib.photo_check("h2").unwrap().is_some());
}
