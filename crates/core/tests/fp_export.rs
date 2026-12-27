// SPDX-License-Identifier: GPL-3.0-or-later
//! Export failpoints (S11 §3.4): `export.after_tmp`, `export.after_rename`, `record_export.before_row`,
//! `export.before_link`, `export.no_hard_link`.
//! An `Error` action stands in for a kill: nothing is cleaned up, and the next run must repair.
#![cfg(feature = "failpoints")]

mod common;

use rawflow_core::edit::EditDoc;
use rawflow_core::export::*;
use rawflow_core::failpoint::{self, Action, Guard};
use rawflow_core::library::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!(
        "rawflow-fpexp-{}-{}-{tag}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    common::remove_at_end(&p);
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
    // the photo that ended the run is in `failed` with its code
    assert!(r.written.is_empty(), "{r:?}");
    assert_eq!(
        r.failed,
        vec![(hash(&key).to_string(), "E_LIBRARY_IO".to_string())]
    );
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
    // S08-A44: the photo whose file is placed but whose `done` row failed is in `failed` with the library code
    assert!(r.written.is_empty(), "{r:?}");
    assert_eq!(
        r.failed,
        vec![(hash(&key).to_string(), "E_LIBRARY_IO".to_string())]
    );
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

// ---- S08 cases with failpoints and kills (S11 §3.5) ----

/// A world in `dir`: a library, `n` fake RAWs `P00.ARW`, … (hashed) and an empty `dest`.
fn world(dir: &Path, n: usize) -> (Library, Vec<ItemKey>, PathBuf) {
    let lib = Library::open_in(&dir.join("data"), &dir.join("cache")).unwrap();
    let photos = dir.join("photos");
    let dest = dir.join("dest");
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    lib.add_folder(&photos).unwrap();
    let keys = (0..n)
        .map(|i| {
            let f = photos.join(format!("P{i:02}.ARW"));
            std::fs::write(&f, [i as u8 + 1; 64]).unwrap();
            ItemKey::Hash(lib.ensure_hashed(&f).unwrap())
        })
        .collect();
    (lib, keys, dest)
}

/// A render whose output names its source: every file differs.
fn unique(source: &Path, out: &Path) -> Result<(u32, u32), String> {
    std::fs::write(out, format!("img:{}", source.display())).map_err(|e| e.to_string())?;
    Ok((4, 3))
}

type Render<'a> = dyn Fn(&Path, &Path) -> Result<(u32, u32), String> + Sync + 'a;

fn go_with(lib: &Library, p: &ExportPlan, r: &Render<'_>) -> ExportReport {
    run_with(lib, p, &|_: Progress| {}, &AtomicBool::new(false), r).unwrap()
}

fn tmps(d: &Path) -> Vec<String> {
    names(d)
        .into_iter()
        .filter(|n| n.ends_with(".rawflow-tmp"))
        .collect()
}

#[test]
fn s08_a4_jobs_bound_the_renders_in_flight() {
    use std::sync::atomic::AtomicUsize;
    let _g = Guard::new();
    let (lib, keys, dest) = world(&tmp("a4"), 8);
    let count = std::sync::Arc::new(AtomicU64::new(0));
    failpoint::set("export.before_render", Action::Count(count.clone()));
    for jobs in [2u8, 1, 8] {
        let mut s = settings(&dest);
        s.jobs = jobs;
        s.scope = Scope::All;
        s.quality = 50 + jobs; // another setting each time, so every run renders
        let p = plan(&lib, &keys, &s).unwrap();
        let (now, peak) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let spy = |src: &Path, out: &Path| {
            peak.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(40));
            let r = unique(src, out);
            now.fetch_sub(1, Ordering::SeqCst);
            r
        };
        count.store(0, Ordering::SeqCst);
        let r = go_with(&lib, &p, &spy);
        assert_eq!(r.written.len(), 8, "{r:?}");
        assert_eq!(count.load(Ordering::SeqCst), 8);
        let peak = peak.load(Ordering::SeqCst);
        assert!(
            peak <= jobs as usize,
            "jobs {jobs}: {peak} renders in flight"
        );
        assert!(
            peak >= usize::from(jobs).min(2),
            "jobs {jobs}: only {peak} at once"
        );
    }
    for bad in [0u8, 9] {
        let mut s = settings(&dest);
        s.jobs = bad;
        assert_eq!(
            plan(&lib, &keys, &s).err().unwrap().code(),
            "E_EXPORT_SETTING"
        );
    }
}

/// The child of the kill tests: export A as `old`, edit it, export it again as `new`.
fn kill_flow(dir: &Path) {
    let (lib, keys, dest) = world(&dir.canonicalize().unwrap(), 1);
    let s = settings(&dest);
    let p = plan(&lib, &keys, &s).unwrap();
    go_with(&lib, &p, &writes(b"old"));
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.5").unwrap();
    lib.commit(hash(&keys[0]), &doc, Origin::Edit, None)
        .unwrap();
    let p = plan(&lib, &keys, &s).unwrap();
    go_with(&lib, &p, &writes(b"new"));
}

/// The parent's view of a kill-test directory.
fn reopen(dir: &Path) -> (Library, ItemKey, PathBuf) {
    let dir = dir.canonicalize().unwrap();
    let lib = Library::open_in(&dir.join("data"), &dir.join("cache")).unwrap();
    let key = ItemKey::Hash(lib.ensure_hashed(&dir.join("photos/P00.ARW")).unwrap());
    (lib, key, dir.join("dest"))
}

#[test]
fn s08_a22_killed_after_the_tmp_write_leaves_the_old_target() {
    let _g = Guard::new();
    let me = "s08_a22_killed_after_the_tmp_write_leaves_the_old_target";
    if let Some(dir) = common::kill_child() {
        kill_flow(&dir);
        return;
    }
    // the second `after_tmp` hit is the re-export
    let dir = common::kill_rerun(me, "export.after_tmp@2");
    let (lib, key, dest) = reopen(&dir);
    assert_eq!(std::fs::read(dest.join("P00.jpg")).unwrap(), b"old");
    let t = tmps(&dest);
    assert_eq!(t.len(), 1, "{:?}", names(&dest));
    assert!(t[0].starts_with("P00.jpg.") && t[0].ends_with(".rawflow-tmp"));
    let rows = lib.export_rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].meta.state, ExportRowState::Writing);
    assert_ne!(lib.export_state(hash(&key)).unwrap(), ExportState::Exported);
    // the next run repairs: the row and the tmp file go, the target is replaced by rename only
    let p = plan(&lib, std::slice::from_ref(&key), &settings(&dest)).unwrap();
    assert_eq!(p.items[0].target_path, dest.join("P00.jpg"), "no twin");
    assert_eq!(go_with(&lib, &p, &writes(b"new")).written.len(), 1);
    assert_eq!(names(&dest), ["P00.jpg"]);
    assert_eq!(std::fs::read(dest.join("P00.jpg")).unwrap(), b"new");
}

#[test]
fn s08_a37_killed_between_the_rename_and_done_is_repaired_without_a_twin() {
    let _g = Guard::new();
    let me = "s08_a37_killed_between_the_rename_and_done_is_repaired_without_a_twin";
    if let Some(dir) = common::kill_child() {
        kill_flow(&dir);
        return;
    }
    let dir = common::kill_rerun(me, "export.after_rename");
    let (lib, key, dest) = reopen(&dir);
    // a killed run leaves its (unlocked) lock file; the next run reuses and removes it
    assert_eq!(names(&dest), [".rawflow-export.lock", "P00.jpg"]);
    assert_eq!(
        lib.export_rows().unwrap()[0].meta.state,
        ExportRowState::Writing
    );
    let p = plan(&lib, std::slice::from_ref(&key), &settings(&dest)).unwrap();
    assert_eq!(p.items[0].target_path, dest.join("P00.jpg"));
    let r = go_with(&lib, &p, &writes(b"never rendered"));
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(names(&dest), ["P00.jpg"], "no P00-2.jpg");
    let row = &lib.export_rows().unwrap()[0];
    assert_eq!(row.meta.state, ExportRowState::Done);
    let bytes = std::fs::read(dest.join("P00.jpg")).unwrap();
    assert_eq!(
        row.meta.file_hash,
        blake3::hash(&bytes).to_hex().to_string()
    );
    assert_eq!(lib.export_state(hash(&key)).unwrap(), ExportState::Exported);
    assert!(plan(&lib, &[key], &settings(&dest))
        .unwrap()
        .items
        .is_empty());
}

#[test]
fn s08_a37_killed_after_the_writing_row_the_photo_is_not_exported() {
    let _g = Guard::new();
    let me = "s08_a37_killed_after_the_writing_row_the_photo_is_not_exported";
    if let Some(dir) = common::kill_child() {
        kill_flow(&dir);
        return;
    }
    let dir = common::kill_rerun(me, "export.after_tmp");
    let (lib, key, dest) = reopen(&dir);
    assert!(!dest.join("P00.jpg").exists());
    assert_eq!(
        lib.export_rows().unwrap()[0].meta.state,
        ExportRowState::Writing
    );
    assert!(matches!(
        lib.export_state(hash(&key)).unwrap(),
        ExportState::Left | ExportState::Changed
    ));
}

/// Photo `P<n>` renders for 25 ms times `n`, so with two jobs the renames come in the order 0, 1, 2, … and
/// the `done` row of an earlier photo is in before a later photo's rename: the kill leaves exact counts.
fn staggered(source: &Path, out: &Path) -> Result<(u32, u32), String> {
    let n: u64 = source
        .file_stem()
        .and_then(|s| s.to_string_lossy().get(1..)?.parse().ok())
        .unwrap_or(0);
    std::thread::sleep(std::time::Duration::from_millis(25 * n));
    unique(source, out)
}

#[test]
fn s08_a23_killed_at_the_third_rename_with_two_jobs() {
    // two `done` rows, three files, 8 photos without a done row
    a23(
        "s08_a23_killed_at_the_third_rename_with_two_jobs",
        "export.after_rename@3",
        (3, 2),
    );
}

#[test]
fn s08_a23_killed_after_the_third_done_record_with_two_jobs() {
    // the fourth rename is the kill: three `done` rows, four files, 7 photos without a done row
    a23(
        "s08_a23_killed_after_the_third_done_record_with_two_jobs",
        "export.after_rename@4",
        (4, 3),
    );
}

fn a23(me: &str, point: &str, (files, done_rows): (usize, usize)) {
    let _g = Guard::new();
    if let Some(dir) = common::kill_child() {
        let (lib, keys, dest) = world(&dir.canonicalize().unwrap(), 10);
        let mut s = settings(&dest);
        s.jobs = 2;
        let p = plan(&lib, &keys, &s).unwrap();
        let _ = run_with(
            &lib,
            &p,
            &|_: Progress| {},
            &AtomicBool::new(false),
            &staggered,
        );
        return;
    }
    let dir = common::kill_rerun(me, point);
    let (lib, _, dest) = reopen(&dir);
    let keys: Vec<ItemKey> = (0..10)
        .map(|i| {
            ItemKey::Hash(
                lib.ensure_hashed(
                    &dir.canonicalize()
                        .unwrap()
                        .join(format!("photos/P{i:02}.ARW")),
                )
                .unwrap(),
            )
        })
        .collect();
    assert!(tmps(&dest).len() <= 2, "{:?}", names(&dest));
    let root = dir.canonicalize().unwrap();
    let mut before = Vec::new();
    for n in names(&dest).into_iter().filter(|n| n.ends_with(".jpg")) {
        let stem = n.strip_suffix(".jpg").unwrap();
        let bytes = std::fs::read(dest.join(&n)).unwrap();
        let whole = format!("img:{}", root.join(format!("photos/{stem}.ARW")).display());
        assert_eq!(
            String::from_utf8(bytes.clone()).unwrap(),
            whole,
            "{n} is whole"
        );
        before.push((n, bytes));
    }
    assert_eq!(before.len(), files, "{before:?}");
    let done = lib
        .export_rows()
        .unwrap()
        .iter()
        .filter(|r| r.meta.state == ExportRowState::Done)
        .count();
    assert_eq!(done, done_rows);
    let p = plan(&lib, &keys, &settings(&dest)).unwrap();
    assert_eq!(
        p.items.len(),
        10 - done_rows,
        "a Pending plan has the photos without a done row"
    );
    let r = go_with(&lib, &p, &unique);
    assert!(r.failed.is_empty() && r.stopped.is_none(), "{r:?}");
    for (n, bytes) in &before {
        assert_eq!(
            &std::fs::read(dest.join(n)).unwrap(),
            bytes,
            "{n} is byte-identical"
        );
    }
    assert!(tmps(&dest).is_empty());
    assert_eq!(names(&dest).len(), 10);
    let c = lib.export_counts().unwrap();
    assert_eq!((c.left, c.changed, c.exported), (0, 0, 10));
}

#[test]
fn s08_a28_a_preset_edited_after_the_plan_is_a_stale_plan() {
    /// Puts `RAWFLOW_PRESETS_DIR` back.
    struct Env(Option<std::ffi::OsString>);
    impl Drop for Env {
        fn drop(&mut self) {
            match &self.0 {
                Some(v) => std::env::set_var("RAWFLOW_PRESETS_DIR", v),
                None => std::env::remove_var("RAWFLOW_PRESETS_DIR"),
            }
        }
    }
    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let t = to.join(e.file_name());
            if e.path().is_dir() {
                copy_dir(&e.path(), &t);
            } else {
                std::fs::copy(e.path(), &t).unwrap();
            }
        }
    }
    let _g = Guard::new();
    let _env = Env(std::env::var_os("RAWFLOW_PRESETS_DIR"));
    let root = tmp("a28preset");
    let presets = root.join("presets");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"),
        &presets,
    );
    std::env::set_var("RAWFLOW_PRESETS_DIR", &presets);
    let (lib, keys, dest) = world(&root.join("world"), 2);
    let p = plan(&lib, &keys, &settings(&dest)).unwrap();
    assert_eq!(p.items.len(), 2);
    // the preset of the default document: its file gets one more byte
    let file = rawflow_core::presets::preset_files(&presets)
        .into_iter()
        .find(|f| {
            std::fs::read(f)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| {
                    v.get("id")
                        .and_then(|i| i.as_str())
                        .map(|i| i == "true-natural")
                })
                .unwrap_or(false)
        })
        .expect("the bundled true-natural preset");
    // a real change to the look (S06 §2.6: the fingerprint is over the canonical JSON, so white space alone is
    // not an edit)
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    v["look"]["ops"][0]["basic"]["saturation"] = 6.into();
    std::fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
    let r = go_with(&lib, &p, &writes(b"x"));
    assert!(r.written.is_empty(), "{r:?}");
    assert_eq!(r.failed.len(), 2);
    assert!(r.failed.iter().all(|f| f.1 == "E_EXPORT_PLAN"));
    assert!(names(&dest).is_empty());
    assert_eq!(
        plan(&lib, &keys, &settings(&dest)).unwrap().items.len(),
        2,
        "the next plan has them"
    );
}

/// Determinism of the export bytes (S08-A29): the same photo exported twice gives the same files.
/// Export never uses the GPU (S08 §2 item 2: the CPU pipeline only), so the "GPU off" leg
/// (`RAWFLOW_NO_GPU`, `preview.no_adapter`) is equivalent to the other by construction; this test cannot
/// fail because of a GPU and does not claim to test one.
#[test]
fn s08_a29_export_bytes_are_deterministic() {
    let _g = Guard::new();
    let root = tmp("a29");
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let photos = root.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    lib.add_folder(&photos).unwrap();
    image::RgbImage::from_fn(96, 64, |x, y| {
        image::Rgb([x as u8 * 2, y as u8 * 3, (x ^ y) as u8])
    })
    .save(photos.join("A.png"))
    .unwrap();
    let key = ItemKey::Hash(lib.ensure_hashed(&photos.join("A.png")).unwrap());
    let mut out = Vec::new();
    for gpu in [true, false] {
        let dest = root.join(if gpu { "gpu" } else { "nogpu" });
        std::fs::create_dir_all(&dest).unwrap();
        if !gpu {
            std::env::set_var("RAWFLOW_NO_GPU", "1");
            failpoint::set("preview.no_adapter", Action::Error);
        }
        for f in [
            ExportFormat::Jpeg,
            ExportFormat::Tiff16,
            ExportFormat::Png16,
        ] {
            let mut s = settings(&dest);
            s.format = f;
            let p = plan(&lib, std::slice::from_ref(&key), &s).unwrap();
            let r = run(&lib, &p, &|_: Progress| {}, &AtomicBool::new(false)).unwrap();
            assert_eq!(r.written.len(), 1, "{r:?}");
            out.push(std::fs::read(&p.items[0].target_path).unwrap());
        }
        std::env::remove_var("RAWFLOW_NO_GPU");
        failpoint::clear();
    }
    assert_eq!(out[..3], out[3..]);
}

#[test]
fn s08_a44_library_failures_in_plan_and_run() {
    let _g = Guard::new();
    // plan: the library fails with E_LIBRARY_IO, nothing is written
    let (lib, key, dest) = fresh("a44");
    let db = rusqlite::Connection::open(dest.parent().unwrap().join("data/library.db")).unwrap();
    db.execute("DROP TABLE exports", []).unwrap();
    let e = plan(&lib, std::slice::from_ref(&key), &settings(&dest))
        .err()
        .unwrap();
    assert!(matches!(e, ExportError::Library(_)), "{e:?}");
    assert_eq!(e.code(), "E_LIBRARY_IO");
    assert!(names(&dest).is_empty());
    // a Hash key the library does not hold, and an extension outside S04 item 1
    let (lib, _key, dest) = fresh("a44b");
    let unknown = ItemKey::Hash("0".repeat(64));
    let gif = dest.parent().unwrap().join("photos/x.gif");
    std::fs::write(&gif, b"GIF89a").unwrap();
    let gif = ItemKey::Pending(gif);
    let p = plan(&lib, &[unknown.clone(), gif.clone()], &settings(&dest)).unwrap();
    assert_eq!(
        p.skipped,
        vec![
            (unknown, "E_PHOTO_UNKNOWN".to_string()),
            (gif, "E_FORMAT_UNSUPPORTED".to_string())
        ]
    );
    // run: a truncated RAW is in `failed` with a decode code and leaves nothing behind
    let (lib, key, dest) = fresh("a44c");
    let p = plan(&lib, std::slice::from_ref(&key), &settings(&dest)).unwrap();
    let r = run(&lib, &p, &|_: Progress| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(r.failed.len(), 1);
    assert!(r.failed[0].1.starts_with("E_DECODE"), "{r:?}");
    assert!(names(&dest).is_empty());
    // run: `record_export` fails for A after its file is written: A is in `failed` with the library code,
    // and the next run repairs the row
    let (lib, key, dest) = fresh("a44d");
    failpoint::set(
        "record_export.before_row",
        Action::Call(Box::new(|| {
            failpoint::set("record_export.before_row", Action::Error)
        })),
    );
    let (_, r) = go(&lib, &key, &dest, b"new");
    failpoint::clear();
    assert_eq!(
        r.failed,
        vec![(hash(&key).to_string(), "E_LIBRARY_IO".to_string())]
    );
    assert_eq!(names(&dest), ["A.jpg"]);
    let (_, r) = go(&lib, &key, &dest, b"never rendered");
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(
        lib.export_rows().unwrap()[0].meta.state,
        ExportRowState::Done
    );
}

#[test]
fn s08_a45_an_edit_between_the_hash_and_the_render_is_not_lost() {
    let _g = Guard::new();
    let (lib, key, dest) = fresh("a45");
    let root = dest.parent().unwrap().to_path_buf();
    let h = hash(&key).to_string();
    let p = plan(&lib, std::slice::from_ref(&key), &settings(&dest)).unwrap();
    failpoint::set(
        "export.after_hash",
        Action::Call(Box::new(move || {
            let other = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
            let mut doc = EditDoc::default();
            doc.set("exposure_ev", "0.8").unwrap();
            other.commit(&h, &doc, Origin::Edit, None).unwrap();
        })),
    );
    let r = go_with(&lib, &p, &writes(b"rendered"));
    failpoint::clear();
    assert_eq!(r.written.len(), 1, "{r:?}");
    // the row holds the hash of the document that was hashed (the plan's), not the new one
    assert_eq!(
        lib.export_rows().unwrap()[0].edit_hash.as_deref(),
        Some(p.items[0].edit_hash.as_str())
    );
    assert_eq!(lib.export_state(hash(&key)).unwrap(), ExportState::Changed);
    let next = plan(&lib, std::slice::from_ref(&key), &settings(&dest)).unwrap();
    assert_eq!(next.items.len(), 1, "the next Pending plan includes it");
}

#[test]
fn s08_a36_a_preset_whose_lut_file_is_missing_fails_that_photo() {
    /// Puts `RAWFLOW_PRESETS_DIR` back.
    struct Env(Option<std::ffi::OsString>);
    impl Drop for Env {
        fn drop(&mut self) {
            match &self.0 {
                Some(v) => std::env::set_var("RAWFLOW_PRESETS_DIR", v),
                None => std::env::remove_var("RAWFLOW_PRESETS_DIR"),
            }
        }
    }
    let _g = Guard::new();
    let _env = Env(std::env::var_os("RAWFLOW_PRESETS_DIR"));
    let root = tmp("a36lut");
    let presets = root.join("presets");
    std::fs::create_dir_all(&presets).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets/clean-bright.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(src).unwrap()).unwrap();
    v["id"] = "missing-lut".into();
    v["lut"] =
        serde_json::json!({"file": "gone.cube", "input_space": "srgb_display", "strength": 1.0});
    std::fs::write(
        presets.join("missing-lut.json"),
        serde_json::to_vec(&v).unwrap(),
    )
    .unwrap();
    std::env::set_var("RAWFLOW_PRESETS_DIR", &presets);
    let version = v["version"].as_str().unwrap_or("1.0.0").to_string();
    let (lib, keys, dest) = world(&root.join("world"), 1);
    let doc = EditDoc {
        preset: Some(format!("missing-lut@{version}")),
        ..EditDoc::default()
    };
    lib.commit(hash(&keys[0]), &doc, Origin::Preset, None)
        .unwrap();
    let source = root.join("world/photos/P00.ARW");
    let before = std::fs::read(&source).unwrap();
    let p = plan(&lib, &keys, &settings(&dest)).unwrap();
    assert_eq!(p.items.len(), 1, "{:?}", p.skipped);
    let r = go_with(&lib, &p, &writes(b"x"));
    assert_eq!(
        r.failed,
        vec![(hash(&keys[0]).to_string(), "E_LUT_MISSING".to_string())]
    );
    assert!(names(&dest).is_empty());
    assert_eq!(std::fs::read(&source).unwrap(), before);
}

#[test]
fn s08_a34_the_ten_thousandth_item_gets_five_digits() {
    /// Puts `RAWFLOW_PRESETS_DIR` back.
    struct Env(Option<std::ffi::OsString>);
    impl Drop for Env {
        fn drop(&mut self) {
            match &self.0 {
                Some(v) => std::env::set_var("RAWFLOW_PRESETS_DIR", v),
                None => std::env::remove_var("RAWFLOW_PRESETS_DIR"),
            }
        }
    }
    let _g = Guard::new();
    let _env = Env(std::env::var_os("RAWFLOW_PRESETS_DIR"));
    // one small preset: every photo's edit hash reads the preset files, so a big folder would be slow
    let root = tmp("a34many");
    let presets = root.join("presets");
    std::fs::create_dir_all(&presets).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets/true-natural.json"),
        presets.join("true-natural.json"),
    )
    .unwrap();
    std::env::set_var("RAWFLOW_PRESETS_DIR", &presets);
    let (lib, _, dest) = world(&root.join("world"), 0);
    let many = root.join("world/photos");
    for i in 0..10_000u32 {
        std::fs::write(many.join(format!("m{i}.ARW")), i.to_le_bytes().repeat(9)).unwrap();
    }
    let id = lib.folders().unwrap()[0].id;
    lib.scan(id, false, &|_| {}, &AtomicBool::new(false))
        .unwrap();
    lib.hash_pending(20_000, &[], &|_, _| {}, &|_| {}, &AtomicBool::new(false))
        .unwrap();
    let keys: Vec<ItemKey> = (0..10_000u32)
        .map(|i| ItemKey::Hash(lib.ensure_hashed(&many.join(format!("m{i}.ARW"))).unwrap()))
        .collect();
    let mut s = settings(&dest);
    s.name = "{seq}".to_string();
    let t = std::time::Instant::now();
    let p = plan(&lib, &keys, &s).unwrap();
    eprintln!("plan of 10000 photos: {:?}", t.elapsed());
    assert_eq!(p.items.len(), 10_000);
    let n = |i: usize| {
        p.items[i]
            .target_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(
        (n(0), n(9_998), n(9_999)),
        ("0001.jpg".into(), "9999.jpg".into(), "10000.jpg".into())
    );
}

#[test]
fn s08_library_failure_mid_run_keeps_the_written_photos_in_the_report() {
    let _g = Guard::new();
    let (lib, keys, dest) = world(&tmp("midrun"), 3);
    let hits = std::sync::Arc::new(AtomicU32::new(0));
    let h = hits.clone();
    // photo 0 records `writing` and `done` (two hits); the third record, photo 1's `writing` row, fails
    failpoint::set(
        "record_export.before_row",
        Action::Call(Box::new(move || {
            if h.fetch_add(1, Ordering::SeqCst) == 1 {
                failpoint::set("record_export.before_row", Action::Error);
            }
        })),
    );
    let mut s = settings(&dest);
    s.jobs = 1;
    let p = plan(&lib, &keys, &s).unwrap();
    let r = go_with(&lib, &p, &writes(b"x"));
    failpoint::clear();
    assert_eq!(r.written, vec![hash(&keys[0]).to_string()], "{r:?}");
    assert_eq!(r.stopped.as_deref(), Some("E_LIBRARY_IO"));
    assert_eq!(
        r.failed,
        vec![(hash(&keys[1]).to_string(), "E_LIBRARY_IO".to_string())]
    );
    assert_eq!(names(&dest), ["P00.jpg"]);
}

/// S08-A55 (item 18): `jobs` 8 over a gate of 2 background permits renders at most 2
/// photos at once, and every photo's render took a permit.
#[test]
fn s08_a55_export_jobs_8_hold_at_most_2_permits() {
    let _g = Guard::new();
    /// Restores the process-wide gate to this machine's size, also when an assert fails.
    struct Permits;
    impl Drop for Permits {
        fn drop(&mut self) {
            rawflow_core::mem::set_decode_permits(rawflow_core::mem::limits().background + 1);
        }
    }
    rawflow_core::mem::set_decode_permits(3);
    let _p = Permits;
    let root = tmp("gate");
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let (photos, dest) = (root.join("photos"), root.join("dest"));
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    lib.add_folder(&photos).unwrap();
    let keys: Vec<ItemKey> = (0..6u32)
        .map(|i| {
            let p = photos.join(format!("P{i}.png"));
            image::RgbImage::from_fn(48, 32, |x, y| {
                image::Rgb([(x * 5) as u8, (y * 7) as u8, i as u8])
            })
            .save(&p)
            .unwrap();
            ItemKey::Hash(lib.ensure_hashed(&p).unwrap())
        })
        .collect();
    let hits = std::sync::Arc::new(AtomicU64::new(0));
    {
        let hits = hits.clone();
        failpoint::set(
            "mem.decode_held",
            Action::Call(Box::new(move || {
                hits.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(30));
            })),
        );
    }
    let mut s = settings(&dest);
    s.jobs = 8;
    let p = plan(&lib, &keys, &s).unwrap();
    let r = run(&lib, &p, &|_: Progress| {}, &AtomicBool::new(false)).unwrap();
    failpoint::clear();
    let peak = rawflow_core::mem::gate().peak();
    assert_eq!(r.written.len(), 6, "{r:?}");
    assert_eq!(hits.load(Ordering::SeqCst), 6, "every render took a permit");
    assert_eq!(peak, 2, "at most 2 at once, and both used");
}
