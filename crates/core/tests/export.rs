// SPDX-License-Identifier: GPL-3.0-or-later
//! Export (S08 §3.1–3.4, Phase 1 subset): settings, names, plan, run. Plan tests use fake RAW files
//! (the plan never decodes); the render test copies one real ARW and is samples-gated.

mod common;

use rawflow_core::edit::EditDoc;
use rawflow_core::export::*;
use rawflow_core::library::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!(
        "rawflow-exp-{}-{}-{tag}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    p.canonicalize().unwrap()
}

/// A fresh library, an empty `photos` folder (added) and an empty `dest`.
fn fresh(tag: &str) -> (Library, PathBuf, PathBuf) {
    let root = tmp(tag);
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let photos = root.join("photos");
    let dest = root.join("dest");
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    lib.add_folder(&photos).unwrap();
    (lib, photos, dest)
}

fn fake_raw(p: &Path, seed: u8) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, [seed; 64]).unwrap();
}

fn photo(lib: &Library, p: &Path, seed: u8) -> ItemKey {
    fake_raw(p, seed);
    ItemKey::Hash(lib.ensure_hashed(p).unwrap())
}

fn settings(dest: &Path) -> ExportSettings {
    ExportSettings {
        dest: dest.to_path_buf(),
        ..ExportSettings::default()
    }
}

fn never(_: Progress) {}

fn target_names(plan: &ExportPlan) -> Vec<String> {
    plan.items
        .iter()
        .map(|i| {
            i.target_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn dir_len(d: &Path) -> usize {
    std::fs::read_dir(d).unwrap().count()
}

fn code(r: Result<ExportPlan, ExportError>) -> &'static str {
    r.err().unwrap().code()
}

#[test]
fn p1_default_settings() {
    let s = ExportSettings::default();
    assert_eq!(
        (s.quality, s.resize, s.name.as_str(), s.metadata, s.scope),
        (
            90,
            Resize::Original,
            "{name}",
            MetadataMode::All,
            Scope::Pending
        )
    );
    assert_eq!(s.format, ExportFormat::Jpeg);
    assert!(s.dest.as_os_str().is_empty());
    assert!((1..=4).contains(&s.jobs));
}

#[test]
fn p1_settings_out_of_range_fail_the_plan() {
    let (lib, photos, dest) = fresh("settings");
    let k = photo(&lib, &photos.join("A.ARW"), 1);
    let ok = |f: &dyn Fn(&mut ExportSettings)| {
        let mut s = settings(&dest);
        f(&mut s);
        plan(&lib, std::slice::from_ref(&k), &s)
    };
    assert!(ok(&|s| s.quality = 1).is_ok());
    assert!(ok(&|s| s.quality = 100).is_ok());
    assert_eq!(code(ok(&|s| s.quality = 0)), "E_EXPORT_SETTING");
    assert_eq!(code(ok(&|s| s.quality = 101)), "E_EXPORT_SETTING");
    assert!(ok(&|s| s.resize = Resize::LongEdge(256)).is_ok());
    assert!(ok(&|s| s.resize = Resize::LongEdge(20000)).is_ok());
    assert_eq!(
        code(ok(&|s| s.resize = Resize::LongEdge(255))),
        "E_EXPORT_SETTING"
    );
    assert_eq!(
        code(ok(&|s| s.resize = Resize::LongEdge(20001))),
        "E_EXPORT_SETTING"
    );
    assert!(ok(&|s| s.jobs = 1).is_ok());
    assert!(ok(&|s| s.jobs = 8).is_ok());
    assert_eq!(code(ok(&|s| s.jobs = 0)), "E_EXPORT_SETTING");
    assert_eq!(code(ok(&|s| s.jobs = 9)), "E_EXPORT_SETTING");
    assert_eq!(
        code(ok(&|s| s.format = ExportFormat::Tiff16)),
        "E_EXPORT_SETTING"
    );
    assert_eq!(
        code(ok(&|s| s.format = ExportFormat::Png16)),
        "E_EXPORT_SETTING"
    );
    let up = Enlarge::Factor {
        factor: 2,
        method: "standard".to_string(),
    };
    assert_eq!(code(ok(&|s| s.enlarge = up.clone())), "E_EXPORT_SETTING");
    assert_eq!(dir_len(&dest), 0, "a plan writes nothing");
}

#[test]
fn p1_dest_must_exist_and_be_writable() {
    use std::os::unix::fs::PermissionsExt;
    let (lib, photos, dest) = fresh("dest");
    let k = photo(&lib, &photos.join("A.ARW"), 1);
    let keys = std::slice::from_ref(&k);
    assert_eq!(
        code(plan(&lib, keys, &settings(&dest.join("nope")))),
        "E_EXPORT_DEST"
    );
    assert_eq!(
        code(plan(&lib, keys, &ExportSettings::default())),
        "E_EXPORT_DEST",
        "no dest"
    );
    assert_eq!(
        code(plan(&lib, keys, &settings(&photos.join("A.ARW")))),
        "E_EXPORT_DEST",
        "a file"
    );
    std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o555)).unwrap();
    let r = plan(&lib, keys, &settings(&dest));
    std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(code(r), "E_EXPORT_DEST", "read-only");
}

#[test]
fn p1_name_tokens() {
    let (lib, photos, dest) = fresh("tokens");
    let a = photo(&lib, &photos.join("DSC01234.ARW"), 1);
    let b = photo(&lib, &photos.join("DSC01235.ARW"), 2);
    let mut s = settings(&dest);
    s.name = "{name}_{seq}_{preset}".to_string();
    let p = plan(&lib, &[a.clone(), b.clone()], &s).unwrap();
    assert_eq!(
        target_names(&p),
        [
            "DSC01234_0001_true-natural.jpg",
            "DSC01235_0002_true-natural.jpg"
        ]
    );
    assert!(p.skipped.is_empty());
    // {date}: the capture date, else the file's mtime date; shaped YYYY-MM-DD
    s.name = "{date}".to_string();
    let p = plan(&lib, std::slice::from_ref(&a), &s).unwrap();
    let n = target_names(&p).remove(0);
    let d = n.strip_suffix(".jpg").unwrap();
    let ok = d.len() == 10
        && d.char_indices().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }
        });
    assert!(ok, "{n}");
    // no preset in the document: {preset} is `none`
    let ItemKey::Hash(h) = &a else { panic!() };
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.2").unwrap();
    lib.commit(h, &doc, Origin::Edit, None).unwrap();
    s.name = "{preset}".to_string();
    assert_eq!(
        target_names(&plan(&lib, std::slice::from_ref(&a), &s).unwrap()),
        ["none.jpg"]
    );
    // the sequence counts the items that will be written
    s.name = "{seq}".to_string();
    let off = ItemKey::Hash("0".repeat(64));
    let p = plan(&lib, &[off.clone(), a, b], &s).unwrap();
    assert_eq!(target_names(&p), ["0001.jpg", "0002.jpg"]);
    assert_eq!(p.skipped, vec![(off, "E_PHOTO_UNKNOWN".to_string())]);
}

#[test]
fn p1_bad_names_fail_the_plan_and_write_nothing() {
    let (lib, photos, dest) = fresh("badnames");
    let k = photo(&lib, &photos.join("A.ARW"), 1);
    for t in [
        "{foo}",
        "{name}/x",
        "{name}\\x",
        "..",
        ".",
        "",
        "{name",
        "name}",
        "{name}{",
    ] {
        let mut s = settings(&dest);
        s.name = t.to_string();
        assert_eq!(
            code(plan(&lib, std::slice::from_ref(&k), &s)),
            "E_EXPORT_NAME",
            "{t:?}"
        );
    }
    let mut s = settings(&dest);
    s.name = "x".repeat(201);
    assert_eq!(
        code(plan(&lib, std::slice::from_ref(&k), &s)),
        "E_EXPORT_NAME"
    );
    s.name = "x".repeat(200);
    assert!(plan(&lib, std::slice::from_ref(&k), &s).is_ok());
    assert_eq!(dir_len(&dest), 0);
    assert!(lib.export_rows().unwrap().is_empty());
}

#[test]
fn p1_foreign_files_are_never_targets() {
    let (lib, photos, dest) = fresh("foreign");
    let a = photo(&lib, &photos.join("DSC01.ARW"), 1);
    std::fs::write(dest.join("DSC01.jpg"), b"foreign").unwrap();
    let p = plan(&lib, std::slice::from_ref(&a), &settings(&dest)).unwrap();
    assert_eq!(target_names(&p), ["DSC01-2.jpg"]);
    assert_eq!(p.items[0].action, Action::Write);
    std::fs::write(dest.join("DSC01-2.jpg"), b"foreign").unwrap();
    assert_eq!(
        target_names(&plan(&lib, std::slice::from_ref(&a), &settings(&dest)).unwrap()),
        ["DSC01-3.jpg"]
    );
    // names compare lower-cased
    let (lib, photos, dest) = fresh("foreign2");
    let a = photo(&lib, &photos.join("DSC01.ARW"), 1);
    std::fs::write(dest.join("dsc01.JPG"), b"foreign").unwrap();
    assert_eq!(
        target_names(&plan(&lib, &[a], &settings(&dest)).unwrap()),
        ["DSC01-2.jpg"]
    );
    assert_eq!(std::fs::read(dest.join("dsc01.JPG")).unwrap(), b"foreign");
}

#[test]
fn p1_same_name_in_one_plan_gets_suffixes_in_plan_order() {
    let (lib, photos, dest) = fresh("samename");
    let a = photo(&lib, &photos.join("1/IMG.ARW"), 1);
    let b = photo(&lib, &photos.join("2/img.ARW"), 2);
    let c = photo(&lib, &photos.join("3/IMG.ARW"), 3);
    let p = plan(
        &lib,
        &[a.clone(), b.clone(), c.clone(), a.clone()],
        &settings(&dest),
    )
    .unwrap();
    assert_eq!(
        target_names(&p),
        ["IMG.jpg", "img-2.jpg", "IMG-3.jpg"],
        "A, B, C, A: A once"
    );
}

#[test]
fn p1_scope_overwrite_and_skip_codes() {
    let (lib, photos, dest) = fresh("scope");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let b = photo(&lib, &photos.join("B.ARW"), 2);
    let (ItemKey::Hash(ha), ItemKey::Hash(hb)) = (&a, &b) else {
        panic!()
    };
    // A was exported by us: our file, unchanged, with its row
    let out = dest.join("A.jpg");
    std::fs::write(&out, b"jpeg bytes").unwrap();
    let eh = lib.edit_hash(ha).unwrap().unwrap();
    let meta = ExportMeta {
        format: ExportFormat::Jpeg,
        width: 4,
        height: 3,
        quality: 90,
        bytes: 10,
        metadata: MetadataMode::All,
        enlarge: None,
        format_v: 1,
        file_hash: blake3::hash(b"jpeg bytes").to_hex().to_string(),
        state: ExportRowState::Done,
        tmp: None,
    };
    lib.record_export(ha, &out, &eh, meta).unwrap();
    let keys = [a.clone(), b.clone()];
    let p = plan(&lib, &keys, &settings(&dest)).unwrap();
    assert_eq!(
        target_names(&p),
        ["B.jpg"],
        "Pending scope leaves the exported one out"
    );
    assert!(p.skipped.is_empty());
    let mut all = settings(&dest);
    all.scope = Scope::All;
    let p = plan(&lib, &keys, &all).unwrap();
    assert_eq!(target_names(&p), ["A.jpg", "B.jpg"]);
    assert_eq!(
        (p.items[0].action, p.items[1].action),
        (Action::Overwrite, Action::Write)
    );
    assert_eq!(p.items[0].edit_hash, eh);
    // the user changed our file: it is foreign now
    std::fs::write(&out, b"edited elsewhere").unwrap();
    let p = plan(&lib, &keys, &all).unwrap();
    assert_eq!(target_names(&p), ["A-2.jpg", "B.jpg"]);
    // an edit makes the photo pending again, and A's row still names the unchanged-file rule
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.2").unwrap();
    lib.commit(ha, &doc, Origin::Edit, None).unwrap();
    assert_eq!(plan(&lib, &keys, &settings(&dest)).unwrap().items.len(), 2);
    let _ = hb;
}

#[test]
fn p1_unexportable_photos_are_skipped_with_their_codes() {
    use std::os::unix::fs::PermissionsExt;
    let (lib, photos, dest) = fresh("skips");
    let ok = photo(&lib, &photos.join("ok.ARW"), 1);
    let newer = photo(&lib, &photos.join("newer.ARW"), 2);
    let unreadable = photo(&lib, &photos.join("unreadable.ARW"), 3);
    let nopreset = photo(&lib, &photos.join("nopreset.ARW"), 4);
    let offline = photo(&lib, &photos.join("offline.ARW"), 5);
    let jpg = {
        let p = photos.join("pic.jpg");
        image::RgbImage::new(8, 8).save(&p).unwrap();
        ItemKey::Hash(lib.ensure_hashed(&p).unwrap())
    };
    let h = |k: &ItemKey| match k {
        ItemKey::Hash(h) => h.clone(),
        ItemKey::Pending(_) => panic!(),
    };
    let db = rusqlite::Connection::open(dest.parent().unwrap().join("data/library.db")).unwrap();
    db.execute(
        "UPDATE state SET doc_json=?2 WHERE hash=?1",
        [&h(&newer), r#"{"v":3,"ops":[]}"#],
    )
    .unwrap();
    db.execute(
        "UPDATE state SET doc_json='not json' WHERE hash=?1",
        [&h(&unreadable)],
    )
    .unwrap();
    let doc = EditDoc {
        preset: Some("gone@1.0.0".to_string()),
        ..EditDoc::default()
    };
    lib.commit(&h(&nopreset), &doc, Origin::Preset, None)
        .unwrap();
    std::fs::remove_file(photos.join("offline.ARW")).unwrap();
    // a pending file that cannot be read
    let locked = photos.join("locked.ARW");
    fake_raw(&locked, 9);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let locked_key = ItemKey::Pending(locked.clone());
    let keys = [
        ok.clone(),
        newer.clone(),
        unreadable.clone(),
        nopreset.clone(),
        offline.clone(),
        jpg.clone(),
        locked_key.clone(),
    ];
    let p = plan(&lib, &keys, &settings(&dest));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    let p = p.unwrap();
    assert_eq!(target_names(&p), ["ok.jpg"]);
    let want = [
        (newer, "E_DOC_NEWER"),
        (unreadable, "E_DOC_PARSE"),
        (nopreset, "E_PRESET_MISSING"),
        (offline, "E_EXPORT_OFFLINE"),
        (jpg, "E_FORMAT_UNSUPPORTED"),
        (locked_key, "E_FILE_UNREADABLE"),
    ];
    let got: Vec<(ItemKey, String)> = want
        .iter()
        .map(|(k, c)| (k.clone(), c.to_string()))
        .collect();
    assert_eq!(p.skipped, got);
}

#[test]
fn p1_run_with_cancel_set_writes_nothing() {
    let (lib, photos, dest) = fresh("cancelrun");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let p = plan(&lib, &[a], &settings(&dest)).unwrap();
    let r = run(&lib, &p, &never, &AtomicBool::new(true)).unwrap();
    assert!(r.cancelled);
    assert!(r.written.is_empty() && r.failed.is_empty());
    assert_eq!(dir_len(&dest), 0);
}

#[test]
fn p1_run_fails_one_photo_and_leaves_no_file_or_row() {
    let (lib, photos, dest) = fresh("badraw");
    let a = photo(&lib, &photos.join("A.ARW"), 1); // 64 bytes: not a RAW
    let p = plan(&lib, std::slice::from_ref(&a), &settings(&dest)).unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    let r = run(
        &lib,
        &p,
        &|pr| seen.borrow_mut().push((pr.done, pr.total, pr.current)),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(r.written.is_empty());
    assert_eq!(r.failed.len(), 1);
    assert!(r.failed[0].1.starts_with("E_DECODE"), "{:?}", r.failed);
    assert_eq!(dir_len(&dest), 0, "no target, no tmp");
    assert!(lib.export_rows().unwrap().is_empty());
    assert_eq!(
        seen.borrow().clone(),
        [(1, 1, Some(PathBuf::from("A.jpg")))]
    );
    // dest gone after the plan
    std::fs::remove_dir_all(&dest).unwrap();
    assert_eq!(
        run(&lib, &p, &never, &AtomicBool::new(false))
            .err()
            .unwrap()
            .code(),
        "E_EXPORT_DEST"
    );
}

#[test]
fn p1_run_repairs_writing_rows() {
    let (lib, photos, dest) = fresh("repair");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let b = photo(&lib, &photos.join("B.ARW"), 2);
    let (ItemKey::Hash(ha), ItemKey::Hash(hb)) = (&a, &b) else {
        panic!()
    };
    let eh = lib.edit_hash(ha).unwrap().unwrap();
    let writing = |tmp: &Path, file_hash: String| ExportMeta {
        format: ExportFormat::Jpeg,
        width: 2,
        height: 2,
        quality: 90,
        bytes: 5,
        metadata: MetadataMode::All,
        enlarge: None,
        format_v: 1,
        file_hash,
        state: ExportRowState::Writing,
        tmp: Some(tmp.to_string_lossy().into_owned()),
    };
    // A: renamed, killed before `done`: the target is whole -> becomes done
    let ta = dest.join("A.jpg");
    std::fs::write(&ta, b"whole").unwrap();
    let tmp_a = dest.join("A.jpg.1a2b3c4d.rawflow-tmp");
    lib.record_export(
        ha,
        &ta,
        &eh,
        writing(&tmp_a, blake3::hash(b"whole").to_hex().to_string()),
    )
    .unwrap();
    // B: killed after the tmp: no target; the row and the tmp file go
    let tb = dest.join("B.jpg");
    let tmp_b = dest.join("B.jpg.1a2b3c4d.rawflow-tmp");
    std::fs::write(&tmp_b, b"half").unwrap();
    let ehb = lib.edit_hash(hb).unwrap().unwrap();
    lib.record_export(hb, &tb, &ehb, writing(&tmp_b, "cd".repeat(32)))
        .unwrap();
    // a stray tmp that no row names is never touched
    let stray = dest.join("notes.rawflow-tmp");
    std::fs::write(&stray, b"mine").unwrap();
    let p = plan(&lib, &[], &settings(&dest)).unwrap();
    run(&lib, &p, &never, &AtomicBool::new(false)).unwrap();
    let rows = lib.export_rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].meta.state,
            rows[0].meta.tmp.clone(),
            rows[0].path.clone()
        ),
        (ExportRowState::Done, None, ta)
    );
    assert!(!tmp_b.exists());
    assert!(stray.exists());
    assert_eq!(lib.export_state(ha).unwrap(), ExportState::Exported);
    assert_eq!(lib.export_state(hb).unwrap(), ExportState::Left);
}

#[test]
fn p1_run_exports_a_sample_raw() {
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
    let (lib, photos, dest) = fresh("sampleexport");
    let a = photos.join(src.file_name().unwrap());
    std::fs::copy(src, &a).unwrap();
    let key = ItemKey::Pending(a.clone());
    let mut s = settings(&dest);
    s.resize = Resize::LongEdge(256);
    let p = plan(&lib, std::slice::from_ref(&key), &s).unwrap();
    assert_eq!(p.items.len(), 1);
    let item = &p.items[0];
    assert_eq!(item.action, Action::Write);
    let r = run(&lib, &p, &never, &AtomicBool::new(false)).unwrap();
    assert_eq!(r.written, vec![item.hash.clone()], "{r:?}");
    assert!(r.failed.is_empty() && r.stopped.is_none() && !r.cancelled);
    let bytes = std::fs::read(&item.target_path).unwrap();
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).unwrap();
    assert_eq!(img.width().max(img.height()), 256);
    let rows = lib.export_rows().unwrap();
    assert_eq!(rows.len(), 1);
    let m = &rows[0].meta;
    assert_eq!(m.state, ExportRowState::Done);
    assert_eq!((m.width, m.height), (img.width(), img.height()));
    assert_eq!(m.file_hash, blake3::hash(&bytes).to_hex().to_string());
    assert_eq!(
        (m.bytes, m.format_v, m.quality, m.tmp.clone()),
        (bytes.len() as u64, 1, 90, None)
    );
    assert_eq!(rows[0].edit_hash.as_deref(), Some(item.edit_hash.as_str()));
    assert_eq!(lib.export_state(&item.hash).unwrap(), ExportState::Exported);
    assert_eq!(dir_len(&dest), 1, "no tmp file left");
    // the same plan again: nothing pending; an edit makes it pending, over the same file
    assert!(plan(&lib, std::slice::from_ref(&key), &s)
        .unwrap()
        .items
        .is_empty());
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.5").unwrap();
    lib.commit(&item.hash, &doc, Origin::Edit, None).unwrap();
    assert_eq!(lib.export_state(&item.hash).unwrap(), ExportState::Changed);
    let p2 = plan(&lib, &[key], &s).unwrap();
    assert_eq!((p2.items.len(), p2.items[0].action), (1, Action::Overwrite));
    assert_eq!(p2.items[0].target_path, item.target_path);
    assert_ne!(p2.items[0].edit_hash, item.edit_hash);
}

// ---- the render seam: no samples needed ----

/// A render that writes `bytes` to the output and reports 4x3.
fn writes(bytes: &'static [u8]) -> impl Fn(&Path, &Path) -> Result<(u32, u32), String> {
    move |_, out| {
        std::fs::write(out, bytes).map_err(|e| e.to_string())?;
        Ok((4, 3))
    }
}

type Wh = (u32, u32);

fn go(
    lib: &Library,
    p: &ExportPlan,
    r: &dyn Fn(&Path, &Path) -> Result<Wh, String>,
) -> ExportReport {
    run_with(lib, p, &never, &AtomicBool::new(false), r).unwrap()
}

fn files(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn p1_run_with_writes_file_and_done_row() {
    let (lib, photos, dest) = fresh("seam");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let ItemKey::Hash(h) = &a else { panic!() };
    let p = plan(&lib, std::slice::from_ref(&a), &settings(&dest)).unwrap();
    let r = go(&lib, &p, &writes(b"jpeg one"));
    assert_eq!(r.written, vec![h.clone()]);
    assert_eq!(files(&dest), ["A.jpg"], "no tmp left");
    let rows = lib.export_rows().unwrap();
    assert_eq!(rows.len(), 1);
    let m = &rows[0].meta;
    assert_eq!(m.state, ExportRowState::Done);
    assert_eq!(m.file_hash, blake3::hash(b"jpeg one").to_hex().to_string());
    assert_eq!((m.width, m.height, m.bytes, m.tmp.clone()), (4, 3, 8, None));
    assert_eq!(lib.export_state(h).unwrap(), ExportState::Exported);
}

#[test]
fn p1_foreign_file_appearing_during_render_is_kept() {
    let (lib, photos, dest) = fresh("race");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let p = plan(&lib, &[a], &settings(&dest)).unwrap();
    assert_eq!(target_names(&p), ["A.jpg"]);
    let d = dest.clone();
    let render = move |_: &Path, out: &Path| {
        std::fs::write(d.join("A.jpg"), b"foreign").unwrap();
        std::fs::write(out, b"mine").unwrap();
        Ok((2, 2))
    };
    let r = go(&lib, &p, &render);
    assert_eq!(r.written.len(), 1, "{r:?}");
    assert_eq!(std::fs::read(dest.join("A.jpg")).unwrap(), b"foreign");
    assert_eq!(std::fs::read(dest.join("A-2.jpg")).unwrap(), b"mine");
    assert_eq!(files(&dest), ["A-2.jpg", "A.jpg"]);
    let rows = lib.export_rows().unwrap();
    assert_eq!(rows.len(), 1, "the writing row moved with the file");
    assert_eq!(rows[0].path, dest.join("A-2.jpg"));
    assert_eq!(rows[0].meta.state, ExportRowState::Done);
}

#[test]
fn p1_foreign_tmp_file_is_untouched() {
    let (lib, photos, dest) = fresh("foreigntmp");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    std::fs::write(dest.join("A.jpg.rawflow-tmp"), b"mine").unwrap();
    std::fs::write(dest.join("A.jpg.deadbeef.rawflow-tmp"), b"also mine").unwrap();
    let p = plan(&lib, &[a], &settings(&dest)).unwrap();
    assert_eq!(go(&lib, &p, &writes(b"x")).written.len(), 1);
    assert_eq!(
        std::fs::read(dest.join("A.jpg.rawflow-tmp")).unwrap(),
        b"mine"
    );
    assert_eq!(
        std::fs::read(dest.join("A.jpg.deadbeef.rawflow-tmp")).unwrap(),
        b"also mine"
    );
}

#[test]
fn p1_repeat_run_writes_nothing_and_an_edit_overwrites_in_place() {
    let (lib, photos, dest) = fresh("repeat");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let ItemKey::Hash(h) = &a else { panic!() };
    let mut all = settings(&dest);
    all.scope = Scope::All;
    let p = plan(&lib, std::slice::from_ref(&a), &all).unwrap();
    assert_eq!(go(&lib, &p, &writes(b"one")).written.len(), 1);
    let renders = std::cell::Cell::new(0);
    let counting = |_: &Path, out: &Path| {
        renders.set(renders.get() + 1);
        std::fs::write(out, b"two").unwrap();
        Ok((4, 3))
    };
    let p2 = plan(&lib, std::slice::from_ref(&a), &all).unwrap();
    assert_eq!(p2.items[0].action, Action::Overwrite);
    let r = go(&lib, &p2, &counting);
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(renders.get(), 0, "nothing rendered");
    assert_eq!(std::fs::read(dest.join("A.jpg")).unwrap(), b"one");
    // a template that now yields another name still goes to the same path
    let mut other = all.clone();
    other.name = "{seq}-{name}".to_string();
    let p3 = plan(&lib, std::slice::from_ref(&a), &other).unwrap();
    assert_eq!(target_names(&p3), ["A.jpg"]);
    // an edit: the same file is replaced, no twin
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", "0.5").unwrap();
    lib.commit(h, &doc, Origin::Edit, None).unwrap();
    let p4 = plan(&lib, std::slice::from_ref(&a), &settings(&dest)).unwrap();
    assert_eq!(go(&lib, &p4, &counting).written.len(), 1);
    assert_eq!(renders.get(), 1);
    assert_eq!(files(&dest), ["A.jpg"]);
    assert_eq!(std::fs::read(dest.join("A.jpg")).unwrap(), b"two");
    assert_eq!(lib.export_state(h).unwrap(), ExportState::Exported);
}

#[test]
fn p1_long_stem_skips_that_photo_only() {
    let (lib, photos, dest) = fresh("longstem");
    let long = photo(&lib, &photos.join(format!("{}.ARW", "x".repeat(190))), 1);
    let ok = photo(&lib, &photos.join("A.ARW"), 2);
    let mut s = settings(&dest);
    s.name = "{name}{name}".to_string();
    let p = plan(&lib, &[long.clone(), ok], &s).unwrap();
    assert_eq!(p.items.len(), 1);
    assert_eq!(p.skipped, vec![(long, "E_EXPORT_NAME".to_string())]);
}

#[test]
fn p1_run_does_not_trust_the_plan() {
    let (lib, photos, dest) = fresh("tamper");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let b = photo(&lib, &photos.join("B.ARW"), 2);
    let mut p = plan(&lib, &[a, b], &settings(&dest)).unwrap();
    p.items[0].target_path = photos.join("A.jpg");
    p.items[1].source_path = photos.join("elsewhere.ARW");
    let r = go(&lib, &p, &writes(b"x"));
    assert!(r.written.is_empty());
    let codes: Vec<&str> = r.failed.iter().map(|f| f.1.as_str()).collect();
    assert_eq!(codes, ["E_EXPORT_PLAN", "E_EXPORT_PLAN"]);
    assert!(files(&dest).is_empty());
    assert_eq!(files(&photos), ["A.ARW", "B.ARW"]);
}
