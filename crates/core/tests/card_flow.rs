// SPDX-License-Identifier: GPL-3.0-or-later
//! The v1 card flows the app calls through the core (import, back up plan and run, free the card,
//! cull suggest), on a fake card in a temp folder. Offline: a local destination only, an empty
//! RCLONE_CONFIG, no `RAWFLOW_RCLONE`. Nothing real is touched.

mod common;

use rawflow_core::backup::{self, Dest, Opts};
use rawflow_core::freecard;
use rawflow_core::library::Progress;
use rawflow_core::{cull, shoot};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

static ENV: Mutex<()> = Mutex::new(());

/// A fresh temp root with the data and cache dirs pointed at it; holds the env lock.
struct Env {
    root: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

fn env(name: &str) -> Env {
    let guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!("rawflow-cardflow-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // our own temp dir from an earlier run
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("empty.conf"), b"").unwrap();
    // SAFETY: every test in this binary holds ENV while it touches the environment.
    unsafe {
        std::env::set_var("RCLONE_CONFIG", root.join("empty.conf"));
        std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
        std::env::set_var("RAWFLOW_CACHE_DIR", root.join("cache"));
        std::env::set_var(
            "RAWFLOW_PRESETS_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"),
        );
        std::env::remove_var("RAWFLOW_RCLONE");
    }
    assert!(shoot::data_dir().starts_with(&root));
    assert!(shoot::cache_dir().starts_with(&root));
    Env {
        root,
        _guard: guard,
    }
}

fn put(p: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// 3 ARW (the first with a JPEG pair), 1 video, 1 file rawflow does not track.
fn fake_card(root: &Path) -> PathBuf {
    let c = root.join("card");
    let d = c.join("DCIM/100MSDCF");
    put(&d.join("DSC00001.ARW"), b"raw-one");
    put(&d.join("DSC00001.JPG"), b"jpg-one");
    put(&d.join("DSC00002.ARW"), b"raw-two-longer");
    put(&d.join("DSC00003.ARW"), b"raw-three-longest");
    put(&c.join("PRIVATE/M4ROOT/CLIP/C0001.MP4"), b"video-bytes");
    put(&c.join("NOTE.TXT"), b"not tracked");
    c
}

fn all() -> Opts {
    Opts {
        rejects: true,
        videos: true,
    }
}

#[test]
fn import_reports_counts_and_progress() {
    let e = env("import");
    let card = fake_card(&e.root);
    let log = RefCell::new(Vec::<Progress>::new());
    let r = shoot::import_with(
        &card,
        "t",
        &|p| log.borrow_mut().push(p),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(
        (
            r.photos_found,
            r.imported,
            r.jpeg_pairs,
            r.videos,
            r.cancelled
        ),
        (3, 3, 1, 1, false)
    );
    assert_eq!(r.bytes_copied, (7 + 7 + 14 + 17) as u64);
    let log = log.into_inner();
    assert_eq!(
        log.iter().map(|p| (p.done, p.total)).collect::<Vec<_>>(),
        [(1, 3), (2, 3), (3, 3)]
    );
    assert!(log.iter().all(|p| p.current.is_some()));
}

#[test]
fn import_cancelled_after_one_file_then_rerun_copies_only_the_rest() {
    let e = env("import-cancel");
    let card = fake_card(&e.root);
    let cancel = AtomicBool::new(false);
    let r = shoot::import_with(
        &card,
        "t",
        &|p| {
            if p.done >= 1 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
        &cancel,
    )
    .unwrap();
    assert!(r.cancelled);
    assert_eq!((r.imported, r.already_imported), (1, 0));
    assert!(shoot::cache_dir().join("t/DSC00001.ARW").exists());
    assert!(!shoot::cache_dir().join("t/DSC00002.ARW").exists());

    let r = shoot::import(&card, "t").unwrap();
    assert!(!r.cancelled);
    assert_eq!(
        (r.imported, r.already_imported, r.videos, r.bytes_copied),
        (2, 1, 1, 14 + 17)
    );
    assert!(shoot::cache_dir().join("t/DSC00003.ARW").exists());
}

#[test]
fn default_name_is_a_date_for_a_card_with_raws_else_the_folder_name() {
    let e = env("name");
    let card = fake_card(&e.root);
    let n = shoot::default_name(&card);
    let b = n.as_bytes();
    assert_eq!(b.len(), 10, "{n}");
    assert!(b.iter().enumerate().all(|(i, c)| match i {
        4 | 7 => *c == b'-',
        _ => c.is_ascii_digit(),
    }));
    let empty = e.root.join("no-raws-here");
    std::fs::create_dir_all(&empty).unwrap();
    assert_eq!(shoot::default_name(&empty), "no-raws-here");
}

fn backups_of(ix: &rawflow_core::index::Index) -> Vec<(String, String)> {
    ix.backups()
        .unwrap()
        .into_iter()
        .map(|b| (b.card_path, b.state))
        .collect()
}

/// Every file under `dir` with size and mtime (empty when `dir` does not exist).
fn snapshot(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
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

#[test]
fn backup_plan_to_a_local_folder_lists_files_and_writes_nothing() {
    let e = env("plan");
    let card = fake_card(&e.root);
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    ix.set_cull("DSC00002", "reject").unwrap();
    let dest = e.root.join("dest");
    let d = Dest::Local(dest.clone());
    let (data_before, cache_before) = (snapshot(&shoot::data_dir()), snapshot(&shoot::cache_dir()));

    let o = Opts {
        rejects: false,
        videos: false,
    };
    let p = backup::plan(&ix, "t", &d, &o).unwrap();
    let mut names: Vec<_> = p.files.iter().map(|f| f.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["DSC00001.ARW", "DSC00001.JPG", "DSC00003.ARW"]);
    assert!(p.files.iter().all(|f| f.sub.is_empty()));
    assert_eq!(
        (
            p.selected,
            p.bytes,
            p.rejects_left_out,
            p.videos_left_out,
            p.already_verified
        ),
        (3, 7 + 7 + 17, 1, 1, 0)
    );

    let p = backup::plan(&ix, "t", &d, &all()).unwrap();
    assert_eq!(
        (p.selected, p.rejects_left_out, p.videos_left_out),
        (5, 0, 0)
    );
    let sub = |n: &str| p.files.iter().find(|f| f.name == n).unwrap().sub.clone();
    assert_eq!(sub("DSC00002.ARW"), "rejects");
    assert_eq!(sub("C0001.MP4"), "videos");

    assert!(!dest.exists(), "plan wrote into the destination");
    assert!(snapshot(&dest).is_empty());
    assert_eq!(
        snapshot(&shoot::data_dir()),
        data_before,
        "plan wrote to the data dir"
    );
    assert_eq!(
        snapshot(&shoot::cache_dir()),
        cache_before,
        "plan wrote to the cache"
    );
    assert!(backups_of(&ix).is_empty(), "plan wrote to the index");
}

#[test]
fn backup_plan_to_a_remote_counts_verified_rows_without_calling_rclone() {
    let e = env("plan-remote");
    let card = fake_card(&e.root);
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    // an rclone that would fail loudly if it were ever run
    // SAFETY: ENV is held by `e`.
    unsafe { std::env::set_var("RAWFLOW_RCLONE", e.root.join("no-such-rclone")) };
    let src = ix.get("DSC00001").unwrap().unwrap().src_path;
    ix.set_backup(
        &src,
        "gdrive:",
        "gdrive:t/DSC00001.ARW",
        "verified",
        Some("rclone check"),
    )
    .unwrap();
    // unverified rows do not count
    let src3 = ix.get("DSC00003").unwrap().unwrap().src_path;
    ix.set_backup(
        &src3,
        "gdrive:",
        "gdrive:t/DSC00003.ARW",
        "unverified",
        None,
    )
    .unwrap();
    let p = backup::plan(&ix, "t", &Dest::Remote("gdrive:".into()), &all()).unwrap();
    unsafe { std::env::remove_var("RAWFLOW_RCLONE") };
    assert_eq!(p.dest, "gdrive:t");
    assert_eq!((p.selected, p.already_verified), (5, 1));
    // another remote has nothing verified
    let q = backup::plan(&ix, "t", &Dest::Remote("b2:".into()), &all()).unwrap();
    assert_eq!(q.already_verified, 0);
}

#[test]
fn backup_run_local_cancelled_after_one_file_then_rerun_completes() {
    let e = env("run");
    let card = fake_card(&e.root);
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let dest = Dest::Local(e.root.join("dest"));

    let cancel = AtomicBool::new(false);
    let seen = RefCell::new(Vec::<(u64, u64)>::new());
    let r = backup::run(
        &ix,
        "t",
        &dest,
        &all(),
        &|p| {
            seen.borrow_mut().push((p.done, p.total));
            cancel.store(true, Ordering::Relaxed);
        },
        &cancel,
    )
    .unwrap();
    assert!(r.cancelled);
    assert_eq!((r.verified, r.already_verified), (1, 0));
    assert_eq!(seen.into_inner(), [(1, 5)]);
    assert_eq!(backups_of(&ix).len(), 1);

    let r = backup::run(&ix, "t", &dest, &all(), &|_| {}, &AtomicBool::new(false)).unwrap();
    assert!(!r.cancelled && r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!((r.verified, r.already_verified), (4, 1));

    let p = backup::plan(&ix, "t", &dest, &all()).unwrap();
    assert_eq!((p.selected, p.already_verified), (5, 5));
}

fn plan_file(copies: Vec<freecard::Copy>) -> freecard::PlanFile {
    freecard::PlanFile {
        card_path: "/card/A.ARW".into(),
        size: 1,
        blake3: "h".into(),
        kind: backup::Kind::Arw,
        photo: Some("A".into()),
        copies,
    }
}

fn copy(remote: &str) -> freecard::Copy {
    freecard::Copy {
        remote: remote.into(),
        remote_path: format!("{remote}x/A.ARW"),
        method: "rclone check".into(),
    }
}

fn plan_of(files: Vec<freecard::PlanFile>) -> freecard::Plan {
    freecard::Plan {
        schema: 1,
        id: "0".into(),
        shoot: "t".into(),
        files,
        bytes: 0,
        rejects_without_backup: false,
        skipped: Vec::new(),
    }
}

#[test]
fn only_copy_names_remotes_unless_a_local_copy_exists() {
    let cloud = plan_of(vec![
        plan_file(vec![copy("gdrive:"), copy("b2:")]),
        plan_file(Vec::new()),
    ]);
    assert_eq!(freecard::only_copy(&cloud), ["b2:", "gdrive:"]);
    let both = plan_of(vec![plan_file(vec![copy("gdrive:"), copy("local:/mnt/x")])]);
    assert!(freecard::only_copy(&both).is_empty());
    assert!(freecard::only_copy(&plan_of(Vec::new())).is_empty());
    // macOS may keep an iCloud Drive file only in the cloud
    let icloud = "local:/Users/x/Library/Mobile Documents/com~apple~CloudDocs/rawflow";
    let one = plan_of(vec![plan_file(vec![copy(icloud)])]);
    assert_eq!(freecard::only_copy(&one), ["iCloud Drive"]);
}

/// Import + local backup of the 3 photos (not the video), then a free-card plan.
fn planned(e: &Env) -> (PathBuf, rawflow_core::index::Index, freecard::Plan) {
    let card = fake_card(&e.root);
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let o = Opts {
        rejects: false,
        videos: false,
    };
    let r = backup::run(
        &ix,
        "t",
        &Dest::Local(e.root.join("dest")),
        &o,
        &|_| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    let p = freecard::plan(&ix, "t", false).unwrap();
    (card, ix, p)
}

#[test]
fn free_card_apply_deletes_only_the_verified_files() {
    let e = env("free");
    let (card, ix, p) = planned(&e);
    assert_eq!(p.files.len(), 4); // 3 ARW + the JPEG; the video was never backed up
    assert!(freecard::only_copy(&p).is_empty()); // local copy
    let seen = RefCell::new(Vec::<(u64, u64)>::new());
    let out = freecard::apply_with(
        &ix,
        &p,
        &|g| seen.borrow_mut().push((g.done, g.total)),
        &AtomicBool::new(false),
    )
    .unwrap()
    .unwrap();
    assert_eq!((out.deleted.len(), out.cancelled), (4, false));
    assert_eq!(seen.into_inner().len(), 4);
    for f in &p.files {
        assert!(!Path::new(&f.card_path).exists());
    }
    assert!(card.join("PRIVATE/M4ROOT/CLIP/C0001.MP4").exists());
    assert!(card.join("NOTE.TXT").exists());
}

#[test]
fn free_card_apply_refuses_and_deletes_nothing_when_a_card_file_changed() {
    let e = env("free-changed");
    let (card, ix, p) = planned(&e);
    // same size, different content
    std::fs::write(
        card.join("DCIM/100MSDCF/DSC00003.ARW"),
        b"RAW-THREE-LONGEST",
    )
    .unwrap();
    let seen = RefCell::new(0u32);
    let refused = freecard::apply_with(
        &ix,
        &p,
        &|_| *seen.borrow_mut() += 1,
        &AtomicBool::new(false),
    )
    .unwrap()
    .unwrap_err();
    assert!(refused
        .iter()
        .any(|s| s.card_path.ends_with("DSC00003.ARW")));
    assert_eq!(*seen.borrow(), 0);
    for f in &p.files {
        assert!(
            Path::new(&f.card_path).exists(),
            "{} was deleted",
            f.card_path
        );
    }
}

#[test]
fn free_card_cancel_after_one_file_deletes_one_and_the_rest_refuses() {
    let e = env("free-cancel");
    let (_, ix, p) = planned(&e);
    let cancel = AtomicBool::new(false);
    let out = freecard::apply_with(
        &ix,
        &p,
        &|g| {
            if g.done >= 1 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
        &cancel,
    )
    .unwrap()
    .unwrap();
    assert!(out.cancelled);
    assert_eq!(out.deleted, [p.files[0].card_path.clone()]);
    assert!(!Path::new(&p.files[0].card_path).exists());
    for f in &p.files[1..] {
        assert!(
            Path::new(&f.card_path).exists(),
            "{} was deleted",
            f.card_path
        );
    }
    assert!(freecard::plans_dir()
        .join(format!("{}.result.json", p.id))
        .exists());
    // the same plan again: its first file is gone, so the plan no longer holds
    let again = freecard::apply_with(&ix, &p, &|_| {}, &AtomicBool::new(false))
        .unwrap()
        .unwrap_err();
    assert!(!again.is_empty());
    for f in &p.files[1..] {
        assert!(
            Path::new(&f.card_path).exists(),
            "{} was deleted",
            f.card_path
        );
    }
}

#[test]
fn free_card_cancel_set_before_the_call_deletes_nothing() {
    let e = env("free-precancel");
    let (_, ix, p) = planned(&e);
    let out = freecard::apply_with(&ix, &p, &|_| {}, &AtomicBool::new(true))
        .unwrap()
        .unwrap();
    assert!(out.cancelled && out.deleted.is_empty());
    for f in &p.files {
        assert!(
            Path::new(&f.card_path).exists(),
            "{} was deleted",
            f.card_path
        );
    }
}

#[test]
fn free_card_apply_refuses_and_deletes_nothing_when_the_index_changed() {
    let e = env("free-index");
    let (_, ix, p) = planned(&e);
    // the backup row of one photo is no longer verified
    let src = ix.get("DSC00003").unwrap().unwrap().src_path;
    let key = format!("local:{}", e.root.join("dest").display());
    ix.set_backup(&src, &key, "x", "unverified", None).unwrap();
    let refused = freecard::apply_with(&ix, &p, &|_| {}, &AtomicBool::new(false))
        .unwrap()
        .unwrap_err();
    assert!(refused.iter().any(|s| s.why.contains("index changed")));
    for f in &p.files {
        assert!(
            Path::new(&f.card_path).exists(),
            "{} was deleted",
            f.card_path
        );
    }
}

#[cfg(not(feature = "clip"))]
#[test]
fn cull_suggest_cancelled_mid_run_stores_nothing_and_reports_cancelled() {
    let e = env("cull-mid");
    let card = fake_card(&e.root);
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let cancel = AtomicBool::new(false);
    let r = cull::suggest(
        &ix,
        &[],
        1,
        &|_| cancel.store(true, Ordering::Relaxed),
        &cancel,
    )
    .unwrap();
    assert!(r.cancelled);
    assert_eq!((r.failed.len(), r.photos.len(), r.bursts), (1, 0, 0));
    assert!(r.tags.is_empty());
    assert!(ix.all().unwrap().iter().all(|p| p.suggestion.is_none()));
}

#[test]
fn cull_suggest_unknown_id_is_a_typed_error() {
    let e = env("cull-noid");
    let card = fake_card(&e.root);
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let err =
        cull::suggest(&ix, &["NOPE".into()], 0, &|_| {}, &AtomicBool::new(false)).unwrap_err();
    assert!(matches!(err, cull::Error::NoPhoto(ref id) if id == "NOPE"));
}

#[cfg(not(feature = "clip"))]
#[test]
fn cull_suggest_without_clip_reports_each_photo_failed() {
    let e = env("cull-noclip");
    let card = fake_card(&e.root);
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let r = cull::suggest(&ix, &[], 2, &|_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!((r.measured, r.failed.len(), r.cancelled), (0, 3, false));
    assert!(r.photos.is_empty());
    assert!(r
        .failed
        .iter()
        .all(|f| f["error"] == "built without the `clip` feature"));
}

#[cfg(feature = "clip")]
#[test]
fn cull_suggest_on_a_sample_raw_stores_a_suggestion_and_returns_the_blake3() {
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
    let e = env("cull-clip");
    let card = e.root.join("card");
    let name = src.file_name().unwrap();
    std::fs::create_dir_all(card.join("DCIM/100MSDCF")).unwrap();
    std::fs::copy(src, card.join("DCIM/100MSDCF").join(name)).unwrap();
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let r = cull::suggest(&ix, &[], 1, &|_| {}, &AtomicBool::new(false)).unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!((r.measured, r.photos.len(), r.cancelled), (1, 1, false));
    let p = ix.get(&r.photos[0].id).unwrap().unwrap();
    assert_eq!(r.photos[0].blake3, p.blake3);
    assert!(p.suggestion.is_some(), "suggestion not stored");
}

#[test]
fn cull_suggest_cancelled_before_start_stores_nothing() {
    let e = env("cull-cancel");
    let card = fake_card(&e.root);
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let r = cull::suggest(&ix, &[], 2, &|_| {}, &AtomicBool::new(true)).unwrap();
    assert!(r.cancelled);
    assert_eq!((r.measured, r.failed.len()), (0, 0));
    assert!(ix.all().unwrap().iter().all(|p| p.suggestion.is_none()));
}
