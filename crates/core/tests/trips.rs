// SPDX-License-Identifier: GPL-3.0-or-later
//! S13 trips (A2–A6) on fake cards in a temp folder: capture days come from file mtimes (the
//! fake ARWs have no EXIF). Data, cache and photo dirs point into the temp folder; rclone runs
//! only against a plain local folder with an empty RCLONE_CONFIG. Nothing real is touched.

mod common;

use rawflow_core::backup::{self, Dest, Opts};
use rawflow_core::index::Index;
use rawflow_core::library::{FileState, Flag, Library, Progress};
use rawflow_core::trips::{self, TripError, TripSel};
use rawflow_core::{cull, freecard, shoot};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static ENV: Mutex<()> = Mutex::new(());

struct Env {
    root: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

fn env(name: &str) -> Env {
    let guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!("rawflow-trips-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // our own temp dir from an earlier run
    std::fs::create_dir_all(&root).unwrap();
    common::remove_at_end(&root);
    std::fs::write(root.join("empty.conf"), b"").unwrap();
    // SAFETY: every test in this binary holds ENV while it touches the environment.
    unsafe {
        std::env::set_var("RCLONE_CONFIG", root.join("empty.conf"));
        std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
        std::env::set_var("RAWFLOW_CACHE_DIR", root.join("cache"));
        std::env::set_var("RAWFLOW_PHOTO_DIR", root.join("photos"));
        std::env::set_var(
            "RAWFLOW_PRESETS_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"),
        );
        std::env::remove_var("RAWFLOW_RCLONE");
    }
    assert!(shoot::data_dir().starts_with(&root));
    assert!(trips::default_root().starts_with(&root));
    assert!(shoot::default_export_dir("x").starts_with(root.join("photos/Exports")));
    Env {
        root,
        _guard: guard,
    }
}

/// Write `bytes` at `p` with an mtime at noon UTC of `day` (`YYYY-MM-DD`).
fn put(p: &Path, bytes: &[u8], day: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
    let secs = trips::day_number(day).unwrap() * 86_400 + 43_200;
    let t = UNIX_EPOCH + Duration::from_secs(secs as u64);
    std::fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

/// Three trips: 09-01..09-03 (3 photos, one with a JPG), 09-10 (1 photo, 1 video), 09-20 (1 photo).
fn card(root: &Path) -> PathBuf {
    let c = root.join("card");
    let d = c.join("DCIM/100MSDCF");
    put(&d.join("DSC00001.ARW"), b"raw-one", "2026-09-01");
    put(&d.join("DSC00001.JPG"), b"jpg-one", "2026-09-01");
    put(&d.join("DSC00002.ARW"), b"raw-two-longer", "2026-09-01");
    put(&d.join("DSC00003.ARW"), b"raw-three-longest", "2026-09-03");
    put(&d.join("DSC00004.ARW"), b"raw-four", "2026-09-10");
    put(
        &c.join("PRIVATE/M4ROOT/CLIP/C0001.MP4"),
        b"video-bytes",
        "2026-09-10",
    );
    put(&d.join("DSC00005.ARW"), b"raw-five-five", "2026-09-20");
    put(&c.join("NOTE.TXT"), b"not tracked", "2026-09-20");
    c
}

fn sel(name: &str, start: &str, end: &str) -> TripSel {
    TripSel {
        name: name.into(),
        start: start.into(),
        end: end.into(),
    }
}

fn import(src: &Path, root: &Path, sels: &[TripSel]) -> trips::TripsReport {
    trips::import(src, root, sels, &|_| {}, &AtomicBool::new(false)).unwrap()
}

/// Every file under `dir` with size and mtime (empty when `dir` does not exist).
fn snapshot(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let m = e.metadata().unwrap();
            if m.is_dir() {
                stack.push(e.path());
            } else {
                out.push((e.path(), m.len(), m.modified().unwrap()));
            }
        }
    }
    out.sort();
    out
}

fn names_in(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn ix(name: &str) -> Index {
    Index::open(&shoot::index_path(name)).unwrap()
}

fn code<T: std::fmt::Debug>(r: Result<T, TripError>) -> &'static str {
    r.unwrap_err().code()
}

#[test]
fn s13_a2_plan_is_read_only_and_counts_already_imported_under_any_shoot() {
    let e = env("a2");
    let c = card(&e.root);
    let all_dirs = |e: &Env| {
        (
            snapshot(&e.root.join("data")),
            snapshot(&e.root.join("cache")),
            snapshot(&e.root.join("photos")),
            snapshot(&c),
        )
    };
    let before = all_dirs(&e);
    let p = trips::plan(&c).unwrap();
    assert_eq!(all_dirs(&e), before, "plan wrote something");
    assert!(!e.root.join("data").exists() && !e.root.join("photos").exists());
    assert_eq!(p.default_root, e.root.join("photos"));
    let rows: Vec<_> = p
        .trips
        .iter()
        .map(|t| {
            (
                t.name.as_str(),
                t.start.as_str(),
                t.end.as_str(),
                t.photos,
                t.videos,
                t.bytes,
                t.already,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "2026-09-01 to 09-03",
                "2026-09-01",
                "2026-09-03",
                3,
                0,
                7 + 7 + 14 + 17,
                0
            ),
            ("2026-09-10", "2026-09-10", "2026-09-10", 1, 1, 8 + 11, 0),
            ("2026-09-20", "2026-09-20", "2026-09-20", 1, 0, 13, 0),
        ]
    );
    assert!(p.trips.iter().all(|t| t.joins.is_none()));

    // DSC00005 imported earlier by v1 into an old shoot (same name and size, other folder);
    // the first trip imported under a place name.
    let other = e.root.join("other-card");
    put(&other.join("DSC00005.ARW"), b"raw-five-five", "2026-09-20");
    shoot::import(&other, "old-shoot").unwrap();
    import(
        &c,
        &e.root.join("photos"),
        &[sel("Lisbon", "2026-09-01", "2026-09-03")],
    );

    let before = all_dirs(&e);
    let p = trips::plan(&c).unwrap();
    assert_eq!(
        all_dirs(&e),
        before,
        "plan wrote something (indexes exist now)"
    );
    // only the files not imported yet make trips; the rest are counted at the top
    let rows: Vec<_> = p
        .trips
        .iter()
        .map(|t| (t.name.as_str(), t.photos, t.videos, t.already))
        .collect();
    assert_eq!(rows, [("2026-09-10", 1, 1, 0)]);
    assert_eq!(p.already, 4);
}

/// Finding 7: a card that is part imported still joins the trip it continues.
#[test]
fn s13_a2_plan_of_a_part_imported_card_joins_the_trip_it_continues() {
    let e = env("a2-part");
    let c = e.root.join("card");
    put(&c.join("DCIM/DSC00001.ARW"), b"raw-one", "2026-09-01");
    put(&c.join("DCIM/DSC00002.ARW"), b"raw-two-x", "2026-09-02");
    import(
        &c,
        &e.root.join("photos"),
        &[sel("Lisbon", "2026-09-01", "2026-09-02")],
    );
    put(&c.join("DCIM/DSC00003.ARW"), b"raw-three", "2026-09-03");
    put(&c.join("DCIM/DSC00004.ARW"), b"raw-four-x", "2026-09-04");
    let p = trips::plan(&c).unwrap();
    let rows: Vec<_> = p
        .trips
        .iter()
        .map(|t| {
            (
                t.name.as_str(),
                t.joins.as_deref(),
                t.start.as_str(),
                t.end.as_str(),
                t.photos,
                t.already,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [("Lisbon", Some("Lisbon"), "2026-09-03", "2026-09-04", 2, 0)]
    );
    assert_eq!(p.already, 2);
}

#[test]
fn s13_a3_import_two_trips_skip_one_join_by_name_and_reimport_copies_nothing() {
    let e = env("a3");
    let c = card(&e.root);
    let root = e.root.join("photos");
    let r = import(
        &c,
        &root,
        &[
            sel("Lisbon", "2026-09-01", "2026-09-01"),
            sel("2026-09-20", "2026-09-20", "2026-09-20"),
            // "merge with next" is a wider range under one name; two selections, one trip
            sel("Lisbon", "2026-09-02", "2026-09-03"),
        ],
    );
    assert!(!r.cancelled);
    let got: Vec<_> = r
        .trips
        .iter()
        .map(|t| (t.name.as_str(), t.report.imported, t.complete))
        .collect();
    assert_eq!(got, [("Lisbon", 3, true), ("2026-09-20", 1, true)]);
    assert_eq!(r.trips[0].dir, root.join("Lisbon"));
    assert_eq!(
        names_in(&root.join("Lisbon")),
        [
            "DSC00001.ARW",
            "DSC00001.JPG",
            "DSC00002.ARW",
            "DSC00003.ARW"
        ]
        .map(String::from)
        .into()
    );
    assert_eq!(
        names_in(&root.join("2026-09-20")),
        ["DSC00005.ARW".to_string()].into()
    );
    assert_eq!(names_in(&root).len(), 2, "the skipped trip made no folder");
    assert!(!shoot::index_path("2026-09-10").exists());
    let l = ix("Lisbon");
    assert_eq!(
        l.meta("dir").unwrap(),
        Some(root.join("Lisbon").display().to_string())
    );
    assert_eq!(l.meta("last_day").unwrap().as_deref(), Some("2026-09-03"));
    assert!(
        l.videos().unwrap().is_empty(),
        "the skipped trip's video is not in Lisbon"
    );
    assert!(l
        .all()
        .unwrap()
        .iter()
        .all(|p| Path::new(&p.cache_path).starts_with(root.join("Lisbon"))));

    // A second card: a photo two days after Lisbon's last day joins Lisbon by name, and goes
    // to Lisbon's folder whatever root is given.
    let c2 = e.root.join("card2");
    put(&c2.join("DCIM/DSC00100.ARW"), b"raw-hundred", "2026-09-05");
    let p = trips::plan(&c2).unwrap();
    assert_eq!(p.trips.len(), 1);
    assert_eq!(p.trips[0].joins.as_deref(), Some("Lisbon"));
    assert_eq!(p.trips[0].name, "Lisbon");
    let r = import(
        &c2,
        &e.root.join("elsewhere"),
        &[sel("Lisbon", "2026-09-05", "2026-09-05")],
    );
    assert_eq!(r.trips[0].report.imported, 1);
    assert!(root.join("Lisbon/DSC00100.ARW").exists());
    assert!(!e.root.join("elsewhere").exists());
    assert_eq!(
        ix("Lisbon").meta("last_day").unwrap().as_deref(),
        Some("2026-09-05")
    );

    // Re-import of the first card: nothing copied, whatever trip names are chosen now.
    let before = snapshot(&root);
    let r = import(
        &c,
        &root,
        &[
            sel("Lisbon", "2026-09-01", "2026-09-03"),
            sel("2026-09-20", "2026-09-20", "2026-09-20"),
        ],
    );
    assert!(r
        .trips
        .iter()
        .all(|t| t.report.imported == 0 && t.report.bytes_copied == 0));
    assert_eq!(
        r.trips
            .iter()
            .map(|t| t.report.already_imported)
            .sum::<u64>(),
        4
    );
    let r = import(&c, &root, &[sel("Renamed", "2026-09-01", "2026-09-03")]);
    assert_eq!(
        (
            r.trips[0].report.imported,
            r.trips[0].report.already_imported
        ),
        (0, 3)
    );
    assert!(r.trips[0].complete);
    assert!(
        !root.join("Renamed").exists() && !shoot::index_path("Renamed").exists(),
        "a trip with nothing to copy makes no shoot"
    );
    assert_eq!(
        snapshot(&root)
            .into_iter()
            .filter(|(p, ..)| !p.starts_with(root.join("Renamed")))
            .collect::<Vec<_>>(),
        before
    );

    // Refusals: a bad name, a new name onto a folder that is not a trip, a bad date.
    std::fs::create_dir_all(root.join("Mine")).unwrap();
    let go = |s: TripSel| trips::import(&c, &root, &[s], &|_| {}, &AtomicBool::new(false));
    assert_eq!(
        code(go(sel("Mine", "2026-09-10", "2026-09-10"))),
        "E_TRIP_EXISTS"
    );
    assert_eq!(
        code(go(sel("../x", "2026-09-10", "2026-09-10"))),
        "E_IPC_ARG"
    );
    assert_eq!(code(go(sel("", "2026-09-10", "2026-09-10"))), "E_IPC_ARG");
    assert_eq!(code(go(sel("x", "2026-09-31", "2026-10-01"))), "E_IPC_ARG");
    assert_eq!(code(go(sel("x", "2026-09-11", "2026-09-10"))), "E_IPC_ARG");
    assert!(!shoot::index_path("Mine").exists() && !shoot::index_path("x").exists());
}

#[test]
fn s13_a3_import_progress_runs_once_over_all_trips_and_cancel_reports_incomplete_trips() {
    let e = env("a3-progress");
    let c = card(&e.root);
    let root = e.root.join("photos");
    let log = Mutex::new(Vec::<(u64, u64)>::new());
    let sels = [
        sel("A", "2026-09-01", "2026-09-03"),
        sel("B", "2026-09-20", "2026-09-20"),
    ];
    trips::import(
        &c,
        &root,
        &sels,
        &|p: Progress| log.lock().unwrap().push((p.done, p.total)),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(log.into_inner().unwrap(), [(1, 4), (2, 4), (3, 4), (4, 4)]);
    drop(e);

    let e2 = env("a3-cancel");
    let c = card(&e2.root);
    let root = e2.root.join("photos");
    let cancel = AtomicBool::new(false);
    let r = trips::import(
        &c,
        &root,
        &sels,
        &|p| {
            if p.done >= 1 {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
        &cancel,
    )
    .unwrap();
    assert!(r.cancelled);
    let got: Vec<_> = r
        .trips
        .iter()
        .map(|t| (t.name.as_str(), t.complete))
        .collect();
    assert_eq!(got, [("A", false), ("B", false)]);
    assert_eq!(r.trips[0].report.imported, 1);
    // a re-run finishes
    let r = import(&c, &root, &sels);
    assert!(r.trips.iter().all(|t| t.complete));
    assert_eq!(names_in(&root.join("A")).len(), 4);
}

/// Lisbon (09-01..09-03) and 2026-09-20 from `card`, the library showing both folders.
fn two_trips(e: &Env) -> (PathBuf, PathBuf, Library) {
    let c = card(&e.root);
    let root = e.root.join("photos");
    import(
        &c,
        &root,
        &[
            sel("Lisbon", "2026-09-01", "2026-09-03"),
            sel("2026-09-20", "2026-09-20", "2026-09-20"),
        ],
    );
    let lib = Library::open_default().unwrap();
    for t in ["Lisbon", "2026-09-20"] {
        let id = lib.add_folder(&root.join(t)).unwrap();
        lib.scan(id, false, &|_| {}, &AtomicBool::new(false))
            .unwrap();
    }
    (c, root, lib)
}

#[test]
fn s13_a4_rename_moves_folder_and_index_keeps_edits_and_backups_refuses_taken_names() {
    let e = env("a4");
    let (_c, root, lib) = two_trips(&e);
    let h = lib
        .ensure_hashed(&root.join("Lisbon/DSC00002.ARW"))
        .unwrap();
    lib.set_flag(&h, Flag::Reject).unwrap();
    lib.set_rating(&h, 4).unwrap();
    {
        let l = ix("Lisbon");
        let src = l.get("DSC00002").unwrap().unwrap().src_path;
        l.set_backup(
            &src,
            "remote:",
            "remote:Lisbon/DSC00002.ARW",
            "verified",
            Some("rclone check"),
        )
        .unwrap();
        freecard::plan(&l, "Lisbon", false).unwrap();
    }
    let backups_before = ix("Lisbon").backups().unwrap();
    let plan_files = || {
        std::fs::read_dir(freecard::plans_dir())
            .map(|rd| rd.count())
            .unwrap_or(0)
    };
    assert_eq!(plan_files(), 1);

    // refusals change nothing
    let before = (snapshot(&root), snapshot(&shoot::data_dir()));
    assert_eq!(
        code(trips::rename(&lib, "Lisbon", "2026-09-20")),
        "E_TRIP_EXISTS"
    );
    std::fs::create_dir_all(root.join("Taken")).unwrap();
    assert_eq!(
        code(trips::rename(&lib, "Lisbon", "Taken")),
        "E_TRIP_EXISTS"
    );
    std::fs::remove_dir(root.join("Taken")).unwrap();
    assert_eq!(code(trips::rename(&lib, "Nope", "X")), "E_TRIP_UNKNOWN");
    assert_eq!(code(trips::rename(&lib, "Lisbon", "a/b")), "E_IPC_ARG");
    assert_eq!((snapshot(&root), snapshot(&shoot::data_dir())), before);

    let t = trips::rename(&lib, "Lisbon", "Porto").unwrap();
    assert_eq!(t.name, "Porto");
    assert_eq!(t.dir, root.join("Porto"));
    assert!(!root.join("Lisbon").exists());
    assert_eq!(names_in(&root.join("Porto")).len(), 4);
    assert!(!shoot::index_path("Lisbon").exists() && shoot::index_path("Porto").exists());
    let p = ix("Porto");
    assert_eq!(
        p.meta("dir").unwrap(),
        Some(root.join("Porto").display().to_string())
    );
    assert!(p
        .all()
        .unwrap()
        .iter()
        .all(|x| Path::new(&x.cache_path).starts_with(root.join("Porto"))
            && Path::new(&x.cache_path).exists()));
    assert_eq!(p.backups().unwrap().len(), backups_before.len());
    for (a, b) in p.backups().unwrap().iter().zip(&backups_before) {
        assert_eq!(
            (
                &a.card_path,
                &a.remote,
                &a.remote_path,
                &a.state,
                &a.verified_at
            ),
            (
                &b.card_path,
                &b.remote,
                &b.remote_path,
                &b.state,
                &b.verified_at
            )
        );
    }
    assert_eq!(plan_files(), 0, "Lisbon's saved free-card plan is gone");
    // library: the old folder is gone, the new one is a folder, edits survive by hash
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap();
    let folders: Vec<PathBuf> = lib.folders().unwrap().into_iter().map(|f| f.path).collect();
    assert!(folders.contains(&canon(&root.join("Porto"))));
    assert_eq!(folders.len(), 2);
    assert!(t.folder.is_some());
    assert_eq!(
        lib.ensure_hashed(&root.join("Porto/DSC00002.ARW")).unwrap(),
        h
    );
    let s = lib.state(&h).unwrap();
    assert_eq!((s.flag, s.rating), (Flag::Reject, 4));
    let list = trips::list(&lib).unwrap();
    let names: Vec<_> = list
        .iter()
        .map(|t| (t.name.as_str(), t.folder.is_some()))
        .collect();
    assert_eq!(names, [("2026-09-20", true), ("Porto", true)]);
}

#[cfg(feature = "failpoints")]
#[test]
fn s13_a4_rename_failing_after_the_folder_move_puts_everything_back() {
    use rawflow_core::failpoint::{self, Action};
    let _fp = failpoint::Guard::new();
    let e = env("a4-fp");
    let (_c, root, lib) = two_trips(&e);
    let before = (snapshot(&root), names_in(&shoot::data_dir()));
    let cache_before: Vec<String> = ix("Lisbon")
        .all()
        .unwrap()
        .into_iter()
        .map(|p| p.cache_path)
        .collect();
    failpoint::set("trips.rename.after_index", Action::Error);
    assert_eq!(code(trips::rename(&lib, "Lisbon", "Porto")), "E_V1");
    failpoint::clear();
    assert_eq!(snapshot(&root).len(), before.0.len());
    assert!(root.join("Lisbon").is_dir() && !root.join("Porto").exists());
    assert!(shoot::index_path("Lisbon").exists() && !shoot::index_path("Porto").exists());
    let cache_now: Vec<String> = ix("Lisbon")
        .all()
        .unwrap()
        .into_iter()
        .map(|p| p.cache_path)
        .collect();
    assert_eq!(cache_now, cache_before);
    trips::rename(&lib, "Lisbon", "Porto").unwrap();
    assert!(root.join("Porto").is_dir());
}

#[test]
fn s13_a5_merge_plan_refuses_shared_names_and_apply_moves_everything() {
    let e = env("a5");
    let (_c, root, lib) = two_trips(&e);
    // a third trip from another card holding another DSC00001 (other content)
    let c3 = e.root.join("card3");
    put(
        &c3.join("DCIM/DSC00001.ARW"),
        b"another-one-other-size",
        "2026-10-10",
    );
    put(&c3.join("DCIM/DSC00200.ARW"), b"raw-200", "2026-10-10");
    import(&c3, &root, &[sel("Dup", "2026-10-10", "2026-10-10")]);
    let before = (snapshot(&root), snapshot(&shoot::data_dir()));
    match trips::merge_plan("Dup", "Lisbon") {
        Err(TripError::Collision { names }) => {
            assert!(names.contains(&"DSC00001".to_string()), "{names:?}");
            assert!(names.contains(&"DSC00001.ARW".to_string()), "{names:?}");
            assert!(!names.iter().any(|n| n.contains("DSC00200")), "{names:?}");
        }
        other => panic!("expected a collision, got {other:?}"),
    }
    assert_eq!(
        code(trips::merge_apply(&lib, "Dup", "Lisbon")),
        "E_TRIP_COLLISION"
    );
    assert_eq!(
        (snapshot(&root), snapshot(&shoot::data_dir())),
        before,
        "a refused merge changed something"
    );
    assert_eq!(code(trips::merge_plan("Nope", "Lisbon")), "E_TRIP_UNKNOWN");
    assert_eq!(code(trips::merge_plan("Lisbon", "Lisbon")), "E_IPC_ARG");

    {
        let s = ix("2026-09-20");
        let src = s.get("DSC00005").unwrap().unwrap().src_path;
        s.set_backup(
            &src,
            "remote:",
            "remote:2026-09-20/DSC00005.ARW",
            "verified",
            Some("rclone check"),
        )
        .unwrap();
    }
    let p = trips::merge_plan("2026-09-20", "Lisbon").unwrap();
    assert_eq!(
        (p.files.clone(), p.photos, p.resume),
        (vec!["DSC00005.ARW".to_string()], 1, false)
    );
    let h = lib
        .ensure_hashed(&root.join("2026-09-20/DSC00005.ARW"))
        .unwrap();
    lib.set_rating(&h, 5).unwrap();
    let r = trips::merge_apply(&lib, "2026-09-20", "Lisbon").unwrap();
    assert_eq!((r.moved, r.photos), (1, 1));
    assert!(!root.join("2026-09-20").exists());
    assert!(!shoot::index_path("2026-09-20").exists());
    assert_eq!(names_in(&root.join("Lisbon")).len(), 5);
    let l = ix("Lisbon");
    let moved = l.get("DSC00005").unwrap().unwrap();
    assert_eq!(
        Path::new(&moved.cache_path),
        root.join("Lisbon/DSC00005.ARW")
    );
    let b = l.backups().unwrap();
    assert_eq!(b.len(), 1);
    assert_eq!(
        (b[0].remote_path.as_str(), b[0].state.as_str()),
        ("remote:2026-09-20/DSC00005.ARW", "verified")
    );
    assert_eq!(l.meta("last_day").unwrap().as_deref(), Some("2026-09-20"));
    assert_eq!(
        lib.ensure_hashed(&root.join("Lisbon/DSC00005.ARW"))
            .unwrap(),
        h
    );
    assert_eq!(lib.state(&h).unwrap().rating, 5);
    let list = trips::list(&lib).unwrap();
    assert_eq!(
        list.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["Dup", "Lisbon"]
    );
    assert!(list
        .iter()
        .find(|t| t.name == "Dup")
        .unwrap()
        .folder
        .is_none());
}

/// Videos have no id, so two clips from cards mounted at one path show only by their card path.
#[test]
fn s13_a5_merge_refuses_two_clips_with_one_card_path() {
    let e = env("a5-clips");
    let (c, root) = (e.root.join("card"), e.root.join("photos"));
    for (trip, photo, clip, day) in [
        ("X", "DSC1.ARW", "clip of x", "2026-09-01"),
        ("Y", "DSC2.ARW", "the clip of y", "2026-10-01"),
    ] {
        put(&c.join("DCIM").join(photo), photo.as_bytes(), day);
        put(&c.join("CLIP/C0001.MP4"), clip.as_bytes(), day);
        import(&c, &root, &[sel(trip, day, day)]);
        assert_eq!(ix(trip).videos().unwrap().len(), 1);
    }
    match trips::merge_plan("Y", "X") {
        Err(TripError::Collision { names }) => assert_eq!(names, ["C0001.MP4"]),
        other => panic!("expected a collision, got {other:?}"),
    }
}

/// A merge stopped while files were moving has the video in both indexes; a backup since then gave one of them its hash.
#[test]
fn s13_a5_merge_goes_on_after_a_backup_hashed_the_clip_in_one_trip() {
    for hashed in ["Y", "X"] {
        let e = env(&format!("a5-hashed-{hashed}"));
        let (c, root) = (e.root.join("card"), e.root.join("photos"));
        put(&c.join("DCIM/DSC1.ARW"), b"one", "2026-09-01");
        put(&c.join("DCIM/DSC2.ARW"), b"two!", "2026-10-01");
        put(&c.join("CLIP/C0001.MP4"), b"the clip", "2026-10-01");
        let trips = [
            sel("X", "2026-09-01", "2026-09-01"),
            sel("Y", "2026-10-01", "2026-10-01"),
        ];
        import(&c, &root, &trips);
        // what `merge_apply` had done when it stopped
        ix("Y").set_meta("merge_into", "X").unwrap();
        let dir = |t: &str| format!("{}/", root.join(t).display());
        ix("X")
            .copy_rows_from(&shoot::index_path("Y"), &dir("Y"), &dir("X"))
            .unwrap();
        let (clip, size, none) = ix("X").videos().unwrap().remove(0);
        assert_eq!(none, None);
        ix(hashed).set_video_hash(&clip, "h1").unwrap();
        assert!(trips::merge_plan("Y", "X").unwrap().resume);
        // two known hashes that differ are still two clips
        let other = if hashed == "Y" { "X" } else { "Y" };
        ix(other).set_video_hash(&clip, "h2").unwrap();
        assert_eq!(code(trips::merge_plan("Y", "X")), "E_TRIP_COLLISION");
        ix(other).add_video(&clip, size + 1).unwrap(); // clears the hash
        assert_eq!(code(trips::merge_plan("Y", "X")), "E_TRIP_COLLISION");
        ix(other).add_video(&clip, size).unwrap();

        let lib = Library::open_default().unwrap();
        trips::merge_apply(&lib, "Y", "X").unwrap();
        assert!(!shoot::index_path("Y").exists());
        let videos = ix("X").videos().unwrap();
        assert_eq!(videos, [(clip, size, Some("h1".to_string()))]);
    }
}

/// The cull measures RAWs only, so a trip without one is not held at that step.
#[test]
fn s13_a8_a_trip_without_raws_goes_on_to_edit() {
    let e = env("a8-jpeg");
    let (c, root) = (e.root.join("card"), e.root.join("photos"));
    put(&c.join("DCIM/IMG_1.JPG"), b"lone", "2026-09-01");
    import(&c, &root, &[sel("Phone", "2026-09-01", "2026-09-01")]);
    let lib = Library::open_default().unwrap();
    let s = trips::status(&lib, Some("Phone"), None).unwrap();
    assert_eq!((s.photos, s.culled), (1, true));
    assert_eq!(s.next, trips::TripStep::Edit);
}

#[cfg(feature = "failpoints")]
#[test]
fn s13_a5_merge_stopped_part_way_then_rerun_finishes_with_no_file_lost() {
    use rawflow_core::failpoint::{self, Action};
    let _fp = failpoint::Guard::new();
    let e = env("a5-fp");
    let (_c, root, lib) = two_trips(&e);
    let all: BTreeSet<String> = names_in(&root.join("Lisbon"))
        .union(&names_in(&root.join("2026-09-20")))
        .cloned()
        .collect();
    failpoint::set("trips.merge.mid", Action::Error);
    assert_eq!(
        code(trips::merge_apply(&lib, "Lisbon", "2026-09-20")),
        "E_V1"
    );
    failpoint::clear();
    let (a, b) = (
        names_in(&root.join("Lisbon")),
        names_in(&root.join("2026-09-20")),
    );
    assert!(a.is_disjoint(&b), "a file is in both folders");
    assert_eq!(
        a.union(&b).cloned().collect::<BTreeSet<_>>(),
        all,
        "a file was lost"
    );
    assert_eq!(a.len(), 3, "one file moved before the stop");
    // both indexes readable; the plan says this is a resume, not a collision
    assert_eq!(ix("Lisbon").all().unwrap().len(), 3);
    assert_eq!(ix("2026-09-20").all().unwrap().len(), 4);
    assert!(trips::merge_plan("Lisbon", "2026-09-20").unwrap().resume);
    assert_eq!(code(trips::merge_plan("Lisbon", "Other")), "E_TRIP_UNKNOWN");

    let r = trips::merge_apply(&lib, "Lisbon", "2026-09-20").unwrap();
    assert_eq!(r.moved, 3);
    assert!(!root.join("Lisbon").exists() && !shoot::index_path("Lisbon").exists());
    assert_eq!(names_in(&root.join("2026-09-20")), all);
    let t = ix("2026-09-20");
    assert_eq!(t.all().unwrap().len(), 4);
    assert!(t
        .all()
        .unwrap()
        .iter()
        .all(|p| Path::new(&p.cache_path).exists()));
    assert_eq!(t.meta("last_day").unwrap().as_deref(), Some("2026-09-20"));
}

fn rclone_ok() -> bool {
    Command::new("rclone")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn s13_a6_card_steps_over_two_trips_equal_the_per_shoot_results() {
    let e = env("a6");
    let (c, _root, _lib) = two_trips(&e);
    let shoots = ["Lisbon".to_string(), "2026-09-20".to_string()];
    let o = Opts {
        rejects: true,
        videos: true,
    };
    let none = AtomicBool::new(false);

    // cull: the summed report (fake ARWs fail to measure; each failure is reported once)
    let one = |s: &str| {
        cull::suggest(
            &shoot::open_shoot(Some(s)).unwrap().1,
            &[],
            1,
            &|_| {},
            &none,
        )
        .unwrap()
    };
    let (a, b) = (one("Lisbon"), one("2026-09-20"));
    let all = trips::cull_all(&shoots, 1, &|_| {}, &none).unwrap();
    assert_eq!(all.measured, a.measured + b.measured);
    assert_eq!(all.failed.len(), a.failed.len() + b.failed.len());
    assert_eq!(all.photos.len(), a.photos.len() + b.photos.len());

    // backup plan and run to a local folder: <dest>/<trip>/…
    let dest = Dest::Local(e.root.join("backup"));
    let plan =
        |s: &str| backup::plan(&shoot::open_shoot(Some(s)).unwrap().1, s, &dest, &o).unwrap();
    let (pa, pb) = (plan("Lisbon"), plan("2026-09-20"));
    let p = trips::backup_plan_all(&shoots, &dest, &o).unwrap();
    assert_eq!(
        (p.selected, p.bytes, p.files.len()),
        (
            pa.selected + pb.selected,
            pa.bytes + pb.bytes,
            pa.files.len() + pb.files.len()
        )
    );
    assert_eq!((pa.selected, pb.selected), (4, 1));
    let r = trips::backup_all(&shoots, &dest, &o, &|_| {}, &none).unwrap();
    assert_eq!((r.selected, r.verified, r.failed.len()), (5, 5, 0));
    assert!(e.root.join("backup/Lisbon/DSC00001.JPG").exists());
    assert!(e.root.join("backup/2026-09-20/DSC00005.ARW").exists());

    // free card: one plan per shoot, one id listing both; apply frees every file of both
    let fp = trips::free_plan_all(&shoots, false).unwrap();
    let ids: Vec<&str> = fp.id.split(trips::PLAN_ID_SEP).collect();
    assert_eq!(ids.len(), 2);
    let fa = freecard::load(ids[0]).unwrap();
    let fb = freecard::load(ids[1]).unwrap();
    assert_eq!(
        (fa.shoot.as_str(), fb.shoot.as_str()),
        ("Lisbon", "2026-09-20")
    );
    assert_eq!(fp.files.len(), fa.files.len() + fb.files.len());
    assert_eq!(fp.files.len(), 5);
    let out = trips::free_apply_all(&fp.id, &|_| {}, &none)
        .unwrap()
        .unwrap();
    assert_eq!(out.deleted.len(), 5);
    assert!(out.errors.is_empty());
    let d = c.join("DCIM/100MSDCF");
    assert!(!d.join("DSC00001.ARW").exists() && !d.join("DSC00005.ARW").exists());
    assert!(
        d.join("DSC00004.ARW").exists(),
        "the trip not imported stays on the card"
    );
    // a stale combined plan refuses as a whole
    assert!(trips::free_apply_all(&fp.id, &|_| {}, &none)
        .unwrap()
        .is_err());
}

#[test]
fn s13_a6_layout_backup_runs_once_per_card_and_counts_every_trip_as_tracked() {
    if !rclone_ok() {
        common::skip("rclone", "no rclone on PATH");
        return;
    }
    let e = env("a6-layout");
    let c = card(&e.root);
    let root = e.root.join("photos");
    // every trip of the card, so only NOTE.TXT is neither a photo nor a video of a shoot
    import(
        &c,
        &root,
        &[
            sel("Lisbon", "2026-09-01", "2026-09-03"),
            sel("Mid", "2026-09-10", "2026-09-10"),
            sel("Late", "2026-09-20", "2026-09-20"),
        ],
    );
    let remote = e.root.join("remote");
    std::fs::create_dir_all(&remote).unwrap();
    let rm = remote.display().to_string();
    let o = Opts {
        rejects: true,
        videos: true,
    };
    let shoots = ["Lisbon".to_string(), "Mid".to_string(), "Late".to_string()];
    let r = trips::backup_all(
        &shoots,
        &Dest::Remote(rm.clone()),
        &o,
        &|_| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!(r.verified, 7);
    let l = r.layout.expect("card mounted: one layout backup");
    assert_eq!(l.extra_files, 1, "only NOTE.TXT is an extra: {l:?}");
    assert_eq!(l.manifest_files, 8);
    assert!(remote.join("Lisbon/layout/manifest.tsv").exists());
    assert!(
        !remote.join("Mid/layout").exists(),
        "layout runs once per card"
    );
    assert!(remote.join("Mid/videos/C0001.MP4").exists());
    assert!(remote.join("Late/DSC00005.ARW").exists());
}

/// Trip names are free text: spaces and URI characters reach the read-only index reader intact.
#[test]
fn s13_a2_a4_names_with_spaces_and_uri_characters() {
    let e = env("uri");
    let c = card(&e.root);
    let root = e.root.join("photos");
    let name = "A b #1?%20";
    import(&c, &root, &[sel(name, "2026-09-01", "2026-09-03")]);
    assert_eq!(names_in(&root.join(name)).len(), 4);
    let before = snapshot(&shoot::data_dir());
    let p = trips::plan(&c).unwrap();
    assert_eq!(
        snapshot(&shoot::data_dir()),
        before,
        "plan wrote to the data dir"
    );
    assert_eq!(p.already, 3);
    assert_eq!(trips::dir_of(name), root.join(name));
    let lib = Library::open_default().unwrap();
    let t = trips::rename(&lib, name, "C d #2?").unwrap();
    assert_eq!(t.dir, root.join("C d #2?"));
    assert_eq!(trips::dir_of("C d #2?"), root.join("C d #2?"));
    assert_eq!(trips::plan(&c).unwrap().already, 3);
}

/// Finding 0: same name and size as a photo of another shoot, other bytes: imported, not skipped.
#[test]
fn s13_a3_same_name_and_size_with_other_bytes_is_imported() {
    let e = env("a3-same-size");
    let c = card(&e.root);
    let other = e.root.join("other-card");
    put(&other.join("DSC00005.ARW"), b"raw-five-FIVE", "2026-09-20");
    shoot::import(&other, "old-shoot").unwrap();
    let root = e.root.join("photos");
    let r = import(&c, &root, &[sel("Late", "2026-09-20", "2026-09-20")]);
    assert_eq!(
        (
            r.trips[0].report.imported,
            r.trips[0].report.already_imported
        ),
        (1, 0)
    );
    assert_eq!(
        std::fs::read(root.join("Late/DSC00005.ARW")).unwrap(),
        b"raw-five-five"
    );
    // the same bytes are still skipped
    let c2 = e.root.join("card2");
    put(&c2.join("DSC00005.ARW"), b"raw-five-FIVE", "2026-09-21");
    let r = import(&c2, &root, &[sel("Later", "2026-09-21", "2026-09-21")]);
    assert_eq!(
        (
            r.trips[0].report.imported,
            r.trips[0].report.already_imported
        ),
        (0, 1)
    );
    assert!(!root.join("Later").exists());
}

/// Finding 8: progress counts only the files copied, so `done` reaches `total`.
#[test]
fn s13_a3_import_progress_total_leaves_out_files_held_elsewhere() {
    let e = env("a3-total");
    let c = card(&e.root);
    let other = e.root.join("other-card");
    put(&other.join("DSC00005.ARW"), b"raw-five-five", "2026-09-20");
    shoot::import(&other, "old-shoot").unwrap();
    let log = Mutex::new(Vec::<(u64, u64)>::new());
    let r = trips::import(
        &c,
        &e.root.join("photos"),
        &[
            sel("A", "2026-09-01", "2026-09-03"),
            sel("B", "2026-09-20", "2026-09-20"),
        ],
        &|p: Progress| log.lock().unwrap().push((p.done, p.total)),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(r.trips[1].report.already_imported, 1);
    assert_eq!(log.into_inner().unwrap(), [(1, 3), (2, 3), (3, 3)]);
}

/// Finding 6: the root is absolute and never the card or inside it.
#[test]
fn s13_a3_import_refuses_a_relative_root_or_one_on_the_card() {
    let e = env("a3-root");
    let c = card(&e.root);
    let go = |root: &Path| {
        trips::import(
            &c,
            root,
            &[sel("A", "2026-09-01", "2026-09-03")],
            &|_| {},
            &AtomicBool::new(false),
        )
    };
    assert_eq!(code(go(Path::new("relative/photos"))), "E_IPC_ARG");
    assert_eq!(code(go(&c)), "E_IPC_ARG");
    assert_eq!(code(go(&c.join("DCIM/out"))), "E_IPC_ARG");
    // the same card folder named through a `..`
    assert_eq!(code(go(&c.join("DCIM/../trips"))), "E_IPC_ARG");
    assert!(!c.join("DCIM/out").exists() && !c.join("trips").exists());
    assert!(!Path::new("relative").exists());
    assert!(!shoot::index_path("A").exists());
}

/// Finding 2: once the rename or merge has happened, a failing tidy-up step is not an error.
#[test]
fn s13_a4_a5_rename_and_merge_succeed_when_a_tidy_up_step_fails() {
    let e = env("a4-tidy");
    let (_c, root, lib) = two_trips(&e);
    // `delete_plans` cannot read the plans folder: it is a file
    std::fs::write(freecard::plans_dir(), b"not a folder").unwrap();
    let t = trips::rename(&lib, "Lisbon", "Porto").unwrap();
    assert_eq!(t.dir, root.join("Porto"));
    assert!(shoot::index_path("Porto").exists() && !shoot::index_path("Lisbon").exists());
    let r = trips::merge_apply(&lib, "2026-09-20", "Porto").unwrap();
    assert_eq!(r.moved, 1);
    assert!(!shoot::index_path("2026-09-20").exists());
    assert_eq!(names_in(&root.join("Porto")).len(), 5);
}

/// Finding 3: a resumed merge still refuses a different photo under an id both trips hold.
#[test]
fn s13_a5_merge_resume_refuses_a_different_photo_with_a_shared_id() {
    let e = env("a5-resume-id");
    let (_c, root, lib) = two_trips(&e);
    // a merge of 2026-09-20 into Lisbon stopped before it copied anything …
    ix("2026-09-20").set_meta("merge_into", "Lisbon").unwrap();
    // … then Lisbon got another DSC00005 (other bytes) from another card
    let c3 = e.root.join("card3");
    put(
        &c3.join("DCIM/DSC00005.ARW"),
        b"another-five-other",
        "2026-09-02",
    );
    let r = import(&c3, &root, &[sel("Lisbon", "2026-09-02", "2026-09-02")]);
    assert_eq!(r.trips[0].report.imported, 1);
    let before = (snapshot(&root), snapshot(&shoot::data_dir()));
    match trips::merge_plan("2026-09-20", "Lisbon") {
        Err(TripError::Collision { names }) => {
            assert!(names.contains(&"DSC00005".to_string()), "{names:?}");
            assert!(names.contains(&"DSC00005.ARW".to_string()), "{names:?}");
        }
        other => panic!("expected a collision, got {other:?}"),
    }
    assert_eq!(
        code(trips::merge_apply(&lib, "2026-09-20", "Lisbon")),
        "E_TRIP_COLLISION"
    );
    assert_eq!((snapshot(&root), snapshot(&shoot::data_dir())), before);
    assert_eq!(
        ix("Lisbon").get("DSC00005").unwrap().unwrap().size,
        "another-five-other".len() as u64
    );
}

/// Finding 9: a cancel during the second shoot reports nothing decided.
#[test]
fn s13_a6_cull_all_cancelled_part_way_reports_nothing_decided() {
    let e = env("a6-cull-cancel");
    let (_c, _root, _lib) = two_trips(&e);
    let shoots = ["Lisbon".to_string(), "2026-09-20".to_string()];
    let cancel = AtomicBool::new(false);
    let r = trips::cull_all(
        &shoots,
        1,
        &|p: Progress| {
            if p.done >= 4 {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
        &cancel,
    )
    .unwrap();
    assert!(r.cancelled);
    assert!(r.photos.is_empty() && r.tags.is_empty());
    assert_eq!(r.bursts, 0);
}

#[cfg(feature = "failpoints")]
fn library_has(lib: &Library, dir: &Path) -> bool {
    let canon = std::fs::canonicalize(dir.parent().unwrap())
        .unwrap()
        .join(dir.file_name().unwrap());
    lib.folders().unwrap().iter().any(|f| f.path == canon)
}

/// Finding 1: a rename killed after the folder move (or after the index rewrite) is finished
/// by running it again; another new name is refused until then.
#[cfg(feature = "failpoints")]
#[test]
fn s13_a4_rename_stopped_part_way_finishes_on_rerun() {
    use rawflow_core::failpoint::{self, Action};
    let _fp = failpoint::Guard::new();
    for (point, panic) in [
        ("trips.rename.after_move", false),
        ("trips.rename.after_index", true),
    ] {
        let e = env(&format!("a4-resume-{panic}"));
        let (_c, root, lib) = two_trips(&e);
        let files = names_in(&root.join("Lisbon"));
        let ids: Vec<(String, String)> = ix("Lisbon")
            .all()
            .unwrap()
            .into_iter()
            .map(|p| (p.id, p.blake3))
            .collect();
        {
            let l = ix("Lisbon");
            let src = l.get("DSC00002").unwrap().unwrap().src_path;
            l.set_backup(
                &src,
                "remote:",
                "remote:Lisbon/DSC00002.ARW",
                "verified",
                None,
            )
            .unwrap();
        }
        if panic {
            // a kill: no error path runs
            failpoint::set(point, Action::Panic);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                trips::rename(&lib, "Lisbon", "Porto")
            }));
            assert!(r.is_err(), "{point} did not stop the rename");
        } else {
            failpoint::set(point, Action::Error);
            assert_eq!(code(trips::rename(&lib, "Lisbon", "Porto")), "E_V1");
        }
        failpoint::clear();
        assert!(!root.join("Lisbon").exists() && root.join("Porto").is_dir());
        assert!(shoot::index_path("Lisbon").exists() && !shoot::index_path("Porto").exists());
        assert_eq!(
            code(trips::rename(&lib, "Lisbon", "Faro")),
            "E_IPC_ARG",
            "{point}"
        );

        let t = trips::rename(&lib, "Lisbon", "Porto").unwrap();
        assert_eq!(t.dir, root.join("Porto"));
        assert!(t.folder.is_some());
        assert_eq!(names_in(&root.join("Porto")), files);
        assert!(!shoot::index_path("Lisbon").exists());
        let p = ix("Porto");
        let now: Vec<(String, String)> = p
            .all()
            .unwrap()
            .into_iter()
            .map(|x| (x.id, x.blake3))
            .collect();
        assert_eq!(now, ids);
        assert!(p
            .all()
            .unwrap()
            .iter()
            .all(|x| Path::new(&x.cache_path).starts_with(root.join("Porto"))
                && Path::new(&x.cache_path).exists()));
        assert_eq!(p.backups().unwrap().len(), 1);
        assert_eq!(p.meta("rename_to").unwrap(), None, "the marker is cleared");
        assert_eq!(
            p.meta("dir").unwrap(),
            Some(root.join("Porto").display().to_string())
        );
        assert!(library_has(&lib, &root.join("Porto")));
        assert!(!library_has(&lib, &root.join("Lisbon")));
        // done: a third call finds no Lisbon
        assert_eq!(
            code(trips::rename(&lib, "Lisbon", "Porto")),
            "E_TRIP_UNKNOWN"
        );
        drop(e);
    }
}

/// Finding 1, the last window: the index already carries the new name (and the marker), the
/// library is not updated yet. `rename(old, new)` again finishes it.
#[test]
fn s13_a4_rename_stopped_after_the_index_moved_finishes_on_rerun() {
    let e = env("a4-resume-moved");
    let (_c, root, lib) = two_trips(&e);
    let (old_dir, new_dir) = (root.join("Lisbon"), root.join("Porto"));
    // what `rename` had done when it stopped: marker, folder, index rows, index file
    {
        let mut l = ix("Lisbon");
        let mark = serde_json::json!({ "from": "Lisbon", "to": "Porto", "dir": old_dir });
        l.set_meta("rename_to", &mark.to_string()).unwrap();
        std::fs::rename(&old_dir, &new_dir).unwrap();
        l.rewrite_dir(
            &format!("{}/", old_dir.display()),
            &format!("{}/", new_dir.display()),
            &new_dir.display().to_string(),
        )
        .unwrap();
        l.checkpoint().unwrap();
    }
    std::fs::rename(shoot::index_path("Lisbon"), shoot::index_path("Porto")).unwrap();
    assert_eq!(
        code(trips::rename(&lib, "Lisbon", "Faro")),
        "E_TRIP_UNKNOWN"
    );
    let t = trips::rename(&lib, "Lisbon", "Porto").unwrap();
    assert_eq!(t.dir, new_dir);
    assert!(t.folder.is_some());
    assert_eq!(ix("Porto").meta("rename_to").unwrap(), None);
    let canon = std::fs::canonicalize(&root).unwrap();
    let folders: Vec<PathBuf> = lib.folders().unwrap().into_iter().map(|f| f.path).collect();
    assert!(folders.contains(&canon.join("Porto")));
    assert!(!folders.contains(&canon.join("Lisbon")), "{folders:?}");
}

/// Finding 3: a merge stopped part-way refuses, before moving anything more, a file that
/// appeared in `into` under the name of a file still to move.
#[cfg(feature = "failpoints")]
#[test]
fn s13_a5_merge_resume_refuses_a_new_file_with_a_shared_name() {
    use rawflow_core::failpoint::{self, Action};
    let _fp = failpoint::Guard::new();
    let e = env("a5-resume-file");
    let (_c, root, lib) = two_trips(&e);
    failpoint::set("trips.merge.mid", Action::Error);
    assert_eq!(
        code(trips::merge_apply(&lib, "Lisbon", "2026-09-20")),
        "E_V1"
    );
    failpoint::clear();
    assert!(names_in(&root.join("Lisbon")).contains("DSC00003.ARW"));
    std::fs::write(root.join("2026-09-20/DSC00003.ARW"), b"someone else's").unwrap();
    let before = (snapshot(&root), snapshot(&shoot::data_dir()));
    match trips::merge_plan("Lisbon", "2026-09-20") {
        Err(TripError::Collision { names }) => {
            assert_eq!(names, ["DSC00003.ARW".to_string()]);
        }
        other => panic!("expected a collision, got {other:?}"),
    }
    assert_eq!(
        code(trips::merge_apply(&lib, "Lisbon", "2026-09-20")),
        "E_TRIP_COLLISION"
    );
    assert_eq!(
        (snapshot(&root), snapshot(&shoot::data_dir())),
        before,
        "a refused resume moved something"
    );
}

/// S15-E9: the card's photos with their days, and one another trip holds is `Already`, never `Checked`.
#[test]
fn s15_e9_card_photos_and_the_steps_of_an_import_name_the_same_files() {
    let e = env("s15-photos");
    let c = card(&e.root);
    let other = e.root.join("other-card");
    put(&other.join("DSC00005.ARW"), b"raw-five-five", "2026-09-20");
    shoot::import(&other, "old-shoot").unwrap();
    let photos = trips::card_photos(&c).unwrap();
    assert!(photos.windows(2).all(|w| w[0].day <= w[1].day));
    let held: Vec<_> = photos.iter().filter(|p| p.already).collect();
    assert_eq!((held.len(), held[0].name.as_str()), (1, "DSC00005.ARW"));
    assert_eq!(held[0].day, "2026-09-20");

    let last = Mutex::new(std::collections::BTreeMap::new());
    trips::import_steps(
        &c,
        &e.root.join("photos"),
        &[
            sel("A", "2026-09-01", "2026-09-20"),
            sel("B", "2026-09-20", "2026-09-20"), // a day both have: the first name copies it
        ],
        &|_| {},
        &|s, _, _| {
            last.lock().unwrap().insert(s.path, s.state);
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    let last = last.into_inner().unwrap();
    assert_eq!(last.len(), photos.len());
    for p in &photos {
        let want = match p.already {
            true => FileState::Already,
            false => FileState::Checked,
        };
        assert_eq!(last.get(&p.path), Some(&want), "{}", p.name);
    }
}

/// A photo another trip holds only on paper is copied and checked again, never called safe.
#[test]
fn s15_e9_a_photo_whose_other_copy_is_gone_is_copied_again() {
    let e = env("s15-gone");
    let c = card(&e.root);
    let other = e.root.join("other-card");
    put(&other.join("DSC00005.ARW"), b"raw-five-five", "2026-09-20");
    let old = shoot::import(&other, "old-shoot").unwrap();
    std::fs::remove_dir_all(&old.cache_dir).unwrap();
    // The page before the import must not call it imported either: the card may be erased on that word.
    assert!(trips::card_photos(&c).unwrap().iter().all(|p| !p.already));
    let last = Mutex::new(Vec::new());
    trips::import_steps(
        &c,
        &e.root.join("photos"),
        &[sel("A", "2026-09-01", "2026-09-20")],
        &|_| {},
        &|s, _, _| last.lock().unwrap().push((s.path, s.state)),
        &AtomicBool::new(false),
    )
    .unwrap();
    let last = last.into_inner().unwrap();
    let five = last.iter().rfind(|(p, _)| p.ends_with("DSC00005.ARW"));
    assert_eq!(five.map(|(_, s)| *s), Some(FileState::Checked));
}
