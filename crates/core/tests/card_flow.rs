// SPDX-License-Identifier: GPL-3.0-or-later
//! The v1 card flows the app calls through the core (import, back up plan and run, free the card,
//! cull suggest), on a fake card in a temp folder. Offline: a local destination only, an empty
//! RCLONE_CONFIG, no `RAWFLOW_RCLONE`. Nothing real is touched.

mod common;

use rawflow_core::backup::{self, Dest, Opts};
use rawflow_core::freecard;
use rawflow_core::library::{FileState, FileStep, Progress};
use rawflow_core::{cull, shoot, trips};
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
    common::remove_at_end(&root);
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

/// `(id, file name of the trip's copy, file name of its JPEG)` of every photo.
fn photos_of(shoot: &str) -> Vec<(String, String, Option<String>)> {
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    let (_, ix) = shoot::open_shoot(Some(shoot)).unwrap();
    let all = ix.all().unwrap().into_iter();
    all.map(|p| {
        let jpg = p.jpg_blake3.as_ref().map(|_| name(&p.jpg_path()));
        (p.id.clone(), name(Path::new(&p.cache_path)), jpg)
    })
    .collect()
}

fn tagged(stem: &str, content: &[u8]) -> String {
    format!("{stem}-{}", &blake3::hash(content).to_hex()[..8])
}

#[test]
fn s13_a17_import_takes_every_photo_format_and_counts_the_rest() {
    let e = env("formats");
    let card = e.root.join("card");
    let d = card.join("DCIM/100MIXED");
    put(&d.join("DSC00001.ARW"), b"sony");
    put(&d.join("DSC00001.JPG"), b"sony-jpg");
    put(&d.join("IMG_0001.CR3"), b"canon");
    put(&d.join("img_0001.jpg"), b"canon-jpg");
    put(&d.join("DSCF0001.raf"), b"fuji");
    put(&d.join("PHONE.jpeg"), b"lone-jpeg");
    put(&d.join("SCAN.TIF"), b"scan");
    put(&d.join("SHOT.png"), b"shot");
    put(&d.join("DSC00001.HIF"), b"heif");
    put(&d.join("VOICE.wav"), b"memo");
    put(&card.join("NOTE.TXT"), b"note");
    put(&card.join("README"), b"no extension");
    // what the camera writes for itself is neither imported nor counted
    put(&d.join("DSC00001.XMP"), b"sidecar");
    put(&d.join(".DS_Store"), b"finder");
    put(&card.join("PRIVATE/M4ROOT/CLIP/C0001.MP4"), b"video");
    put(&card.join("PRIVATE/M4ROOT/CLIP/C0001M01.XML"), b"xml");
    put(&card.join("PRIVATE/M4ROOT/THMBNL/C0001T01.JPG"), b"thumb");
    let left: std::collections::BTreeMap<String, u64> =
        [("hif", 1), ("no extension", 1), ("txt", 1), ("wav", 1)]
            .map(|(e, n)| (e.to_string(), n))
            .into();

    let p = trips::plan(&card).unwrap();
    assert_eq!(p.left_out, left);
    assert_eq!(p.trips.iter().map(|t| t.photos).sum::<u64>(), 6);

    let r = shoot::import(&card, "t").unwrap();
    assert_eq!(r.left_out, left);
    assert_eq!(
        (r.photos_found, r.imported, r.jpeg_pairs, r.videos),
        (6, 6, 2, 1)
    );
    let row = |id: &str, file: &str, jpg: Option<&str>| {
        (id.to_string(), file.to_string(), jpg.map(String::from))
    };
    let want = [
        row("DSC00001", "DSC00001.ARW", Some("DSC00001.JPG")),
        row("DSCF0001", "DSCF0001.raf", None),
        row("IMG_0001", "IMG_0001.CR3", Some("IMG_0001.jpg")),
        row("PHONE", "PHONE.jpeg", None),
        row("SCAN", "SCAN.TIF", None),
        row("SHOT", "SHOT.png", None),
    ];
    assert_eq!(photos_of("t"), want);

    let before = snapshot(&shoot::cache_dir());
    let r = shoot::import(&card, "t").unwrap();
    assert_eq!((r.imported, r.already_imported, r.bytes_copied), (0, 6, 0));
    assert_eq!(photos_of("t"), want);
    assert_eq!(snapshot(&shoot::cache_dir()), before);

    // the files left out reach neither the backup nor free-card
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let dest = Dest::Local(e.root.join("dest"));
    let r = backup::run(&ix, "t", &dest, &all(), &|_| {}, &AtomicBool::new(false)).unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    let plan = freecard::plan(&ix, "t", false).unwrap();
    assert_eq!(plan.files.len(), 6 + 2 + 1);
    let outcome = freecard::apply(&ix, &plan).unwrap().unwrap();
    assert_eq!(outcome.deleted.len(), 9);
    for f in ["DSC00001.HIF", "VOICE.wav", "DSC00001.XMP"] {
        assert!(d.join(f).exists(), "{f}");
    }
    assert!(card.join("PRIVATE/M4ROOT/THMBNL/C0001T01.JPG").exists());

    // the import of trips reports them once, for the whole card
    let root = e.root.join("trips");
    let sel = trips::TripSel {
        name: "Rest".into(),
        start: "2000-01-01".into(),
        end: "2100-01-01".into(),
    };
    put(&d.join("NEW.NEF"), b"nikon");
    let r = trips::import(&card, &root, &[sel], &|_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(r.left_out, left);
    assert!(r.trips[0].report.left_out.is_empty());
    assert!(root.join("Rest/NEW.NEF").exists());
}

#[test]
fn s13_a18_photos_that_share_a_name_get_ids_that_never_change() {
    let e = env("clash");
    let card = e.root.join("card");
    let (a, b) = (card.join("DCIM/100CANON"), card.join("DCIM/101CANON"));
    put(&a.join("IMG_0001.CR3"), b"first-cr3");
    put(&b.join("IMG_0001.CR3"), b"other-cr3"); // same name and size
    put(&b.join("IMG_0001.JPG"), b"other-jpg"); // goes with it
    put(&a.join("IMG_0002.JPG"), b"lone");
    put(&b.join("IMG_0002.CR3"), b"raw-after-lone");
    put(&card.join("DCIM/102CANON/IMG_0001.CR3"), b"first-cr3"); // the same photo again
    let r = shoot::import(&card, "t").unwrap();
    assert!(r.conflicts.is_empty());
    assert_eq!((r.imported, r.already_imported, r.jpeg_pairs), (4, 1, 1));
    let (one, two) = (
        tagged("IMG_0001", b"other-cr3"),
        tagged("IMG_0002", b"raw-after-lone"),
    );
    let mut want = vec![
        ("IMG_0001".into(), "IMG_0001.CR3".into(), None),
        (
            one.clone(),
            format!("{one}.CR3"),
            Some(format!("{one}.JPG")),
        ),
        ("IMG_0002".into(), "IMG_0002.JPG".into(), None),
        (two.clone(), format!("{two}.CR3"), None),
    ];
    want.sort();
    assert_eq!(photos_of("t"), want);
    let before = snapshot(&shoot::cache_dir());
    let r = shoot::import(&card, "t").unwrap();
    assert_eq!((r.imported, r.already_imported), (0, 5));
    shoot::import(&card, "again").unwrap();
    assert_eq!(photos_of("t"), want);
    assert_eq!(photos_of("again"), want);
    let mut after = snapshot(&shoot::cache_dir());
    after.retain(|(p, ..)| p.starts_with(shoot::cache_dir().join("t")));
    assert_eq!(after, before);

    // a backup keeps them apart, and only a card file with its own verified copy can go
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let dest = e.root.join("dest");
    let to = Dest::Local(dest.clone());
    let r = backup::run(&ix, "t", &to, &all(), &|_| {}, &AtomicBool::new(false)).unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    let copy = |n: &str| std::fs::read(dest.join("t").join(n)).unwrap();
    assert_eq!(copy("IMG_0001.CR3"), b"first-cr3");
    assert_eq!(copy(&format!("{one}.CR3")), b"other-cr3");
    let plan = freecard::plan(&ix, "t", false).unwrap();
    assert_eq!(plan.files.len(), 5);
    put(&b.join("IMG_0001.CR3"), b"other-CR3"); // changed on the card, same size
    let refused = freecard::apply(&ix, &plan).unwrap().unwrap_err();
    assert!(refused.iter().any(|s| s.why.contains("hash differs")));
    put(&b.join("IMG_0001.CR3"), b"other-cr3");
    let done = freecard::apply(&ix, &plan).unwrap().unwrap();
    assert_eq!(done.deleted.len(), 5);
    assert!(
        card.join("DCIM/102CANON/IMG_0001.CR3").exists(),
        "a second card file of a photo is not in the index, so it stays"
    );
}

/// Two trips from one card, each with an IMG_0001.CR3 of the same size: the card's layout, saved once with the first trip,
/// must hold the second trip's file itself, or a restore would put the first trip's photo at its path.
#[test]
fn the_layout_keeps_a_photo_of_another_trip_with_the_same_name() {
    let e = env("two-trips");
    let card = e.root.join("card");
    let day = |rel: &str, bytes: &[u8], day: u64| {
        let p = card.join(rel);
        put(&p, bytes);
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(day * 86_400 + 43_200);
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(at).unwrap();
        trips::ymd(day as i64)
    };
    let (one, two) = ("DCIM/100CANON/IMG_0001.CR3", "DCIM/101CANON/IMG_0001.CR3");
    let days = [day(one, b"trip-one", 20_000), day(two, b"trip-two", 20_100)];
    day("DCIM/101CANON/IMG_0002.CR3", b"no clash", 20_100);
    let sels = [("One", &days[0]), ("Two", &days[1])].map(|(name, d)| trips::TripSel {
        name: name.into(),
        start: d.clone(),
        end: d.clone(),
    });
    let root = e.root.join("trips");
    let r = trips::import(&card, &root, &sels, &|_| {}, &AtomicBool::new(false)).unwrap();
    assert!(root.join("Two/IMG_0001.CR3").exists(), "{r:?}");

    let dest = e.root.join("dest");
    let names = ["One".to_string(), "Two".to_string()];
    let to = Dest::Local(dest.clone());
    let r = trips::backup_all(&names, &to, &all(), &|_| {}, &AtomicBool::new(false)).unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    let files = dest.join("One/layout/files");
    assert_eq!(std::fs::read(files.join(two)).unwrap(), b"trip-two");
    assert!(
        !files.join(one).exists(),
        "in the flat folder under its own name"
    );
    assert!(!files.join("DCIM/101CANON/IMG_0002.CR3").exists());

    // the restore itself reads the backup through rclone
    if std::process::Command::new("rclone")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        let new = e.root.join("new-card");
        std::fs::create_dir_all(&new).unwrap();
        rawflow_core::card::restore(&dest.display().to_string(), "One", &new).unwrap();
        assert_eq!(std::fs::read(new.join(one)).unwrap(), b"trip-one");
        assert_eq!(std::fs::read(new.join(two)).unwrap(), b"trip-two");
    } else {
        common::skip("rclone", "not on PATH (the restore half)");
    }
}

/// Two cameras whose cards mount at the same place, with the same file names: the backup of one photo must never count
/// for the other.
#[test]
fn s13_a18_another_card_at_the_same_path_is_not_taken_as_backed_up() {
    let e = env("two-cards");
    let card = e.root.join("card");
    let raw = card.join("DCIM/100CANON/IMG_0001.CR3");
    let jpg = raw.with_extension("JPG");
    let at = raw.display().to_string();
    let dest = Dest::Local(e.root.join("dest"));
    let run = |ix: &rawflow_core::index::Index| {
        backup::run(ix, "t", &dest, &all(), &|_| {}, &AtomicBool::new(false)).unwrap()
    };
    put(&raw, b"camera-a");
    put(&jpg, b"jpeg-a");
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    assert_eq!(run(&ix).verified, 2);

    put(&raw, b"camera-b");
    put(&jpg, b"jpeg-b");
    let r = shoot::import(&card, "t").unwrap();
    assert_eq!((r.imported, r.conflicts.len()), (1, 0));
    let b = tagged("IMG_0001", b"camera-b");
    let src = |id: &str| ix.get(id).unwrap().unwrap().src_path;
    assert_eq!(src(&b), at);
    assert_ne!(src("IMG_0001"), at);
    let p = backup::plan(&ix, "t", &dest, &all()).unwrap();
    assert_eq!((p.selected, p.already_verified), (4, 2));
    let free = freecard::plan(&ix, "t", false).unwrap();
    assert!(free.files.is_empty(), "{:?}", free.files);
    assert_eq!(shoot::import(&card, "t").unwrap().already_imported, 1);

    // the first card again: its photo is known, and its backup still counts
    put(&raw, b"camera-a");
    put(&jpg, b"jpeg-a");
    let r = shoot::import(&card, "t").unwrap();
    assert_eq!((r.imported, r.already_imported), (0, 1));
    assert_eq!(src("IMG_0001"), at);
    assert_ne!(src(&b), at);
    assert_eq!(ix.all().unwrap().len(), 2);
    let free = freecard::plan(&ix, "t", false).unwrap();
    assert_eq!(free.files.len(), 2);
    assert!(free.files.iter().all(|f| f.copies.len() == 1));
}

fn has_rclone() -> bool {
    let o = std::process::Command::new("rclone").arg("version").output();
    o.is_ok_and(|o| o.status.success())
}

/// Two clips with one name on a card: both are in the backup, the card can be freed, and a restore puts each at its path.
#[test]
fn s13_a18_two_clips_with_one_name_are_both_backed_up() {
    let e = env("two-clips");
    let card = e.root.join("card");
    let (a, b) = ("DCIM/100CANON/MVI_1.MP4", "DCIM/101CANON/MVI_1.MP4");
    put(&card.join(a), b"clip one");
    put(&card.join(b), b"clip two"); // same size
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let mut dests = vec![Dest::Local(e.root.join("local"))];
    let rclone = has_rclone();
    if rclone {
        dests.push(Dest::Remote(e.root.join("remote").display().to_string()));
    } else {
        common::skip("rclone", "not on PATH (the remote and restore halves)");
    }
    let other = format!("{}.MP4", tagged("MVI_1", b"clip two"));
    for (n, dest) in dests.iter().enumerate() {
        let at = e.root.join(["local", "remote"][n]).join("t");
        let run = || backup::run(&ix, "t", dest, &all(), &|_| {}, &AtomicBool::new(false)).unwrap();
        let r = run();
        assert_eq!((r.verified, r.failed.len()), (2, 0), "{r:?}");
        let copy = |n: &str| std::fs::read(at.join("videos").join(n)).unwrap();
        assert_eq!(copy("MVI_1.MP4"), b"clip one");
        assert_eq!(copy(&other), b"clip two");
        let files = at.join("layout/files");
        assert!(files.join(b).exists() && !files.join(a).exists());
        let before = snapshot(&at.join("videos"));
        let r = run();
        assert_eq!((r.already_verified, r.failed.len()), (2, 0), "{r:?}");
        assert_eq!(snapshot(&at.join("videos")), before);
    }
    if rclone {
        let new = e.root.join("new-card");
        std::fs::create_dir_all(&new).unwrap();
        let from = e.root.join("remote").display().to_string();
        rawflow_core::card::restore(&from, "t", &new).unwrap();
        assert_eq!(std::fs::read(new.join(a)).unwrap(), b"clip one");
        assert_eq!(std::fs::read(new.join(b)).unwrap(), b"clip two");

        // the renamed remote copy is compared with the card file: a changed copy refuses the plan
        let plan = freecard::plan(&ix, "t", false).unwrap();
        let copy = e.root.join("remote/t/videos").join(&other);
        put(&copy, b"CLIP two");
        let refused = freecard::apply(&ix, &plan).unwrap().unwrap_err();
        assert!(refused.iter().any(|s| s.card_path.ends_with(b)));
        assert!(card.join(b).exists());
        put(&copy, b"clip two");
    }
    let plan = freecard::plan(&ix, "t", false).unwrap();
    assert_eq!(plan.files.len(), 2);
    let done = freecard::apply(&ix, &plan).unwrap().unwrap();
    assert_eq!(done.deleted.len(), 2);
}

/// The only copy of a freed clip is in the backup: a clip of another card with its name and path must neither replace it
/// nor count as backed up because of it.
#[test]
fn s13_a18_a_clip_of_another_card_leaves_the_first_ones_backup_alone() {
    let e = env("clip-cards");
    let card = e.root.join("card");
    let clip = card.join("PRIVATE/M4ROOT/CLIP/C0001.MP4");
    let videos = e.root.join("dest/t/videos");
    let dest = Dest::Local(e.root.join("dest"));
    put(&clip, b"clip of a");
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let run = || backup::run(&ix, "t", &dest, &all(), &|_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(run().verified, 1);
    let plan = freecard::plan(&ix, "t", false).unwrap();
    assert_eq!(
        freecard::apply(&ix, &plan).unwrap().unwrap().deleted.len(),
        1
    );

    put(&clip, b"clip of b"); // same size
    shoot::import(&card, "t").unwrap();
    let p = backup::plan(&ix, "t", &dest, &all()).unwrap();
    assert_eq!((p.selected, p.already_verified), (2, 1));
    assert!(freecard::plan(&ix, "t", false).unwrap().files.is_empty());
    let r = run();
    assert_eq!(
        (r.verified, r.already_verified, r.failed.len()),
        (1, 1, 0),
        "{r:?}"
    );
    let other = format!("{}.MP4", tagged("C0001", b"clip of b"));
    assert_eq!(
        std::fs::read(videos.join("C0001.MP4")).unwrap(),
        b"clip of a"
    );
    assert_eq!(std::fs::read(videos.join(other)).unwrap(), b"clip of b");
    let r = run();
    assert_eq!((r.already_verified, r.failed.len()), (2, 0), "{r:?}");

    // the first card again: the clip is known, with its backup
    put(&clip, b"clip of a");
    shoot::import(&card, "t").unwrap();
    assert_eq!(ix.videos().unwrap().len(), 2);
    let free = freecard::plan(&ix, "t", false).unwrap();
    assert_eq!(free.files.len(), 1);
    let hash = blake3::hash(b"clip of a").to_hex().to_string();
    assert_eq!(free.files[0].blake3, hash);
}

/// A photo whose name another file has in the backup fails; only its own damaged copy is replaced.
#[test]
fn a_backup_replaces_only_a_damaged_copy_of_the_same_photo() {
    let e = env("taken");
    let card = e.root.join("card");
    put(&card.join("DCIM/DSC1.ARW"), b"this photo");
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let src = ix.get("DSC1").unwrap().unwrap().src_path;
    let (local, remote) = (e.root.join("local"), e.root.join("remote"));
    let mut dests = vec![(
        local.clone(),
        Dest::Local(local.clone()),
        format!("local:{}", local.display()),
    )];
    if has_rclone() {
        let r = remote.display().to_string();
        dests.push((remote, Dest::Remote(r.clone()), r));
    } else {
        common::skip("rclone", "not on PATH (the remote half)");
    }
    for (root, dest, key) in &dests {
        let copy = root.join("t/DSC1.ARW");
        let run = || backup::run(&ix, "t", dest, &all(), &|_| {}, &AtomicBool::new(false)).unwrap();
        put(&copy, b"a photo of an older trip");
        for _ in 0..2 {
            let r = run();
            assert_eq!((r.verified, r.failed.len()), (0, 1), "{r:?}");
            assert_eq!(std::fs::read(&copy).unwrap(), b"a photo of an older trip");
        }
        std::fs::remove_file(&copy).unwrap(); // our own temp file
        assert_eq!(run().verified, 1);
        put(&copy, b"rot");
        let at = copy.display().to_string();
        ix.set_backup(&src, key, &at, "unverified", None).unwrap(); // as `check` does
        let r = run();
        assert_eq!((r.verified, r.failed.len()), (1, 0), "{r:?}");
        assert_eq!(std::fs::read(&copy).unwrap(), b"this photo");
    }
}

/// Free card deletes the recorded JPEG, so one in another folder than the RAW's is never recorded.
#[test]
fn s13_a18_a_jpeg_in_another_folder_is_not_the_card_photos_jpeg() {
    let e = env("archive-jpeg");
    let (card, archive) = (e.root.join("card"), e.root.join("archive"));
    put(&card.join("DCIM/DSC1.ARW"), b"raw");
    put(&archive.join("DSC1.ARW"), b"raw");
    put(&archive.join("DSC1.JPG"), b"jpeg");
    shoot::import(&card, "t").unwrap();
    let r = shoot::import(&archive, "t").unwrap();
    assert_eq!((r.imported, r.already_imported), (0, 1));
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    assert!(ix.get("DSC1").unwrap().unwrap().jpg_src.is_none());
    // the one beside the card's RAW is
    let jpg = card.join("DCIM/DSC1.JPG");
    put(&jpg, b"jpeg");
    shoot::import(&card, "t").unwrap();
    let src = ix.get("DSC1").unwrap().unwrap().jpg_src;
    assert_eq!(src, Some(jpg.display().to_string()));
}

#[test]
fn s13_a18_a_name_with_a_dot_gets_its_hash_at_the_end() {
    let e = env("dots");
    let card = e.root.join("card");
    put(&card.join("DCIM/100/IMG.0001.CR3"), b"one");
    put(&card.join("DCIM/101/IMG.0001.CR3"), b"two");
    shoot::import(&card, "t").unwrap();
    let ids: Vec<String> = photos_of("t").into_iter().map(|p| p.0).collect();
    assert_eq!(ids, ["IMG.0001".to_string(), tagged("IMG.0001", b"two")]);
}

/// Only Sony's thumbnails, sidecars and database files are ignored in silence, whatever folder is imported.
#[test]
fn s13_a17_photos_in_the_cameras_own_folders_are_not_hidden() {
    let e = env("own-folders");
    let card = e.root.join("card");
    put(&card.join("MISC/IMG_1.JPG"), b"lone");
    put(&card.join("MISC/DSC1.ARW"), b"raw");
    put(&card.join("MISC/DSC1.JPG"), b"its jpeg");
    put(&card.join("PRIVATE/XDROOT/CLIP.MXF"), b"mxf");
    let dump = card.join("dumps/card1/PRIVATE/M4ROOT");
    put(&dump.join("THMBNL/C0001T01.JPG"), b"thumb");
    put(&dump.join("MEDIAPRO.XML"), b"database");
    put(&card.join("AVF_INFO/AVIN0001.BNP"), b"database");
    let r = shoot::import(&card, "t").unwrap();
    assert_eq!((r.imported, r.jpeg_pairs), (2, 1));
    assert_eq!(r.left_out, [("mxf".to_string(), 1)].into());
}

/// A trip from before other cameras: no `jpg_name` column, the JPEG always copied as `.JPG`.
#[test]
fn an_older_trip_opens_and_imports_nothing_twice() {
    let e = env("old-index");
    let card = fake_card(&e.root);
    let d = card.join("DCIM/100MSDCF");
    shoot::import(&card, "t").unwrap();
    let before = (photos_of("t"), snapshot(&shoot::cache_dir()));
    let db = rusqlite::Connection::open(shoot::index_path("t")).unwrap();
    db.execute_batch("ALTER TABLE photos DROP COLUMN jpg_name;")
        .unwrap();
    drop(db);
    assert_eq!(photos_of("t"), before.0);
    let r = shoot::import(&card, "t").unwrap();
    assert_eq!((r.imported, r.already_imported), (0, 3));
    assert_eq!((photos_of("t"), snapshot(&shoot::cache_dir())), before);
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let dest = Dest::Local(e.root.join("dest"));
    let r = backup::run(&ix, "t", &dest, &all(), &|_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!((r.verified, r.failed.len()), (5, 0), "{:?}", r.failed);

    // the RAW is gone from the card, its JPEG stayed: still the same photo, not a new one
    std::fs::remove_file(d.join("DSC00001.ARW")).unwrap(); // our temp card
    let r = shoot::import(&card, "t").unwrap();
    assert_eq!((r.imported, r.already_imported), (0, 3));
}

#[test]
fn s13_a19_an_import_that_does_not_fit_writes_nothing() {
    let e = env("space");
    let card = fake_card(&e.root);
    // 8 TB that take no space here: a sparse file, as a camera JPEG so nothing tries to decode it
    let big = card.join("DCIM/100MSDCF/DSC00002.JPG");
    let size = 1u64 << 43;
    std::fs::File::create(&big).unwrap().set_len(size).unwrap();
    let needs = format!("needs {} bytes", size + 7 + 7 + 14 + 17);
    let err = shoot::import(&card, "t").unwrap_err().to_string();
    assert!(
        err.contains("Not enough space") && err.contains(&needs),
        "{err}"
    );
    let sel = trips::TripSel {
        name: "Trip".into(),
        start: "2000-01-01".into(),
        end: "2100-01-01".into(),
    };
    let root = e.root.join("trips");
    let err = trips::import(&card, &root, &[sel], &|_| {}, &AtomicBool::new(false))
        .unwrap_err()
        .to_string();
    assert!(
        err.contains(&needs) && err.contains("bytes are free"),
        "{err}"
    );
    for p in [shoot::data_dir(), shoot::cache_dir(), root] {
        assert!(!p.exists(), "{} was written", p.display());
    }

    // without it the import fits, and a later run needs no space for what is already there
    std::fs::remove_file(&big).unwrap(); // our temp card
    assert_eq!(shoot::import(&card, "t").unwrap().imported, 3);
}

#[test]
fn cull_skips_photos_that_are_not_raw() {
    let e = env("cull-jpeg");
    let card = e.root.join("card");
    put(&card.join("DCIM/PHONE.JPG"), b"lone");
    shoot::import(&card, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    let r = cull::suggest(&ix, &[], 1, &|_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!((r.skipped, r.measured, r.failed.len()), (1, 0, 0));
    assert!(ix.get("PHONE").unwrap().unwrap().suggestion.is_none());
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

/// S15-E9: a photo is `Checked` only when its copy is in place under its name, never when it is only written.
#[test]
fn s15_e9_a_photo_is_checked_only_after_its_copy_was_read_back() {
    let e = env("s15-steps");
    let card = fake_card(&e.root);
    let trip = shoot::cache_dir().join("t");
    let steps = RefCell::new(Vec::<(String, FileState)>::new());
    let run = || {
        let hear = |s: FileStep, _: u64, total: u64| {
            let name = s.path.file_name().unwrap().to_string_lossy().into_owned();
            assert_eq!(total, 3);
            match s.state {
                FileState::Copied => assert!(!trip.join(&name).exists(), "{name} not checked yet"),
                FileState::Checked => {
                    let (a, b) = (std::fs::read(&s.path), std::fs::read(trip.join(&name)));
                    assert_eq!(a.unwrap(), b.unwrap());
                    if name == "DSC00001.ARW" {
                        assert!(trip.join("DSC00001.JPG").exists(), "with its camera JPEG");
                    }
                }
                _ => {}
            }
            steps.borrow_mut().push((name, s.state));
        };
        shoot::import_steps(&card, "t", &|_| {}, &hear, &AtomicBool::new(false)).unwrap();
        steps.take()
    };
    let [one, two, three] = ["DSC00001.ARW", "DSC00002.ARW", "DSC00003.ARW"].map(String::from);
    use FileState::*;
    let both = |n: &String| [(n.clone(), Copied), (n.clone(), Checked)];
    assert_eq!(run(), [both(&one), both(&two), both(&three)].concat());
    // again, with one working copy gone: only that one is copied and checked
    std::fs::remove_file(trip.join(&two)).unwrap();
    assert_eq!(
        run(),
        [
            vec![(one, Already)],
            both(&two).to_vec(),
            vec![(three.clone(), Already)]
        ]
        .concat()
    );
    // a camera JPEG that another file keeps out of the trip: the photo is not reported as safely there
    std::fs::write(trip.join("DSC00003.JPG"), b"another file").unwrap();
    let raw = std::fs::read_dir(card.join("DCIM")).unwrap();
    let dir = raw
        .map(|d| d.unwrap().path())
        .find(|d| d.join(&three).exists());
    std::fs::write(dir.unwrap().join("DSC00003.JPG"), b"camera jpeg").unwrap();
    assert_eq!(run().last(), Some(&(three, Failed)));
}
