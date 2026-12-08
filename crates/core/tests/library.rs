// SPDX-License-Identifier: GPL-3.0-or-later
//! v2 library (S01 §3.4–3.5, S04): folders, scan, hashing, query, thumbnails, state, export rows.
//! Every test has its own temp data dir, cache dir and photo folders; synthetic files are small JPEGs.

mod common;

use rawflow_core::edit::EditDoc;
use rawflow_core::library::*;
use std::cell::Cell;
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

#[test]
fn p1_library_is_send_sync() {
    fn ok<T: Send + Sync>() {}
    ok::<Library>();
}

#[test]
fn p1_open_creates_schema_and_keeps_device_id() {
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
fn p1_add_folder_missing_nested_same() {
    let (lib, photos) = fresh("addfolder");
    let id = lib.add_folder(&photos).unwrap();
    assert_eq!(lib.add_folder(&photos).unwrap(), id, "same path, same id");
    assert_eq!(
        lib.add_folder(&photos.join("")).unwrap(),
        id,
        "trailing slash"
    );
    std::fs::create_dir_all(photos.join("sub")).unwrap();
    assert_eq!(
        lib.add_folder(&photos.join("sub")).err().unwrap().code(),
        "E_FOLDER_NESTED"
    );
    let parent = photos.parent().unwrap();
    assert_eq!(
        lib.add_folder(parent).err().unwrap().code(),
        "E_FOLDER_NESTED"
    );
    let sibling = parent.join("photos-2");
    std::fs::create_dir_all(&sibling).unwrap();
    assert_ne!(
        lib.add_folder(&sibling).unwrap(),
        id,
        "a sibling with the same prefix is not nested"
    );
    let e = lib.add_folder(&parent.join("no-such-dir")).err().unwrap();
    assert_eq!(e.code(), "E_FOLDER_MISSING");
    assert_eq!(lib.folders().unwrap().len(), 2, "nothing written on error");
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

#[test]
fn p1_scan_missing_folder() {
    let (lib, photos) = fresh("offline");
    jpeg(&photos.join("a.jpg"), 8, 8, 1);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    hash_all(&lib, 10);
    let moved = photos.with_file_name("photos-away");
    std::fs::rename(&photos, &moved).unwrap();
    let e = lib
        .scan(id, false, &never, &AtomicBool::new(false))
        .err()
        .unwrap();
    assert_eq!(e.code(), "E_FOLDER_MISSING");
    assert!(lib.folders().unwrap()[0].offline);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].offline);
    std::fs::rename(&moved, &photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!(r.known, 1);
    assert!(!lib.query(&Query::default()).unwrap()[0].offline);
}

#[test]
fn p1_pairs_hidden_unless_shown() {
    let (lib, photos) = fresh("pairs");
    std::fs::write(photos.join("DSC1.ARW"), b"not a raw 1").unwrap();
    jpeg(&photos.join("dsc1.jpg"), 8, 8, 1);
    jpeg(&photos.join("solo.jpg"), 8, 8, 2);
    let id = lib.add_folder(&photos).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!(
        (r.listed, r.pending),
        (3, 2),
        "the paired JPEG gets no pending row"
    );
    let q = Query::default();
    assert_eq!(names(&lib.query(&q).unwrap()), ["DSC1.ARW", "solo.jpg"]);
    let r = scan(&lib, id, true);
    assert_eq!(r.pending, 3);
    assert_eq!(
        names(&lib.query(&q).unwrap()),
        ["DSC1.ARW", "solo.jpg"],
        "hidden again at query time"
    );
    let shown = Query {
        show_paired_jpegs: true,
        ..Query::default()
    };
    assert_eq!(lib.query(&shown).unwrap().len(), 3);
    let jpegs = Query {
        show_paired_jpegs: true,
        filter: Filter {
            kinds: Some(vec![FileKind::Jpeg]),
            ..Filter::default()
        },
        ..Query::default()
    };
    assert_eq!(lib.query(&jpegs).unwrap().len(), 2);
}

#[test]
fn p1_hash_pending_moves_rows_and_calls_back() {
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
    let r = lib
        .hash_pending(
            2,
            &visible,
            &|p, h| {
                calls.set(calls.get() + 1);
                seen.borrow_mut().push((p.to_path_buf(), h.clone()));
            },
            &never,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!((r.hashed, calls.get(), r.failed.len()), (2, 2, 0));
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
fn p1_hash_pending_unreadable_file_fails_and_stays() {
    use std::os::unix::fs::PermissionsExt;
    let (lib, photos) = fresh("unreadable");
    jpeg(&photos.join("bad.jpg"), 8, 8, 1);
    jpeg(&photos.join("good.jpg"), 8, 8, 2);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    std::fs::set_permissions(
        photos.join("bad.jpg"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();
    let r = hash_all(&lib, 10);
    std::fs::set_permissions(
        photos.join("bad.jpg"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    assert_eq!(r.hashed, 1);
    assert_eq!(
        r.failed,
        vec![(photos.join("bad.jpg"), "E_FILE_UNREADABLE".to_string())]
    );
    assert_eq!(lib.folders().unwrap()[0].pending, 1, "the row stays");
    assert_eq!(hash_all(&lib, 10).hashed, 1, "and hashes once readable");
}

#[test]
fn p1_zero_byte_raw_hashes_with_default_meta() {
    let (lib, photos) = fresh("zero");
    std::fs::write(photos.join("bad.ARW"), b"").unwrap();
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    assert_eq!(hash_all(&lib, 10).hashed, 1);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(
        (items[0].kind, items[0].captured_at.clone()),
        (FileKind::Raw, None)
    );
    assert!(matches!(items[0].key, ItemKey::Hash(_)));
    let e = lib.thumbnail(&items[0].key, ThumbKind::Base).err().unwrap();
    assert_eq!(e.code(), "E_FILE_UNREADABLE");
    assert_eq!(lib.folders().unwrap()[0].photos, 1, "the row stays");
}

#[test]
fn p1_ensure_hashed_does_not_reread_unchanged_file() {
    let (lib, photos) = fresh("ensure");
    let a = photos.join("a.jpg");
    jpeg(&a, 16, 16, 1);
    let id = lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    assert_eq!(h.len(), 64);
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
fn p1_equal_bytes_are_one_photo() {
    let (lib, photos) = fresh("dupe");
    jpeg(&photos.join("a.jpg"), 16, 16, 1);
    std::fs::copy(photos.join("a.jpg"), photos.join("b.jpg")).unwrap();
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    assert_eq!(hash_all(&lib, 10).hashed, 2);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 1);
    let ItemKey::Hash(h) = &items[0].key else {
        panic!("hashed")
    };
    assert_eq!(lib.state(h).unwrap().paths.len(), 2);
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
fn p1_pending_photos_sort_after_known_times() {
    let (lib, photos) = fresh("pendsort");
    jpeg(&photos.join("z.jpg"), 8, 8, 1);
    jpeg(&photos.join("a.jpg"), 8, 8, 2);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    hash_of(&lib, &photos.join("z.jpg"));
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(names(&items), ["z.jpg", "a.jpg"]);
    assert!(matches!(items[1].key, ItemKey::Pending(_)));
    let p = &items[1];
    assert_eq!(
        (p.rating, p.flag, p.edited, p.export_state),
        (0, Flag::None, false, ExportState::Left)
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
    let newer = r#"{"v":3,"ops":[{"future":{}}]}"#;
    db.execute("UPDATE state SET doc_json=?2 WHERE hash=?1", [&h, newer])
        .unwrap();
    assert!(matches!(
        lib.state(&h).unwrap().document,
        StateDoc::Newer { v: 3, .. }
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
fn p1_moved_file_keeps_edits() {
    let (lib, photos) = fresh("moved");
    let a = photos.join("a.jpg");
    jpeg(&a, 8, 8, 1);
    let id = lib.add_folder(&photos).unwrap();
    let h = hash_of(&lib, &a);
    lib.set_rating(&h, 4).unwrap();
    std::fs::create_dir_all(photos.join("new")).unwrap();
    std::fs::rename(&a, photos.join("new/a2.jpg")).unwrap();
    let r = scan(&lib, id, false);
    assert_eq!((r.vanished, r.new_pending), (1, 1));
    hash_all(&lib, 10);
    let items = lib.query(&Query::default()).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!((items[0].rating, items[0].name.as_str()), (4, "a2.jpg"));
}

#[test]
fn p1_thumbnail_is_512_cached_and_regenerated() {
    let (lib, photos) = fresh("thumb");
    let a = photos.join("a.jpg");
    jpeg(&a, 1000, 600, 1);
    let id = lib.add_folder(&photos).unwrap();
    scan(&lib, id, false);
    let pending = ItemKey::Pending(a.clone());
    let t = lib.thumbnail(&pending, ThumbKind::Base).unwrap();
    let cache = photos.parent().unwrap().join("cache/thumbs");
    assert!(t.starts_with(&cache), "{t:?}");
    let (w, h) = image::image_dimensions(&t).unwrap();
    assert_eq!((w, h.abs_diff(307) <= 1), (512, true));
    assert_eq!(
        lib.thumbnail(&pending, ThumbKind::Edited).unwrap(),
        t,
        "edited is the base for now"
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
    assert_ne!(lib.thumbnail(&pending, ThumbKind::Base).unwrap(), t);
    // by hash
    let h = hash_of(&lib, &a);
    let th = lib.thumbnail(&ItemKey::Hash(h), ThumbKind::Base).unwrap();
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
fn p1_sample_raw_scan_hash_thumbnail() {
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
