// SPDX-License-Identifier: GPL-3.0-or-later
//! Kill and failpoint cases of S04 (S11 §3.4): `scan.after_row` (A6, A7), `hash_pending.before_move`
//! (A10, A44), `hash_pending.mid_stat` (A43), `remove_folder.mid` and `merge_folders.mid` (A39–A40,
//! A51), the copies of the library (A75), and the migration runner (A30, A55) through `open_with_migrations`. A kill test re-runs
//! itself as a child that aborts at the point (`common::kill_rerun`), then the parent opens what
//! the child left. Layout: `<dir>/data/library/` is the library, `<dir>/photos/` the folder.
#![cfg(feature = "failpoints")]

mod common;

use rawflow_core::failpoint::{self, Action, Guard};
use rawflow_core::library::{FolderId, ItemKey, Library, Progress, ThumbKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

fn open(dir: &Path) -> Library {
    Library::open_in(&dir.join("data/library"), &dir.join("cache")).unwrap()
}

fn db_path(dir: &Path) -> PathBuf {
    dir.join("data/library/library.db")
}

fn never(_: Progress) {}

fn jpeg(path: &Path, seed: u8) {
    let img = image::RgbImage::from_fn(16, 12, |x, y| {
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

fn junk(path: &Path, seed: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("not a raw {seed}")).unwrap();
}

fn set_mtime(p: &Path, t: SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

fn scan(lib: &Library, id: FolderId) -> rawflow_core::library::ScanReport {
    lib.scan(id, false, &never, &AtomicBool::new(false))
        .unwrap()
}

fn hash_all(lib: &Library, max: usize) -> rawflow_core::library::HashReport {
    lib.hash_pending(max, &[], &|_, _| {}, &never, &AtomicBool::new(false))
        .unwrap()
}

fn count(db: &rusqlite::Connection, table: &str) -> i64 {
    db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

/// Every row of `tables`, in key order, as text.
fn dump(db: &Path) -> String {
    let db = rusqlite::Connection::open(db).unwrap();
    let mut out = String::new();
    for t in [
        "folders",
        "paths",
        "pending_files",
        "pairs",
        "photos",
        "state",
        "history",
    ] {
        let mut st = db
            .prepare(&format!("SELECT * FROM {t} ORDER BY 1, 2"))
            .unwrap();
        let n = st.column_count();
        let mut rows = st.query([]).unwrap();
        while let Some(r) = rows.next().unwrap() {
            out.push_str(t);
            for i in 0..n {
                out.push_str(&format!("|{:?}", r.get_ref(i).unwrap()));
            }
            out.push('\n');
        }
    }
    out
}

/// `<dir>/photos` with 1,000 files that no decoder reads.
fn thousand(dir: &Path) -> PathBuf {
    let photos = dir.join("photos");
    for i in 0..1000u32 {
        junk(&photos.join(format!("IMG_{i:04}.ARW")), i);
    }
    photos
}

#[test]
fn s04_a6_killed_scan_keeps_the_committed_rows_and_resumes() {
    if let Some(dir) = common::kill_child() {
        let lib = open(&dir);
        let id = lib.add_folder(&thousand(&dir)).unwrap();
        let _ = lib.scan(id, false, &never, &AtomicBool::new(false));
        return;
    }
    let dir = common::kill_rerun(
        "s04_a6_killed_scan_keeps_the_committed_rows_and_resumes",
        "scan.after_row@400",
    );
    let db = rusqlite::Connection::open(db_path(&dir)).unwrap();
    assert_eq!(
        count(&db, "pending_files"),
        400,
        "the rows committed so far"
    );
    let lib = open(&dir);
    let id = lib.folders().unwrap()[0].id;
    let r = scan(&lib, id);
    assert_eq!((r.listed, r.new_pending, r.pending), (1000, 600, 1000));
    let distinct: i64 = db
        .query_row("SELECT COUNT(DISTINCT path) FROM pending_files", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!((count(&db, "pending_files"), distinct), (1000, 1000));
    assert_eq!(scan(&lib, id).new_pending, 0, "a third scan adds none");
}

#[test]
fn s04_a7_cancelled_scan_and_hash_pending_return_ok_with_what_was_done() {
    let _g = Guard::new();
    let dir = common::tmp_dir("a7");
    let lib = open(&dir);
    let id = lib.add_folder(&thousand(&dir)).unwrap();
    // `cancel` is set from the 100th row's failpoint
    let cancel = Arc::new(AtomicBool::new(false));
    let hits = Arc::new(AtomicU64::new(0));
    let (c, h) = (cancel.clone(), hits.clone());
    failpoint::set(
        "scan.after_row",
        Action::Call(Box::new(move || {
            if h.fetch_add(1, Ordering::SeqCst) + 1 == 100 {
                c.store(true, Ordering::SeqCst);
            }
        })),
    );
    let r = lib.scan(id, false, &never, &cancel).unwrap();
    assert!(r.cancelled);
    let db = rusqlite::Connection::open(db_path(&dir)).unwrap();
    assert_eq!(count(&db, "pending_files"), 100, "those 100 rows stay");
    failpoint::clear();
    let r = scan(&lib, id);
    assert!(!r.cancelled);
    assert_eq!((r.new_pending, r.pending), (900, 1000));
    assert_eq!(count(&db, "pending_files"), 1000, "none twice");
    // hash_pending cancelled after its first file: Ok, one moved
    let stop = AtomicBool::new(false);
    let r = lib
        .hash_pending(
            10,
            &[],
            &|_, _| stop.store(true, Ordering::SeqCst),
            &never,
            &stop,
        )
        .unwrap();
    assert_eq!((r.cancelled, r.hashed), (true, 1));
    assert_eq!(
        (count(&db, "photos"), count(&db, "pending_files")),
        (1, 999)
    );
}

#[test]
fn s04_a10_killed_hash_pending_leaves_the_pending_row_and_the_next_call_moves_it() {
    if let Some(dir) = common::kill_child() {
        let lib = open(&dir);
        jpeg(&dir.join("photos/a.jpg"), 1);
        let id = lib.add_folder(&dir.join("photos")).unwrap();
        scan(&lib, id);
        hash_all(&lib, 1);
        return;
    }
    let dir = common::kill_rerun(
        "s04_a10_killed_hash_pending_leaves_the_pending_row_and_the_next_call_moves_it",
        "hash_pending.before_move",
    );
    let db = rusqlite::Connection::open(db_path(&dir)).unwrap();
    assert_eq!(
        (count(&db, "pending_files"), count(&db, "photos")),
        (1, 0),
        "the pending row, no photos row"
    );
    assert_eq!((count(&db, "paths"), count(&db, "photo_meta")), (0, 0));
    let lib = open(&dir);
    assert_eq!(hash_all(&lib, 1).hashed, 1);
    assert_eq!(
        (
            count(&db, "pending_files"),
            count(&db, "photos"),
            count(&db, "paths"),
            count(&db, "photo_meta")
        ),
        (0, 1, 1, 1),
        "no row twice"
    );
}

#[test]
fn s04_a43_a_file_rewritten_between_the_two_stats_is_not_hashed() {
    let _g = Guard::new();
    let dir = common::tmp_dir("a43");
    let lib = open(&dir);
    let a = dir.join("photos/a.jpg");
    jpeg(&a, 1);
    let id = lib.add_folder(&dir.join("photos")).unwrap();
    scan(&lib, id);
    let rewrite = a.clone();
    failpoint::set(
        "hash_pending.mid_stat",
        Action::Call(Box::new(move || {
            jpeg(&rewrite, 2);
            set_mtime(&rewrite, SystemTime::now() + Duration::from_secs(30));
        })),
    );
    let r = hash_all(&lib, 1);
    assert_eq!((r.hashed, r.failed.len()), (0, 0));
    let db = rusqlite::Connection::open(db_path(&dir)).unwrap();
    assert_eq!(
        (count(&db, "pending_files"), count(&db, "photos")),
        (1, 0),
        "the row stays, no photos row"
    );
    failpoint::clear();
    let first_stat = std::fs::metadata(&a).unwrap().modified().unwrap();
    assert_eq!(hash_all(&lib, 1).hashed, 1);
    let (hash, mtime): (String, i64) = db
        .query_row("SELECT hash, mtime_ns FROM paths", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(
        hash,
        blake3::hash(&std::fs::read(&a).unwrap())
            .to_hex()
            .to_string()
    );
    let ns = first_stat
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64;
    assert_eq!(mtime, ns, "that call's first stat");
}

#[test]
fn s04_a44_removed_folder_writes_nothing_and_a_v1_path_rehashes_once() {
    let _g = Guard::new();
    let dir = common::tmp_dir("a44");
    let lib = Arc::new(open(&dir));
    let photos = dir.join("photos");
    jpeg(&photos.join("a.jpg"), 1);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id);
    let l2 = lib.clone();
    failpoint::set(
        "hash_pending.before_move",
        Action::Call(Box::new(move || l2.remove_folder(id).unwrap())),
    );
    let r = hash_all(&lib, 1);
    assert_eq!(
        r.hashed, 0,
        "the folder was removed while the file was hashed"
    );
    failpoint::clear();
    let db = rusqlite::Connection::open(db_path(&dir)).unwrap();
    assert_eq!(
        (
            count(&db, "photos"),
            count(&db, "paths"),
            count(&db, "photo_meta"),
            count(&db, "pending_files"),
            count(&db, "folders")
        ),
        (0, 0, 0, 0, 0),
        "the transaction wrote nothing"
    );
    // a `paths` row from v1 migration: NULL size, mtime and folder
    let b = photos.join("b.jpg");
    jpeg(&b, 2);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id);
    assert_eq!(hash_all(&lib, 10).hashed, 2);
    db.execute(
        "UPDATE paths SET size = NULL, mtime_ns = NULL, folder_id = NULL WHERE path LIKE '%/b.jpg'",
        [],
    )
    .unwrap();
    assert_eq!(scan(&lib, id).new_pending, 1, "a NULL size is not known");
    assert_eq!(hash_all(&lib, 10).hashed, 1);
    assert_eq!(count(&db, "paths"), 2, "one paths row for it");
    let row: (Option<i64>, Option<i64>, Option<i64>) = db
        .query_row(
            "SELECT size, mtime_ns, folder_id FROM paths WHERE path LIKE '%/b.jpg'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(row.0, Some(std::fs::metadata(&b).unwrap().len() as i64));
    assert!(row.1.is_some_and(|n| n > 0), "mtime is set");
    assert_eq!(row.2, Some(id));
}

/// `<dir>/photos/a` and `<dir>/photos/b` added, scanned and hashed; the dump before the call goes to
/// `<dir>/before.txt`. Returns the library and the two folder ids.
fn two_folders(dir: &Path) -> (Library, FolderId, FolderId) {
    let lib = open(dir);
    let photos = dir.join("photos");
    for (d, seeds) in [("a", [1u8, 2]), ("b", [3, 4])] {
        for s in seeds {
            jpeg(&photos.join(d).join(format!("{s}.jpg")), s);
        }
    }
    junk(&photos.join("b/DSC.ARW"), 9);
    jpeg(&photos.join("b/dsc.jpg"), 9);
    let (a, b) = (
        lib.add_folder(&photos.join("a")).unwrap(),
        lib.add_folder(&photos.join("b")).unwrap(),
    );
    scan(&lib, a);
    scan(&lib, b);
    assert_eq!(hash_all(&lib, 3).hashed, 3);
    std::fs::write(dir.join("before.txt"), dump(&db_path(dir))).unwrap();
    (lib, a, b)
}

#[test]
fn s04_a51_killed_remove_folder_leaves_every_row() {
    if let Some(dir) = common::kill_child() {
        let (lib, a, _) = two_folders(&dir);
        let _ = lib.remove_folder(a);
        return;
    }
    let dir = common::kill_rerun(
        "s04_a51_killed_remove_folder_leaves_every_row",
        "remove_folder.mid",
    );
    let before = std::fs::read_to_string(dir.join("before.txt")).unwrap();
    assert!(before.contains("pending_files|"), "{before}");
    assert_eq!(dump(&db_path(&dir)), before, "every row as before the call");
    // re-running completes
    let lib = open(&dir);
    let a = lib
        .folders()
        .unwrap()
        .into_iter()
        .find(|f| f.path.ends_with("a"))
        .unwrap();
    lib.remove_folder(a.id).unwrap();
    let db = rusqlite::Connection::open(db_path(&dir)).unwrap();
    assert_eq!(count(&db, "folders"), 1);
    let left: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM paths WHERE folder_id = ?1",
            [a.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn s04_a39_a40_a51_killed_merge_leaves_every_row() {
    if let Some(dir) = common::kill_child() {
        let (lib, _, _) = two_folders(&dir);
        let _ = lib.add_folder(&dir.join("photos"));
        return;
    }
    let dir = common::kill_rerun(
        "s04_a39_a40_a51_killed_merge_leaves_every_row",
        "merge_folders.mid",
    );
    let before = std::fs::read_to_string(dir.join("before.txt")).unwrap();
    assert!(before.contains("folders|"), "{before}");
    assert_eq!(dump(&db_path(&dir)), before, "the old folders and rows");
    // re-running completes: one folders row, every row carries its id
    let lib = open(&dir);
    assert_eq!(lib.folders().unwrap().len(), 2);
    let id = lib.add_folder(&dir.join("photos")).unwrap();
    let db = rusqlite::Connection::open(db_path(&dir)).unwrap();
    assert_eq!(count(&db, "folders"), 1);
    for t in ["paths", "pending_files", "pairs"] {
        let other: i64 = db
            .query_row(
                &format!("SELECT COUNT(*) FROM {t} WHERE folder_id IS NOT ?1"),
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(other, 0, "{t}");
    }
}

fn scripts_dir(tag: &str) -> (PathBuf, PathBuf) {
    let dir = common::tmp_dir(tag);
    (dir.join("data"), dir.join("cache"))
}

fn baks(data: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(data)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("library.db.bak-v"))
        .collect();
    v.sort();
    v
}

fn version(data: &Path) -> String {
    rusqlite::Connection::open(data.join("library.db"))
        .unwrap()
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn s04_a30_migration_backs_up_keeps_two_and_a_failing_script_changes_nothing() {
    let (data, cache) = scripts_dir("a30");
    drop(Library::open_in(&data, &cache).unwrap());
    let s = [
        "CREATE TABLE m2(x INTEGER);",
        "CREATE TABLE m3(x INTEGER);",
        "CREATE TABLE m4(x INTEGER);",
    ];
    // N -> N+1 leaves library.db.bak-vN
    drop(Library::open_with_migrations(&data, &cache, &s[..1]).unwrap());
    assert_eq!(baks(&data), ["library.db.bak-v1"]);
    assert_eq!(version(&data), "2");
    // three migrations in all: only the two newest backups remain
    drop(Library::open_with_migrations(&data, &cache, &s).unwrap());
    assert_eq!(version(&data), "4");
    assert_eq!(
        baks(&data),
        ["library.db.bak-v2", "library.db.bak-v3"],
        "the two newest"
    );
    // a failing script: the old file byte for byte, E_LIBRARY_IO
    let before = std::fs::read(data.join("library.db")).unwrap();
    let failing = [
        s[0],
        s[1],
        s[2],
        "CREATE TABLE m5(x INTEGER); INSERT INTO no_such_table VALUES(1);",
    ];
    let e = Library::open_with_migrations(&data, &cache, &failing)
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_LIBRARY_IO");
    assert_eq!(
        std::fs::read(data.join("library.db")).unwrap(),
        before,
        "byte-identical"
    );
    assert_eq!(version(&data), "4");
    // a newer library than the list knows is refused as before
    let e = Library::open_with_migrations(&data, &cache, &s[..1])
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_LIBRARY_NEWER");
}

#[test]
fn s04_a55_backup_opens_with_the_same_rows_during_a_read_and_open_migrates_version_n() {
    let (data, cache) = scripts_dir("a55");
    let photos = data.parent().unwrap().join("photos");
    {
        let lib = Library::open_in(&data, &cache).unwrap();
        jpeg(&photos.join("a.jpg"), 1);
        jpeg(&photos.join("b.jpg"), 2);
        let id = lib.add_folder(&photos).unwrap();
        scan(&lib, id);
        assert_eq!(hash_all(&lib, 10).hashed, 2);
    }
    let rows = |c: &rusqlite::Connection| -> Vec<i64> {
        ["photos", "paths", "state", "photo_meta", "folders"]
            .iter()
            .map(|t| count(c, t))
            .collect()
    };
    // a second connection holds a read while the migration runs
    let reader = rusqlite::Connection::open(data.join("library.db")).unwrap();
    reader
        .execute_batch("BEGIN; SELECT COUNT(*) FROM photos;")
        .unwrap();
    let before = rows(&reader);
    assert_eq!(before, [2, 2, 2, 2, 1]);
    let lib =
        Library::open_with_migrations(&data, &cache, &["CREATE TABLE extra(x INTEGER);"]).unwrap();
    assert_eq!(
        version(&data),
        "2",
        "opening a version 1 database migrated it"
    );
    let bak = rusqlite::Connection::open(data.join("library.db.bak-v1")).unwrap();
    assert_eq!(rows(&bak), before, "the same rows");
    let v: String = bak
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v, "1");
    reader.execute_batch("COMMIT").unwrap();
    assert_eq!(lib.folders().unwrap().len(), 1);
}

#[test]
fn s04_a30_failing_second_step_keeps_the_first_and_leaves_both_backups() {
    let (data, cache) = scripts_dir("a30-two");
    drop(Library::open_in(&data, &cache).unwrap());
    let scripts = [
        "CREATE TABLE m2(x INTEGER);",
        "CREATE TABLE m3(x INTEGER); INSERT INTO no_such_table VALUES(1);",
    ];
    let e = Library::open_with_migrations(&data, &cache, &scripts)
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_LIBRARY_IO");
    // step 1 stays (its own transaction); step 2 left nothing, not even its CREATE TABLE
    assert_eq!(version(&data), "2");
    let db = rusqlite::Connection::open(data.join("library.db")).unwrap();
    let has = |t: &str| -> i64 {
        db.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = ?1",
            [t],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!((has("m2"), has("m3")), (1, 0));
    assert_eq!(baks(&data), ["library.db.bak-v1", "library.db.bak-v2"]);
}

#[test]
fn s04_a29_cache_cap_removes_the_least_recently_used_first_and_reads_touch_once_an_hour() {
    let dir = common::tmp_dir("a29");
    let a = dir.join("photos/a.jpg");
    jpeg(&a, 1);
    let key = ItemKey::Pending(a.clone());
    let thumbs = dir.join("cache/thumbs");
    let size = {
        let lib = open(&dir);
        let t = lib
            .thumbnail_capped(&key, ThumbKind::Base, u64::MAX)
            .unwrap();
        let size = std::fs::metadata(&t).unwrap().len();
        std::fs::remove_file(&t).unwrap();
        size
    };
    let now = SystemTime::now();
    let day = Duration::from_secs(86_400);
    // known last use: old1 is the least recently used, then old3, then old2
    for (n, age) in [("old1", 3), ("old2", 1), ("old3", 2)] {
        std::fs::write(thumbs.join(n), vec![0u8; 4000]).unwrap();
        set_mtime(&thumbs.join(n), now - day * age);
    }
    let lib = open(&dir); // its running total starts from what the folder holds
    let cap = 8000 + size;
    let t = lib.thumbnail_capped(&key, ThumbKind::Base, cap).unwrap();
    assert!(!thumbs.join("old1").exists(), "the oldest went first");
    assert!(thumbs.join("old2").exists() && thumbs.join("old3").exists() && t.exists());
    let total: u64 = std::fs::read_dir(&thumbs)
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .sum();
    assert!(total <= cap, "{total} > {cap}");
    // a read touches the mtime when it is over an hour old, not when it is younger
    let age = |p: &Path| {
        std::fs::metadata(p)
            .unwrap()
            .modified()
            .unwrap()
            .elapsed()
            .unwrap()
    };
    set_mtime(&t, SystemTime::now() - Duration::from_secs(7200));
    lib.thumbnail_capped(&key, ThumbKind::Base, cap).unwrap();
    assert!(age(&t) < Duration::from_secs(300), "touched");
    set_mtime(&t, SystemTime::now() - Duration::from_secs(1800));
    lib.thumbnail_capped(&key, ThumbKind::Base, cap).unwrap();
    assert!(
        age(&t) > Duration::from_secs(1700),
        "not touched twice in an hour"
    );
}

/// S04-A59 (item 25): 16 threads asking for 8 base thumbnails at once decode under background
/// permits only (3 in all: 2 background + the reserved one), and every thumbnail is made.
#[test]
fn s04_a59_thumbnail_burst_shares_the_decode_gate() {
    let _g = Guard::new();
    struct Permits;
    impl Drop for Permits {
        fn drop(&mut self) {
            rawflow_core::mem::set_decode_permits(rawflow_core::mem::limits().background + 1);
        }
    }
    rawflow_core::mem::set_decode_permits(3);
    let _p = Permits;
    let hits = Arc::new(AtomicU64::new(0));
    {
        let hits = hits.clone();
        failpoint::set(
            "mem.decode_held",
            Action::Call(Box::new(move || {
                hits.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(20));
            })),
        );
    }
    let dir = common::tmp_dir("a59");
    let keys: Vec<ItemKey> = (0..8u8)
        .map(|i| {
            let p = dir.join(format!("photos/{i}.jpg"));
            jpeg(&p, i);
            ItemKey::Pending(p)
        })
        .collect();
    let lib = open(&dir);
    let thumbs: Vec<PathBuf> = std::thread::scope(|s| {
        let all: Vec<_> = (0..16)
            .map(|i| {
                let (lib, key) = (&lib, &keys[i % 8]);
                s.spawn(move || lib.thumbnail(key, ThumbKind::Base).unwrap())
            })
            .collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    failpoint::clear();
    assert!(thumbs.iter().all(|t| t.exists()));
    assert_eq!(thumbs[..8], thumbs[8..], "one thumbnail per photo");
    let hits = hits.load(Ordering::SeqCst);
    assert!((8..=16).contains(&hits), "every miss took a permit: {hits}");
    assert_eq!(
        rawflow_core::mem::gate().peak(),
        2,
        "background permits only"
    );
}

/// `<dir>` with a photo rated 2 in a copy of 2026-12-20, and rated 5 since. Returns its hash.
fn copied(dir: &Path) -> String {
    let photo = dir.join("photos/a.jpg");
    jpeg(&photo, 1);
    let lib = open(dir);
    lib.add_folder(&dir.join("photos")).unwrap();
    let hash = lib.ensure_hashed(&photo).unwrap();
    lib.set_rating(&hash, 2).unwrap();
    lib.copy_daily_on("2026-12-20").unwrap().unwrap();
    lib.set_rating(&hash, 5).unwrap();
    hash
}

fn backup_files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir.join("data/library/backups"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

#[test]
fn s04_a75_a_killed_daily_copy_leaves_no_half_file_under_a_real_name() {
    if let Some(dir) = common::kill_child() {
        jpeg(&dir.join("photos/a.jpg"), 1);
        let lib = open(&dir);
        lib.add_folder(&dir.join("photos")).unwrap();
        lib.ensure_hashed(&dir.join("photos/a.jpg")).unwrap();
        let _ = lib.copy_daily_on("2026-12-20");
        return;
    }
    let dir = common::kill_rerun(
        "s04_a75_a_killed_daily_copy_leaves_no_half_file_under_a_real_name",
        "library_copy.before_rename",
    );
    let left = backup_files(&dir);
    assert!(left.len() == 1 && left[0].ends_with(".tmp"), "{left:?}");
    let lib = open(&dir);
    assert!(rawflow_core::library::copies(lib.dir()).unwrap().is_empty());
    // the same day is tried again; the temp file goes once it is a day old
    let tmp = dir.join("data/library/backups").join(&left[0]);
    set_mtime(&tmp, SystemTime::now() - Duration::from_secs(25 * 3600));
    assert!(lib.copy_daily_on("2026-12-20").unwrap().is_some());
    assert_eq!(backup_files(&dir), ["library-2026-12-20.db"]);
}

/// The kill half of A75: `point` aborts the restore, and the library opens with `rating`.
fn killed_restore(test: &str, point: &str, rating: u8) {
    use rawflow_core::library::{copies, restore_copy};
    if let Some(dir) = common::kill_child() {
        copied(&dir);
        let _ = restore_copy(&dir.join("data/library"), "library-2026-12-20");
        return;
    }
    let dir = common::kill_rerun(test, point);
    let lib = open(&dir);
    let hash = lib.ensure_hashed(&dir.join("photos/a.jpg")).unwrap();
    assert_eq!(lib.state(&hash).unwrap().rating, rating);
    let all = copies(lib.dir()).unwrap();
    assert_eq!(all.len(), 2, "the copy and the library as it was before");
    drop(lib);
    // the library as it was can be restored whichever way it ended, and a re-run completes
    let data = dir.join("data/library");
    restore_copy(&data, &all[0].id).unwrap();
    assert_eq!(open(&dir).state(&hash).unwrap().rating, 5);
    restore_copy(&data, "library-2026-12-20").unwrap();
    assert_eq!(open(&dir).state(&hash).unwrap().rating, 2);
    assert!(!data.join("library.db.restore").exists());
}

#[test]
fn s04_a75_a_restore_killed_before_the_swap_leaves_the_library_as_it_was() {
    killed_restore(
        "s04_a75_a_restore_killed_before_the_swap_leaves_the_library_as_it_was",
        "library_restore.before_swap",
        5,
    );
}

#[test]
fn s04_a75_a_restore_killed_after_the_swap_leaves_the_restored_library() {
    killed_restore(
        "s04_a75_a_restore_killed_after_the_swap_leaves_the_restored_library",
        "library_restore.after_swap",
        2,
    );
}

#[test]
fn s04_a75_a_restore_that_fails_half_way_leaves_the_library_as_it_was() {
    let _g = Guard::new();
    let dir = common::tmp_dir("a75");
    let hash = copied(&dir);
    let data = dir.join("data/library");
    failpoint::set("library_restore.before_swap", Action::Error);
    let e = rawflow_core::library::restore_copy(&data, "library-2026-12-20").unwrap_err();
    assert_eq!(e.code(), "E_LIBRARY_COPY");
    failpoint::clear();
    assert!(!data.join("library.db.restore").exists());
    assert_eq!(open(&dir).state(&hash).unwrap().rating, 5);
}
