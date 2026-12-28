// SPDX-License-Identifier: GPL-3.0-or-later
//! Versions of one photo (S05 item 18) and their export (S08 item 21).

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::edit::{self, EditError};
use rawflow_core::export::{plan, run, ExportPlan, ExportReport, ExportSettings, Scope};
use rawflow_core::library::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

struct Rig {
    lib: Library,
    root: PathBuf,
    h: String,
}

/// A library with one hashed JPEG, `photos/a.jpg`.
fn rig(tag: &str) -> Rig {
    let root = std::env::temp_dir().join(format!("rawflow-versions-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    temp::remove_at_end(&root);
    std::fs::create_dir_all(root.join("photos")).unwrap();
    std::fs::create_dir_all(root.join("dest")).unwrap();
    let root = root.canonicalize().unwrap();
    let p = root.join("photos/a.jpg");
    image::RgbImage::from_pixel(32, 24, image::Rgb([90, 120, 60]))
        .save(&p)
        .unwrap();
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    lib.add_folder(&root.join("photos")).unwrap();
    let h = lib.ensure_hashed(&p).unwrap();
    Rig { lib, root, h }
}

fn code<T: std::fmt::Debug>(r: Result<T, EditError>) -> &'static str {
    r.unwrap_err().code()
}

impl Rig {
    fn contrast(&self, v: &str) {
        let mut d = edit::implicit();
        d.set("contrast", v).unwrap();
        assert!(self.lib.commit(&self.h, &d, Origin::Edit, None).unwrap());
    }

    /// The contrast of the photo's edit, 0 when unset.
    fn now(&self) -> f64 {
        contrast_of(&self.lib, &self.h)
    }

    fn open(&self) -> u32 {
        self.lib.versions(&self.h).unwrap().open
    }

    fn names(&self) -> Vec<String> {
        let v = self.lib.versions(&self.h).unwrap();
        v.versions.into_iter().map(|v| v.name).collect()
    }

    fn slots(&self) -> Vec<u32> {
        let v = self.lib.versions(&self.h).unwrap();
        v.versions.into_iter().map(|v| v.slot).collect()
    }

    fn rows(&self) -> i64 {
        rusqlite::Connection::open(self.root.join("data/library.db"))
            .unwrap()
            .query_row("SELECT COUNT(*) FROM versions", [], |r| r.get(0))
            .unwrap()
    }

    fn at(&self) -> (u32, f64) {
        (self.open(), self.now())
    }

    fn undo(&self) -> (u32, f64) {
        assert!(self.lib.undo(&self.h).unwrap());
        self.at()
    }

    fn redo(&self) -> (u32, f64) {
        assert!(self.lib.redo(&self.h).unwrap());
        self.at()
    }

    fn settings(&self, every_version: bool) -> ExportSettings {
        ExportSettings {
            dest: self.root.join("dest"),
            every_version,
            ..ExportSettings::default()
        }
    }

    fn plan(&self, s: &ExportSettings) -> ExportPlan {
        plan(&self.lib, &[ItemKey::Hash(self.h.clone())], s).unwrap()
    }

    fn run(&self, p: &ExportPlan) -> ExportReport {
        run(&self.lib, p, &|_| {}, &AtomicBool::new(false)).unwrap()
    }

    /// Plans and runs; the names of the files written.
    fn export(&self, s: &ExportSettings) -> Vec<String> {
        let p = self.plan(s);
        assert!(p.skipped.is_empty(), "{p:?}");
        let r = self.run(&p);
        assert!(r.failed.is_empty() && r.stopped.is_none(), "{r:?}");
        assert_eq!(r.written.len(), p.items.len());
        targets(&p)
    }
}

fn targets(p: &ExportPlan) -> Vec<String> {
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    p.items.iter().map(|i| name(&i.target_path)).collect()
}

fn contrast_of(lib: &Library, h: &str) -> f64 {
    let StateDoc::Current(d) = lib.state(h).unwrap().document else {
        panic!("not current")
    };
    let v: serde_json::Value = serde_json::from_str(&d.to_canonical_json()).unwrap();
    let ops = v["ops"].as_array().cloned().unwrap_or_default();
    ops.iter()
        .find_map(|o| o["basic"]["contrast"].as_f64())
        .unwrap_or(0.0)
}

#[test]
fn s05_a60_a_photo_never_versioned_lists_one_version_and_has_no_rows() {
    let r = rig("a60");
    r.contrast("10");
    assert_eq!((r.open(), r.names()), (1, vec!["Version 1".to_string()]));
    assert!(!r.lib.version_switch(&r.h, 1).unwrap());
    assert_eq!(code(r.lib.version_switch(&r.h, 2)), "E_ARG");
    assert_eq!(r.rows(), 0);
    let items = r.lib.query(&Query::default()).unwrap();
    assert_eq!(items[0].versions, None);
    assert_eq!(code(r.lib.versions("nope")), "E_PHOTO_UNKNOWN");
    assert_eq!(code(r.lib.version_add("nope", None)), "E_PHOTO_UNKNOWN");
}

#[test]
fn s05_a61_add_copies_and_opens_and_switch_round_trips_two_edits() {
    let r = rig("a61");
    r.contrast("10");
    r.lib.version_add(&r.h, Some("  B&W ")).unwrap();
    assert_eq!(r.names(), ["Version 1", "B&W"]);
    assert_eq!(r.at(), (2, 10.0));
    let items = r.lib.query(&Query::default()).unwrap();
    assert_eq!(items[0].versions, Some(2));
    r.contrast("20");
    let n = r.lib.history(&r.h).unwrap().len();
    assert!(r.lib.version_switch(&r.h, 1).unwrap());
    assert_eq!(r.at(), (1, 10.0));
    let hist = r.lib.history(&r.h).unwrap();
    assert_eq!(hist.len(), n + 1, "one history step");
    let label = |e: &HistoryEntry| edit::origin_label(&e.origin, e.label.as_deref(), None, None);
    assert_eq!(label(&hist[0]), "Version: Version 1");
    assert!(r.lib.version_switch(&r.h, 2).unwrap());
    assert_eq!(r.at(), (2, 20.0));
    assert_eq!(label(&r.lib.history(&r.h).unwrap()[0]), "Version: B&W");
}

/// The rule of S05 item 18: undo and redo open the version the entry they land on was made in.
#[test]
fn s05_a62_undo_and_redo_carry_the_open_marker() {
    let r = rig("a62");
    r.contrast("10");
    r.contrast("11");
    r.lib.version_add(&r.h, None).unwrap(); // same document, still a step
    r.contrast("20");
    r.lib.version_switch(&r.h, 1).unwrap();
    r.contrast("12");
    let back = [(1, 11.0), (2, 20.0), (2, 11.0), (1, 11.0), (1, 10.0)];
    for want in back {
        assert_eq!(r.undo(), want);
    }
    assert_eq!(r.names().len(), 2, "undo removes no version");
    for want in [(1, 11.0), (2, 11.0), (2, 20.0), (1, 11.0), (1, 12.0)] {
        assert_eq!(r.redo(), want);
    }
    // the closed version was kept up to date on the way
    r.lib.version_switch(&r.h, 2).unwrap();
    assert_eq!(r.at(), (2, 20.0));

    // an edit after undoing a switch belongs to the version that undo opened
    assert_eq!(r.undo(), (1, 12.0));
    r.contrast("13");
    assert!(!r.lib.redo(&r.h).unwrap());
    r.lib.version_switch(&r.h, 2).unwrap();
    assert_eq!(r.at(), (2, 20.0));
    assert_eq!(r.undo(), (1, 13.0));

    // restore copies an old edit into the open version and leaves the others alone
    let hist = r.lib.history(&r.h).unwrap();
    let seq = hist.iter().rev().find(|e| e.origin == "edit").unwrap().seq;
    r.lib.version_switch(&r.h, 2).unwrap();
    assert!(r.lib.restore(&r.h, seq).unwrap());
    assert_eq!(r.at(), (2, 10.0));
    assert_eq!(r.undo(), (2, 20.0));
    r.lib.version_switch(&r.h, 1).unwrap();
    assert_eq!(r.at(), (1, 13.0));
}

#[test]
fn s05_a62_a_photo_without_history_undoes_to_its_unedited_version() {
    let r = rig("a62-fresh");
    r.lib.version_add(&r.h, None).unwrap();
    r.contrast("20");
    assert_eq!(r.undo(), (2, 0.0));
    assert_eq!(r.undo(), (1, 0.0));
    assert!(!r.lib.undo(&r.h).unwrap());
    r.lib.version_switch(&r.h, 2).unwrap();
    assert_eq!(
        r.at(),
        (2, 20.0),
        "the version undo passed through keeps its edit"
    );
}

/// Undoing past a switch and going on there never costs the other version its work, nor its steps.
#[test]
fn s05_a70_undo_through_another_version_keeps_its_edits() {
    for click in [false, true] {
        let r = rig(&format!("a70-{click}"));
        r.contrast("10");
        r.contrast("11");
        r.lib.version_add(&r.h, None).unwrap();
        r.contrast("20");
        r.contrast("21");
        r.lib.version_switch(&r.h, 1).unwrap();
        while r.at() != (1, 10.0) {
            r.undo();
        }
        if !click {
            r.contrast("12");
            assert!(!r.lib.redo(&r.h).unwrap());
        }
        r.lib.version_switch(&r.h, 2).unwrap();
        assert_eq!(r.at(), (2, 21.0));
        let mine = if click { 10.0 } else { 12.0 };
        assert_eq!(r.undo(), (1, mine));
        if !click {
            assert_eq!(
                r.undo(),
                (1, 10.0),
                "the edit undoes to what it was made on"
            );
        }
        // v2's own steps are still there, before it
        assert_eq!(r.undo(), (2, 21.0));
        assert_eq!(r.undo(), (2, 20.0));
        // an edit here drops only v2's undone steps
        r.contrast("30");
        r.lib.version_switch(&r.h, 1).unwrap();
        assert_eq!(r.at(), (1, mine));
    }
}

#[test]
fn s05_a62_undo_batch_across_a_switch_moves_the_marker_too() {
    let r = rig("a62-batch");
    r.contrast("10");
    r.lib.version_add(&r.h, None).unwrap();
    let seq = r.lib.history(&r.h).unwrap()[0].seq;
    let rep = r.lib.undo_batch(&[(r.h.clone(), seq)]).unwrap();
    assert_eq!(rep.changed.len(), 1);
    assert_eq!(r.at(), (1, 10.0));
}

#[test]
fn s05_a63_names_are_checked() {
    let r = rig("a63");
    r.lib.version_rename(&r.h, 1, "Colour").unwrap();
    assert_eq!(r.names(), ["Colour"]);
    r.lib.version_add(&r.h, None).unwrap();
    assert_eq!(r.names(), ["Colour", "Version 1"], "the lowest free number");
    for bad in ["", "   ", "colour", " COLOUR ", "a\nb", &"x".repeat(41)] {
        assert_eq!(code(r.lib.version_rename(&r.h, 2, bad)), "E_ARG", "{bad:?}");
        assert_eq!(code(r.lib.version_add(&r.h, Some(bad))), "E_ARG", "{bad:?}");
    }
    assert_eq!(code(r.lib.version_rename(&r.h, 9, "ok")), "E_ARG");
    r.lib.version_rename(&r.h, 1, "COLOUR").unwrap(); // its own name in another case
    r.lib.version_rename(&r.h, 2, &"ü".repeat(40)).unwrap();
    assert_eq!(r.names(), ["COLOUR".to_string(), "ü".repeat(40)]);
}

#[test]
fn s05_a64_five_versions_duplicate_and_delete() {
    let r = rig("a64");
    assert_eq!(code(r.lib.version_delete(&r.h, 1)), "E_VERSION_LAST");
    assert_eq!(r.rows(), 0, "a refused command writes nothing");
    r.contrast("10");
    r.lib.version_add(&r.h, None).unwrap();
    r.contrast("20");
    r.lib.version_duplicate(&r.h, 1).unwrap(); // not the open one
    assert_eq!(r.at(), (3, 10.0));
    r.lib.version_duplicate(&r.h, 3).unwrap();
    r.lib.version_add(&r.h, None).unwrap();
    assert_eq!(r.slots(), [1, 2, 3, 4, 5]);
    assert_eq!(code(r.lib.version_add(&r.h, None)), "E_VERSION_LIMIT");
    assert_eq!(code(r.lib.version_duplicate(&r.h, 1)), "E_VERSION_LIMIT");
    assert_eq!(code(r.lib.version_delete(&r.h, 9)), "E_ARG");

    // a closed version goes without a change to the open one
    assert!(!r.lib.version_delete(&r.h, 4).unwrap());
    assert_eq!((r.slots(), r.open()), (vec![1, 2, 3, 5], 5));
    // the open one opens the next tab, the last one the tab before it
    assert!(r.lib.version_delete(&r.h, 5).unwrap());
    assert_eq!(r.at(), (3, 10.0));
    r.lib.version_switch(&r.h, 1).unwrap();
    assert!(r.lib.version_delete(&r.h, 1).unwrap());
    assert_eq!(r.at(), (2, 20.0));
    assert!(!r.lib.version_delete(&r.h, 3).unwrap());
    assert_eq!(code(r.lib.version_delete(&r.h, 2)), "E_VERSION_LAST");

    // undo never lands on the edit of a version that is gone
    while r.lib.undo(&r.h).unwrap() {
        assert_eq!(r.open(), 2);
        assert!([20.0, 10.0].contains(&r.now()));
    }
    while r.lib.redo(&r.h).unwrap() {
        assert_eq!(r.open(), 2);
    }
    assert_eq!(r.at(), (2, 20.0));
    r.lib.version_add(&r.h, None).unwrap();
    assert_eq!(r.names(), ["Version 2", "Version 1"]);
}

#[test]
fn s05_a65_copy_from_overwrites_the_open_edit_in_one_step() {
    let r = rig("a65");
    r.contrast("10");
    r.lib.version_add(&r.h, None).unwrap();
    assert!(!r.lib.version_copy_from(&r.h, 1).unwrap(), "equal already");
    assert!(!r.lib.version_copy_from(&r.h, 2).unwrap(), "from itself");
    r.contrast("20");
    let n = r.lib.history(&r.h).unwrap().len();
    assert!(r.lib.version_copy_from(&r.h, 1).unwrap());
    assert_eq!(r.at(), (2, 10.0));
    let hist = r.lib.history(&r.h).unwrap();
    assert_eq!((hist.len(), hist[0].origin.as_str()), (n + 1, "paste"));
    assert_eq!(r.undo(), (2, 20.0));
    assert_eq!(code(r.lib.version_copy_from(&r.h, 7)), "E_ARG");
}

/// A library written before `versions`, `history.slot` and `exports.slot` existed.
#[test]
fn s05_a66_an_older_library_opens_and_takes_versions() {
    let root = rig("a66").root;
    let (data, cache) = (root.join("old"), root.join("cache"));
    std::fs::create_dir_all(&data).unwrap();
    let old = rusqlite::Connection::open(data.join("library.db")).unwrap();
    old.execute_batch(include_str!("fixtures/library-before-photo-info.sql"))
        .unwrap();
    let h = "4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a";
    old.execute(
        "INSERT INTO exports(hash, path, edit_hash, exported_at) VALUES(?1, '/out/a.jpg', 'x', '2026-12-21T22:22:42')",
        [h],
    )
    .unwrap();
    drop(old);
    let lib = Library::open_in(&data, &cache).unwrap();
    assert_eq!(lib.history(h).unwrap().len(), 2);
    assert_eq!(lib.export_rows().unwrap()[0].meta.slot, None);
    assert_eq!(lib.versions(h).unwrap().versions.len(), 1);
    let before = lib.state(h).unwrap().document;
    lib.version_add(h, Some("B&W")).unwrap();
    lib.commit(h, &edit::implicit(), Origin::Edit, None)
        .unwrap();
    drop(lib);
    let lib = Library::open_in(&data, &cache).unwrap(); // a second open adds nothing again
    assert_eq!(lib.versions(h).unwrap().open, 2);
    assert!(lib.undo(h).unwrap() && lib.undo(h).unwrap());
    assert_eq!(lib.versions(h).unwrap().open, 1);
    assert_eq!(lib.state(h).unwrap().document, before);
}

/// `remove_folder` keeps a photo's edits (S04-A18), so it keeps its versions; no operation deletes a photo.
#[test]
fn s05_a67_versions_stay_when_the_folder_is_removed() {
    let r = rig("a67");
    r.lib.version_add(&r.h, None).unwrap();
    let id = r.lib.folders().unwrap()[0].id;
    r.lib.remove_folder(id).unwrap();
    assert_eq!((r.names().len(), r.rows()), (2, 2));
}

#[test]
fn s08_a56_every_version_writes_one_file_each() {
    let r = rig("s08-a56");
    r.contrast("10");
    assert_eq!(r.export(&r.settings(true)), ["a.jpg"], "never versioned");
    r.lib.version_add(&r.h, Some("B&W: 1/2")).unwrap();
    r.contrast("60");
    assert_eq!(r.export(&r.settings(false)), ["a.jpg"], "off by default");
    r.lib.version_add(&r.h, Some("Third")).unwrap();
    r.contrast("-60");

    let all = r.settings(true);
    let p = r.plan(&all);
    assert_eq!(targets(&p), ["a.jpg", "a Version 1.jpg", "a B&W- 1-2.jpg"]);
    let versions: Vec<_> = p.items.iter().map(|i| i.version).collect();
    assert_eq!(versions, [None, Some(1), Some(2)]);
    assert_eq!(r.run(&p).written.len(), 3);
    let bytes = |n: &str| std::fs::read(r.root.join("dest").join(n)).unwrap();
    assert_ne!(bytes("a.jpg"), bytes("a Version 1.jpg"));
    assert_ne!(bytes("a.jpg"), bytes("a B&W- 1-2.jpg"));

    // pending: nothing is left; a changed version is written over its own file
    assert_eq!(r.export(&all), [""; 0]);
    assert_eq!(r.lib.export_state(&r.h).unwrap(), ExportState::Exported);
    r.lib.version_switch(&r.h, 1).unwrap();
    // the extra files never count as the photo's own export, nor are they its target
    assert_eq!(r.lib.export_state(&r.h).unwrap(), ExportState::Changed);
    assert_eq!(targets(&r.plan(&r.settings(false))), ["a.jpg"]);
    r.contrast("30");
    r.lib.version_switch(&r.h, 3).unwrap();
    assert_eq!(r.lib.export_state(&r.h).unwrap(), ExportState::Exported);
    assert_eq!(r.export(&all), ["a Version 1.jpg"]);
    assert_eq!(r.export(&all), [""; 0]);

    // one number per photo, whatever its versions
    let s = ExportSettings {
        name: "{seq}-{name}".to_string(),
        dest: r.root.join("seq"),
        scope: Scope::All,
        ..all
    };
    std::fs::create_dir_all(&s.dest).unwrap();
    let b = r.root.join("photos/b.jpg");
    image::RgbImage::from_pixel(32, 24, image::Rgb([9, 20, 60]))
        .save(&b)
        .unwrap();
    let keys = [
        ItemKey::Hash(r.h.clone()),
        ItemKey::Hash(r.lib.ensure_hashed(&b).unwrap()),
    ];
    let p = plan(&r.lib, &keys, &s).unwrap();
    assert_eq!(targets(&p).last().unwrap(), "0002-b.jpg");
}

/// Names that give the same file name keep their own files, and an equal edit under a like name is no export.
#[test]
fn s08_a58_a_version_never_takes_or_counts_the_file_of_another() {
    let r = rig("s08-a58");
    r.contrast("10");
    r.lib.version_add(&r.h, Some("A/B")).unwrap();
    r.contrast("60");
    r.lib.version_add(&r.h, Some("A-B")).unwrap();
    r.contrast("-60");
    r.lib.version_switch(&r.h, 1).unwrap();
    let all = r.settings(true);
    assert_eq!(r.export(&all), ["a.jpg", "a A-B.jpg", "a A-B-2.jpg"]);
    let first = std::fs::read(r.root.join("dest/a A-B.jpg")).unwrap();
    r.lib.version_switch(&r.h, 3).unwrap();
    r.contrast("-20");
    r.lib.version_switch(&r.h, 1).unwrap();
    assert_eq!(r.export(&all), ["a A-B-2.jpg"]);
    assert_eq!(first, std::fs::read(r.root.join("dest/a A-B.jpg")).unwrap());
    assert_eq!(r.export(&all), [""; 0]);

    let r = rig("s08-a58-equal");
    r.contrast("10");
    r.lib.version_add(&r.h, Some("B-2")).unwrap();
    r.lib.version_switch(&r.h, 1).unwrap();
    let all = r.settings(true);
    assert_eq!(r.export(&all), ["a.jpg", "a B-2.jpg"]);
    r.lib.version_add(&r.h, Some("B")).unwrap();
    r.lib.version_switch(&r.h, 1).unwrap();
    assert_eq!(r.export(&all), ["a B.jpg"]);
}

#[test]
fn s08_a57_a_version_changed_after_the_plan_is_not_exported() {
    let r = rig("s08-a57");
    r.contrast("10");
    r.lib.version_add(&r.h, None).unwrap();
    r.contrast("20");
    let p = r.plan(&r.settings(true));
    r.lib.version_switch(&r.h, 1).unwrap();
    let rep = r.run(&p);
    assert!(rep.written.is_empty());
    let codes: Vec<&str> = rep.failed.iter().map(|f| f.1.as_str()).collect();
    assert_eq!(codes, ["E_EXPORT_PLAN", "E_EXPORT_PLAN"]);
}

// ---------- S15 §3.7: the History list (cases H-1 to H-9 of docs/v2/competitor-study.md §3.5) ----------

/// The one-line form of a row: the title and values, and whether it is current or later.
fn drawn(r: &Rig) -> Vec<String> {
    let rows = r.lib.history_rows(&r.h).unwrap();
    rows.iter()
        .map(|w| {
            let v = match (&w.old, &w.new) {
                (Some(a), Some(b)) => format!(" {a} → {b}"),
                _ => String::new(),
            };
            let at = match (w.is_current, w.is_later) {
                (true, false) => " *",
                (false, true) => " later",
                (false, false) => "",
                _ => panic!("current and later"),
            };
            format!("{}{v}{at}", w.title)
        })
        .collect()
}

fn sql(r: &Rig, q: &str) {
    rusqlite::Connection::open(r.root.join("data/library.db"))
        .unwrap()
        .execute_batch(q)
        .unwrap();
}

#[test]
fn s15_h4_nudges_of_one_control_fold_and_split_at_the_marker() {
    let r = rig("e7-fold");
    for v in ["10", "11", "12", "13", "14"] {
        r.contrast(v);
    }
    assert_eq!(drawn(&r), ["Contrast 0 → +14 *", "Original"]);
    let rows = r.lib.history_rows(&r.h).unwrap();
    assert_eq!(
        (rows[0].section.as_str(), rows[0].steps.len()),
        ("light", 5)
    );
    assert_eq!(rows[0].steps[0].seq, rows[0].seq);
    assert!(r.lib.undo(&r.h).unwrap());
    assert_eq!(r.now(), 13.0, "undo still goes back one nudge");
    assert_eq!(
        drawn(&r),
        ["Contrast +13 → +14 later", "Contrast 0 → +13 *", "Original"]
    );
    // More than a minute apart is two rows.
    sql(
        &r,
        "UPDATE history SET created_at = '2026-01-01T10:00:00' WHERE seq <= 3;
             UPDATE history SET created_at = '2026-01-01T10:01:01' WHERE seq > 3;",
    );
    assert!(r.lib.redo(&r.h).unwrap());
    assert_eq!(
        drawn(&r),
        ["Contrast +11 → +14 *", "Contrast 0 → +11", "Original"]
    );
}

#[test]
fn s15_h6_going_to_a_step_adds_none_and_later_ones_stay_until_an_edit() {
    let r = rig("e7-go");
    for v in ["10", "20", "30"] {
        r.contrast(v);
    }
    let before = r.lib.history(&r.h).unwrap();
    assert!(r.lib.go_to_step(&r.h, 2).unwrap());
    assert!(!r.lib.go_to_step(&r.h, 2).unwrap(), "already there");
    assert_eq!(r.now(), 10.0);
    let after = r.lib.history(&r.h).unwrap();
    assert_eq!(after.len(), before.len());
    // The same place undo reaches; redo walks on from it.
    assert!(r.lib.redo(&r.h).unwrap());
    assert_eq!(r.now(), 20.0);
    assert!(r.lib.go_to_step(&r.h, 4).unwrap());
    assert_eq!(r.now(), 30.0);
    assert_eq!(code(r.lib.go_to_step(&r.h, 99)), "E_HISTORY_UNKNOWN");
    let state = r.lib.state(&r.h).unwrap();
    let old = r.lib.step_doc(&r.h, 2).unwrap();
    assert!(old.to_canonical_json().contains("10"));
    assert_eq!(r.lib.state(&r.h).unwrap(), state, "reading writes nothing");
    r.lib.go_to_step(&r.h, 2).unwrap();
    r.contrast("40");
    assert_eq!(drawn(&r)[0], "Contrast 0 → +40 *");
    assert_eq!(r.lib.history(&r.h).unwrap().len(), 3);
    // Across versions it opens the one the step was made in.
    r.lib.version_add(&r.h, None).unwrap();
    r.contrast("50");
    let v2 = r.lib.history(&r.h).unwrap()[0].seq;
    assert!(r.lib.go_to_step(&r.h, 2).unwrap());
    assert_eq!(r.at(), (1, 10.0));
    assert!(r.lib.go_to_step(&r.h, v2).unwrap());
    assert_eq!(r.at(), (2, 50.0));
}

#[test]
fn s15_h6_a_named_step_outlives_every_pruning_and_changes_no_undo() {
    let r = rig("e7-name");
    for v in ["10", "20", "30"] {
        r.contrast(v);
    }
    r.lib.name_step(&r.h, 3, Some("  Warm ")).unwrap();
    r.lib.name_step(&r.h, 4, Some("Last")).unwrap();
    assert_eq!(code(r.lib.name_step(&r.h, 4, Some(" "))), "E_ARG");
    assert_eq!(code(r.lib.name_step(&r.h, 99, None)), "E_HISTORY_UNKNOWN");
    let named = |seq: u64| {
        let rows = r.lib.history_rows(&r.h).unwrap();
        let w = rows.into_iter().find(|w| w.seq == seq).unwrap();
        (w.name, w.kept)
    };
    assert_eq!(named(3), (Some("Warm".into()), false));
    // Undo passes through a named step as through any other.
    assert!(r.lib.undo(&r.h).unwrap());
    assert_eq!(r.now(), 20.0);
    assert!(r.lib.undo(&r.h).unwrap());
    // An edit replaces the later steps; the named ones are kept beside them.
    r.contrast("15");
    assert_eq!(named(3), (Some("Warm".into()), true));
    assert_eq!(named(4), (Some("Last".into()), true));
    assert!(r.lib.undo(&r.h).unwrap());
    assert_eq!(r.now(), 10.0, "not the kept step");
    assert!(r.lib.redo(&r.h).unwrap());
    // The 200 limit.
    r.lib.name_step(&r.h, 2, Some("First")).unwrap();
    for i in 0..205 {
        r.contrast(&format!("{}", 20 + i % 2));
    }
    assert_eq!(named(2), (Some("First".into()), true));
    let left = r.lib.history(&r.h).unwrap();
    assert_eq!(left.iter().filter(|e| !e.pinned).count(), 200);
    // A kept step comes back as a copy.
    let n = left.len();
    assert!(r.lib.go_to_step(&r.h, 2).unwrap());
    assert_eq!(r.now(), 10.0);
    assert_eq!(r.lib.history(&r.h).unwrap()[0].origin, "restore");
    assert!(r.lib.history(&r.h).unwrap().len() >= n);
    // Deleting its version.
    r.lib.version_add(&r.h, None).unwrap();
    r.contrast("77");
    let seq = r.lib.history(&r.h).unwrap()[0].seq;
    r.lib.name_step(&r.h, seq, Some("B")).unwrap();
    r.lib.version_delete(&r.h, 2).unwrap();
    assert_eq!(named(seq), (Some("B".into()), true));
    // Without its name it stays; a snapshot is renamed like any step.
    r.lib.name_step(&r.h, seq, None).unwrap();
    assert_eq!(named(seq), (None, true));
    r.lib.snapshot(&r.h, "Snap").unwrap();
    let snap = r.lib.history(&r.h).unwrap()[0].seq;
    assert_eq!(named(snap).0.as_deref(), Some("Snap"));
    r.lib.name_step(&r.h, snap, Some("Better")).unwrap();
    assert_eq!(named(snap).0.as_deref(), Some("Better"));
    r.lib.name_step(&r.h, snap, None).unwrap();
    assert_eq!(named(snap).0, None);
}

#[test]
fn s15_h7_rows_say_why_and_where_from_and_an_older_library_opens() {
    let r = rig("e7-words");
    r.contrast("10");
    let mut d = edit::implicit();
    d.set("preset", "muted-slide@1.0.0").unwrap();
    d.set("strength", "0.7").unwrap();
    let why = "Muted Slide 70% — crowd, people in shadow lifted";
    r.lib.commit(&r.h, &d, Origin::Auto, Some(why)).unwrap();
    d.set("exposure_ev", "0.5").unwrap();
    d.set("contrast", "5").unwrap();
    d.set("vignette", "-20").unwrap();
    r.lib
        .commit(&r.h, &d, Origin::Paste, Some("DSC01408"))
        .unwrap();
    d.set("strength", "1").unwrap();
    r.lib.commit(&r.h, &d, Origin::Preset, None).unwrap();
    let rows = r.lib.history_rows(&r.h).unwrap();
    let text = |i: usize| (rows[i].title.as_str(), rows[i].detail.as_deref());
    assert_eq!(text(0), ("Preset: Muted Slide", None));
    assert_eq!(
        text(1),
        ("Pasted from DSC01408", Some("Exposure, Contrast, 1 more"))
    );
    assert_eq!(
        text(2),
        (
            "Auto: Muted Slide 70%",
            Some("Crowd, people in shadow lifted")
        )
    );
    // A library from before names and notes, with a step nobody can read.
    let Rig { lib, root, h } = r;
    drop(lib);
    let db = rusqlite::Connection::open(root.join("data/library.db")).unwrap();
    db.execute_batch(
        "ALTER TABLE history DROP COLUMN name; UPDATE history SET label = NULL;
         UPDATE history SET doc_json = '{\"v\":99}' WHERE seq = 2;",
    )
    .unwrap();
    drop(db);
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let rows = lib.history_rows(&h).unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[1].title, "Paste");
    assert!(rows[3].blocked.is_some());
    assert_eq!(code(lib.go_to_step(&h, 2)), "E_DOC_NEWER");
}
