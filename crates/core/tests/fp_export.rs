// SPDX-License-Identifier: GPL-3.0-or-later
//! Export failpoints (S11 §3.4): `export.after_tmp`, `export.after_rename`, `record_export.before_row`,
//! `export.before_link`, `export.no_hard_link`.
//! An `Error` action stands in for a kill: nothing is cleaned up, and the next run must repair.
#![cfg(feature = "failpoints")]

use rawflow_core::edit::EditDoc;
use rawflow_core::export::*;
use rawflow_core::failpoint::{self, Action, Guard};
use rawflow_core::library::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!(
        "rawflow-fpexp-{}-{}-{tag}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    p.canonicalize().unwrap()
}

/// A library with one fake RAW `A.ARW` (hashed) and an empty `dest`.
fn fresh(tag: &str) -> (Library, ItemKey, PathBuf) {
    let root = tmp(tag);
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let photos = root.join("photos");
    let dest = root.join("dest");
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    lib.add_folder(&photos).unwrap();
    std::fs::write(photos.join("A.ARW"), [7u8; 64]).unwrap();
    let key = ItemKey::Hash(lib.ensure_hashed(&photos.join("A.ARW")).unwrap());
    (lib, key, dest)
}

fn settings(dest: &Path) -> ExportSettings {
    ExportSettings {
        dest: dest.to_path_buf(),
        ..ExportSettings::default()
    }
}

fn names(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn writes(bytes: &'static [u8]) -> impl Fn(&Path, &Path) -> Result<(u32, u32), String> {
    move |_, out| {
        std::fs::write(out, bytes).map_err(|e| e.to_string())?;
        Ok((4, 3))
    }
}

fn go(
    lib: &Library,
    key: &ItemKey,
    dest: &Path,
    bytes: &'static [u8],
) -> (ExportPlan, ExportReport) {
    let p = plan(lib, std::slice::from_ref(key), &settings(dest)).unwrap();
    let r = run_with(
        lib,
        &p,
        &|_: Progress| {},
        &AtomicBool::new(false),
        &writes(bytes),
    )
    .unwrap();
    (p, r)
}

fn hash(key: &ItemKey) -> &str {
    match key {
        ItemKey::Hash(h) => h,
        ItemKey::Pending(_) => panic!(),
    }
}

#[test]
fn p1_after_tmp_error_leaves_a_state_the_next_run_repairs() {
    let _g = Guard::new();
    let (lib, key, dest) = fresh("aftertmp");
    failpoint::set("export.after_tmp", Action::Error);
    let (_, r) = go(&lib, &key, &dest, b"new");
    assert_eq!(r.failed.len(), 1);
    assert!(r.written.is_empty());
    let n = names(&dest);
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(
        n[0].starts_with("A.jpg.") && n[0].ends_with(".rawflow-tmp"),
        "{n:?}"
    );
    let rows = lib.export_rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].meta.state, ExportRowState::Writing);
    assert_ne!(lib.export_state(hash(&key)).unwrap(), ExportState::Exported);
    failpoint::clear();
    let (p, r) = go(&lib, &key, &dest, b"new");
    assert_eq!(p.items.len(), 1);
    assert_eq!(r.written.len(), 1, "{r:?}");
    assert_eq!(names(&dest), ["A.jpg"], "tmp gone, no A-2");
    let rows = lib.export_rows().unwrap();
    assert_eq!((rows.len(), rows[0].meta.state), (1, ExportRowState::Done));
}

#[test]
fn p1_after_rename_error_is_repaired_without_a_twin() {
    let _g = Guard::new();
    let (lib, key, dest) = fresh("afterrename");
    failpoint::set("export.after_rename", Action::Error);
    let (_, r) = go(&lib, &key, &dest, b"new");
    assert_eq!(r.failed.len(), 1);
    failpoint::clear();
    assert_eq!(names(&dest), ["A.jpg"], "the file is in place");
    assert_eq!(
        lib.export_rows().unwrap()[0].meta.state,
        ExportRowState::Writing
    );
    let p = plan(&lib, std::slice::from_ref(&key), &settings(&dest)).unwrap();
    assert_eq!(
        p.items[0].target_path,
        dest.join("A.jpg"),
        "a crashed run's own file is not foreign"
    );
    let r = run_with(
        &lib,
        &p,
        &|_: Progress| {},
        &AtomicBool::new(false),
        &writes(b"never rendered"),
    )
    .unwrap();
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(std::fs::read(dest.join("A.jpg")).unwrap(), b"new");
    assert_eq!(names(&dest), ["A.jpg"]);
    assert_eq!(
        lib.export_rows().unwrap()[0].meta.state,
        ExportRowState::Done
    );
    assert_eq!(lib.export_state(hash(&key)).unwrap(), ExportState::Exported);
}

#[test]
fn p1_reexport_killed_before_rename_keeps_the_old_file_ours() {
    let _g = Guard::new();
    let (lib, key, dest) = fresh("reexport");
    let (_, r) = go(&lib, &key, &dest, b"one");
    assert_eq!(r.written.len(), 1);
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.5").unwrap();
    lib.commit(hash(&key), &doc, Origin::Edit, None).unwrap();
    failpoint::set("export.after_tmp", Action::Error);
    let (_, r) = go(&lib, &key, &dest, b"two");
    assert_eq!(r.failed.len(), 1);
    failpoint::clear();
    assert_eq!(
        std::fs::read(dest.join("A.jpg")).unwrap(),
        b"one",
        "old file untouched"
    );
    // the plan before repair already sees the old file as ours
    let p = plan(&lib, std::slice::from_ref(&key), &settings(&dest)).unwrap();
    assert_eq!(
        (p.items[0].target_path.clone(), p.items[0].action),
        (dest.join("A.jpg"), rawflow_core::export::Action::Overwrite)
    );
    let r = run_with(
        &lib,
        &p,
        &|_: Progress| {},
        &AtomicBool::new(false),
        &writes(b"two"),
    )
    .unwrap();
    assert_eq!(r.written.len(), 1, "{r:?}");
    assert_eq!(names(&dest), ["A.jpg"], "no twin, no tmp");
    assert_eq!(std::fs::read(dest.join("A.jpg")).unwrap(), b"two");
    assert_eq!(lib.export_state(hash(&key)).unwrap(), ExportState::Exported);
}

#[test]
fn p1_library_io_while_recording_stops_the_run() {
    let _g = Guard::new();
    let (lib, key, dest) = fresh("recordstop");
    failpoint::set("record_export.before_row", Action::Error);
    let (_, r) = go(&lib, &key, &dest, b"new");
    assert_eq!(r.stopped.as_deref(), Some("E_LIBRARY_IO"));
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert!(names(&dest).is_empty(), "no file, no tmp");
    // the first row succeeds, the one after the rename fails: the file stays, the run stops
    failpoint::set(
        "record_export.before_row",
        Action::Call(Box::new(|| {
            failpoint::set("record_export.before_row", Action::Error)
        })),
    );
    let (_, r) = go(&lib, &key, &dest, b"new");
    assert_eq!(r.stopped.as_deref(), Some("E_LIBRARY_IO"));
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(names(&dest), ["A.jpg"], "the file is kept");
    failpoint::clear();
    let (_, r) = go(&lib, &key, &dest, b"new");
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(
        lib.export_rows().unwrap()[0].meta.state,
        ExportRowState::Done
    );
    assert_eq!(names(&dest), ["A.jpg"]);
}

/// A foreign file that appears between the last check and the placement is kept; the photo takes the next name.
fn foreign_appears_at_link(tag: &str, no_hard_link: bool) {
    let _g = Guard::new();
    let (lib, key, dest) = fresh(tag);
    let target = dest.join("A.jpg");
    failpoint::set(
        "export.before_link",
        Action::Call(Box::new(move || {
            if !target.exists() {
                std::fs::write(&target, b"foreign").unwrap();
            }
        })),
    );
    if no_hard_link {
        failpoint::set("export.no_hard_link", Action::Error);
    }
    let (_, r) = go(&lib, &key, &dest, b"new");
    failpoint::clear();
    assert_eq!(r.written.len(), 1, "{r:?}");
    assert_eq!(names(&dest), ["A-2.jpg", "A.jpg"], "no temp left");
    assert_eq!(std::fs::read(dest.join("A.jpg")).unwrap(), b"foreign");
    assert_eq!(std::fs::read(dest.join("A-2.jpg")).unwrap(), b"new");
}

#[test]
fn p1_foreign_file_at_link_is_kept() {
    foreign_appears_at_link("fglink", false);
}

#[test]
fn p1_foreign_file_is_kept_without_hard_links() {
    foreign_appears_at_link("fgnolink", true);
}

#[test]
fn p1_export_without_hard_links_places_the_file() {
    let _g = Guard::new();
    let (lib, key, dest) = fresh("nolink");
    failpoint::set("export.no_hard_link", Action::Error);
    let (_, r) = go(&lib, &key, &dest, b"new");
    failpoint::clear();
    assert_eq!(r.written.len(), 1, "{r:?}");
    assert_eq!(names(&dest), ["A.jpg"]);
    assert_eq!(std::fs::read(dest.join("A.jpg")).unwrap(), b"new");
}
