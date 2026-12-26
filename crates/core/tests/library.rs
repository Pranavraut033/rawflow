// SPDX-License-Identifier: GPL-3.0-or-later
//! v2 library (S01 §3.4–3.5, S04): folders, scan, hashing, query, thumbnails, state, export rows.
//! Every test has its own temp data dir, cache dir and photo folders; synthetic files are small JPEGs.

mod common;

use rawflow_core::edit::EditDoc;
use rawflow_core::library::*;
use std::cell::Cell;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!(
        "rawflow-lib-{}-{}-{tag}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    common::remove_at_end(&p);
    p.canonicalize().unwrap()
}

/// A fresh library with its own data and cache dirs, and an empty `photos` folder.
fn fresh(tag: &str) -> (Library, PathBuf) {
    let root = tmp(tag);
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let photos = root.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    (lib, photos)
}

fn jpeg(path: &Path, w: u32, h: u32, seed: u8) {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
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

fn never(_: Progress) {}

fn scan(lib: &Library, id: FolderId, paired: bool) -> ScanReport {
    lib.scan(id, paired, &never, &AtomicBool::new(false))
        .unwrap()
}

fn hash_all(lib: &Library, max: usize) -> HashReport {
    lib.hash_pending(max, &[], &|_, _| {}, &never, &AtomicBool::new(false))
        .unwrap()
}

fn names(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.name.as_str()).collect()
}

fn hash_of(lib: &Library, p: &Path) -> String {
    lib.ensure_hashed(p).unwrap()
}

fn set_mtime(p: &Path, t: SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

/// 2026-03-05T`h`:00:00 UTC.
fn at(h: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_772_668_800 + 3600 * h)
}

fn set_mode(p: &Path, mode: u32) {
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A file with a RAW extension that no decoder reads; `seed` makes the bytes differ.
fn junk(path: &Path, seed: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("not a raw {seed}")).unwrap();
}

/// A JPEG with `DateTimeOriginal` = `captured` (`YYYY-MM-DDTHH:MM:SS`) in its EXIF block.
fn jpeg_taken(path: &Path, captured: &str, seed: u8) {
    jpeg(path, 16, 12, seed);
    let meta = rawflow_core::library::Meta {
        captured_at: Some(captured.to_string()),
        ..Default::default()
    };
    let app1 = rawflow_core::exif::app1(&meta, rawflow_core::export::MetadataMode::All);
    let bytes = rawflow_core::exif::insert_app1(&std::fs::read(path).unwrap(), &app1).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// The library's database, read through a second connection.
fn db_of(photos: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(photos.parent().unwrap().join("data/library.db")).unwrap()
}

fn count(db: &rusqlite::Connection, table: &str) -> i64 {
    db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

/// S04 item 25: the file name of `p`'s `base` thumbnail, BLAKE3 of path, size, mtime in ns.
fn base_name(p: &Path) -> String {
    let m = std::fs::metadata(p).unwrap();
    let ns = m
        .modified()
        .unwrap()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64;
    let mut h = blake3::Hasher::new();
    h.update(p.to_string_lossy().as_bytes());
    h.update(&m.len().to_le_bytes());
    h.update(&ns.to_le_bytes());
    format!("{}.jpg", h.finalize().to_hex())
}

fn query_names(lib: &Library, q: &Query) -> Vec<String> {
    lib.query(q).unwrap().into_iter().map(|i| i.name).collect()
}

#[test]
fn p1_library_is_send_sync() {
    fn ok<T: Send + Sync>() {}
    ok::<Library>();
}

#[test]
fn s04_a31_open_creates_every_table_at_version_1_and_keeps_device_id() {
    let root = tmp("schema");
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let dev = lib.device_id().to_string();
    assert_eq!(dev.len(), 32);
    assert!(dev.chars().all(|c| c.is_ascii_hexdigit()));
    drop(lib);
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    assert_eq!(lib.device_id(), dev);
    let db = rusqlite::Connection::open(root.join("data/library.db")).unwrap();
    for t in [
        "meta",
        "photos",
        "paths",
        "state",
        "history",
        "exports",
        "migrations",
        "migration_sources",
        "folders",
        "pending_files",
        "pairs",
        "photo_meta",
    ] {
        let n: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                [t],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "table {t}");
    }
    // S01's `paths` columns stay, S04's three are added (§3.1)
    let cols: Vec<String> = db
        .prepare("SELECT name FROM pragma_table_info('paths')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for c in [
        "path",
        "hash",
        "present",
        "seen_at",
        "size",
        "mtime_ns",
        "folder_id",
    ] {
        assert!(cols.iter().any(|x| x == c), "paths.{c}");
    }
    let v: String = db
        .query_row(
            "SELECT value FROM meta WHERE key='schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v, "1");
    let mode: String = db
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

#[test]
fn p1_newer_schema_is_refused() {
    let root = tmp("newer");
    drop(Library::open_in(&root.join("data"), &root.join("cache")).unwrap());
    let db = rusqlite::Connection::open(root.join("data/library.db")).unwrap();
    db.execute("UPDATE meta SET value='2' WHERE key='schema_version'", [])
        .unwrap();
    drop(db);
    let e = Library::open_in(&root.join("data"), &root.join("cache"))
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_LIBRARY_NEWER");
}

#[test]
fn s04_a33_a34_missing_folder_writes_nothing_and_denied_folder_keeps_rows() {
    let (lib, photos) = fresh("addfolder");
    let id = lib.add_folder(&photos).unwrap();
    assert_eq!(lib.add_folder(&photos).unwrap(), id, "same path, same id");
    let e = lib
        .add_folder(&photos.parent().unwrap().join("no-such-dir"))
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_FOLDER_MISSING");
    assert_eq!(count(&db_of(&photos), "folders"), 1, "no folders row");
    // A34: rows from an earlier scan stay when the folder cannot be read
    jpeg(&photos.join("a.jpg"), 8, 8, 1);
    assert_eq!(scan(&lib, id, false).new_pending, 1);
    set_mode(&photos, 0o000);
    let e = lib.scan(id, false, &never, &AtomicBool::new(false));
    set_mode(&photos, 0o755);
    assert_eq!(e.err().unwrap().code(), "E_FOLDER_DENIED");
    assert_eq!(count(&db_of(&photos), "pending_files"), 1);
}

#[test]
fn s04_a39_a40_nested_folder_refused_and_parent_merges_children() {
    // A39: inside an added folder is refused and nothing is written
    let (lib, photos) = fresh("nested");
    let id = lib.add_folder(&photos).unwrap();
    std::fs::create_dir_all(photos.join("sub")).unwrap();
    let e = lib.add_folder(&photos.join("sub")).err().unwrap();
    assert_eq!(e.code(), "E_FOLDER_NESTED");
    assert_eq!(count(&db_of(&photos), "folders"), 1);
    assert_eq!(lib.folders().unwrap()[0].id, id);
    // A40: `/p/a` and `/p/b` added and scanned, then `/p`
    let (lib, photos) = fresh("merge");
    let (a, b) = (photos.join("a"), photos.join("b"));
    jpeg(&a.join("x.jpg"), 8, 8, 1);
    jpeg(&a.join("y.jpg"), 8, 8, 2);
    junk(&b.join("DSC.ARW"), 3);
    jpeg(&b.join("dsc.jpg"), 8, 8, 4);
    let (ia, ib) = (lib.add_folder(&a).unwrap(), lib.add_folder(&b).unwrap());
    scan(&lib, ia, false);
    scan(&lib, ib, false);
    hash_of(&lib, &a.join("x.jpg"));
    let db = db_of(&photos);
    assert_eq!(
        (
            count(&db, "paths"),
            count(&db, "pending_files"),
            count(&db, "pairs")
        ),
        (1, 2, 1)
    );
    let parent = lib.add_folder(&photos).unwrap();
    assert!(parent != ia && parent != ib);
    let ids = |table: &str, col: &str| -> Vec<i64> {
        db.prepare(&format!("SELECT DISTINCT {col} FROM {table}"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(ids("folders", "id"), [parent], "one folders row");
    for t in ["paths", "pending_files", "pairs"] {
        assert_eq!(
            ids(t, "folder_id"),
            [parent],
            "{t} rows carry the parent's id"
        );
    }
    assert_eq!(
        (
            count(&db, "paths"),
            count(&db, "pending_files"),
            count(&db, "pairs")
        ),
        (1, 2, 1)
    );
    assert_eq!(lib.query(&Query::default()).unwrap().len(), 3);
}

#[test]
fn s04_a57_nesting_compares_path_components() {
    let root = tmp("a57");
    for d in ["p/sub", "pp"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::os::unix::fs::symlink(root.join("p"), root.join("link")).unwrap();
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let p = lib.add_folder(&root.join("p")).unwrap();
    let pp = lib.add_folder(&root.join("pp")).unwrap();
    assert_ne!(pp, p, "/pp is not inside /p");
    assert_eq!(lib.add_folder(&root.join("p").join("")).unwrap(), p, "/p/");
    assert_eq!(
        lib.add_folder(&root.join("p/sub")).err().unwrap().code(),
        "E_FOLDER_NESTED"
    );
    assert_eq!(lib.add_folder(&root.join("link")).unwrap(), p, "symlink");
    assert_eq!(lib.folders().unwrap().len(), 2);
}

#[test]
fn p1_scan_lists_and_is_idempotent() {
    let (lib, photos) = fresh("scan");
    jpeg(&photos.join("a.jpg"), 40, 30, 1);
    jpeg(&photos.join("sub/b.JPEG"), 40, 30, 2);
    jpeg(&photos.join("sub/deep/c.jpg"), 40, 30, 3);
    jpeg(&photos.join(".hidden.jpg"), 40, 30, 4);
    jpeg(&photos.join(".dir/d.jpg"), 40, 30, 5);
    std::fs::write(photos.join("e.heic"), b"x").unwrap();
    std::fs::write(photos.join("g.txt"), b"x").unwrap();
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.listed, r.new_pending, r.known, r.pending), (3, 3, 0, 3));
    let r = scan(&lib, id, false);
    assert_eq!((r.listed, r.new_pending, r.known, r.pending), (3, 0, 0, 3));
    assert_eq!(hash_all(&lib, 10).hashed, 3);
    let r = scan(&lib, id, false);
    assert_eq!(
        (r.listed, r.new_pending, r.known, r.pending, r.vanished),
        (3, 0, 3, 0, 0)
    );
    let f = &lib.folders().unwrap()[0];
    assert_eq!((f.photos, f.pending, f.offline), (3, 0, false));
}

#[test]
fn s04_a1_only_the_listed_extensions_are_listed() {
    let (lib, photos) = fresh("a1");
    for n in [
        "a.ARW", "b.Jpeg", "c.png", "d.TIFF", "e.heic", "f.mp4", "g.txt",
    ] {
        std::fs::write(photos.join(n), format!("x {n}")).unwrap();
    }
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.listed, r.pending, r.unreadable), (4, 4, 0));
    let by_name = Query {
        sort: Sort::Name,
        ..Query::default()
    };
    assert_eq!(
        query_names(&lib, &by_name),
        ["a.ARW", "b.Jpeg", "c.png", "d.TIFF"]
    );
}

#[test]
fn s04_a2_dot_names_and_symlinks_are_skipped() {
    let (lib, photos) = fresh("a2");
    std::fs::write(photos.join(".DS_Store"), b"x").unwrap();
    junk(&photos.join("._IMG_1.ARW"), 1);
    junk(&photos.join(".hidden/IMG_2.ARW"), 2);
    junk(&photos.join("IMG_3.ARW"), 3);
    let outside = photos.parent().unwrap().join("elsewhere");
    junk(&outside.join("IMG_4.ARW"), 4);
    std::os::unix::fs::symlink(photos.join("IMG_3.ARW"), photos.join("ln.ARW")).unwrap();
    std::os::unix::fs::symlink(&outside, photos.join("lnk")).unwrap();
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.listed, r.pending), (1, 1));
    assert_eq!(
        query_names(&lib, &Query::default()),
        ["IMG_3.ARW"],
        "only IMG_3.ARW"
    );
}

/// Every entry under `dir` with its path, size, mtime and BLAKE3.
fn snapshot(dir: &Path) -> Vec<(PathBuf, u64, i64, String)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, u64, i64, String)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
        entries.sort_by_key(|e| e.path());
        for e in entries {
            let (p, m) = (e.path(), e.metadata().unwrap());
            let ns = m
                .modified()
                .unwrap()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos() as i64;
            if m.is_dir() {
                out.push((p.clone(), 0, ns, String::new()));
                walk(&p, out);
            } else {
                let h = blake3::hash(&std::fs::read(&p).unwrap())
                    .to_hex()
                    .to_string();
                out.push((p, m.len(), ns, h));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out
}

#[test]
fn s04_a3_scan_walks_depth_and_leaves_the_folder_untouched() {
    let (lib, photos) = fresh("a3");
    for (i, d) in ["", "x", "x/y", "x/y/z", "x/y/z"].iter().enumerate() {
        junk(&photos.join(d).join(format!("f{i}.ARW")), i as u32);
    }
    let before = snapshot(&photos);
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.listed, r.new_pending), (5, 5));
    assert_eq!(snapshot(&photos), before, "same bytes, mtimes and entries");
}

#[test]
fn s04_a4_scan_of_1000_files_hashes_none() {
    let (lib, photos) = fresh("a4");
    for i in 0..1000u32 {
        junk(&photos.join(format!("IMG_{i:04}.ARW")), i);
    }
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.listed, r.new_pending, r.pending), (1000, 1000, 1000));
    let db = db_of(&photos);
    assert_eq!(
        (
            count(&db, "pending_files"),
            count(&db, "photos"),
            count(&db, "paths")
        ),
        (1000, 0, 0)
    );
}

#[test]
fn s04_a5_known_files_are_not_read_again() {
    let (lib, photos) = fresh("a5");
    for i in 0..5u8 {
        jpeg(&photos.join(format!("p{i}.jpg")), 8, 8, i);
    }
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    assert_eq!(hash_all(&lib, 3).hashed, 3);
    // mode 000: a scan that read a file's bytes would fail on the three hashed ones
    for i in 0..3 {
        set_mode(&photos.join(format!("p{i}.jpg")), 0o000);
    }
    let r = scan(&lib, id, false);
    for i in 0..3 {
        set_mode(&photos.join(format!("p{i}.jpg")), 0o644);
    }
    assert_eq!(
        (r.known, r.new_pending, r.pending, r.unreadable),
        (3, 0, 2, 0)
    );
}

#[test]
fn p1_scan_cancel_returns_ok() {
    let (lib, photos) = fresh("cancel");
    jpeg(&photos.join("a.jpg"), 8, 8, 1);
    let id = lib.add_folder(&photos).unwrap();
    let r = lib.scan(id, false, &never, &AtomicBool::new(true)).unwrap();
    assert!(r.cancelled);
    assert_eq!(r.new_pending, 0);
    assert_eq!(scan(&lib, id, false).new_pending, 1);
}

#[test]
fn p1_scan_vanished_files() {
    let (lib, photos) = fresh("vanish");
    jpeg(&photos.join("a.jpg"), 8, 8, 1);
    jpeg(&photos.join("b.jpg"), 8, 8, 2);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    assert_eq!(hash_all(&lib, 1).hashed, 1); // a.jpg
    std::fs::remove_file(photos.join("a.jpg")).unwrap();
    std::fs::remove_file(photos.join("b.jpg")).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.vanished, r.pending, r.listed), (2, 0, 0));
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(names(&items), ["a.jpg"], "the hashed photo stays, offline");
    assert!(items[0].offline);
}

/// Two cards that mount at one path and use the same file names.
#[test]
fn s04_a82_another_card_at_the_same_path_never_stands_in_for_a_photo() {
    let (lib, card) = fresh("two-cards");
    let (shot, away) = (card.join("DSC1.jpg"), card.with_file_name("card-a"));
    jpeg(&shot, 8, 8, 1);
    let id = lib.add_folder(&card).unwrap();
    scan(&lib, id, false);
    hash_all(&lib, 10);
    let a = hash_of(&lib, &shot);
    lib.set_rating(&a, 4).unwrap();
    assert_eq!(lib.state(&a).unwrap().original(), Some(&shot));
    assert!(!lib.is_replaced(&shot).unwrap());

    std::fs::rename(&card, &away).unwrap();
    jpeg(&shot, 16, 16, 2);
    // before any scan: the first card's photo is offline, and its path is refused
    let items = lib.query(&Query::default()).unwrap();
    assert!(items.len() == 1 && items[0].offline && items[0].rating == 4);
    let st = lib.state(&a).unwrap();
    assert!(st.offline && st.original().is_none() && st.paths == [shot.clone()]);
    assert!(lib.is_replaced(&shot).unwrap());

    scan(&lib, id, false);
    assert!(
        !lib.is_replaced(&shot).unwrap(),
        "listed: it opens as a new photo"
    );
    hash_all(&lib, 10);
    let b = hash_of(&lib, &shot);
    assert_ne!(a, b);
    assert_eq!(lib.state(&b).unwrap().rating, 0);
    assert!(lib.state(&a).unwrap().offline);

    // the first card is back
    std::fs::remove_dir_all(&card).unwrap();
    std::fs::rename(&away, &card).unwrap();
    scan(&lib, id, false);
    hash_all(&lib, 10);
    let st = lib.state(&a).unwrap();
    assert!(!st.offline && st.rating == 4);
}

#[test]
fn s04_a83_a_card_pulled_out_keeps_its_unread_photos() {
    let (lib, card) = fresh("pulled");
    jpeg(&card.join("a.jpg"), 8, 8, 1);
    jpeg(&card.join("b.jpg"), 8, 8, 2);
    jpeg(&card.join("PRIVATE/M4ROOT/THMBNL/C0001T01.JPG"), 8, 8, 3);
    let id = lib.add_folder(&card).unwrap();
    assert_eq!(scan(&lib, id, false).new_pending, 2, "no video thumbnail");
    let away = card.with_file_name("away");
    std::fs::rename(&card, &away).unwrap();
    let rep = hash_all(&lib, 10);
    assert!(rep.hashed == 0 && rep.failed.is_empty());
    let items = lib.query(&Query::default()).unwrap();
    assert!(items.len() == 2 && items.iter().all(|i| i.offline));
    std::fs::rename(&away, &card).unwrap();
    assert_eq!(hash_all(&lib, 10).hashed, 2);
    // a file gone from a folder that is there is still forgotten (S04 item 13a)
    jpeg(&card.join("c.jpg"), 8, 8, 4);
    scan(&lib, id, false);
    std::fs::remove_file(card.join("c.jpg")).unwrap();
    hash_all(&lib, 10);
    assert_eq!(lib.query(&Query::default()).unwrap().len(), 2);
}

/// Opened on the card, copied later, card out: the copy opens, also in the card's folder.
#[test]
fn s04_a84_a_copy_stands_in_for_the_card_that_is_out() {
    let (lib, card) = fresh("copy-stands-in");
    let copies = card.with_file_name("trip");
    jpeg(&card.join("a.jpg"), 8, 8, 1);
    std::fs::create_dir_all(&copies).unwrap();
    std::fs::copy(card.join("a.jpg"), copies.join("a.jpg")).unwrap();
    let on_card = lib.add_folder(&card).unwrap();
    let copied = lib.add_folder(&copies).unwrap();
    for id in [on_card, copied] {
        scan(&lib, id, false);
    }
    hash_all(&lib, 10);
    let shown = || {
        let q = Query {
            folder: Some(on_card),
            ..Query::default()
        };
        let i = lib.query(&q).unwrap().remove(0);
        (i.path.unwrap(), i.offline)
    };
    assert_eq!(shown(), (card.join("a.jpg"), false));
    std::fs::rename(&card, card.with_file_name("away")).unwrap();
    assert_eq!(shown(), (copies.join("a.jpg"), false));
}

#[test]
fn s04_a17_missing_folder_is_offline_with_its_photos_and_nothing_is_deleted() {
    let (lib, photos) = fresh("offline");
    jpeg(&photos.join("a.jpg"), 8, 8, 1);
    jpeg(&photos.join("b.jpg"), 8, 8, 2);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    hash_all(&lib, 10);
    let rows = |db: &rusqlite::Connection| {
        (
            count(db, "paths"),
            count(db, "photos"),
            count(db, "folders"),
        )
    };
    let before = rows(&db_of(&photos));
    let key = lib.query(&Query::default()).unwrap()[0].key.clone();
    let thumb = lib.thumbnail(&key, ThumbKind::Base).unwrap();
    let moved = photos.with_file_name("photos-away");
    std::fs::rename(&photos, &moved).unwrap();
    let e = lib
        .scan(id, false, &never, &AtomicBool::new(false))
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_FOLDER_MISSING");
    assert!(lib.folders().unwrap()[0].offline);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| i.offline), "photos shown offline");
    lib.set_rating(&hash_key(&items[0]), 3).unwrap();
    assert_eq!(rows(&db_of(&photos)), before, "no row deleted");
    assert_eq!(
        lib.thumbnail(&key, ThumbKind::Base).unwrap(),
        thumb,
        "the cached base of an offline photo"
    );
    std::fs::rename(&moved, &photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!(r.known, 2);
    let items = lib.query(&Query::default()).unwrap();
    assert!(items.iter().all(|i| !i.offline));
    assert_eq!(items.iter().map(|i| i.rating).max(), Some(3));
}

fn hash_key(i: &Item) -> String {
    match &i.key {
        ItemKey::Hash(h) => h.clone(),
        k => panic!("{k:?}"),
    }
}

fn paired(show: bool) -> Query {
    Query {
        show_paired_jpegs: show,
        sort: Sort::Name,
        ..Query::default()
    }
}

#[test]
fn s04_a19_paired_jpeg_has_a_pairs_row_and_no_other_row() {
    let (lib, photos) = fresh("a19");
    junk(&photos.join("DSC1.ARW"), 1);
    jpeg(&photos.join("dsc1.jpg"), 8, 8, 1);
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.listed, r.pending), (2, 1), "no pending row for the JPEG");
    assert_eq!(hash_all(&lib, 10).hashed, 1, "the JPEG is not hashed");
    let items = lib.query(&paired(false)).unwrap();
    assert_eq!((items.len(), items[0].kind), (1, FileKind::Raw));
    let db = db_of(&photos);
    let pair: (String, String) = db
        .query_row("SELECT jpeg_path, raw_path FROM pairs", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(
        pair,
        (
            photos.join("dsc1.jpg").to_string_lossy().into_owned(),
            photos.join("DSC1.ARW").to_string_lossy().into_owned()
        )
    );
    assert_eq!(count(&db, "pairs"), 1);
    let jpeg_rows: i64 = db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM pending_files WHERE path LIKE '%dsc1.jpg')
                  + (SELECT COUNT(*) FROM paths WHERE path LIKE '%dsc1.jpg')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(jpeg_rows, 0, "no pending_files or paths row for the JPEG");
    assert_eq!(count(&db, "photos"), 1, "no photos row for the JPEG");
}

#[test]
fn s04_a20_setting_shows_paired_jpegs_and_the_first_raw_in_order_pairs() {
    let (lib, photos) = fresh("a20");
    junk(&photos.join("DSC1.ARW"), 1);
    jpeg(&photos.join("dsc1.jpg"), 8, 8, 1);
    jpeg(&photos.join("solo.jpg"), 8, 8, 2);
    std::fs::create_dir_all(photos.join("multi")).unwrap();
    junk(&photos.join("multi/a.dng"), 3);
    junk(&photos.join("multi/a.cr2"), 4);
    jpeg(&photos.join("multi/a.jpg"), 8, 8, 3);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, true);
    assert_eq!(
        query_names(&lib, &paired(true)),
        ["a.cr2", "a.dng", "a.jpg", "DSC1.ARW", "dsc1.jpg", "solo.jpg"]
    );
    let hidden = lib.query(&paired(false)).unwrap();
    assert_eq!(
        names(&hidden),
        ["a.cr2", "a.dng", "DSC1.ARW", "solo.jpg"],
        "an unpaired JPEG is an ordinary photo"
    );
    let db = db_of(&photos);
    let pair: String = db
        .query_row(
            "SELECT raw_path FROM pairs WHERE jpeg_path LIKE '%multi/a.jpg'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(pair.ends_with("multi/a.cr2"), "{pair}");
    // deleting the RAW and scanning removes its pairs row
    std::fs::remove_file(photos.join("DSC1.ARW")).unwrap();
    scan(&lib, id, false);
    assert_eq!(count(&db, "pairs"), 1);
    let kinds: Vec<FileKind> = lib
        .query(&paired(false))
        .unwrap()
        .iter()
        .filter(|i| i.name == "dsc1.jpg")
        .map(|i| i.kind)
        .collect();
    assert_eq!(kinds, [FileKind::Jpeg], "now an ordinary photo");
}

#[test]
fn s04_a50_hiding_paired_jpegs_keeps_their_rows() {
    let (lib, photos) = fresh("a50");
    junk(&photos.join("DSC1.ARW"), 1);
    jpeg(&photos.join("dsc1.jpg"), 8, 8, 1);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, true);
    let db = db_of(&photos);
    assert_eq!((count(&db, "pending_files"), count(&db, "pairs")), (2, 1));
    assert_eq!(
        names(&lib.query(&paired(true)).unwrap()),
        ["DSC1.ARW", "dsc1.jpg"]
    );
    assert_eq!(names(&lib.query(&paired(false)).unwrap()), ["DSC1.ARW"]);
    assert_eq!((count(&db, "pending_files"), count(&db, "pairs")), (2, 1));
    assert_eq!(hash_all(&lib, 10).hashed, 2);
    assert_eq!(names(&lib.query(&paired(false)).unwrap()), ["DSC1.ARW"]);
    assert_eq!((count(&db, "paths"), count(&db, "pairs")), (2, 1));
}

#[test]
fn s04_a9_hash_pending_moves_rows_and_calls_back_after_each_commit() {
    let (lib, photos) = fresh("hash");
    for i in 0..5u8 {
        jpeg(&photos.join(format!("p{i}.jpg")), 16, 12, i);
    }
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    assert_eq!(
        lib.hash_pending(0, &[], &|_, _| {}, &never, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code(),
        "E_ARG"
    );
    let calls = Cell::new(0);
    let seen = std::cell::RefCell::new(Vec::new());
    let visible = vec![photos.join("p4.jpg")];
    let db = db_of(&photos);
    let r = lib
        .hash_pending(
            2,
            &visible,
            &|p, h| {
                calls.set(calls.get() + 1);
                seen.borrow_mut().push((p.to_path_buf(), h.clone()));
                // the rows moved before the callback: committed, the pending row gone
                let moved: i64 = db
                    .query_row(
                        "SELECT (SELECT COUNT(*) FROM paths WHERE path = ?1 AND hash = ?2)
                              + (SELECT COUNT(*) FROM pending_files WHERE path = ?1)",
                        rusqlite::params![p.to_string_lossy(), h],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(moved, 1, "paths row there, pending row gone");
            },
            &never,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!((r.hashed, calls.get(), r.failed.len()), (2, 2, 0));
    assert_eq!(
        (
            count(&db, "photos"),
            count(&db, "paths"),
            count(&db, "photo_meta"),
            count(&db, "pending_files")
        ),
        (2, 2, 2, 3)
    );
    assert_eq!(
        seen.borrow()[0].0,
        photos.join("p4.jpg"),
        "visible paths first"
    );
    assert_eq!(seen.borrow()[0].1.len(), 64);
    let items = lib.query(&Query::default()).unwrap();
    let hashed = items
        .iter()
        .filter(|i| matches!(i.key, ItemKey::Hash(_)))
        .count();
    assert_eq!((hashed, items.len()), (2, 5));
    let f = &lib.folders().unwrap()[0];
    assert_eq!((f.photos, f.pending), (2, 3));
    let r = lib
        .hash_pending(10, &[], &|_, _| {}, &never, &AtomicBool::new(true))
        .unwrap();
    assert!(r.cancelled);
    assert_eq!(r.hashed, 0);
}

#[test]
fn s04_a47_unreadable_file_fails_stays_and_is_tried_last_at_3_failures() {
    let (lib, photos) = fresh("unreadable");
    let bad = photos.join("bad.ARW");
    for (i, n) in ["bad.ARW", "g1.ARW", "g2.ARW"].iter().enumerate() {
        junk(&photos.join(n), i as u32);
    }
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    set_mode(&bad, 0o000);
    let db = db_of(&photos);
    let fails = || -> i64 {
        db.query_row(
            "SELECT fail_count FROM pending_files WHERE path LIKE '%bad.ARW'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let r = hash_all(&lib, 3);
    let failed = vec![(bad.clone(), "E_FILE_UNREADABLE".to_string())];
    assert_eq!((r.hashed, &r.failed), (2, &failed));
    assert_eq!(fails(), 1);
    assert_eq!(hash_all(&lib, 3).failed, failed);
    assert_eq!(hash_all(&lib, 3).failed, failed);
    assert_eq!(fails(), 3);
    // at 3 it is tried after newly pending files: with room for one file, n1 goes first
    junk(&photos.join("n1.ARW"), 11);
    junk(&photos.join("n2.ARW"), 12);
    scan(&lib, id, false);
    let r = hash_all(&lib, 1);
    assert_eq!((r.hashed, r.failed.len()), (1, 0));
    assert_eq!(fails(), 3, "not tried yet");
    // a pending file deleted from disk has its row deleted
    std::fs::remove_file(photos.join("n2.ARW")).unwrap();
    let r = hash_all(&lib, 10);
    assert_eq!((r.hashed, &r.failed), (0, &failed));
    assert_eq!(fails(), 4);
    assert_eq!(count(&db, "pending_files"), 1, "bad.ARW only");
    set_mode(&bad, 0o644);
    assert_eq!(hash_all(&lib, 10).hashed, 1, "and hashes once readable");
}

#[test]
fn s04_a35_unreadable_raw_is_listed_hashed_and_cannot_be_opened() {
    let (lib, photos) = fresh("zero");
    std::fs::write(photos.join("bad.ARW"), b"").unwrap();
    let junk_bytes: Vec<u8> = (0..4000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    std::fs::write(photos.join("junk.ARW"), junk_bytes).unwrap();
    let id = lib.add_folder(&photos).unwrap();
    assert_eq!(scan(&lib, id, false).listed, 2);
    assert_eq!(hash_all(&lib, 10).hashed, 2);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 2);
    for i in &items {
        assert_eq!((i.kind, i.captured_at.clone()), (FileKind::Raw, None));
        assert!(matches!(i.key, ItemKey::Hash(_)));
        let e = lib.thumbnail(&i.key, ThumbKind::Base).err().unwrap();
        assert_eq!(e.code(), "E_FILE_UNREADABLE");
    }
    assert_eq!(lib.folders().unwrap()[0].photos, 2, "the rows stay");
    assert_eq!(
        count(&db_of(&photos), "photo_meta WHERE kind = 'raw' AND width = 0 AND height = 0 AND orientation = 1 AND camera IS NULL AND lens IS NULL AND iso IS NULL AND shutter_s IS NULL AND aperture IS NULL AND focal_mm IS NULL AND captured_at IS NULL"),
        2,
        "default meta rows"
    );
    let thumbs = photos.parent().unwrap().join("cache/thumbs");
    assert!(
        !thumbs.exists() || std::fs::read_dir(&thumbs).unwrap().count() == 0,
        "no thumbnail written"
    );
}

#[test]
fn s04_a11_ensure_hashed_moves_the_rows_and_does_not_reread_unchanged_file() {
    let (lib, photos) = fresh("ensure");
    let a = photos.join("a.jpg");
    jpeg(&a, 16, 16, 1);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    let db = db_of(&photos);
    assert_eq!((count(&db, "pending_files"), count(&db, "photos")), (1, 0));
    let h = hash_of(&lib, &a);
    assert_eq!(h.len(), 64);
    assert_eq!(
        (
            count(&db, "pending_files"),
            count(&db, "photos"),
            count(&db, "paths")
        ),
        (0, 1, 1),
        "the rows moved"
    );
    // Same size and mtime, other bytes: only a re-read could notice.
    let mtime = std::fs::metadata(&a).unwrap().modified().unwrap();
    let mut bytes = std::fs::read(&a).unwrap();
    let last = bytes.len() - 20;
    bytes[last] ^= 0xFF;
    std::fs::write(&a, &bytes).unwrap();
    set_mtime(&a, mtime);
    assert_eq!(hash_of(&lib, &a), h);
    // A new mtime is a changed file.
    set_mtime(&a, mtime + Duration::from_secs(5));
    assert_ne!(hash_of(&lib, &a), h);
    assert_eq!(lib.folders().unwrap()[0].id, id);
    let outside = tmp("outside").join("o.jpg");
    jpeg(&outside, 8, 8, 9);
    assert_eq!(lib.ensure_hashed(&outside).err().unwrap().code(), "E_ARG");
    assert_eq!(
        lib.ensure_hashed(&photos.join("x.heic"))
            .err()
            .unwrap()
            .code(),
        "E_FORMAT_UNSUPPORTED"
    );
    assert_eq!(
        lib.ensure_hashed(&photos.join("none.jpg"))
            .err()
            .unwrap()
            .code(),
        "E_ARG"
    );
}

#[test]
fn s04_a13_a14_equal_bytes_one_photo_and_touch_keeps_edits() {
    let (lib, photos) = fresh("dupe");
    jpeg(&photos.join("a.jpg"), 16, 16, 1);
    std::fs::copy(photos.join("a.jpg"), photos.join("b.jpg")).unwrap();
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    assert_eq!(hash_all(&lib, 10).hashed, 2);
    let db = db_of(&photos);
    assert_eq!((count(&db, "photos"), count(&db, "paths")), (1, 2));
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 1);
    let h = hash_key(&items[0]);
    assert_eq!(lib.state(&h).unwrap().paths.len(), 2);
    lib.set_rating(&h, 4).unwrap();
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.3").unwrap();
    assert!(lib.commit(&h, &doc, Origin::Edit, None).unwrap());
    // a rating set through one path shows through the other (one hash)
    assert_eq!(lib.query(&Query::default()).unwrap()[0].rating, 4);
    assert_eq!(
        lib.state(&hash_of(&lib, &photos.join("b.jpg")))
            .unwrap()
            .rating,
        4
    );
    // touch: mtime changes, bytes equal
    let new_mtime = at(9);
    set_mtime(&photos.join("a.jpg"), new_mtime);
    let r = scan(&lib, id, false);
    assert_eq!(
        (r.new_pending, r.known),
        (1, 1),
        "the touched file is pending"
    );
    let pending = lib.query(&Query::default()).unwrap();
    assert!(pending.iter().any(|i| matches!(i.key, ItemKey::Pending(_))));
    assert_eq!(hash_all(&lib, 10).hashed, 1);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(hash_key(&items[0]), h, "equal hash");
    let st = lib.state(&h).unwrap();
    assert_eq!(
        (st.rating, st.document),
        (4, StateDoc::Current(doc)),
        "edit and rating kept"
    );
    let mtime: i64 = db
        .query_row(
            "SELECT mtime_ns FROM paths WHERE path LIKE '%/a.jpg'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let ns = new_mtime
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as i64;
    assert_eq!(mtime, ns, "paths.mtime_ns is the new value");
}

#[test]
fn s04_a15_changed_bytes_are_a_new_photo_and_the_old_one_keeps_its_edits() {
    let (lib, photos) = fresh("a15");
    let a = photos.join("a.jpg");
    jpeg(&a, 16, 16, 1);
    let id = lib.add_folder(&photos).unwrap();
    let old = hash_of(&lib, &a);
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.3").unwrap();
    lib.commit(&old, &doc, Origin::Edit, None).unwrap();
    jpeg(&a, 16, 16, 9);
    set_mtime(&a, at(10));
    assert_eq!(scan(&lib, id, false).new_pending, 1);
    assert_eq!(hash_all(&lib, 10).hashed, 1);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 1);
    let new = hash_key(&items[0]);
    assert_ne!(new, old);
    assert!(!items[0].edited, "the implicit document");
    let path_hash: String = db_of(&photos)
        .query_row(
            "SELECT hash FROM paths WHERE path LIKE '%/a.jpg'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(path_hash, new, "the path is repointed");
    let st = lib.state(&old).unwrap();
    assert_eq!(st.document, StateDoc::Current(doc));
    assert!(st.offline && st.paths.is_empty(), "no other path");
    assert_eq!(lib.history(&old).unwrap().len(), 2, "history kept");
}

#[test]
fn p1_query_sorts_by_name_rating_and_time() {
    let (lib, photos) = fresh("sort");
    let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    for (i, n) in ["img_2.jpg", "IMG_10.jpg", "b.jpg"].iter().enumerate() {
        let p = photos.join(n);
        jpeg(&p, 16, 16, i as u8 + 1);
        set_mtime(&p, t0 + Duration::from_secs(100 * (3 - i as u64)));
    }
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    hash_all(&lib, 10);
    let by = |sort, descending| {
        let q = Query {
            sort,
            descending,
            ..Query::default()
        };
        lib.query(&q).unwrap()
    };
    assert_eq!(
        names(&by(Sort::Name, false)),
        ["b.jpg", "img_2.jpg", "IMG_10.jpg"]
    );
    assert_eq!(
        names(&by(Sort::Name, true)),
        ["IMG_10.jpg", "img_2.jpg", "b.jpg"]
    );
    // capture time falls back to the file's mtime: b is the oldest
    assert_eq!(
        names(&by(Sort::CaptureTime, false)),
        ["b.jpg", "IMG_10.jpg", "img_2.jpg"]
    );
    assert_eq!(
        names(&by(Sort::CaptureTime, true)),
        ["img_2.jpg", "IMG_10.jpg", "b.jpg"]
    );
    for (n, r) in [("img_2.jpg", 3), ("IMG_10.jpg", 5)] {
        lib.set_rating(&hash_of(&lib, &photos.join(n)), r).unwrap();
    }
    assert_eq!(
        names(&by(Sort::Rating, true)),
        ["IMG_10.jpg", "img_2.jpg", "b.jpg"]
    );
    assert_eq!(
        names(&by(Sort::Rating, false)),
        ["b.jpg", "img_2.jpg", "IMG_10.jpg"]
    );
}

#[test]
fn s04_a8_pending_file_is_in_the_grid_at_once_with_a_base_thumbnail() {
    let (lib, photos) = fresh("pendfields");
    jpeg(&photos.join("a.jpg"), 40, 30, 2);
    junk(&photos.join("b.ARW"), 1);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(names(&items), ["a.jpg", "b.ARW"]);
    for (i, kind) in items.iter().zip([FileKind::Jpeg, FileKind::Raw]) {
        let p = photos.join(&i.name);
        assert_eq!(i.key, ItemKey::Pending(p.clone()));
        assert_eq!(i.path, Some(p));
        assert_eq!(
            (i.rating, i.flag, i.edited, i.export_state, i.kind),
            (0, Flag::None, false, ExportState::Left, kind)
        );
        assert_eq!((i.captured_at.clone(), i.offline), (None, false));
    }
    // a base thumbnail before hashing (a RAW's: see the sample test)
    let t = lib.thumbnail(&items[0].key, ThumbKind::Base).unwrap();
    assert_eq!(image::image_dimensions(&t).unwrap().0, 512);
    assert_eq!(count(&db_of(&photos), "photos"), 0, "not hashed");
}

#[test]
fn s04_a21_sort_by_capture_time_name_and_rating_with_ties_by_path() {
    let (lib, photos) = fresh("a21");
    jpeg_taken(&photos.join("ten.jpg"), "2026-03-05T10:00:00", 1);
    jpeg_taken(&photos.join("nine.jpg"), "2026-03-05T09:00:00", 2);
    jpeg(&photos.join("none.jpg"), 16, 12, 3);
    set_mtime(&photos.join("none.jpg"), at(11));
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    assert_eq!(hash_all(&lib, 10).hashed, 3);
    assert_eq!(
        query_names(&lib, &Query::default()),
        ["nine.jpg", "ten.jpg", "none.jpg"],
        "09:00, 10:00, then the file mtime 11:00"
    );
    let desc = Query {
        descending: true,
        ..Query::default()
    };
    assert_eq!(
        query_names(&lib, &desc),
        ["none.jpg", "ten.jpg", "nine.jpg"]
    );
    let (lib2, p2) = fresh("a21-name");
    for (i, n) in ["IMG_10.jpg", "img_2.jpg", "a.jpg", "b.jpg", "c.jpg"]
        .iter()
        .enumerate()
    {
        jpeg(&p2.join(n), 16, 12, i as u8 + 1);
        set_mtime(&p2.join(n), at(8));
    }
    let id2 = lib2.add_folder(&p2).unwrap();
    scan(&lib2, id2, false);
    hash_all(&lib2, 10);
    let by_name = Query {
        sort: Sort::Name,
        ..Query::default()
    };
    assert_eq!(
        query_names(&lib2, &by_name),
        ["a.jpg", "b.jpg", "c.jpg", "img_2.jpg", "IMG_10.jpg"],
        "natural, case-insensitive: img_2 before IMG_10"
    );
    for (n, r) in [("a.jpg", 5), ("b.jpg", 3)] {
        lib2.set_rating(&hash_of(&lib2, &p2.join(n)), r).unwrap();
    }
    let by_rating = Query {
        sort: Sort::Rating,
        descending: true,
        ..Query::default()
    };
    let ratings: Vec<u8> = lib2
        .query(&by_rating)
        .unwrap()
        .iter()
        .map(|i| i.rating)
        .collect();
    assert_eq!(ratings, [5, 3, 0, 0, 0]);
    assert_eq!(
        query_names(&lib2, &by_rating),
        ["a.jpg", "b.jpg", "IMG_10.jpg", "c.jpg", "img_2.jpg"],
        "equal keys are ordered by path"
    );
    // all five have one capture key (mtime 08:00): the order is the path order
    assert_eq!(
        query_names(&lib2, &Query::default()),
        ["IMG_10.jpg", "a.jpg", "b.jpg", "c.jpg", "img_2.jpg"]
    );
}

#[test]
fn s04_a54_pending_photo_sorts_by_mtime_and_moves_when_hashed() {
    let (lib, photos) = fresh("a54");
    jpeg_taken(&photos.join("ten.jpg"), "2026-03-05T10:00:00", 1);
    jpeg_taken(&photos.join("eleven.jpg"), "2026-03-05T11:00:00", 2);
    jpeg_taken(&photos.join("nine.jpg"), "2026-03-05T09:00:00", 3);
    set_mtime(&photos.join("nine.jpg"), at(12));
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    // hash two of the three: nine.jpg stays pending (its mtime is 12:00)
    for n in ["ten.jpg", "eleven.jpg"] {
        hash_of(&lib, &photos.join(n));
    }
    assert_eq!(
        query_names(&lib, &Query::default()),
        ["ten.jpg", "eleven.jpg", "nine.jpg"],
        "last under capture-time sort"
    );
    assert_eq!(hash_all(&lib, 10).hashed, 1);
    assert_eq!(
        query_names(&lib, &Query::default()),
        ["nine.jpg", "ten.jpg", "eleven.jpg"],
        "first once its capture time (09:00) is read"
    );
}

#[test]
fn p1_query_filters() {
    let (lib, photos) = fresh("filter");
    for (i, n) in ["a.jpg", "b.jpg", "c.png", "d.jpg"].iter().enumerate() {
        let p = photos.join(n);
        if n.ends_with("png") {
            image::RgbImage::new(8, 8).save(&p).unwrap();
        } else {
            jpeg(&p, 8, 8, i as u8);
        }
    }
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    let h = |n: &str| hash_of(&lib, &photos.join(n));
    lib.set_flag(&h("a.jpg"), Flag::Pick).unwrap();
    lib.set_rating(&h("a.jpg"), 4).unwrap();
    lib.set_flag(&h("b.jpg"), Flag::Reject).unwrap();
    lib.set_rating(&h("b.jpg"), 2).unwrap();
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.5").unwrap();
    assert!(lib.commit(&h("c.png"), &doc, Origin::Edit, None).unwrap());
    // d.jpg stays pending
    let with = |f: Filter| {
        let q = Query {
            filter: f,
            ..Query::default()
        };
        let items = lib.query(&q).unwrap();
        items.into_iter().map(|i| i.name).collect::<Vec<_>>()
    };
    assert_eq!(with(Filter::default()).len(), 4);
    assert_eq!(
        with(Filter {
            flags: Some(vec![Flag::Pick]),
            ..Filter::default()
        }),
        ["a.jpg"]
    );
    assert_eq!(
        with(Filter {
            flags: Some(vec![Flag::Pick, Flag::Reject]),
            ..Filter::default()
        }),
        ["a.jpg", "b.jpg"]
    );
    assert_eq!(
        with(Filter {
            flags: Some(vec![Flag::None]),
            ..Filter::default()
        }),
        ["c.png", "d.jpg"]
    );
    assert_eq!(
        with(Filter {
            min_rating: 3,
            ..Filter::default()
        }),
        ["a.jpg"]
    );
    assert_eq!(
        with(Filter {
            min_rating: 2,
            ..Filter::default()
        }),
        ["a.jpg", "b.jpg"]
    );
    assert_eq!(
        with(Filter {
            edited: Some(true),
            ..Filter::default()
        }),
        ["c.png"]
    );
    assert_eq!(
        with(Filter {
            edited: Some(false),
            ..Filter::default()
        })
        .len(),
        3
    );
    assert_eq!(
        with(Filter {
            kinds: Some(vec![FileKind::Png]),
            ..Filter::default()
        }),
        ["c.png"]
    );
    assert_eq!(
        with(Filter {
            export: Some(vec![ExportState::Exported]),
            ..Filter::default()
        })
        .len(),
        0
    );
    assert_eq!(
        with(Filter {
            export: Some(vec![ExportState::Left]),
            ..Filter::default()
        })
        .len(),
        4
    );
    assert_eq!(
        with(Filter {
            offline: Some(true),
            ..Filter::default()
        })
        .len(),
        0
    );
    // AND between terms
    assert_eq!(
        with(Filter {
            min_rating: 1,
            flags: Some(vec![Flag::Reject]),
            ..Filter::default()
        }),
        ["b.jpg"]
    );
    let none_here = Query {
        folder: Some(id + 100),
        ..Query::default()
    };
    assert!(lib.query(&none_here).unwrap().is_empty());
    let bad = Query {
        filter: Filter {
            min_rating: 6,
            ..Filter::default()
        },
        ..Query::default()
    };
    assert_eq!(lib.query(&bad).err().unwrap().code(), "E_ARG");
}

fn sorted(f: Filter) -> Query {
    Query {
        sort: Sort::Name,
        filter: f,
        ..Query::default()
    }
}

#[test]
fn s04_a22_a23_filters_combine_with_and_or_and_a_pending_photo_matches_defaults() {
    let (lib, photos) = fresh("a22");
    lib.add_folder(&photos).unwrap();
    // (name, rating, flag)
    let rows = [
        ("p1.ARW", 4, Flag::Pick),
        ("p2.ARW", 3, Flag::Pick),
        ("p3.jpg", 5, Flag::Pick),
        ("p4.ARW", 2, Flag::Pick),
        ("p5.ARW", 4, Flag::Reject),
        ("p6.jpg", 0, Flag::None),
    ];
    for (i, (n, r, f)) in rows.iter().enumerate() {
        let p = photos.join(n);
        if n.ends_with("jpg") {
            jpeg(&p, 8, 8, i as u8);
        } else {
            junk(&p, i as u32);
        }
        let h = hash_of(&lib, &p);
        lib.set_rating(&h, *r).unwrap();
        lib.set_flag(&h, *f).unwrap();
    }
    let with = |f: Filter| query_names(&lib, &sorted(f));
    assert_eq!(
        with(Filter {
            min_rating: 3,
            flags: Some(vec![Flag::Pick]),
            kinds: Some(vec![FileKind::Raw]),
            ..Filter::default()
        }),
        ["p1.ARW", "p2.ARW"],
        "all three terms"
    );
    assert_eq!(
        with(Filter {
            flags: Some(vec![Flag::Pick, Flag::Reject]),
            ..Filter::default()
        }),
        ["p1.ARW", "p2.ARW", "p3.jpg", "p4.ARW", "p5.ARW"],
        "pick OR reject"
    );
    assert_eq!(
        with(Filter {
            kinds: Some(vec![FileKind::Jpeg, FileKind::Png]),
            ..Filter::default()
        }),
        ["p3.jpg", "p6.jpg"],
        "values of one term are ORed"
    );
    assert_eq!(with(Filter::default()).len(), 6, "an empty filter");
    // A23: a pending photo
    jpeg(&photos.join("pend.jpg"), 8, 8, 99);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    for f in [
        Filter {
            min_rating: 0,
            ..Filter::default()
        },
        Filter {
            flags: Some(vec![Flag::None]),
            ..Filter::default()
        },
        Filter {
            edited: Some(false),
            ..Filter::default()
        },
        Filter {
            export: Some(vec![ExportState::Left]),
            ..Filter::default()
        },
    ] {
        assert!(with(f.clone()).contains(&"pend.jpg".to_string()), "{f:?}");
    }
    for f in [
        Filter {
            min_rating: 1,
            ..Filter::default()
        },
        Filter {
            flags: Some(vec![Flag::Pick]),
            ..Filter::default()
        },
        Filter {
            edited: Some(true),
            ..Filter::default()
        },
        Filter {
            export: Some(vec![ExportState::Exported]),
            ..Filter::default()
        },
    ] {
        assert!(!with(f.clone()).contains(&"pend.jpg".to_string()), "{f:?}");
    }
}

#[test]
fn s04_a24_a25_edited_and_export_state_follow_the_stored_document() {
    let (lib, photos) = fresh("a24");
    lib.add_folder(&photos).unwrap();
    let (a, b) = (photos.join("a.jpg"), photos.join("b.jpg"));
    jpeg(&a, 8, 8, 1);
    jpeg(&b, 8, 8, 2);
    let (ha, hb) = (hash_of(&lib, &a), hash_of(&lib, &b));
    // b stores a document equal to the implicit one; a stores NULL
    db_of(&photos)
        .execute(
            "UPDATE state SET doc_json = ?2 WHERE hash = ?1",
            [&hb, &rawflow_core::edit::implicit().to_canonical_json()],
        )
        .unwrap();
    let edited = |e: bool| {
        query_names(
            &lib,
            &sorted(Filter {
                edited: Some(e),
                ..Filter::default()
            }),
        )
    };
    assert_eq!(edited(true), Vec::<String>::new());
    assert_eq!(edited(false), ["a.jpg", "b.jpg"]);
    // A25: no exports row, then the current edit_hash, then a commit
    assert_eq!(lib.export_state(&ha).unwrap(), ExportState::Left);
    let eh = lib.edit_hash(&ha).unwrap().unwrap();
    lib.mark_exported(&ha, Path::new("/out/a.jpg"), &eh)
        .unwrap();
    assert_eq!(lib.export_state(&ha).unwrap(), ExportState::Exported);
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.3").unwrap();
    assert!(lib.commit(&ha, &doc, Origin::Edit, None).unwrap());
    assert_eq!(edited(true), ["a.jpg"], "edited yes after a set");
    assert_eq!(lib.export_state(&ha).unwrap(), ExportState::Changed);
}

#[test]
fn s04_a48_missing_preset_is_changed_with_an_exports_row_and_left_without() {
    let (lib, photos) = fresh("a48");
    lib.add_folder(&photos).unwrap();
    let (a, b) = (photos.join("a.jpg"), photos.join("b.jpg"));
    jpeg(&a, 8, 8, 1);
    jpeg(&b, 8, 8, 2);
    let (ha, hb) = (hash_of(&lib, &a), hash_of(&lib, &b));
    let doc = EditDoc {
        preset: Some("gone@1.0.0".to_string()),
        ..EditDoc::default()
    };
    for h in [&ha, &hb] {
        lib.commit(h, &doc, Origin::Preset, None).unwrap();
    }
    lib.mark_exported(&ha, Path::new("/out/a.jpg"), "x")
        .unwrap();
    assert_eq!(lib.export_state(&ha).unwrap(), ExportState::Changed);
    assert_eq!(lib.export_state(&hb).unwrap(), ExportState::Left);
    let by = |s| {
        query_names(
            &lib,
            &sorted(Filter {
                export: Some(vec![s]),
                ..Filter::default()
            }),
        )
    };
    assert_eq!(by(ExportState::Changed), ["a.jpg"]);
    assert_eq!(by(ExportState::Left), ["b.jpg"]);
}

#[test]
fn s04_a49_newer_and_unreadable_documents_are_edited_and_export_as_changed_or_left() {
    let (lib, photos) = fresh("a49");
    lib.add_folder(&photos).unwrap();
    let (a, b) = (photos.join("a.jpg"), photos.join("b.jpg"));
    jpeg(&a, 8, 8, 1);
    jpeg(&b, 8, 8, 2);
    let (ha, hb) = (hash_of(&lib, &a), hash_of(&lib, &b));
    let db = db_of(&photos);
    for (h, text) in [(&ha, r#"{"v":4,"ops":[{"future":{}}]}"#), (&hb, "not json")] {
        db.execute("UPDATE state SET doc_json = ?2 WHERE hash = ?1", [h, text])
            .unwrap();
    }
    let edited = Filter {
        edited: Some(true),
        ..Filter::default()
    };
    assert_eq!(query_names(&lib, &sorted(edited)), ["a.jpg", "b.jpg"]);
    for h in [&ha, &hb] {
        assert_eq!(lib.export_state(h).unwrap(), ExportState::Left);
        lib.mark_exported(h, Path::new("/out/x.jpg"), "x").unwrap();
        assert_eq!(lib.export_state(h).unwrap(), ExportState::Changed);
    }
}

#[test]
fn p1_commit_writes_history_and_revisions() {
    let (lib, photos) = fresh("commit");
    let a = photos.join("a.jpg");
    jpeg(&a, 8, 8, 1);
    lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    let st = lib.state(&h).unwrap();
    assert_eq!(
        (st.rev_edit, st.look_source.as_str(), st.reason.clone()),
        (0, "default", None)
    );
    assert_eq!(
        st.document,
        StateDoc::Current(rawflow_core::edit::implicit())
    );
    // the implicit document equals the stored NULL
    assert!(!lib
        .commit(&h, &rawflow_core::edit::implicit(), Origin::Edit, None)
        .unwrap());
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.3").unwrap();
    assert!(lib.commit(&h, &doc, Origin::Edit, None).unwrap());
    assert!(
        !lib.commit(&h, &doc, Origin::Edit, None).unwrap(),
        "equal: nothing written"
    );
    let mut doc2 = doc.clone();
    doc2.set("contrast", "10").unwrap();
    assert!(lib
        .commit(&h, &doc2, Origin::Auto, Some("looks flat"))
        .unwrap());
    let st = lib.state(&h).unwrap();
    assert_eq!(st.rev_edit, 2);
    assert_eq!(st.document, StateDoc::Current(doc2.clone()));
    assert_eq!(
        (st.look_source.as_str(), st.reason.as_deref()),
        ("auto", Some("looks flat"))
    );
    let db = rusqlite::Connection::open(photos.parent().unwrap().join("data/library.db")).unwrap();
    let rows: Vec<(i64, String)> = db
        .prepare("SELECT seq, origin FROM history WHERE hash = ?1 ORDER BY seq")
        .unwrap()
        .query_map([&h], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    // S01 §2 item 4: the first commit appends the unedited document as `initial` (S01-A13).
    assert_eq!(
        rows,
        [
            (1, "initial".to_string()),
            (2, "edit".to_string()),
            (3, "auto".to_string())
        ]
    );
    let vv: String = db
        .query_row("SELECT vv_edit FROM state WHERE hash=?1", [&h], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(vv, format!("{{\"{}\":2}}", lib.device_id()));
    // origin preset sets manual; reset sets default and NULL
    assert!(lib.commit(&h, &doc, Origin::Preset, Some("p")).unwrap());
    assert_eq!(lib.state(&h).unwrap().look_source, "manual");
    assert!(lib.commit(&h, &doc2, Origin::Reset, None).unwrap());
    let st = lib.state(&h).unwrap();
    assert_eq!((st.look_source.as_str(), st.reason), ("default", None));
    let unknown = "0".repeat(64);
    assert_eq!(
        lib.commit(&unknown, &doc, Origin::Edit, None)
            .err()
            .unwrap()
            .code(),
        "E_PHOTO_UNKNOWN"
    );
    let mut bad = doc.clone();
    bad.v = 7;
    assert!(lib.commit(&h, &bad, Origin::Edit, None).is_err());
}

#[test]
fn p1_commit_refused_on_newer_and_unreadable_documents() {
    let (lib, photos) = fresh("badstored");
    let a = photos.join("a.jpg");
    jpeg(&a, 8, 8, 1);
    lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    let db = rusqlite::Connection::open(photos.parent().unwrap().join("data/library.db")).unwrap();
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.3").unwrap();
    let newer = r#"{"v":4,"ops":[{"future":{}}]}"#;
    db.execute("UPDATE state SET doc_json=?2 WHERE hash=?1", [&h, newer])
        .unwrap();
    assert!(matches!(
        lib.state(&h).unwrap().document,
        StateDoc::Newer { v: 4, .. }
    ));
    assert_eq!(
        lib.commit(&h, &doc, Origin::Edit, None)
            .err()
            .unwrap()
            .code(),
        "E_DOC_NEWER"
    );
    assert_eq!(lib.edit_hash(&h).err().unwrap().code(), "E_DOC_NEWER");
    lib.set_rating(&h, 3).unwrap();
    let stored: String = db
        .query_row("SELECT doc_json FROM state WHERE hash=?1", [&h], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(stored, newer, "kept byte for byte");
    db.execute("UPDATE state SET doc_json='not json' WHERE hash=?1", [&h])
        .unwrap();
    assert_eq!(
        lib.commit(&h, &doc, Origin::Edit, None)
            .err()
            .unwrap()
            .code(),
        "E_DOC_PARSE"
    );
    assert!(matches!(
        lib.state(&h).unwrap().document,
        StateDoc::Unreadable { .. }
    ));
    assert_eq!(lib.export_state(&h).unwrap(), ExportState::Left);
}

#[test]
fn p1_rating_and_flag_round_trip() {
    let (lib, photos) = fresh("rating");
    let a = photos.join("a.jpg");
    jpeg(&a, 8, 8, 1);
    lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    lib.set_rating(&h, 4).unwrap();
    lib.set_flag(&h, Flag::Pick).unwrap();
    let st = lib.state(&h).unwrap();
    assert_eq!(
        (st.rating, st.flag, st.rev_rating, st.rev_flag, st.rev_edit),
        (4, Flag::Pick, 1, 1, 0)
    );
    assert_eq!((st.paths.clone(), st.offline), (vec![a.clone()], false));
    lib.set_rating(&h, 4).unwrap();
    lib.set_flag(&h, Flag::Pick).unwrap();
    let st = lib.state(&h).unwrap();
    assert_eq!(
        (st.rev_rating, st.rev_flag),
        (1, 1),
        "same value writes nothing"
    );
    assert_eq!(lib.set_rating(&h, 6).err().unwrap().code(), "E_ARG");
    assert_eq!(lib.state(&h).unwrap().rating, 4);
    lib.set_flag(&h, Flag::None).unwrap();
    assert_eq!(lib.state(&h).unwrap().flag, Flag::None);
    std::fs::remove_file(&a).unwrap();
    let st = lib.state(&h).unwrap();
    assert!(st.offline);
    lib.set_rating(&h, 5).unwrap();
    assert_eq!(
        lib.state(&"f".repeat(64)).err().unwrap().code(),
        "E_PHOTO_UNKNOWN"
    );
}

#[test]
fn s04_a16_moved_file_is_found_by_its_hash_and_keeps_edit_rating_and_flag() {
    let (lib, photos) = fresh("moved");
    let a = photos.join("one/a.jpg");
    jpeg(&a, 8, 8, 1);
    std::fs::create_dir_all(photos.join("two")).unwrap();
    let id = lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    lib.set_rating(&h, 4).unwrap();
    lib.set_flag(&h, Flag::Pick).unwrap();
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.3").unwrap();
    lib.commit(&h, &doc, Origin::Edit, None).unwrap();
    std::fs::rename(&a, photos.join("two/a2.jpg")).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.vanished, r.new_pending), (1, 1));
    let present: i64 = db_of(&photos)
        .query_row(
            "SELECT present FROM paths WHERE path LIKE '%/one/a.jpg'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(present, 0, "the old paths row stays, not present");
    hash_all(&lib, 10);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 1);
    let i = &items[0];
    assert_eq!(
        (i.rating, i.flag, i.edited, i.name.as_str()),
        (4, Flag::Pick, true, "a2.jpg")
    );
    assert_eq!(i.key, ItemKey::Hash(h));
}

#[test]
fn s04_a26_base_thumbnail_is_turned_upright_after_the_downscale() {
    let (lib, photos) = fresh("thumb_turn");
    let a = photos.join("turned.jpg");
    jpeg(&a, 1000, 600, 1);
    // an APP1 whose IFD0 holds only Orientation = 6 (turn 90 degrees clockwise)
    let mut app1 = vec![0xFF, 0xE1, 0x00, 0x22];
    app1.extend_from_slice(
        b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0",
    );
    let bytes = rawflow_core::exif::insert_app1(&std::fs::read(&a).unwrap(), &app1).unwrap();
    std::fs::write(&a, bytes).unwrap();
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    let t = lib
        .thumbnail(&ItemKey::Pending(a), ThumbKind::Base)
        .unwrap();
    let (w, h) = image::image_dimensions(&t).unwrap();
    assert_eq!(
        (w.abs_diff(307) <= 1, h),
        (true, 512),
        "portrait, 512 on the long edge"
    );
}

#[test]
fn s04_a26_a28_base_thumbnail_is_512_keyed_by_path_size_mtime_and_regenerated() {
    let (lib, photos) = fresh("thumb");
    let a = photos.join("a.jpg");
    jpeg(&a, 1000, 600, 1);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    let pending = ItemKey::Pending(a.clone());
    let t = lib.thumbnail(&pending, ThumbKind::Base).unwrap();
    let cache = photos.parent().unwrap().join("cache/thumbs");
    assert!(t.starts_with(&cache), "{t:?}");
    assert_eq!(t, cache.join(base_name(&a)), "BLAKE3 of path, size, mtime");
    let (w, h) = image::image_dimensions(&t).unwrap();
    assert_eq!((w, h.abs_diff(307) <= 1), (512, true));
    assert_eq!(
        image::ImageReader::open(&t)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .format(),
        Some(image::ImageFormat::Jpeg)
    );
    assert_eq!(
        lib.thumbnail(&pending, ThumbKind::Edited).unwrap(),
        t,
        "edited of a pending photo is the base"
    );
    std::fs::remove_file(&t).unwrap();
    assert_eq!(lib.thumbnail(&pending, ThumbKind::Base).unwrap(), t);
    assert!(image::open(&t).is_ok());
    std::fs::write(&t, [7u8; 300]).unwrap();
    assert_eq!(lib.thumbnail(&pending, ThumbKind::Base).unwrap(), t);
    assert!(
        image::open(&t).is_ok(),
        "a corrupt thumbnail is regenerated"
    );
    // a new mtime is a new thumbnail file
    set_mtime(&a, SystemTime::now() + Duration::from_secs(60));
    let t2 = lib.thumbnail(&pending, ThumbKind::Base).unwrap();
    assert_ne!(t2, t);
    assert_eq!(t2, cache.join(base_name(&a)));
    // by hash: the same file (same path, size, mtime)
    let h = hash_of(&lib, &a);
    let th = lib.thumbnail(&ItemKey::Hash(h), ThumbKind::Base).unwrap();
    assert_eq!(th, t2);
    assert_eq!(image::image_dimensions(&th).unwrap().0, 512);
    let e = lib
        .thumbnail(&ItemKey::Hash("0".repeat(64)), ThumbKind::Base)
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_PHOTO_UNKNOWN");
    let heic = ItemKey::Pending(photos.join("x.heic"));
    assert_eq!(
        lib.thumbnail(&heic, ThumbKind::Base).err().unwrap().code(),
        "E_FORMAT_UNSUPPORTED"
    );
}

#[test]
fn s04_a27_edited_thumbnail_is_keyed_by_hash_and_edit_hash_and_undo_reuses_it() {
    let (lib, photos) = fresh("a27");
    let a = photos.join("a.jpg");
    jpeg(&a, 200, 120, 1);
    lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    let key = ItemKey::Hash(h.clone());
    let base = lib.thumbnail(&key, ThumbKind::Base).unwrap();
    assert_eq!(
        lib.thumbnail(&key, ThumbKind::Edited).unwrap(),
        base,
        "no edit"
    );
    let mut d1 = EditDoc::default();
    d1.set("exposure_ev", "0.5").unwrap();
    lib.commit(&h, &d1, Origin::Edit, None).unwrap();
    let e1 = lib.thumbnail(&key, ThumbKind::Edited).unwrap();
    let eh1 = lib.edit_hash(&h).unwrap().unwrap();
    let named = |eh: &str| {
        format!(
            "{}.jpg",
            blake3::hash(format!("{h}{eh}").as_bytes()).to_hex()
        )
    };
    assert_eq!(e1.file_name().unwrap().to_string_lossy(), named(&eh1));
    assert_ne!(e1, base);
    assert_ne!(std::fs::read(&e1).unwrap(), std::fs::read(&base).unwrap());
    assert_eq!(image::image_dimensions(&e1).unwrap(), (200, 120));
    let mut d2 = d1.clone();
    d2.set("contrast", "20").unwrap();
    lib.commit(&h, &d2, Origin::Edit, None).unwrap();
    let e2 = lib.thumbnail(&key, ThumbKind::Edited).unwrap();
    assert_ne!(e2, e1);
    let stamp = std::fs::metadata(&e1).unwrap().modified().unwrap();
    assert!(lib.undo(&h).unwrap());
    assert_eq!(lib.thumbnail(&key, ThumbKind::Edited).unwrap(), e1);
    assert_eq!(
        std::fs::metadata(&e1).unwrap().modified().unwrap(),
        stamp,
        "the existing file, not a new one"
    );
    // a long edge over 512 is cut to 512
    let big = photos.join("big.jpg");
    jpeg(&big, 1000, 600, 2);
    let hb = hash_of(&lib, &big);
    lib.commit(&hb, &d1, Origin::Edit, None).unwrap();
    let eb = lib
        .thumbnail(&ItemKey::Hash(hb), ThumbKind::Edited)
        .unwrap();
    assert_eq!(image::image_dimensions(&eb).unwrap().0, 512);
}

#[test]
fn s04_a18_folder_removed_mid_scan_stops_the_scan_and_leaves_no_pending_rows() {
    let (lib, photos) = fresh("rm-mid-scan");
    for i in 0..1000u32 {
        junk(&photos.join(format!("IMG_{i:04}.ARW")), i);
    }
    let id = lib.add_folder(&photos).unwrap();
    // the first 500-row batch is committed, then the folder goes; the second batch writes nothing
    let r = lib
        .scan(
            id,
            false,
            &|_| {
                let _ = lib.remove_folder(id);
            },
            &AtomicBool::new(false),
        )
        .unwrap();
    assert!(r.cancelled);
    let db = db_of(&photos);
    assert_eq!((count(&db, "pending_files"), count(&db, "folders")), (0, 0));
    assert!(lib.query(&Query::default()).unwrap().is_empty());
    // a folder gone before the first write is E_ARG
    assert_eq!(
        lib.scan(id, false, &never, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code(),
        "E_ARG"
    );
}

#[test]
fn s04_a7_scan_cancelled_between_production_batches_keeps_its_rows_and_resumes() {
    let (lib, photos) = fresh("cancel-batches");
    for i in 0..1000u32 {
        junk(&photos.join(format!("IMG_{i:04}.ARW")), i);
    }
    let id = lib.add_folder(&photos).unwrap();
    let cancel = AtomicBool::new(false);
    let r = lib
        .scan(
            id,
            false,
            &|p| {
                if p.done >= 500 {
                    cancel.store(true, Ordering::SeqCst);
                }
            },
            &cancel,
        )
        .unwrap();
    assert!(r.cancelled);
    let db = db_of(&photos);
    assert_eq!(
        count(&db, "pending_files"),
        500,
        "the committed batch stays"
    );
    let r = scan(&lib, id, false);
    assert_eq!((r.cancelled, r.new_pending, r.pending), (false, 500, 1000));
    let distinct: i64 = db
        .query_row("SELECT COUNT(DISTINCT path) FROM pending_files", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!((count(&db, "pending_files"), distinct), (1000, 1000));
}

#[test]
fn s04_a27_changed_original_is_not_rendered_for_the_old_photo() {
    let (lib, photos) = fresh("a27-changed");
    let a = photos.join("a.jpg");
    jpeg(&a, 200, 120, 1);
    lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.5").unwrap();
    lib.commit(&h, &doc, Origin::Edit, None).unwrap();
    let key = ItemKey::Hash(h);
    let e = lib.thumbnail(&key, ThumbKind::Edited).unwrap();
    let b = lib.thumbnail(&key, ThumbKind::Base).unwrap();
    let (eb, bb) = (std::fs::read(&e).unwrap(), std::fs::read(&b).unwrap());
    jpeg(&a, 200, 120, 9);
    set_mtime(&a, at(10));
    // the cached files of the old bytes are returned as they were
    assert_eq!(lib.thumbnail(&key, ThumbKind::Edited).unwrap(), e);
    assert_eq!(lib.thumbnail(&key, ThumbKind::Base).unwrap(), b);
    assert_eq!(std::fs::read(&e).unwrap(), eb);
    assert_eq!(std::fs::read(&b).unwrap(), bb);
    // without them the new bytes are not rendered: the original counts as off disk
    std::fs::remove_file(&e).unwrap();
    std::fs::remove_file(&b).unwrap();
    for kind in [ThumbKind::Edited, ThumbKind::Base] {
        let err = lib.thumbnail(&key, kind).err().unwrap();
        assert_eq!(err.code(), "E_FILE_UNREADABLE");
    }
    assert_eq!(std::fs::read_dir(e.parent().unwrap()).unwrap().count(), 0);
}

#[test]
fn s04_a36_a38_unsupported_unknown_and_out_of_range_arguments_are_refused() {
    let (lib, photos) = fresh("a36");
    let id = lib.add_folder(&photos).unwrap();
    std::fs::write(photos.join("x.heic"), b"x").unwrap();
    assert_eq!(scan(&lib, id, false).listed, 0);
    let heic = photos.join("x.heic");
    assert_eq!(
        lib.ensure_hashed(&heic).err().unwrap().code(),
        "E_FORMAT_UNSUPPORTED"
    );
    assert_eq!(
        lib.thumbnail(&ItemKey::Pending(heic), ThumbKind::Base)
            .err()
            .unwrap()
            .code(),
        "E_FORMAT_UNSUPPORTED"
    );
    let db = db_of(&photos);
    assert_eq!(
        (
            count(&db, "pending_files"),
            count(&db, "photos"),
            count(&db, "paths")
        ),
        (0, 0, 0),
        "nothing written"
    );
    assert!(!photos.parent().unwrap().join("cache/thumbs").exists());
    let bad = Query {
        filter: Filter {
            min_rating: 6,
            ..Filter::default()
        },
        ..Query::default()
    };
    assert_eq!(lib.query(&bad).err().unwrap().code(), "E_ARG");
    let e = lib
        .thumbnail(&ItemKey::Hash("0".repeat(64)), ThumbKind::Base)
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_PHOTO_UNKNOWN");
}

#[test]
fn s04_a37_rating_on_a_pending_file_hashes_it_first() {
    let (lib, photos) = fresh("a37");
    let a = photos.join("a.jpg");
    jpeg(&a, 8, 8, 1);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items[0].key, ItemKey::Pending(a.clone()));
    let h = lib.ensure_hashed(&a).unwrap();
    lib.set_rating(&h, 4).unwrap();
    lib.set_flag(&h, Flag::Pick).unwrap();
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(
        (items[0].key.clone(), items[0].rating, items[0].flag),
        (ItemKey::Hash(h), 4, Flag::Pick)
    );
}

#[test]
fn s04_a42_edited_of_a_pending_photo_is_base_and_item_path_prefers_the_queried_folder() {
    let (lib, photos) = fresh("a42");
    let root = photos.parent().unwrap().to_path_buf();
    let (p1, p2) = (root.join("p1"), root.join("p2"));
    jpeg(&p1.join("x.jpg"), 40, 30, 1);
    std::fs::create_dir_all(&p2).unwrap();
    std::fs::copy(p1.join("x.jpg"), p2.join("x.jpg")).unwrap();
    let (f1, f2) = (lib.add_folder(&p1).unwrap(), lib.add_folder(&p2).unwrap());
    scan(&lib, f1, false);
    scan(&lib, f2, false);
    let pending = ItemKey::Pending(p1.join("x.jpg"));
    assert_eq!(
        lib.thumbnail(&pending, ThumbKind::Edited).unwrap(),
        lib.thumbnail(&pending, ThumbKind::Base).unwrap()
    );
    assert_eq!(hash_all(&lib, 10).hashed, 2);
    let path_in = |folder: Option<FolderId>| {
        let q = Query {
            folder,
            ..Query::default()
        };
        let items = lib.query(&q).unwrap();
        assert_eq!(items.len(), 1);
        items[0].path.clone().unwrap()
    };
    assert_eq!(path_in(Some(f1)), p1.join("x.jpg"));
    assert_eq!(path_in(Some(f2)), p2.join("x.jpg"));
    assert_eq!(
        path_in(None),
        p1.join("x.jpg"),
        "first present in path order"
    );
    // gone from p1: the first present path elsewhere
    std::fs::remove_file(p1.join("x.jpg")).unwrap();
    scan(&lib, f1, false);
    assert_eq!(path_in(Some(f1)), p2.join("x.jpg"));
}

#[test]
fn s04_a42_makers_raw_samples_give_a_512_base_thumbnail() {
    let Some(dir) = std::env::var_os("RAWFLOW_SAMPLES_MAKERS")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
    else {
        return common::skip("samples", "RAWFLOW_SAMPLES_MAKERS unset or not a folder");
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            !p.file_name().unwrap().to_string_lossy().starts_with('.')
                && crate_kind(p) == Some(FileKind::Raw)
        })
        .collect();
    files.sort();
    let (lib, photos) = fresh("a42-makers");
    for src in files.iter().take(4) {
        // copied: the sample folder is read only
        let a = photos.join(src.file_name().unwrap());
        std::fs::copy(src, &a).unwrap();
        let t = lib
            .thumbnail(&ItemKey::Pending(a.clone()), ThumbKind::Base)
            .unwrap_or_else(|e| panic!("{}: {e:?}", a.display()));
        let (w, h) = image::image_dimensions(&t).unwrap();
        assert_eq!(w.max(h), 512, "{}", a.display());
    }
}

fn crate_kind(p: &Path) -> Option<FileKind> {
    let e = p.extension()?.to_str()?.to_ascii_lowercase();
    [
        "arw", "cr2", "cr3", "nef", "nrw", "raf", "rw2", "orf", "dng", "pef", "srw",
    ]
    .contains(&e.as_str())
    .then_some(FileKind::Raw)
}

#[test]
fn s04_a45_returned_folder_shows_known_photos_without_reading_them() {
    let (lib, photos) = fresh("a45");
    for i in 0..3u8 {
        jpeg(&photos.join(format!("p{i}.jpg")), 8, 8, i);
    }
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    assert_eq!(hash_all(&lib, 10).hashed, 3);
    lib.remove_folder(id).unwrap();
    let id = lib.add_folder(&photos).unwrap();
    let db = db_of(&photos);
    db.execute("UPDATE paths SET seen_at = '2000-01-01T00:00:00'", [])
        .unwrap();
    for i in 0..3 {
        set_mode(&photos.join(format!("p{i}.jpg")), 0o000);
    }
    let r = scan(&lib, id, false);
    for i in 0..3 {
        set_mode(&photos.join(format!("p{i}.jpg")), 0o644);
    }
    assert_eq!((r.known, r.new_pending, r.pending), (3, 0, 0));
    let rows: Vec<(Option<i64>, i64, String)> = db
        .prepare("SELECT folder_id, present, seen_at FROM paths")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 3);
    for (folder, present, seen) in rows {
        assert_eq!((folder, present), (Some(id), 1));
        assert!(seen.as_str() > "2000-01-01T00:00:00", "seen_at is newer");
    }
    assert_eq!(lib.query(&Query::default()).unwrap().len(), 3);
    // a deleted file is not present after a scan; restored, it is present after the next one
    let gone = photos.join("p0.jpg");
    let bytes = std::fs::read(&gone).unwrap();
    let mtime = std::fs::metadata(&gone).unwrap().modified().unwrap();
    std::fs::remove_file(&gone).unwrap();
    scan(&lib, id, false);
    let present = || -> i64 {
        db.query_row(
            "SELECT present FROM paths WHERE path LIKE '%/p0.jpg'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(present(), 0);
    std::fs::write(&gone, bytes).unwrap();
    set_mtime(&gone, mtime);
    let r = scan(&lib, id, false);
    assert_eq!((r.known, present()), (3, 1));
}

#[test]
fn s04_a52_vanished_pending_file_row_goes_and_incomplete_scans_change_nothing() {
    let (lib, photos) = fresh("a52");
    jpeg(&photos.join("a.jpg"), 8, 8, 1);
    jpeg(&photos.join("b.jpg"), 8, 8, 2);
    jpeg(&photos.join("sub/c.jpg"), 8, 8, 3);
    jpeg(&photos.join("sub/d.jpg"), 8, 8, 4);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    hash_of(&lib, &photos.join("sub/c.jpg"));
    // a pending file deleted from disk: its row goes, vanished = 1
    std::fs::remove_file(photos.join("b.jpg")).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.vanished, r.pending), (1, 2));
    let db = db_of(&photos);
    assert_eq!(count(&db, "pending_files"), 2);
    // a cancelled scan and one with an unreadable subfolder leave `present` and the pending rows
    let state = || -> Vec<(String, i64)> {
        db.prepare(
            "SELECT path, present FROM paths UNION ALL SELECT path, -1 FROM pending_files ORDER BY 1",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
    };
    let before = state();
    std::fs::remove_file(photos.join("a.jpg")).unwrap();
    std::fs::remove_file(photos.join("sub/c.jpg")).unwrap();
    let r = lib.scan(id, false, &never, &AtomicBool::new(true)).unwrap();
    assert_eq!((r.cancelled, r.vanished), (true, 0));
    assert_eq!(state(), before, "cancelled");
    set_mode(&photos.join("sub"), 0o000);
    let r = lib.scan(id, false, &never, &AtomicBool::new(false));
    set_mode(&photos.join("sub"), 0o755);
    let r = r.unwrap();
    assert_eq!((r.cancelled, r.vanished), (false, 0));
    assert_eq!(state(), before, "unreadable subfolder");
    // complete again: now both go
    let r = scan(&lib, id, false);
    assert_eq!(r.vanished, 2);
}

#[test]
fn s04_a53_scan_reads_no_content_and_counts_entries_it_cannot_stat() {
    let (lib, photos) = fresh("a53");
    for i in 0..5u32 {
        let p = photos.join(format!("IMG_{i}.ARW"));
        junk(&p, i);
        set_mode(&p, 0o000);
    }
    // a folder that can be listed but not searched: its entries cannot be stat-ed
    junk(&photos.join("locked/L.ARW"), 9);
    set_mode(&photos.join("locked"), 0o444);
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    set_mode(&photos.join("locked"), 0o755);
    for i in 0..5 {
        set_mode(&photos.join(format!("IMG_{i}.ARW")), 0o644);
    }
    assert_eq!((r.listed, r.unreadable), (5, 1));
}

#[test]
fn s04_a12_a46_swap_key_replaces_pending_by_hash_and_keeps_one_of_equal_keys() {
    let (p, q) = (PathBuf::from("/p/a.ARW"), PathBuf::from("/p/b.ARW"));
    let h = "f".repeat(64);
    let pend = |x: &PathBuf| ItemKey::Pending(x.clone());
    assert_eq!(swap_key(&[pend(&p)], &p, &h), [ItemKey::Hash(h.clone())]);
    assert_eq!(
        swap_key(&[pend(&p), pend(&q)], &p, &h),
        [ItemKey::Hash(h.clone()), pend(&q)],
        "the other pending key stays"
    );
    // p and q both hash to h: after both swaps one key is left
    let once = swap_key(&[pend(&p), pend(&q)], &p, &h);
    assert_eq!(swap_key(&once, &q, &h), [ItemKey::Hash(h.clone())]);
    assert_eq!(
        swap_key(&[pend(&q), pend(&p), ItemKey::Hash(h.clone())], &p, &h),
        [pend(&q), ItemKey::Hash(h.clone())],
        "first occurrence kept, order kept"
    );
    assert_eq!(swap_key(&[], &p, &h), Vec::<ItemKey>::new());
}

/// Every row of `tables`, in key order, as text.
fn dump(db: &rusqlite::Connection, tables: &[&str]) -> String {
    let mut out = String::new();
    for t in tables {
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

#[test]
fn s04_a18_remove_folder_deletes_the_folder_rows_and_keeps_the_edits() {
    let (lib, photos) = fresh("a18");
    jpeg(&photos.join("a.jpg"), 8, 8, 1);
    jpeg(&photos.join("b.jpg"), 8, 8, 2);
    junk(&photos.join("DSC.ARW"), 3);
    jpeg(&photos.join("dsc.jpg"), 8, 8, 3);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    let h = hash_of(&lib, &photos.join("a.jpg"));
    lib.set_rating(&h, 4).unwrap();
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.3").unwrap();
    lib.commit(&h, &doc, Origin::Edit, None).unwrap();
    let db = db_of(&photos);
    let kept = ["photos", "state", "history"];
    let (kept_before, files_before) = (dump(&db, &kept), snapshot(&photos));
    assert_eq!(
        (
            count(&db, "pending_files"),
            count(&db, "pairs"),
            count(&db, "paths")
        ),
        (2, 1, 1)
    );
    assert_eq!(
        lib.remove_folder(id + 100).err().unwrap().code(),
        "E_ARG",
        "unknown id"
    );
    assert_eq!(count(&db, "folders"), 1, "nothing written");
    lib.remove_folder(id).unwrap();
    assert_eq!(
        (
            count(&db, "folders"),
            count(&db, "pending_files"),
            count(&db, "pairs"),
            count(&db, "paths")
        ),
        (0, 0, 0, 1)
    );
    let folder_ids: i64 = db
        .query_row("SELECT COUNT(folder_id) FROM paths", [], |r| r.get(0))
        .unwrap();
    assert_eq!(folder_ids, 0, "paths.folder_id is NULL");
    assert_eq!(dump(&db, &kept), kept_before, "photos, state, history");
    assert_eq!(snapshot(&photos), files_before, "files on disk");
    assert!(lib.query(&Query::default()).unwrap().is_empty());
    // added again and scanned: back, with the edit
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!(r.known, 1);
    let items = lib.query(&paired(false)).unwrap();
    let a = items.iter().find(|i| i.name == "a.jpg").unwrap();
    assert_eq!((a.rating, a.edited), (4, true));
}

#[test]
fn p1_export_counts_and_state() {
    let (lib, photos) = fresh("counts");
    let a = photos.join("a.jpg");
    jpeg(&a, 8, 8, 1);
    jpeg(&photos.join("b.jpg"), 8, 8, 2);
    lib.add_folder(&photos).unwrap();
    let ha = hash_of(&lib, &a);
    hash_of(&lib, &photos.join("b.jpg"));
    let counts = |l: &Library| {
        let c = l.export_counts().unwrap();
        (c.total, c.exported, c.left, c.changed)
    };
    assert_eq!(counts(&lib), (2, 0, 2, 0));
    assert_eq!(lib.export_state(&ha).unwrap(), ExportState::Left);
    let eh = lib.edit_hash(&ha).unwrap().unwrap();
    assert_eq!(eh.len(), 64);
    lib.mark_exported(&ha, Path::new("/out/a.jpg"), &eh)
        .unwrap();
    assert_eq!(counts(&lib), (2, 1, 1, 0));
    assert_eq!(lib.export_state(&ha).unwrap(), ExportState::Exported);
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.4").unwrap();
    lib.commit(&ha, &doc, Origin::Edit, None).unwrap();
    assert_eq!(counts(&lib), (2, 0, 1, 1));
    assert_ne!(lib.edit_hash(&ha).unwrap().unwrap(), eh);
    let query_states: Vec<ExportState> = lib
        .query(&Query::default())
        .unwrap()
        .iter()
        .map(|i| i.export_state)
        .collect();
    assert!(
        query_states.contains(&ExportState::Changed) && query_states.contains(&ExportState::Left)
    );
    // record_export fills the S08 columns; a writing row is not an export
    let meta = ExportMeta {
        format: rawflow_core::export::ExportFormat::Jpeg,
        width: 10,
        height: 8,
        quality: 90,
        bytes: 123,
        metadata: rawflow_core::export::MetadataMode::All,
        enlarge: None,
        format_v: 1,
        file_hash: "ab".repeat(32),
        state: ExportRowState::Writing,
        tmp: Some("/out/b.jpg.rawflow-tmp".to_string()),
        slot: None,
    };
    let new_eh = lib.edit_hash(&ha).unwrap().unwrap();
    lib.record_export(&ha, Path::new("/out/b.jpg"), &new_eh, meta.clone())
        .unwrap();
    assert_eq!(counts(&lib), (2, 0, 1, 1), "writing is not done");
    let rows = lib.export_rows().unwrap();
    let r = rows
        .iter()
        .find(|r| r.path == Path::new("/out/b.jpg"))
        .unwrap();
    assert_eq!(r.meta, meta);
    let done = ExportMeta {
        state: ExportRowState::Done,
        tmp: None,
        ..meta
    };
    lib.record_export(&ha, Path::new("/out/b.jpg"), &new_eh, done)
        .unwrap();
    assert_eq!(counts(&lib), (2, 1, 1, 0));
    lib.delete_export(&ha, Path::new("/out/b.jpg")).unwrap();
    assert_eq!(counts(&lib), (2, 0, 1, 1));
    assert_eq!(
        lib.export_state(&"0".repeat(64)).err().unwrap().code(),
        "E_PHOTO_UNKNOWN"
    );
}

#[test]
fn p1_edit_hash_is_none_while_preset_missing() {
    let (lib, photos) = fresh("nopreset");
    let a = photos.join("a.jpg");
    jpeg(&a, 8, 8, 1);
    lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    let doc = EditDoc {
        preset: Some("gone@1.0.0".to_string()),
        ..EditDoc::default()
    };
    lib.commit(&h, &doc, Origin::Preset, None).unwrap();
    assert_eq!(lib.edit_hash(&h).unwrap(), None);
    assert_eq!(lib.export_state(&h).unwrap(), ExportState::Left);
    lib.mark_exported(&h, Path::new("/out/a.jpg"), "x").unwrap();
    assert_eq!(lib.export_state(&h).unwrap(), ExportState::Changed);
    // a document with no preset has a defined hash
    let mut plain = EditDoc::default();
    plain.set("exposure_ev", "0.1").unwrap();
    lib.commit(&h, &plain, Origin::Edit, None).unwrap();
    assert!(lib.edit_hash(&h).unwrap().is_some());
}

#[test]
fn s04_a8_raw_sample_has_a_base_thumbnail_before_hashing() {
    let Some(dir) = common::samples_dir().unwrap() else {
        common::skip("samples", "RAWFLOW_SAMPLES not set");
        return;
    };
    let mut raws: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("arw")))
        .collect();
    raws.sort();
    let Some(src) = raws.first() else {
        common::skip("samples", "no ARW in the sample folder");
        return;
    };
    let (lib, photos) = fresh("rawsample");
    let a = photos.join(src.file_name().unwrap());
    std::fs::copy(src, &a).unwrap();
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.listed, r.new_pending), (1, 1));
    let pending = ItemKey::Pending(a.clone());
    let t = lib.thumbnail(&pending, ThumbKind::Base).unwrap();
    let (w, h) = image::image_dimensions(&t).unwrap();
    assert_eq!(w.max(h), 512);
    assert_eq!(hash_all(&lib, 10).hashed, 1);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items[0].kind, FileKind::Raw);
    assert!(
        items[0]
            .captured_at
            .as_deref()
            .is_some_and(|c| c.len() == 19 && c.contains('T')),
        "{:?}",
        items[0].captured_at
    );
    assert_eq!(
        lib.ensure_hashed(&a).unwrap(),
        match &items[0].key {
            ItemKey::Hash(h) => h.clone(),
            _ => panic!(),
        }
    );
}

#[test]
fn fix2_commit_that_changes_nothing_still_records_the_look() {
    let (lib, photos) = fresh("look-noop");
    let a = photos.join("a.jpg");
    jpeg(&a, 8, 8, 1);
    lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    let doc = match lib.state(&h).unwrap().document {
        StateDoc::Current(d) => d,
        other => panic!("{other:?}"),
    };
    let before = lib.state(&h).unwrap();
    assert_eq!(before.look_source, "default");
    // The decided look equals the current document: no entry, no revision, but source and reason.
    assert!(!lib.commit(&h, &doc, Origin::Auto, Some("why")).unwrap());
    let st = lib.state(&h).unwrap();
    assert_eq!(
        (st.look_source.as_str(), st.reason.as_deref(), st.rev_edit),
        ("auto", Some("why"), before.rev_edit)
    );
    assert_eq!(lib.history(&h).unwrap().len(), 0);
    // by hand likewise; a plain edit leaves both alone
    assert!(!lib.commit(&h, &doc, Origin::Preset, Some("mine")).unwrap());
    let st = lib.state(&h).unwrap();
    assert_eq!(
        (st.look_source.as_str(), st.reason.as_deref()),
        ("manual", Some("mine"))
    );
    assert!(!lib.commit(&h, &doc, Origin::Edit, None).unwrap());
    let st = lib.state(&h).unwrap();
    assert_eq!(
        (st.look_source.as_str(), st.reason.as_deref()),
        ("manual", Some("mine"))
    );
}

#[test]
fn fix2_set_flags_is_one_transaction() {
    let (lib, photos) = fresh("flags");
    let (a, b) = (photos.join("a.jpg"), photos.join("b.jpg"));
    jpeg(&a, 8, 8, 1);
    jpeg(&b, 8, 8, 2);
    lib.add_folder(&photos).unwrap();
    let (ha, hb) = (hash_of(&lib, &a), hash_of(&lib, &b));
    lib.set_flags(&[ha.clone(), hb.clone()], Flag::Reject)
        .unwrap();
    assert_eq!(lib.state(&ha).unwrap().flag, Flag::Reject);
    assert_eq!(lib.state(&hb).unwrap().rev_flag, 1);
    // an unknown hash in the list changes none of them
    let err = lib
        .set_flags(&[ha.clone(), "f".repeat(64)], Flag::Pick)
        .err()
        .unwrap();
    assert_eq!(err.code(), "E_PHOTO_UNKNOWN");
    assert_eq!(lib.state(&ha).unwrap().flag, Flag::Reject);
    lib.set_flags(&[ha.clone(), hb.clone()], Flag::Reject)
        .unwrap();
    assert_eq!(
        lib.state(&ha).unwrap().rev_flag,
        1,
        "same value writes nothing"
    );
}

#[test]
fn fix2_shoot_photos_without_a_migrated_shoot_is_e_arg() {
    let (lib, _) = fresh("shoot-none");
    assert_eq!(lib.shoot_photos(None).err().unwrap().code(), "E_ARG");
    assert_eq!(lib.shoot_photos(Some("x")).err().unwrap().code(), "E_ARG");
}
