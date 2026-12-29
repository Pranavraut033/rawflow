// SPDX-License-Identifier: GPL-3.0-or-later
//! S13 §3.8-3.11 (A8-A15): a trip's status, a backup of RAWs, edits and exports, the run log, and a restore. A
//! folder stands in for the card and for every destination; rclone sees an empty config. Nothing real is touched.

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::backup::{self, BackupParts, BackupRun, CopyState, Dest, Opts, Report, RunState};
use rawflow_core::edit;
use rawflow_core::library::{Flag, Library, Origin, PhotoInfo};
use rawflow_core::trips::{self, BackupRequest, TripAlso, TripSel, TripStatus, TripStep};
use rawflow_core::{freecard, shoot};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, UNIX_EPOCH};

static ENV: Mutex<()> = Mutex::new(());
static NEVER: AtomicBool = AtomicBool::new(false);
const TRIP: &str = "Lisbon";
const ALL: BackupParts = BackupParts {
    raws: true,
    edits: true,
    exports: true,
};

struct Rig {
    root: PathBuf,
    lib: Library,
    /// Hashes of DSC1, DSC2, DSC3.
    h: Vec<String>,
    _guard: MutexGuard<'static, ()>,
}

fn point_env_at(root: &Path) {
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
    assert!(shoot::data_dir().starts_with(root));
}

/// Three photos (one with a camera JPEG) and a video imported from a folder card as the trip Lisbon.
fn rig(name: &str) -> Rig {
    let guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!("rawflow-flow-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // our own temp dir from an earlier run
    std::fs::create_dir_all(&root).unwrap();
    temp::remove_at_end(&root);
    let root = root.canonicalize().unwrap();
    std::fs::write(root.join("empty.conf"), b"").unwrap();
    point_env_at(&root);
    let put = |p: &str, bytes: &[u8]| {
        let p = root.join("card").join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        let day = trips::day_number("2026-09-01").unwrap() as u64;
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(UNIX_EPOCH + Duration::from_secs(day * 86_400 + 43_200))
            .unwrap();
    };
    put("DCIM/100MSDCF/DSC1.ARW", b"raw-one");
    put("DCIM/100MSDCF/DSC1.JPG", b"jpg-one");
    put("DCIM/100MSDCF/DSC2.ARW", b"raw-two-longer");
    put("DCIM/100MSDCF/DSC3.ARW", b"raw-three-longest");
    put("PRIVATE/M4ROOT/CLIP/C0001.MP4", b"video-bytes");
    put("NOTE.TXT", b"not tracked");
    let day = "2026-09-01".to_string();
    let sel = TripSel {
        name: TRIP.into(),
        start: day.clone(),
        end: day,
    };
    let photos = root.join("photos");
    trips::import(&root.join("card"), &photos, &[sel], &|_| {}, &NEVER).unwrap();
    let lib = Library::open_default().unwrap();
    let id = lib.add_folder(&photos.join(TRIP)).unwrap();
    lib.scan(id, false, &|_| {}, &NEVER).unwrap();
    let hash = |n: u8| {
        lib.ensure_hashed(&photos.join(format!("{TRIP}/DSC{n}.ARW")))
            .unwrap()
    };
    let h = vec![hash(1), hash(2), hash(3)];
    Rig {
        root,
        lib,
        h,
        _guard: guard,
    }
}

impl Rig {
    fn contrast(&self, i: usize, v: &str) {
        let mut d = edit::implicit();
        d.set("contrast", v).unwrap();
        assert!(self.lib.commit(&self.h[i], &d, Origin::Edit, None).unwrap());
    }

    /// Stands in for an export of the photo as it is edited now.
    fn export(&self, i: usize) -> PathBuf {
        let p = self
            .root
            .join(format!("photos/Exports/{TRIP}/DSC{}.jpg", i + 1));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let edit = self.lib.edit_hash(&self.h[i]).unwrap().unwrap();
        std::fs::write(&p, format!("export of {i} {edit}")).unwrap();
        self.lib.mark_exported(&self.h[i], &p, &edit).unwrap();
        p
    }

    fn request(&self, parts: BackupParts) -> BackupRequest {
        BackupRequest {
            shoots: vec![TRIP.into()],
            folder: None,
            dest: Dest::Local(self.root.join("backup")),
            exports_dest: Some(Dest::Local(self.root.join("exports-backup"))),
            parts,
            opts: Opts {
                rejects: false,
                videos: true,
            },
        }
    }

    fn back_up(&self, parts: BackupParts) -> Report {
        trips::backup_trips(&self.lib, &self.request(parts), &|_| {}, &NEVER).unwrap()
    }

    fn check(&self) -> BackupRun {
        let mut r = backup::check(&self.lib, &[], &|_| {}, &NEVER).unwrap();
        r.remove(0)
    }

    fn status(&self) -> TripStatus {
        trips::status(&self.lib, Some(TRIP), None).unwrap()
    }

    fn step(&self) -> (TripStep, Option<TripAlso>) {
        let s = self.status();
        (s.next, s.also)
    }

    fn contrast_of(&self, i: usize) -> serde_json::Value {
        serde_json::to_value(self.lib.state(&self.h[i]).unwrap().document).unwrap()
    }
}

/// Path below `dir` → BLAKE3 of every file.
fn hashes(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.path() {
                p if p.is_dir() => stack.push(p),
                p => {
                    let rel = p.strip_prefix(dir).unwrap().display().to_string();
                    out.insert(rel, shoot::hash_file(&p).unwrap());
                }
            }
        }
    }
    out
}

fn has_rclone() -> bool {
    Command::new(backup::rclone())
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The whole flow on one trip, each step read back from the status; then the trips list and a rename.
#[test]
fn s13_a8_status_follows_a_trip_from_import_to_a_freed_card() {
    let r = rig("status");
    let s = r.status();
    assert_eq!((s.photos, s.rejects, s.never_exported), (3, 0, 3));
    assert_eq!((s.backup.raws.files, s.backup.videos.files), (4, 1));
    assert!(s.card.unwrap().present && s.folder.is_some() && s.backup.last_run.is_none());
    assert_eq!(r.step(), (TripStep::Cull, Some(TripAlso::Edit)));
    r.lib.set_flag(&r.h[2], Flag::Reject).unwrap();
    assert_eq!(r.step(), (TripStep::Edit, Some(TripAlso::BackUp)));
    r.contrast(0, "20");
    assert_eq!(r.step(), (TripStep::Export, Some(TripAlso::BackUp)));
    r.export(0);
    let s = r.status();
    assert_eq!(
        (s.rejects, s.edited, s.exported, s.never_exported),
        (1, 1, 1, 1)
    );
    assert_eq!(r.step(), (TripStep::Export, Some(TripAlso::BackUp)));
    r.export(1);
    assert_eq!(r.step(), (TripStep::BackUp, None));

    let rep = r.back_up(ALL);
    assert!(rep.failed.is_empty(), "{:?}", rep.failed);
    let s = r.status();
    let b = &s.backup;
    assert_eq!(
        (b.raws.files, b.raws.saved),
        (3, 3),
        "the reject does not count"
    );
    assert_eq!((b.edits.files, b.edits.saved), (2, 2));
    assert_eq!((b.exports.files, b.exports.saved), (2, 2));
    assert_eq!(b.raw_dests, [Dest::Local(r.root.join("backup"))]);
    assert_eq!(b.last_run.as_ref().unwrap().state, RunState::Verified);
    // 3 photo files and the video
    assert_eq!(s.card.unwrap().freeable, 4);
    assert_eq!(r.step(), (TripStep::FreeCard, None));

    // a later edit: exported file and backed-up edit are both out of date
    r.contrast(0, "30");
    let s = r.status();
    assert_eq!((s.changed, s.backup.edits.saved), (1, 1));
    r.export(0);
    assert_eq!(r.back_up(ALL).failed.len(), 0);

    let shoots = [TRIP.to_string()];
    let plan = trips::free_plan_all(&shoots, false).unwrap();
    assert!(!trips::freed(&shoots, &plan).unwrap());
    let out = trips::free_apply_all(&plan.id, &|_| {}, &NEVER).unwrap();
    assert_eq!(out.unwrap().deleted.len(), 4);
    let plan = trips::free_plan_all(&shoots, false).unwrap();
    assert!(plan.files.is_empty());
    assert!(trips::freed(&shoots, &plan).unwrap(), "done, not stuck");
    let card = r.status().card.unwrap();
    assert!(
        card.freed && card.on_card == 1,
        "the reject stays on the card"
    );
    assert_eq!(r.step(), (TripStep::Done, Some(TripAlso::OpenExports)));

    trips::rename(&r.lib, TRIP, "Porto").unwrap();
    let list = trips::list_status(&r.lib).unwrap();
    let s = list[0].status.as_ref().unwrap();
    assert_eq!((s.name.as_str(), s.next), ("Porto", TripStep::Done));
    assert!(s.backup.last_run.is_some(), "the runs follow the rename");
}

/// A look that v1's auto look chose is not an edit by the person after the migration either.
#[test]
fn s13_a8_a_migrated_auto_look_is_not_edited_by_hand() {
    let r = rig("migrated");
    r.contrast(0, "20");
    assert_eq!(r.step().0, TripStep::Export);
    let db = rusqlite::Connection::open(r.root.join("data/library/library.db")).unwrap();
    db.execute_batch(
        "UPDATE history SET origin = 'migrate'; UPDATE state SET look_source = 'auto'",
    )
    .unwrap();
    assert_eq!((r.status().edited, r.step().0), (1, TripStep::Cull));
    db.execute_batch("UPDATE state SET look_source = 'manual'")
        .unwrap();
    assert_eq!(r.step().0, TripStep::Export);
}

#[test]
fn s13_a8_a_card_never_freed_is_not_reported_as_freed() {
    let r = rig("unfreed");
    let shoots = [TRIP.to_string()];
    let plan = trips::free_plan_all(&shoots, false).unwrap();
    assert!(plan.files.is_empty(), "nothing is backed up yet");
    assert!(!trips::freed(&shoots, &plan).unwrap());
    std::fs::remove_dir_all(r.root.join("card")).unwrap();
    let plan = trips::free_plan_all(&shoots, false).unwrap();
    assert!(
        !trips::freed(&shoots, &plan).unwrap(),
        "a pulled card is not a freed one"
    );
    assert!(!r.status().card.unwrap().present);
}

/// S13 §3.8: a folder with no card gets edit and export, and a backup of its exports only.
#[test]
fn s13_a9_an_added_folder_backs_up_only_its_exports() {
    let r = rig("folder");
    let dir = r.root.join("scans");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("a.jpg");
    image::RgbImage::new(8, 8).save(&p).unwrap();
    let id = r.lib.add_folder(&dir).unwrap();
    let h = r.lib.ensure_hashed(&p).unwrap();
    let step = || {
        let s = trips::status(&r.lib, None, Some(id)).unwrap();
        assert!(s.card.is_none() && s.trip.is_none() && s.name == "scans");
        (s.next, s.also)
    };
    assert_eq!(step(), (TripStep::Edit, None));
    let edit = r.lib.edit_hash(&h).unwrap().unwrap();
    std::fs::write(r.root.join("a-out.jpg"), b"exported").unwrap();
    r.lib
        .mark_exported(&h, &r.root.join("a-out.jpg"), &edit)
        .unwrap();
    assert_eq!(step(), (TripStep::BackUp, None));
    let mut req = r.request(ALL);
    (req.shoots, req.folder) = (vec![], Some(id));
    let refused = trips::backup_trips(&r.lib, &req, &|_| {}, &NEVER).unwrap_err();
    assert_eq!(refused.code(), "E_IPC_ARG");
    (req.parts.raws, req.parts.edits) = (false, false);
    assert_eq!(trips::backup_trips_plan(&r.lib, &req).unwrap().exports, 1);
    let rep = trips::backup_trips(&r.lib, &req, &|_| {}, &NEVER).unwrap();
    assert_eq!((rep.exports, rep.runs.len()), (1, 1));
    assert!(r
        .root
        .join("exports-backup/scans/exports/a-out.jpg")
        .is_file());
    assert_eq!(step(), (TripStep::Done, Some(TripAlso::OpenExports)));
    // the folder of a card trip is that trip
    let lisbon = r.status().folder;
    let s = trips::status(&r.lib, None, lisbon).unwrap();
    assert_eq!(s.trip.as_deref(), Some(TRIP));
    // files not hashed yet count as not exported: the folder is not done
    let more = r.root.join("more");
    std::fs::create_dir_all(&more).unwrap();
    image::RgbImage::new(8, 9).save(more.join("b.jpg")).unwrap();
    let new = r.lib.add_folder(&more).unwrap();
    r.lib.scan(new, false, &|_| {}, &NEVER).unwrap();
    let s = trips::status(&r.lib, None, Some(new)).unwrap();
    assert_eq!((s.photos, s.never_exported), (1, 1));
    assert_eq!(s.next, TripStep::Edit);
    req.parts = BackupParts {
        exports: false,
        ..req.parts
    };
    let refused = trips::backup_trips_plan(&r.lib, &req).unwrap_err();
    assert_eq!(refused.code(), "E_IPC_ARG", "no part chosen");
}

#[test]
fn s13_a10_backup_holds_raws_edits_exports_and_the_card_manifest() {
    let r = rig("backup");
    r.contrast(0, "20");
    let out = r.export(0);
    let plan = trips::backup_trips_plan(&r.lib, &r.request(ALL)).unwrap();
    assert_eq!((plan.selected, plan.edits, plan.exports), (5, 1, 1));
    assert!(
        !r.root.join("backup").exists(),
        "a plan writes nothing there"
    );
    let rep = r.back_up(ALL);
    assert!(rep.failed.is_empty(), "{:?}", rep.failed);
    assert_eq!((rep.verified, rep.edits, rep.exports), (5, 1, 1));
    let b = r.root.join("backup").join(TRIP);
    let manifest = std::fs::read_to_string(b.join("layout/manifest.tsv")).unwrap();
    assert!(manifest.contains("DCIM/100MSDCF/DSC1.ARW") && manifest.contains("NOTE.TXT"));
    assert!(b.join("layout/files/NOTE.TXT").is_file());
    let copy = r
        .root
        .join(format!("exports-backup/{TRIP}/exports/DSC1.jpg"));
    let first = std::fs::read(&out).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), first);
    let edits = || hashes(&b.join("edits"));
    assert_eq!(edits().len(), 1);

    // a new export and a new edit go beside the old ones; nothing in a backup is overwritten
    r.contrast(0, "40");
    r.export(0);
    assert!(r.back_up(ALL).failed.is_empty());
    assert_eq!(std::fs::read(&copy).unwrap(), first);
    assert_eq!(hashes(copy.parent().unwrap()).len(), 2);
    assert_eq!(edits().len(), 2);
    let before = hashes(&r.root.join("backup"));
    assert_eq!(r.back_up(ALL).bytes, 0, "a third run copies nothing");
    assert_eq!(hashes(&r.root.join("backup")), before);

    let runs = backup::runs(&r.lib).unwrap();
    assert_eq!(runs.len(), 3);
    let first = runs.last().unwrap();
    assert_eq!(
        (first.trip.as_str(), first.state),
        (TRIP, RunState::Verified)
    );
    assert_eq!(
        (first.raws, first.videos, first.edits, first.exports),
        (4, 1, 1, 1)
    );
    assert_eq!(first.dest, Some(Dest::Local(r.root.join("backup"))));
    assert!(first.verified_at.is_some() && first.failed == 0);
}

/// An exports destination that cannot be written fails its files; the RAWs that got there are logged.
#[test]
fn s13_a10_one_failing_destination_still_logs_the_other() {
    let r = rig("half");
    (0..3).for_each(|i| drop(r.export(i)));
    std::fs::write(r.root.join("exports-backup"), b"a file, not a folder").unwrap();
    let rep = r.back_up(ALL);
    assert_eq!((rep.verified, rep.exports, rep.failed.len()), (5, 0, 3));
    let run = &backup::runs(&r.lib).unwrap()[0];
    assert_eq!((run.raws, run.failed), (4, 3));
    assert_eq!(run.state, RunState::Incomplete);
    let s = r.status();
    assert_eq!(s.next, TripStep::BackUp, "failed is not left out");
    assert_eq!(
        s.exports_dirs,
        [r.root.join(format!("photos/Exports/{TRIP}"))]
    );
    // leaving them out is the person's choice
    r.back_up(BackupParts {
        exports: false,
        ..ALL
    });
    assert_eq!(r.step().0, TripStep::FreeCard);
}

/// A card is told by its content, not its path, and what a layout holds is never replaced.
#[test]
fn s13_a10_another_card_at_the_same_path_leaves_the_layout_alone() {
    let r = rig("cards");
    r.back_up(ALL);
    let (card, layout) = (
        r.root.join("card"),
        r.root.join("backup").join(TRIP).join("layout"),
    );
    // the same card, a file on it changed since
    std::fs::write(card.join("NOTE.TXT"), b"changed on the card").unwrap();
    assert!(r.back_up(ALL).failed.is_empty());
    let first = std::fs::read(layout.join("files/NOTE.TXT")).unwrap();
    assert_eq!(first, b"not tracked");
    let manifest = std::fs::read_to_string(layout.join("manifest.tsv")).unwrap();
    assert!(manifest.contains("11\tNOTE.TXT"), "{manifest}");
    let before = hashes(&layout);
    assert_eq!(before.len(), 3, "the changed one is beside it: {before:?}");
    // another card: same names and sizes, other content
    for (n, bytes) in [
        ("DSC1.ARW", "RAW-one"),
        ("DSC1.JPG", "JPG-one"),
        ("DSC2.ARW", "RAW-two-longer"),
        ("DSC3.ARW", "RAW-three-longest"),
        ("DSC4.ARW", "a new photo"),
    ] {
        std::fs::write(card.join("DCIM/100MSDCF").join(n), bytes).unwrap();
    }
    std::fs::write(card.join("PRIVATE/M4ROOT/CLIP/C0001.MP4"), b"VIDEO-bytes").unwrap();
    std::fs::write(card.join("NOTE.TXT"), b"of another card").unwrap();
    let rep = r.back_up(BackupParts {
        exports: false,
        ..ALL
    });
    assert!(rep.layout.is_none());
    assert_eq!(hashes(&layout), before);

    // the same card again, with a manifest that cannot be read: a failure, not a new manifest
    std::fs::write(card.join("DCIM/100MSDCF/DSC1.ARW"), b"raw-one").unwrap();
    std::fs::write(card.join("PRIVATE/M4ROOT/CLIP/C0001.MP4"), b"video-bytes").unwrap();
    std::fs::write(layout.join("manifest.tsv"), [0xff, 0xfe]).unwrap();
    let rep = r.back_up(ALL);
    assert_eq!(
        (rep.failed.len(), rep.runs.len()),
        (1, 1),
        "{:?}",
        rep.failed
    );
    assert_eq!(
        std::fs::read(layout.join("manifest.tsv")).unwrap(),
        [0xff, 0xfe]
    );
}

/// The folder the originals are in is no backup of them.
#[test]
fn s13_a10_a_file_is_no_copy_of_itself() {
    let r = rig("itself");
    let out = r.root.join(format!("photos/{TRIP}/exports/DSC1.jpg"));
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(&out, b"exported").unwrap();
    let edit = r.lib.edit_hash(&r.h[0]).unwrap().unwrap();
    r.lib.mark_exported(&r.h[0], &out, &edit).unwrap();
    let photos = r.root.join("photos");
    let mut to = vec![Dest::Local(photos.clone())];
    if has_rclone() {
        to.push(Dest::Remote(photos.display().to_string()));
    }
    for dest in to {
        let mut req = r.request(ALL);
        (req.dest, req.exports_dest) = (dest, None);
        let rep = trips::backup_trips(&r.lib, &req, &|_| {}, &NEVER).unwrap();
        // 4 photo files and the export; the video is really copied from the card
        assert_eq!((rep.verified, rep.exports), (1, 0));
        assert_eq!(rep.failed.len(), 5, "{:?}", rep.failed);
        let b = r.status().backup;
        assert_eq!((b.raws.saved, b.exports.saved), (0, 0));
    }
    let plan = trips::free_plan_all(&[TRIP.to_string()], false).unwrap();
    assert!(plan.files.iter().all(|f| f.card_path.ends_with(".MP4")));
}

/// The log says what this run found, not what an earlier one did.
#[test]
fn s13_a10_a_run_logs_only_what_it_verified() {
    let r = rig("honest");
    r.back_up(ALL);
    // the library copy of one photo is gone, and the backup is empty
    std::fs::remove_file(r.root.join(format!("photos/{TRIP}/DSC2.ARW"))).unwrap();
    std::fs::remove_dir_all(r.root.join("backup")).unwrap();
    assert_eq!(r.back_up(ALL).failed.len(), 1);
    let run = &backup::runs(&r.lib).unwrap()[0];
    assert_eq!(
        (run.raws, run.failed, run.state),
        (3, 1, RunState::Incomplete)
    );
    // a remote's verified files are skipped: the run keeps the time they were read
    if !has_rclone() {
        return;
    }
    let mut req = r.request(BackupParts {
        exports: false,
        ..ALL
    });
    let remote = r.root.join("remote").display().to_string();
    req.dest = Dest::Remote(remote.clone());
    trips::backup_trips(&r.lib, &req, &|_| {}, &NEVER).unwrap();
    let db = rusqlite::Connection::open(shoot::index_path(TRIP)).unwrap();
    db.execute(
        "UPDATE backups SET verified_at = '2026-11-02 10:00:00' WHERE remote = ?1",
        [&remote],
    )
    .unwrap();
    drop(db);
    trips::backup_trips(&r.lib, &req, &|_| {}, &NEVER).unwrap();
    let run = &backup::runs(&r.lib).unwrap()[0];
    assert_eq!(run.verified_at.as_deref(), Some("2026-11-02T10:00:00Z"));
}

#[test]
fn s13_a11_check_tells_a_missing_drive_from_a_damaged_copy() {
    let r = rig("check");
    r.export(0);
    r.back_up(ALL);
    let (at, away) = (r.root.join("backup"), r.root.join("away"));
    let verified = r.check();
    assert_eq!((verified.state, verified.damaged), (RunState::Verified, 0));

    std::fs::rename(&at, &away).unwrap();
    let run = r.check();
    assert_eq!((run.state, run.damaged), (RunState::Unreachable, 0));
    assert_eq!(run.verified_at, verified.verified_at);
    std::fs::rename(&away, &at).unwrap();
    assert_eq!(r.check().state, RunState::Verified);

    std::fs::write(at.join(TRIP).join("DSC2.ARW"), b"raw-two-lonGer").unwrap();
    let run = r.check();
    assert_eq!((run.state, run.damaged), (RunState::Damaged, 1));
    let s = r.status();
    assert_eq!((s.backup.raws.files, s.backup.raws.saved), (4, 3));
    let plan = trips::free_plan_all(&[TRIP.to_string()], false).unwrap();
    assert!(plan
        .files
        .iter()
        .all(|f| !f.card_path.ends_with("DSC2.ARW")));
    // not answering does not make a damaged copy good again
    std::fs::rename(&at, &away).unwrap();
    let run = r.check();
    assert_eq!((run.state, run.damaged), (RunState::Damaged, 1));
    assert_eq!(run.connected, Some(false));
}

/// Runs share copies: one found damaged is damaged in every run that lists it.
#[test]
fn s13_a11_a_damaged_copy_counts_in_every_run_that_lists_it() {
    let r = rig("shared");
    r.export(0);
    r.back_up(ALL);
    let second = r.back_up(ALL).runs[0];
    assert_eq!(r.status().backup.exports.saved, 1);
    let copy = format!("exports-backup/{TRIP}/exports/DSC1.jpg");
    std::fs::write(r.root.join(copy), b"rot").unwrap();
    backup::check(&r.lib, &[second], &|_| {}, &NEVER).unwrap();
    let runs = backup::runs(&r.lib).unwrap();
    assert!(
        runs.iter().all(|b| b.state == RunState::Damaged),
        "{runs:?}"
    );
    assert_eq!(r.status().backup.exports.saved, 0);
    // the next backup writes a good copy beside it
    assert!(r.back_up(ALL).failed.is_empty());
    assert_eq!(r.status().backup.exports.saved, 1);
}

#[test]
fn s13_a12_restore_gives_back_the_same_bytes_and_edits() {
    let r = rig("restore");
    r.contrast(0, "20");
    r.lib.version_add(&r.h[0], Some("B&W")).unwrap();
    r.contrast(0, "-35");
    r.lib.set_rating(&r.h[1], 4).unwrap();
    let info = PhotoInfo {
        title: "Tram".into(),
        ..Default::default()
    };
    r.lib.info_set(&r.h[1], &info).unwrap();
    r.export(0);
    r.lib.set_flag(&r.h[2], Flag::Reject).unwrap(); // its RAW is left out, its edit is not
    let run = r.back_up(ALL).runs[0];
    let backed_up = (
        hashes(&r.root.join("backup")),
        hashes(&r.root.join("exports-backup")),
    );
    let edit = r.contrast_of(0);

    // another Mac: the run log is all that is carried over
    let lost = r.root.join("data-lost");
    std::fs::rename(r.root.join("data"), &lost).unwrap();
    let fresh = Library::open_default().unwrap();
    let old = rusqlite::Connection::open(lost.join("library/library.db")).unwrap();
    old.execute(
        "ATTACH ?1 AS new",
        [r.root.join("data/library/library.db").to_str()],
    )
    .unwrap();
    old.execute_batch("INSERT INTO new.backup_runs SELECT * FROM main.backup_runs")
        .unwrap();
    drop(old);

    let to = r.root.join("restored");
    let plan = backup::restore_plan(&fresh, run, &to).unwrap();
    assert_eq!(
        (plan.raws, plan.videos, plan.edits, plan.exports),
        (3, 1, 3, 1)
    );
    assert_eq!((plan.already_there, plan.edits_kept), (0, 0));
    assert!(!to.exists(), "a plan copies nothing");
    let rep = backup::restore_apply(&fresh, &plan.id, &|_| {}, &NEVER).unwrap();
    assert!(rep.failed.is_empty(), "{:?}", rep.failed);
    assert_eq!((rep.copied, rep.edits_applied, rep.edits_kept), (8, 2, 0));
    assert_eq!(rep.edits_no_photo, 1);
    let got = hashes(&to);
    for n in ["DSC1.ARW", "DSC1.JPG", "DSC2.ARW"] {
        let card = r.root.join("card/DCIM/100MSDCF").join(n);
        assert_eq!(
            got[&format!("{TRIP}/{n}")],
            shoot::hash_file(&card).unwrap()
        );
    }
    let export = &got[&format!("Exports/{TRIP}/DSC1.jpg")];
    assert_eq!(*export, backed_up.1[&format!("{TRIP}/exports/DSC1.jpg")]);
    assert!(got.contains_key(&format!("{TRIP}/videos/C0001.MP4")));
    assert_eq!(got.len(), 8, "no leftovers: {got:?}");

    let doc = |i: usize| serde_json::to_value(fresh.state(&r.h[i]).unwrap().document).unwrap();
    assert_eq!(doc(0), edit);
    let v = fresh.versions(&r.h[0]).unwrap();
    assert_eq!((v.open, v.versions.len()), (2, 2));
    fresh.version_switch(&r.h[0], 1).unwrap();
    assert!(doc(0).to_string().contains("20"));
    fresh.version_switch(&r.h[0], 2).unwrap();
    assert_eq!(fresh.state(&r.h[1]).unwrap().rating, 4);
    assert_eq!(fresh.info_get(&r.h[1]).unwrap(), info);
    assert!(rep.folder.is_some());

    // again: nothing to do, nothing changed
    let again = backup::restore_apply(&fresh, &plan.id, &|_| {}, &NEVER).unwrap();
    assert_eq!((again.copied, again.already_there), (0, 8));
    assert_eq!((again.edits_applied, again.edits_kept), (0, 1));
    assert_eq!(hashes(&to), got);
    assert_eq!(doc(0), edit);
    // the backup was only read
    assert_eq!(hashes(&r.root.join("backup")), backed_up.0);
    assert_eq!(hashes(&r.root.join("exports-backup")), backed_up.1);
}

#[test]
fn s13_a13_restore_never_replaces_an_edit_or_a_file() {
    let r = rig("keep");
    r.contrast(0, "20");
    r.contrast(1, "20");
    let run = r.back_up(ALL).runs[0];
    r.contrast(0, "-60");
    r.lib.reset(&r.h[1]).unwrap();
    let mine = r.contrast_of(0);
    let to = r.root.join("restored");
    std::fs::create_dir_all(to.join(TRIP)).unwrap();
    std::fs::write(to.join(TRIP).join("DSC3.ARW"), b"something else").unwrap();
    // one damaged copy in the backup
    let copy = r.root.join("backup").join(TRIP).join("DSC2.ARW");
    std::fs::write(&copy, b"rotten").unwrap();

    let plan = backup::restore_plan(&r.lib, run, &to).unwrap();
    assert_eq!(plan.edits_kept, 1);
    let rep = backup::restore_apply(&r.lib, &plan.id, &|_| {}, &NEVER).unwrap();
    assert_eq!((rep.edits_applied, rep.edits_kept), (1, 1));
    assert_eq!(r.contrast_of(0), mine);
    assert!(r.contrast_of(1).to_string().contains("20"));
    let failed: Vec<&str> = rep.failed.iter().map(|f| f.file.as_str()).collect();
    assert_eq!(failed, ["Lisbon/DSC3.ARW", "Lisbon/DSC2.ARW"]);
    let kept = std::fs::read(to.join(TRIP).join("DSC3.ARW")).unwrap();
    assert_eq!(kept, b"something else");
    assert!(!to.join(TRIP).join("DSC2.ARW").exists());
    // the copy repaired, the same plan finishes the rest
    std::fs::write(&copy, b"raw-two-longer").unwrap();
    let rep = backup::restore_apply(&r.lib, &plan.id, &|_| {}, &NEVER).unwrap();
    assert_eq!((rep.copied, rep.failed.len()), (1, 1));

    // refused: inside the backup, a relative path, a plan edited by hand, a missing drive
    let no = |to: &Path| backup::restore_plan(&r.lib, run, to).unwrap_err();
    no(&r.root.join("backup/x"));
    no(Path::new("restored"));
    let saved = freecard::plans_dir().join(format!("{}.restore.json", plan.id));
    let text = std::fs::read_to_string(&saved).unwrap();
    for (was, is) in [
        ("DSC1.ARW", "DSC9.ARW"),
        ("restored/Lisbon\"", "elsewhere\""),
    ] {
        assert!(text.contains(was));
        std::fs::write(&saved, text.replace(was, is)).unwrap();
        assert!(backup::restore_apply(&r.lib, &plan.id, &|_| {}, &NEVER).is_err());
    }
    // a run log with a path that leaves the backup
    let db = rusqlite::Connection::open(r.root.join("data/library/library.db")).unwrap();
    let up = "UPDATE backup_runs SET files = replace(files, 'Lisbon/DSC1.ARW', '../../DSC1.ARW')";
    assert_eq!(db.execute(up, []).unwrap(), 1);
    drop(db);
    assert!(no(&to).to_string().contains("outside its folder"));
    std::fs::write(&saved, text).unwrap();
    std::fs::rename(r.root.join("backup"), r.root.join("away")).unwrap();
    assert!(no(&to).to_string().contains("connect its drive"));
}

/// The same flow through rclone (a plain folder as the remote).
#[test]
fn s13_a14_a_remote_backs_up_checks_and_restores() {
    if !has_rclone() {
        assert!(
            std::env::var_os("RAWFLOW_NO_SKIP").is_none(),
            "rclone is missing"
        );
        return eprintln!("skipped: no rclone");
    }
    let r = rig("remote");
    r.contrast(0, "20");
    r.export(0);
    let remote = r.root.join("remote").display().to_string();
    let mut req = r.request(ALL);
    req.dest = Dest::Remote(remote.clone());
    req.exports_dest = None; // beside the RAWs
    let go = || trips::backup_trips(&r.lib, &req, &|_| {}, &NEVER).unwrap();
    let rep = go();
    assert!(rep.failed.is_empty(), "{:?}", rep.failed);
    assert_eq!((rep.verified, rep.edits, rep.exports), (5, 1, 1));
    let first = hashes(&r.root.join("remote"));
    r.contrast(0, "50");
    r.export(0);
    let rep = go();
    assert!(rep.failed.is_empty(), "{:?}", rep.failed);
    let now = hashes(&r.root.join("remote"));
    assert!(
        first.iter().all(|(k, v)| now[k] == *v),
        "nothing was overwritten"
    );
    assert_eq!(now.len(), first.len() + 2);
    let all = backup::check(&r.lib, &[], &|_| {}, &NEVER).unwrap();
    assert!(all.iter().all(|b| b.state == RunState::Verified), "{all:?}");

    let to = r.root.join("restored");
    let plan = backup::restore_plan(&r.lib, rep.runs[0], &to).unwrap();
    let rep = backup::restore_apply(&r.lib, &plan.id, &|_| {}, &NEVER).unwrap();
    assert!(rep.failed.is_empty(), "{:?}", rep.failed);
    assert_eq!((rep.copied, rep.edits_kept), (7, 1));

    std::fs::remove_file(r.root.join("remote").join(TRIP).join("DSC3.ARW")).unwrap();
    let freeable = || {
        let plan = trips::free_plan_all(&[TRIP.to_string()], false).unwrap();
        plan.files.iter().any(|f| f.card_path.ends_with("DSC3.ARW"))
    };
    assert!(freeable());
    assert_eq!(r.check().state, RunState::Damaged);
    assert!(!freeable(), "a lost remote copy frees nothing");
}

#[test]
fn s13_a15_an_older_library_opens_and_logs_backups() {
    let r = rig("older");
    let data = r.root.join("old");
    std::fs::create_dir_all(&data).unwrap();
    let old = rusqlite::Connection::open(data.join("library.db")).unwrap();
    old.execute_batch(include_str!("fixtures/library-before-photo-info.sql"))
        .unwrap();
    drop(old);
    let h = "4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a";
    for _ in 0..2 {
        let lib = Library::open_in(&data, &r.root.join("cache")).unwrap();
        assert!(backup::runs(&lib).unwrap().is_empty());
        assert_eq!(lib.state(h).unwrap().rating, 4);
        assert_eq!(lib.history(h).unwrap().len(), 2);
    }
    let lib = Library::open_in(&data, &r.root.join("cache")).unwrap();
    let rep = trips::backup_trips(&lib, &r.request(ALL), &|_| {}, &NEVER).unwrap();
    assert_eq!(backup::runs(&lib).unwrap()[0].id, rep.runs[0]);
}

#[cfg(feature = "failpoints")]
#[test]
fn s13_a12_a_restore_stopped_part_way_finishes_on_rerun() {
    use rawflow_core::failpoint::{self, Action};
    let _fp = failpoint::Guard::new();
    let r = rig("fp");
    let run = r.back_up(ALL).runs[0];
    let to = r.root.join("restored");
    let plan = backup::restore_plan(&r.lib, run, &to).unwrap();
    failpoint::set("backup.restore.mid", Action::Error);
    assert!(backup::restore_apply(&r.lib, &plan.id, &|_| {}, &NEVER).is_err());
    failpoint::clear();
    assert_eq!(hashes(&to).len(), 1, "the file that was done stays");
    let rep = backup::restore_apply(&r.lib, &plan.id, &|_| {}, &NEVER).unwrap();
    assert_eq!((rep.already_there, rep.copied, rep.failed.len()), (1, 4, 0));
}

/// Auto that corrects is the person's own edit; an automatic look is not.
#[test]
fn s15_auto_on_request_counts_as_working_on_the_trip() {
    let r = rig("s15-by-hand");
    let auto = |i: usize, ev: &str, why| {
        let mut doc = edit::implicit();
        doc.set("exposure_ev", ev).unwrap();
        r.lib.commit(&r.h[i], &doc, Origin::Auto, why).unwrap();
    };
    auto(0, "0.5", Some("a look"));
    assert_ne!(r.step().0, TripStep::Export);
    auto(0, "0.7", None);
    assert_eq!(r.step().0, TripStep::Export);
}

#[test]
fn s15_backup_photos_name_the_copy_that_is_missing_or_changed() {
    let r = rig("s15-photos");
    r.contrast(0, "20");
    let run = r.back_up(ALL).runs[0];
    let db = rusqlite::Connection::open(r.lib.dir().join("library.db")).unwrap();
    let log = || -> String {
        db.query_row("SELECT files FROM backup_runs", [], |r| r.get(0))
            .unwrap()
    };
    let before = log();
    assert!(
        !before.contains("bad"),
        "nothing new in a good backup's log"
    );
    let row = |n: &str| {
        let all = backup::photos(&r.lib, run).unwrap();
        assert_eq!(all.len(), 4, "three photos and the video");
        all.into_iter().find(|p| p.name == n).unwrap()
    };
    let one = row("DSC1.ARW");
    assert_eq!((one.photo.as_ref(), one.files), (Some(&r.h[0]), 3));
    assert_eq!(one.state, CopyState::Matches);
    r.check();
    assert_eq!(log(), before, "a check that finds nothing changes no byte");

    let at = r.root.join("backup").join(TRIP);
    let jpg = std::fs::read(at.join("DSC1.JPG")).unwrap();
    std::fs::remove_file(at.join("DSC1.JPG")).unwrap();
    std::fs::write(at.join("DSC2.ARW"), b"raw-two-lonGer").unwrap();
    r.check();
    let one = row("DSC1.ARW");
    assert_eq!(one.state, CopyState::Missing);
    assert_eq!(one.bad.len(), 1);
    assert_eq!(one.bad[0].path, format!("{TRIP}/DSC1.JPG"));
    assert_eq!(row("DSC2.ARW").state, CopyState::Changed);
    assert_eq!(row("DSC3.ARW").state, CopyState::Matches);
    // a drive that is away leaves the last answer
    std::fs::rename(r.root.join("backup"), r.root.join("away")).unwrap();
    r.check();
    assert_eq!(row("DSC2.ARW").state, CopyState::Changed);
    std::fs::rename(r.root.join("away"), r.root.join("backup")).unwrap();
    // and a copy that is good again loses its note
    std::fs::write(at.join("DSC1.JPG"), jpg).unwrap();
    r.check();
    assert_eq!(row("DSC1.ARW").state, CopyState::Matches);

    // a log from before the notes: damaged, but not known where; one note does not explain two
    db.execute("UPDATE backup_runs SET files = ?1, damaged = 2", [before])
        .unwrap();
    assert_eq!(row("DSC3.ARW").state, CopyState::Unknown);
}
