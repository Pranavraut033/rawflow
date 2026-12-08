// SPDX-License-Identifier: GPL-3.0-or-later
//! Kill and failpoint cases of S01 (S11 §3.4): `commit.in_tx` (A29), `migrate_v1.after_index` (A26),
//! `migrate_v1.mid_copy` (A36). A kill test re-runs itself as a child that aborts at the point
//! (`common::kill_rerun`), then the parent opens what the child left.
//! Layout: `<dir>/data/library/` is the library, `<dir>/data/<shoot>.sqlite` the v1 indexes.
#![cfg(feature = "failpoints")]

mod common;

use rawflow_core::edit::EditDoc;
use rawflow_core::failpoint::{self, Action, Guard};
use rawflow_core::index::Index;
use rawflow_core::library::{Library, Origin, StateDoc};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

fn open(dir: &Path) -> Library {
    Library::open_in(&dir.join("data/library"), &dir.join("cache")).unwrap()
}

fn hex(seed: &str) -> String {
    blake3::hash(seed.as_bytes()).to_hex().to_string()
}

fn add(ix: &Index, id: &str, seed: &str) {
    assert!(ix
        .add_photo(
            id,
            &format!("/orig/{id}.ARW"),
            &format!("/cache/{id}.ARW"),
            10,
            &hex(seed)
        )
        .unwrap());
}

fn shoot(dir: &Path, name: &str) -> Index {
    std::fs::create_dir_all(dir.join("data")).unwrap();
    Index::open(&dir.join(format!("data/{name}.sqlite"))).unwrap()
}

/// Three shoots `a`, `b`, `c` of two, two and one photos; edits, flags and an export among them.
fn three_shoots(dir: &Path) {
    let ix = shoot(dir, "a");
    add(&ix, "A1", "a1");
    ix.set_edit("A1", r#"{"exposure_ev":0.3}"#).unwrap();
    add(&ix, "A2", "a2");
    ix.set_cull("A2", "keep").unwrap();
    drop(ix);
    let ix = shoot(dir, "b");
    add(&ix, "B1", "b1");
    ix.set_edit("B1", r#"{"contrast":10}"#).unwrap();
    add(&ix, "B2", "b2");
    let hash = ix.get("B2").unwrap().unwrap().edit_hash;
    ix.mark_exported("B2", &hash, "/out/b2.jpg").unwrap();
    drop(ix);
    let ix = shoot(dir, "c");
    add(&ix, "C1", "c1");
    ix.set_cull("C1", "reject").unwrap();
}

/// Row counts of every table a migration writes, and the migrated documents.
fn totals(dir: &Path) -> (Vec<i64>, Vec<String>) {
    let db = rusqlite::Connection::open(dir.join("data/library/library.db")).unwrap();
    let counts = [
        "photos",
        "paths",
        "state",
        "history",
        "exports",
        "migrations",
        "migration_sources",
    ]
    .iter()
    .map(|t| {
        db.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
            .unwrap()
    })
    .collect();
    let docs = db
        .prepare("SELECT hash || ' ' || COALESCE(doc_json, '-') || ' ' || flag || ' ' || rev_edit FROM state ORDER BY hash")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    (counts, docs)
}

#[test]
fn s01_a26_killed_migration_resumes_without_repeating() {
    if let Some(dir) = common::kill_child() {
        three_shoots(&dir);
        let _ = open(&dir).migrate_v1(false);
        return;
    }
    let dir = common::kill_rerun(
        "s01_a26_killed_migration_resumes_without_repeating",
        "migrate_v1.after_index@1",
    );
    let lib = open(&dir);
    let db = rusqlite::Connection::open(dir.join("data/library/library.db")).unwrap();
    let recorded: Vec<String> = db
        .prepare("SELECT source FROM migration_sources ORDER BY source")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(recorded, ["a.sqlite"], "the index recorded before the kill");
    let rep = lib.migrate_v1(false).unwrap();
    assert_eq!(
        (rep.shoots, rep.photos),
        (2, 3),
        "the other two, nothing twice"
    );
    // the totals equal an uninterrupted run
    let clean = common::tmp_dir("a26-clean");
    three_shoots(&clean);
    let whole = open(&clean).migrate_v1(false).unwrap();
    assert_eq!((whole.shoots, whole.photos), (3, 5));
    let (counts, docs) = totals(&dir);
    let (clean_counts, clean_docs) = totals(&clean);
    assert_eq!(counts, clean_counts);
    assert_eq!(docs, clean_docs);
    // nothing is left to do, and a photo imported afterwards is picked up
    let again = lib.migrate_v1(false).unwrap();
    assert_eq!((again.shoots, again.photos), (0, 0));
    let ix = shoot(&dir, "c");
    add(&ix, "C2", "c2");
    drop(ix);
    let later = lib.migrate_v1(false).unwrap();
    assert_eq!((later.shoots, later.photos), (1, 1));
    assert!(lib.state(&hex("c2")).is_ok());
    assert_eq!(lib.migrate_v1(false).unwrap().photos, 0);
}

#[test]
fn s01_a29_killed_commit_leaves_the_previous_document() {
    let raw = |dir: &Path| dir.join("photos/a.ARW");
    if let Some(dir) = common::kill_child() {
        let lib = open(&dir);
        std::fs::create_dir_all(dir.join("photos")).unwrap();
        std::fs::write(raw(&dir), [5u8; 64]).unwrap();
        lib.add_folder(&dir.join("photos")).unwrap();
        let h = lib.ensure_hashed(&raw(&dir)).unwrap();
        let mut doc = EditDoc::default();
        doc.set("exposure_ev", "0.1").unwrap();
        lib.commit(&h, &doc, Origin::Edit, None).unwrap();
        doc.set("exposure_ev", "0.2").unwrap();
        lib.commit(&h, &doc, Origin::Edit, None).unwrap();
        return;
    }
    let dir = common::kill_rerun(
        "s01_a29_killed_commit_leaves_the_previous_document",
        "commit.in_tx@2",
    );
    let lib = open(&dir);
    let h = lib.ensure_hashed(&raw(&dir)).unwrap();
    let mut first = EditDoc::default();
    first.set("exposure_ev", "0.1").unwrap();
    let st = lib.state(&h).unwrap();
    assert_eq!(st.document, StateDoc::Current(first.clone()));
    assert_eq!(st.rev_edit, 1);
    let hist = lib.history(&h).unwrap();
    assert_eq!(hist.len(), 2, "initial and the first commit only");
    assert!(hist[0].is_cursor);
    assert_eq!(hist[0].document, StateDoc::Current(first));
    let db = rusqlite::Connection::open(dir.join("data/library/library.db")).unwrap();
    let (next_seq, vv): (i64, String) = db
        .query_row(
            "SELECT next_seq, vv_edit FROM state WHERE hash = ?1",
            [&h],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(next_seq, 3);
    assert_eq!(vv, format!("{{\"{}\":1}}", lib.device_id()));
    // the library still works
    let mut second = EditDoc::default();
    second.set("exposure_ev", "0.2").unwrap();
    assert!(lib.commit(&h, &second, Origin::Edit, None).unwrap());
}

fn one_shoot(dir: &Path) {
    let ix = shoot(dir, "only");
    add(&ix, "O1", "o1");
    ix.set_edit("O1", r#"{"exposure_ev":0.3}"#).unwrap();
}

fn tmp_files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir.join("data/library/tmp"))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn s01_a36_a_file_left_by_a_killed_copy_is_deleted_by_the_next_run() {
    if let Some(dir) = common::kill_child() {
        one_shoot(&dir);
        let _ = open(&dir).migrate_v1(false);
        return;
    }
    let dir = common::kill_rerun(
        "s01_a36_a_file_left_by_a_killed_copy_is_deleted_by_the_next_run",
        "migrate_v1.mid_copy",
    );
    assert_eq!(
        tmp_files(&dir),
        ["only.sqlite"],
        "the killed run left its copy"
    );
    let db = rusqlite::Connection::open(dir.join("data/library/library.db")).unwrap();
    let recorded: i64 = db
        .query_row("SELECT COUNT(*) FROM migration_sources", [], |r| r.get(0))
        .unwrap();
    assert_eq!(recorded, 0);
    std::fs::write(dir.join("data/library/tmp/stray"), b"x").unwrap();
    let rep = open(&dir).migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (1, 1));
    assert_eq!(tmp_files(&dir), Vec::<String>::new());
}

#[test]
fn s01_a36_an_index_changed_during_its_copy_is_migrated_by_the_next_run() {
    let _g = Guard::new();
    let dir = common::tmp_dir("a36-change");
    one_shoot(&dir);
    let lib = open(&dir);
    let index_file: PathBuf = dir.join("data/only.sqlite");
    let writes = Arc::new(AtomicU64::new(0));
    let (n, f) = (writes.clone(), index_file.clone());
    failpoint::set(
        "migrate_v1.mid_copy",
        Action::Call(Box::new(move || {
            n.fetch_add(1, Ordering::SeqCst);
            // a v1 process writes while the copy is being made
            let ix = Index::open(&f).unwrap();
            ix.set_meta("touched", &n.load(Ordering::SeqCst).to_string())
                .unwrap();
        })),
    );
    let rep = lib.migrate_v1(false).unwrap();
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    assert_eq!((rep.shoots, rep.photos), (0, 0), "the copy was discarded");
    let db = rusqlite::Connection::open(dir.join("data/library/library.db")).unwrap();
    let count = |t: &str| -> i64 {
        db.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(
        (
            count("migration_sources"),
            count("migrations"),
            count("photos")
        ),
        (0, 0, 0),
        "not recorded"
    );
    assert!(tmp_files(&dir).is_empty());
    failpoint::clear();
    let rep = lib.migrate_v1(false).unwrap();
    assert_eq!((rep.shoots, rep.photos), (1, 1));
    assert_eq!(count("migration_sources"), 1);
}

#[test]
fn s01_a36_unchanged_indexes_are_neither_copied_nor_opened() {
    let _g = Guard::new();
    let dir = common::tmp_dir("a36-skip");
    three_shoots(&dir);
    let lib = open(&dir);
    let copies = Arc::new(AtomicU64::new(0));
    failpoint::set("migrate_v1.mid_copy", Action::Count(copies.clone()));
    assert_eq!(lib.migrate_v1(false).unwrap().photos, 5);
    assert_eq!(copies.load(Ordering::SeqCst), 3, "one copy per index");
    let after = Arc::new(AtomicU64::new(0));
    failpoint::set("migrate_v1.after_index", Action::Count(after.clone()));
    assert_eq!(lib.migrate_v1(false).unwrap().photos, 0);
    assert_eq!(
        copies.load(Ordering::SeqCst),
        3,
        "the second run copied nothing"
    );
    assert_eq!(after.load(Ordering::SeqCst), 0, "and recorded nothing");
    assert!(!dir.join("data/library/tmp").exists());
}
