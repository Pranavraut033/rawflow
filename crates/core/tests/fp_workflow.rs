// SPDX-License-Identifier: GPL-3.0-or-later
//! Kill cases of S05 (S11 §3.4): `commit_batch.mid` (A22) and `undo_batch.mid` (A59). A kill test
//! re-runs itself as a child that aborts at the point (`common::kill_rerun`), then the parent opens
//! what the child left. Layout: `<dir>/data/library/` is the library, `<dir>/photos/` the folder.
#![cfg(feature = "failpoints")]

mod common;

use rawflow_core::edit::EditDoc;
use rawflow_core::library::{BatchItem, Library, Origin};
use std::path::Path;

const PHOTOS: u8 = 50;

fn open(dir: &Path) -> Library {
    Library::open_in(&dir.join("data/library"), &dir.join("cache")).unwrap()
}

/// 50 distinct JPEGs, each with its own document (exposure 0.1) committed.
fn photos(dir: &Path, lib: &Library) -> Vec<String> {
    let folder = dir.join("photos");
    std::fs::create_dir_all(&folder).unwrap();
    lib.add_folder(&folder).unwrap();
    (0..PHOTOS)
        .map(|i| {
            let p = folder.join(format!("{i}.jpg"));
            let img = image::RgbImage::from_fn(8, 8, |x, y| {
                let s = i.wrapping_mul(5);
                image::Rgb([s.wrapping_add(x as u8), s ^ (y as u8), i])
            });
            img.save_with_format(&p, image::ImageFormat::Jpeg).unwrap();
            let h = lib.ensure_hashed(&p).unwrap();
            let mut doc = EditDoc::default();
            doc.set("exposure_ev", "0.1").unwrap();
            assert!(lib.commit(&h, &doc, Origin::Edit, None).unwrap());
            h
        })
        .collect()
}

fn batch(hashes: &[String]) -> Vec<BatchItem> {
    let mut doc = EditDoc::default();
    doc.set("contrast", "20").unwrap();
    hashes
        .iter()
        .map(|h| BatchItem {
            hash: h.clone(),
            doc: doc.clone(),
            reason: None,
            expect_cursor: None,
        })
        .collect()
}

/// Hash, document, cursor, revision and entry count of one photo.
type Left = (String, Option<String>, Option<i64>, i64, i64);

/// What a killed batch may not change, per photo: document, cursor, revision and entry count.
fn state_of(dir: &Path) -> Vec<Left> {
    let db = rusqlite::Connection::open(dir.join("data/library/library.db")).unwrap();
    let mut q = db
        .prepare(
            "SELECT s.hash, s.doc_json, s.cursor, s.rev_edit, (SELECT COUNT(*) FROM history h WHERE h.hash = s.hash)
             FROM state s ORDER BY s.hash",
        )
        .unwrap();
    q.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

#[test]
fn s05_a22_killed_commit_batch_changes_no_photo() {
    if let Some(dir) = common::kill_child() {
        let lib = open(&dir);
        let hs = photos(&dir, &lib);
        let _ = lib.commit_batch(&batch(&hs), Origin::Paste);
        return;
    }
    let dir = common::kill_rerun(
        "s05_a22_killed_commit_batch_changes_no_photo",
        "commit_batch.mid",
    );
    // what the child left is what its own setup wrote: 50 photos, one edit each, nothing of the batch
    let left = state_of(&dir);
    assert_eq!(left.len(), usize::from(PHOTOS));
    for (_, doc, cursor, rev, entries) in &left {
        assert_eq!((*rev, *entries), (1, 2), "initial and the one edit");
        assert_eq!(*cursor, Some(2));
        assert!(!doc.as_deref().unwrap_or_default().contains("contrast"));
    }
    // the library still works and the batch runs through
    let lib = open(&dir);
    let hs: Vec<String> = left.iter().map(|r| r.0.clone()).collect();
    let rep = lib.commit_batch(&batch(&hs), Origin::Paste).unwrap();
    assert_eq!(rep.changed.len(), usize::from(PHOTOS));
}

#[test]
fn s05_a59_killed_undo_batch_changes_no_photo() {
    if let Some(dir) = common::kill_child() {
        let lib = open(&dir);
        let hs = photos(&dir, &lib);
        let rep = lib.commit_batch(&batch(&hs), Origin::Paste).unwrap();
        let _ = lib.undo_batch(&rep.changed);
        return;
    }
    let dir = common::kill_rerun(
        "s05_a59_killed_undo_batch_changes_no_photo",
        "undo_batch.mid",
    );
    // the batch itself was committed before the kill; the undo left every photo on it
    let left = state_of(&dir);
    assert_eq!(left.len(), usize::from(PHOTOS));
    for (_, doc, cursor, rev, entries) in &left {
        assert_eq!((*rev, *entries), (2, 3), "the edit, then the batch");
        assert_eq!(*cursor, Some(3));
        assert!(doc.as_deref().unwrap_or_default().contains("contrast"));
    }
    let lib = open(&dir);
    let done: Vec<(String, u64)> = left.iter().map(|r| (r.0.clone(), 3)).collect();
    let rep = lib.undo_batch(&done).unwrap();
    assert_eq!(rep.changed.len(), usize::from(PHOTOS));
}
