// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of the library (S04 items 35-38): the daily copy, pruning, the list and going back to a copy. The kill cases
//! are in `fp_library.rs`, the one about presets in `presets.rs`.

mod common;

use rawflow_core::edit::{EditDoc, EditError};
use rawflow_core::library::{
    copies, copy_plan, restore_copy, CopyKind, Library, LibraryCopy, Origin,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A library with one edited photo rated 3, in `<root>/library`; the photo is `<root>/photos/a.jpg`.
struct Rig {
    root: PathBuf,
    hash: String,
}

impl Rig {
    fn new(tag: &str) -> (Rig, Library) {
        let root = common::tmp_dir(tag).canonicalize().unwrap();
        let photo = root.join("photos/a.jpg");
        std::fs::create_dir_all(photo.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(16, 12, image::Rgb([90, 120, 60]))
            .save(&photo)
            .unwrap();
        let mut r = Rig {
            root,
            hash: String::new(),
        };
        let lib = r.open();
        lib.add_folder(&r.root.join("photos")).unwrap();
        r.hash = lib.ensure_hashed(&photo).unwrap();
        lib.set_rating(&r.hash, 3).unwrap();
        r.expose(&lib, "0.5");
        (r, lib)
    }

    fn dir(&self) -> PathBuf {
        self.root.join("library")
    }

    fn open(&self) -> Library {
        Library::open_in(&self.dir(), &self.root.join("cache")).unwrap()
    }

    fn backups(&self) -> PathBuf {
        self.dir().join("backups")
    }

    fn expose(&self, lib: &Library, ev: &str) {
        let mut d = EditDoc::default();
        d.set("basic.exposure_ev", ev).unwrap();
        assert!(lib.commit(&self.hash, &d, Origin::Edit, None).unwrap());
    }

    /// Rating and document of the photo.
    fn now(&self, lib: &Library) -> (u8, String) {
        let s = lib.state(&self.hash).unwrap();
        (s.rating, format!("{:?}", s.document))
    }

    fn files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.backups())
            .map(|rd| {
                rd.map(|e| e.unwrap().file_name().into_string().unwrap())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }
}

fn ids(all: &[LibraryCopy]) -> Vec<&str> {
    all.iter().map(|c| c.id.as_str()).collect()
}

fn age(p: &Path, t: SystemTime) {
    let f = std::fs::File::options().write(true).open(p).unwrap();
    f.set_modified(t).unwrap();
}

fn why(r: Result<impl std::fmt::Debug, EditError>) -> String {
    let e = r.unwrap_err();
    assert_eq!(e.code(), "E_LIBRARY_COPY", "{e}");
    e.to_string()
}

#[test]
fn s04_a68_the_first_open_of_a_day_writes_one_copy_with_what_the_wal_holds() {
    let (r, lib) = Rig::new("a68");
    let wal = std::fs::metadata(r.dir().join("library.db-wal")).unwrap();
    assert!(wal.len() > 0, "the edits are still in the WAL");
    let c = lib.copy_daily_on("2026-12-20").unwrap().unwrap();
    assert_eq!(c.id, "library-2026-12-20");
    assert_eq!((c.kind, c.date.as_str()), (CopyKind::Daily, "2026-12-20"));
    assert_eq!((c.photos, c.edits, c.problem), (Some(1), Some(1), None));
    assert_eq!(r.files(), ["library-2026-12-20.db"], "no temp file is left");
    // once a day, changed or not
    lib.set_rating(&r.hash, 5).unwrap();
    assert_eq!(lib.copy_daily_on("2026-12-20").unwrap(), None);
    assert!(lib.copy_daily_on("2026-12-21").unwrap().is_some());
    // the copy holds the older rating, and a photo without an edit is no edit
    let read = |day: &str| -> u8 {
        let file = r.backups().join(format!("library-{day}.db"));
        rusqlite::Connection::open(file)
            .unwrap()
            .query_row("SELECT rating FROM state", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!((read("2026-12-20"), read("2026-12-21")), (3, 5));
    lib.reset(&r.hash).unwrap();
    let c = lib.copy_daily_on("2026-12-22").unwrap().unwrap();
    assert_eq!((c.photos, c.edits), (Some(1), Some(0)));
    assert!(lib.copy_daily_on("yesterday").is_err());
    // the real clock
    lib.set_rating(&r.hash, 1).unwrap();
    assert!(lib.copy_daily().unwrap().is_some());
}

#[test]
fn s04_a69_no_copy_when_nothing_changed_or_there_is_no_photo() {
    let (r, lib) = Rig::new("a69");
    lib.copy_daily_on("2026-12-20").unwrap().unwrap();
    assert_eq!(lib.copy_daily_on("2026-12-21").unwrap(), None);
    // closing folds the WAL into the file, which is no change either
    drop(lib);
    let lib = r.open();
    assert_eq!(lib.copy_daily_on("2026-12-22").unwrap(), None);
    // the same bytes written again: compared, not copied, and not looked at again
    let db = r.dir().join("library.db");
    age(&db, SystemTime::now() + Duration::from_secs(5));
    assert_eq!(lib.copy_daily_on("2026-12-23").unwrap(), None);
    assert_eq!(r.files(), ["library-2026-12-20.db"]);
    lib.set_rating(&r.hash, 1).unwrap();
    assert!(lib.copy_daily_on("2026-12-24").unwrap().is_some());

    let root = common::tmp_dir("a69-empty");
    let empty = Library::open_in(&root.join("library"), &root.join("cache")).unwrap();
    assert_eq!(empty.copy_daily().unwrap(), None);
    assert!(!root.join("library/backups").exists());
}

/// The clock was years ahead for a while: the copy made then is no newer than a change made after it was put right.
#[test]
fn s04_a69_a_copy_from_the_future_does_not_stop_the_daily_one() {
    let (r, lib) = Rig::new("a69-future");
    lib.copy_daily_on("2030-01-03").unwrap().unwrap();
    let ahead = SystemTime::now() + Duration::from_secs(3 * 365 * 24 * 3600);
    age(&r.backups().join("library-2030-01-03.db"), ahead);
    lib.set_rating(&r.hash, 5).unwrap();
    assert!(lib.copy_daily_on("2026-12-20").unwrap().is_some());
    // the copy just made is the one compared with
    assert_eq!(lib.copy_daily_on("2026-12-21").unwrap(), None);
    lib.set_rating(&r.hash, 4).unwrap();
    assert!(lib.copy_daily_on("2026-12-22").unwrap().is_some());
}

#[test]
fn s04_a70_pruning_and_cleaning_touch_only_their_own_files() {
    let (r, lib) = Rig::new("a70");
    let long_ago = SystemTime::now() - Duration::from_secs(48 * 3600);
    std::fs::create_dir_all(r.backups()).unwrap();
    let mine = [
        "library-2020-01-01 copy.db",
        "library-2020-01-01.db.bak",
        "library-2020-01-01-120000-before-restore.db",
        "library-2020-01-01-120000-damaged.db",
        "library-2020-01-01.db.12345678.tmp.txt",
        "library-2020-01-01.db.1234.tmp",
        "notes.txt",
    ];
    let gone = ["library-2020-01-01.db.12345678.tmp"];
    for f in mine.iter().chain(&gone) {
        std::fs::write(r.backups().join(f), f).unwrap();
        age(&r.backups().join(f), long_ago);
    }
    // another process's copy, at work now
    let busy = r.backups().join("library-2026-12-01.db.87654321.tmp");
    std::fs::write(&busy, "half").unwrap();
    for (i, day) in (1..=10).enumerate() {
        lib.set_rating(&r.hash, (i % 5) as u8 + 1).unwrap();
        let day = format!("2026-12-{day:02}");
        assert!(lib.copy_daily_on(&day).unwrap().is_some(), "{day}");
    }
    let mut want: Vec<String> = mine.map(String::from).to_vec();
    want.push("library-2026-12-01.db.87654321.tmp".into());
    want.extend((4..=10).map(|d| format!("library-2026-12-{d:02}.db")));
    want.sort();
    assert_eq!(r.files(), want);
}

#[test]
fn s04_a71_the_list_keeps_a_row_for_a_copy_it_cannot_read() {
    let (r, lib) = Rig::new("a71");
    assert_eq!(copies(&r.dir()).unwrap(), []);
    lib.copy_daily_on("2026-12-20").unwrap();
    std::fs::write(r.backups().join("library-2026-12-21.db"), [7u8; 9000]).unwrap();
    std::fs::write(r.backups().join("library-2026-12-19.db"), "").unwrap();
    std::fs::write(r.backups().join("holiday.db"), "not ours").unwrap();
    let all = copies(&r.dir()).unwrap();
    let newest_first = [
        "library-2026-12-21",
        "library-2026-12-20",
        "library-2026-12-19",
    ];
    assert_eq!(ids(&all), newest_first);
    assert_eq!((all[0].photos, all[0].bytes), (None, 9000));
    assert!(all[0].problem.as_deref().unwrap().contains("damaged"));
    assert_eq!((all[1].photos, all[1].problem.as_ref()), (Some(1), None));
    assert!(all[2]
        .problem
        .as_deref()
        .unwrap()
        .contains("not a rawflow library"));
    // reading leaves no side files behind
    assert_eq!(r.files().len(), 4);
}

#[test]
fn s04_a72_a_damaged_newer_or_unknown_copy_is_refused_and_nothing_changes() {
    let (r, lib) = Rig::new("a72");
    lib.copy_daily_on("2026-12-20").unwrap();
    lib.set_rating(&r.hash, 5).unwrap();
    let good = r.backups().join("library-2026-12-20.db");
    let at = |day: &str| r.backups().join(format!("library-{day}.db"));
    // damaged past the first page: it opens, and only the full check finds it
    let mut bytes = std::fs::read(&good).unwrap();
    let n = bytes.len();
    bytes[8192..n - 4096].fill(0xA5);
    std::fs::write(at("2026-12-21"), bytes).unwrap();
    std::fs::copy(&good, at("2026-12-22")).unwrap();
    rusqlite::Connection::open(at("2026-12-22"))
        .unwrap()
        .execute("UPDATE meta SET value='9' WHERE key='schema_version'", [])
        .unwrap();
    std::fs::write(r.root.join("library-2026-12-23.db"), "outside").unwrap();
    drop(lib);
    let before = (
        r.files(),
        std::fs::read(r.dir().join("library.db")).unwrap(),
    );
    for (id, said) in [
        ("library-2026-12-21", "damaged"),
        ("library-2026-12-22", "a newer rawflow made it"),
    ] {
        assert!(why(copy_plan(&r.dir(), id)).contains(said), "{id}");
        assert!(why(restore_copy(&r.dir(), id)).contains(said), "{id}");
    }
    for id in [
        "library-2026-12-01",
        "../../library-2026-12-23",
        "library",
        "",
    ] {
        assert_eq!(restore_copy(&r.dir(), id).unwrap_err().code(), "E_ARG");
    }
    let after = (
        r.files(),
        std::fs::read(r.dir().join("library.db")).unwrap(),
    );
    assert!(before == after, "no file changed");
    assert_eq!(r.now(&r.open()).0, 5);
}

#[test]
fn s04_a73_restore_and_back_again_with_what_the_wal_held() {
    let (r, lib) = Rig::new("a73");
    let photo = r.root.join("photos/a.jpg");
    let original = std::fs::read(&photo).unwrap();
    let old = r.now(&lib);
    lib.copy_daily_on("2026-12-20").unwrap();
    lib.set_rating(&r.hash, 5).unwrap();
    r.expose(&lib, "1.5");
    let new = r.now(&lib);
    assert_ne!(old, new);
    let p = copy_plan(&r.dir(), "library-2026-12-20").unwrap();
    assert_eq!(
        (p.copy.photos, p.photos_now, p.edits_now),
        (Some(1), Some(1), Some(1))
    );
    // A crash leaves the newest edits in the WAL only: files as they are now, put back after the close.
    let names = ["library.db", "library.db-wal"].map(|n| r.dir().join(n));
    let crashed = names.each_ref().map(|p| std::fs::read(p).unwrap());
    assert!(!crashed[1].is_empty());
    drop(lib);
    for (p, bytes) in names.iter().zip(&crashed) {
        std::fs::write(p, bytes).unwrap();
    }

    let done = restore_copy(&r.dir(), "library-2026-12-20").unwrap();
    assert_eq!((done.copy, done.damaged), (p.copy, None));
    let kept = done.kept.unwrap();
    assert!(!names[1].exists(), "no old WAL beside the restored file");
    let lib = r.open();
    assert_eq!(r.now(&lib), old);
    assert!(lib.undo(&r.hash).unwrap(), "its history came back too");
    let all = copies(&r.dir()).unwrap();
    assert_eq!(ids(&all), [kept.as_str(), "library-2026-12-20"]);
    assert_eq!(all[0].kind, CopyKind::BeforeRestore);
    drop(lib);

    // and back, twice in one second
    let again = restore_copy(&r.dir(), &kept).unwrap().kept.unwrap();
    assert_ne!(again, kept);
    let lib = r.open();
    assert_eq!(r.now(&lib), new);
    assert_eq!(copies(&r.dir()).unwrap().len(), 3);
    assert_eq!(std::fs::read(&photo).unwrap(), original);
    // a restored library is a changed one: the next day gets its copy
    assert!(lib.copy_daily_on("2026-12-27").unwrap().is_some());
}

#[test]
fn s04_a74_a_restore_needs_the_library_to_itself() {
    let (r, lib) = Rig::new("a74");
    lib.copy_daily_on("2026-12-20").unwrap();
    lib.set_rating(&r.hash, 5).unwrap();
    // open in this rawflow, or another one
    let e = restore_copy(&r.dir(), "library-2026-12-20").unwrap_err();
    assert_eq!(e.code(), "E_LIBRARY_BUSY");
    lib.set_rating(&r.hash, 4).unwrap();
    drop(lib);
    // a rawflow from before the lock file: only its SQLite connection says so
    let old = rusqlite::Connection::open(r.dir().join("library.db")).unwrap();
    let n: i64 = old
        .query_row("SELECT COUNT(*) FROM photos", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
    let e = restore_copy(&r.dir(), "library-2026-12-20").unwrap_err();
    assert_eq!(e.code(), "E_LIBRARY_BUSY");
    assert!(!r.dir().join("library.db.restore").exists());
    drop(old);
    assert_eq!(r.now(&r.open()).0, 4);
    assert_eq!(r.files(), ["library-2026-12-20.db"]);
}

#[test]
fn s04_a76_a_damaged_library_can_be_restored_and_its_files_are_kept() {
    let (r, lib) = Rig::new("a76");
    lib.copy_daily_on("2026-12-20").unwrap();
    let old = r.now(&lib);
    drop(lib);
    let db = r.dir().join("library.db");
    std::fs::write(&db, [9u8; 5000]).unwrap();
    assert!(Library::open_in(&r.dir(), &r.root.join("cache")).is_err());
    let p = copy_plan(&r.dir(), "library-2026-12-20").unwrap();
    assert_eq!((p.photos_now, p.edits_now), (None, None));
    let done = restore_copy(&r.dir(), "library-2026-12-20").unwrap();
    assert_eq!(done.kept, None);
    let damaged = done.damaged.unwrap();
    assert_eq!(std::fs::read(&damaged).unwrap(), [9u8; 5000]);
    assert_eq!(r.now(&r.open()), old);
    // no library at all: nothing to keep
    std::fs::remove_file(&db).unwrap();
    let done = restore_copy(&r.dir(), "library-2026-12-20").unwrap();
    assert_eq!((done.kept, done.damaged), (None, None));
    assert_eq!(r.now(&r.open()), old);
}

/// SQLite reads a WAL beside a database as its own, whichever file it was written for.
#[test]
fn s04_a76_the_wal_of_a_library_that_is_gone_is_not_read_into_the_restored_one() {
    let (r, lib) = Rig::new("a76-wal");
    lib.copy_daily_on("2026-12-20").unwrap();
    let old = r.now(&lib);
    lib.set_rating(&r.hash, 5).unwrap();
    let wal = r.dir().join("library.db-wal");
    let bytes = std::fs::read(&wal).unwrap();
    assert!(!bytes.is_empty());
    drop(lib);
    std::fs::remove_file(r.dir().join("library.db")).unwrap();
    std::fs::write(&wal, &bytes).unwrap();
    let done = restore_copy(&r.dir(), "library-2026-12-20").unwrap();
    assert_eq!((done.kept, done.damaged), (None, None));
    assert!(!wal.exists());
    let files = r.files();
    let kept = files.iter().find(|f| f.ends_with("-damaged.db-wal"));
    let kept = r.backups().join(kept.unwrap());
    assert_eq!(std::fs::read(kept).unwrap(), bytes, "it is kept");
    assert_eq!(r.now(&r.open()), old);
}

/// SQLite rolls a journal back into whatever file has its name next: one a killed restore left is of another copy.
#[test]
fn s04_a76_the_journal_of_a_restore_cut_short_is_not_read_into_the_next_one() {
    let (r, lib) = Rig::new("a76-journal");
    lib.copy_daily_on("2026-12-20").unwrap();
    let old = r.now(&lib);
    drop(lib);
    // another copy, its first page changed and cut short before the commit
    let other = r.root.join("other.db");
    std::fs::copy(r.backups().join("library-2026-12-20.db"), &other).unwrap();
    let c = rusqlite::Connection::open(&other).unwrap();
    c.execute_batch(
        "PRAGMA journal_mode=DELETE; PRAGMA synchronous=OFF; CREATE TABLE more(x);
         INSERT INTO more WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 500)
           SELECT randomblob(4000) FROM n;
         PRAGMA cache_size=1; BEGIN; CREATE TABLE last(x); UPDATE more SET x = randomblob(4000);",
    )
    .unwrap();
    let journal = std::fs::read(r.root.join("other.db-journal")).unwrap();
    assert!(journal.starts_with(&[0xd9, 0xd5, 0x05, 0xf9]), "a real one");
    let left = r.dir().join("library.db.restore-journal");
    std::fs::write(&left, &journal).unwrap();
    restore_copy(&r.dir(), "library-2026-12-20").unwrap();
    assert!(!left.exists());
    let lib = r.open();
    assert_eq!(r.now(&lib), old);
    // the daily copy clears one away too
    std::fs::write(&left, &journal).unwrap();
    lib.set_rating(&r.hash, 5).unwrap();
    assert!(lib.copy_daily_on("2026-12-21").unwrap().is_some());
    assert!(!left.exists());
}
