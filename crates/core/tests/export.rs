// SPDX-License-Identifier: GPL-3.0-or-later
//! Export (S08): settings, names, plan, run. Plan tests use fake RAW files (the plan never decodes); render
//! tests use small synthetic PNG/JPEG originals (S02 item 10); the RAW tests copy one real ARW and are
//! samples-gated.

mod common;

use rawflow_core::edit::EditDoc;
use rawflow_core::export::*;
use rawflow_core::library::*;
use rawflow_core::render;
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
    common::remove_at_end(&p);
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
            MetadataMode::NoGps,
            Scope::Pending
        )
    );
    assert_eq!(s.format, ExportFormat::Jpeg);
    assert!(s.dest.as_os_str().is_empty());
    assert!((1..=4).contains(&s.jobs));
}

#[test]
fn s08_a3_settings_out_of_range_fail_the_plan() {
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
    // 16-bit formats are exportable now; the plan names the extension
    for (f, ext) in [
        (ExportFormat::Tiff16, "A.tif"),
        (ExportFormat::Png16, "A.png"),
    ] {
        let p = ok(&|s| s.format = f).unwrap();
        assert_eq!(target_names(&p), [ext]);
    }
    let up = Enlarge::Factor {
        factor: 2,
        method: "standard".to_string(),
    };
    assert_eq!(code(ok(&|s| s.enlarge = up.clone())), "E_EXPORT_SETTING");
    assert_eq!(dir_len(&dest), 0, "a plan writes nothing");
}

#[test]
fn s08_a21_dest_must_exist_and_be_writable() {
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
fn s08_a8_bad_names_fail_the_plan_and_write_nothing() {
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
fn s08_a9_a33_foreign_files_are_never_targets() {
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
fn s08_a12_a33_same_name_in_one_plan_gets_suffixes_in_plan_order() {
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
        metadata: MetadataMode::NoGps,
        enlarge: None,
        format_v: 1,
        file_hash: blake3::hash(b"jpeg bytes").to_hex().to_string(),
        state: ExportRowState::Done,
        tmp: None,
        slot: None,
    };
    lib.record_export(ha, &out, &eh, meta).unwrap();
    let keys = [a.clone(), b.clone()];
    // an album takes what is exported already, from this folder only
    let album = |dir: &Path| rawflow_core::cloud::album_files(&lib, &[ha.clone(), hb.clone()], dir);
    assert_eq!(album(&dest).unwrap(), std::slice::from_ref(&out));
    assert!(album(&photos).unwrap().is_empty());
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
    // a JPEG is a valid original now (S02 item 10); a `.gif` is not a photo format at all
    let jpg = {
        let p = photos.join("pic.jpg");
        image::RgbImage::new(8, 8).save(&p).unwrap();
        ItemKey::Hash(lib.ensure_hashed(&p).unwrap())
    };
    let gif = ItemKey::Pending(photos.join("pic.gif"));
    std::fs::write(photos.join("pic.gif"), b"GIF89a").unwrap();
    let h = |k: &ItemKey| match k {
        ItemKey::Hash(h) => h.clone(),
        ItemKey::Pending(_) => panic!(),
    };
    let db = rusqlite::Connection::open(dest.parent().unwrap().join("data/library.db")).unwrap();
    db.execute(
        "UPDATE state SET doc_json=?2 WHERE hash=?1",
        [&h(&newer), r#"{"v":4,"ops":[]}"#],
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
        gif.clone(),
        locked_key.clone(),
    ];
    let p = plan(&lib, &keys, &settings(&dest));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    let p = p.unwrap();
    assert_eq!(target_names(&p), ["ok.jpg", "pic.jpg"]);
    let want = [
        (newer, "E_DOC_NEWER"),
        (unreadable, "E_DOC_PARSE"),
        (nopreset, "E_PRESET_MISSING"),
        (offline, "E_EXPORT_OFFLINE"),
        (gif, "E_FORMAT_UNSUPPORTED"),
        (locked_key, "E_FILE_UNREADABLE"),
    ];
    let _ = jpg;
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
        slot: None,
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
    r: &(dyn Fn(&Path, &Path) -> Result<Wh, String> + Sync),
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
    let renders = AtomicU32::new(0);
    let counting = |_: &Path, out: &Path| {
        renders.fetch_add(1, Ordering::SeqCst);
        std::fs::write(out, b"two").unwrap();
        Ok((4, 3))
    };
    let p2 = plan(&lib, std::slice::from_ref(&a), &all).unwrap();
    assert_eq!(p2.items[0].action, Action::Overwrite);
    let r = go(&lib, &p2, &counting);
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(renders.load(Ordering::SeqCst), 0, "nothing rendered");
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
    assert_eq!(renders.load(Ordering::SeqCst), 1);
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

// ---- S08 cases with real renders (small synthetic originals, S02 item 10) ----

use rawflow_core::exif;
use rawflow_core::render::Frame32;
use rawflow_core::tiff::Tiff;
use std::io::Write;

const SRGB_ICC: &[u8] = include_bytes!("../assets/sRGB-v2-magic.icc");

/// A PNG original of seeded noise.
fn noise_png(p: &Path, w: u32, h: u32, seed: u32) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    image::RgbImage::from_fn(w, h, |x, y| {
        let v = x
            .wrapping_mul(2_654_435_761)
            .wrapping_add(y.wrapping_mul(40_503))
            .wrapping_add(seed.wrapping_mul(97));
        image::Rgb([
            (v >> 8) as u8,
            (v >> 16) as u8,
            ((x * 255 / w.max(1)) as u8).wrapping_add(seed as u8),
        ])
    })
    .save(p)
    .unwrap();
}

fn png_photo(lib: &Library, p: &Path, w: u32, h: u32, seed: u32) -> ItemKey {
    noise_png(p, w, h, seed);
    ItemKey::Hash(lib.ensure_hashed(p).unwrap())
}

fn hex(k: &ItemKey) -> &str {
    match k {
        ItemKey::Hash(h) => h,
        ItemKey::Pending(_) => panic!(),
    }
}

fn run_plan(lib: &Library, p: &ExportPlan) -> ExportReport {
    run(lib, p, &never, &AtomicBool::new(false)).unwrap()
}

/// Plan and run.
fn export(lib: &Library, keys: &[ItemKey], s: &ExportSettings) -> (ExportPlan, ExportReport) {
    let p = plan(lib, keys, s).unwrap();
    let r = run_plan(lib, &p);
    (p, r)
}

fn edit_exposure(lib: &Library, k: &ItemKey, ev: &str) {
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", ev).unwrap();
    lib.commit(hex(k), &doc, Origin::Edit, None).unwrap();
}

fn dims(p: &Path) -> (u32, u32) {
    image::image_dimensions(p).unwrap()
}

fn b3(b: &[u8]) -> String {
    blake3::hash(b).to_hex().to_string()
}

/// The frame export renders for photo `k` (same document, same grain seed).
fn frame_of(lib: &Library, k: &ItemKey, src: &Path) -> Frame32 {
    let h = hex(k);
    let StateDoc::Current(doc) = lib.state(h).unwrap().document else {
        panic!()
    };
    let (look, _) = rawflow_core::edit::to_v1(&doc).unwrap();
    let seed = u64::from_str_radix(&h[..16], 16).unwrap();
    render::frame(src, &look, &doc, seed).unwrap().0
}

fn icc_of(p: &Path) -> Option<Vec<u8>> {
    use image::ImageDecoder;
    let mut d = image::ImageReader::open(p)
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .into_decoder()
        .unwrap();
    d.icc_profile().unwrap()
}

/// The TIFF block of the APP1 segment that export puts right after SOI.
fn exif_block(jpeg: &[u8]) -> Option<Vec<u8>> {
    if jpeg.get(2..4)? != [0xFF, 0xE1] {
        return None;
    }
    let len = u16::from_be_bytes([jpeg[4], jpeg[5]]) as usize;
    assert_eq!(&jpeg[6..12], b"Exif\0\0");
    Some(jpeg[12..4 + len].to_vec())
}

fn camera_meta() -> Meta {
    Meta {
        captured_at: Some("2026-03-05T10:00:01".to_string()),
        make: Some("SONY".to_string()),
        model: Some("ILCE-7M4".to_string()),
        lens: Some("FE 35mm F1.8".to_string()),
        iso: Some(400),
        exposure_time: Some((1, 250)),
        fnumber: Some((28, 10)),
        focal_length: Some((35, 1)),
        offset_time_original: Some("+01:00".to_string()),
        gps: Some(Gps {
            version: Some([2, 3, 0, 0]),
            lat_ref: Some("N".to_string()),
            lat: Some([(52, 1), (30, 1), (15, 1)]),
            lon_ref: Some("E".to_string()),
            lon: Some([(13, 1), (24, 1), (0, 1)]),
            ..Gps::default()
        }),
        ..Meta::default()
    }
}

/// A JPEG original with the camera EXIF of `meta` and EXIF orientation `orientation`.
fn jpeg_original(p: &Path, w: u32, h: u32, meta: &Meta, orientation: u16) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 90])
    });
    img.save(p).unwrap();
    let mut seg = exif::app1(meta, MetadataMode::All);
    let tiff = Tiff::new(&seg[10..]).unwrap();
    let at = tiff.entry(tiff.ifd0().unwrap(), 0x0112).unwrap().2;
    seg[10 + at..10 + at + 2].copy_from_slice(&orientation.to_le_bytes());
    let out = exif::insert_app1(&std::fs::read(p).unwrap(), &seg).unwrap();
    std::fs::write(p, out).unwrap();
}

fn jpeg_photo(lib: &Library, p: &Path, meta: &Meta, orientation: u16) -> ItemKey {
    jpeg_original(p, 96, 64, meta, orientation);
    ItemKey::Hash(lib.ensure_hashed(p).unwrap())
}

#[test]
fn s08_a1_defaults_and_default_jobs() {
    let s = ExportSettings::default();
    assert_eq!(
        (s.quality, s.resize, s.name.as_str(), s.metadata, s.scope),
        (
            90,
            Resize::Original,
            "{name}",
            MetadataMode::NoGps,
            Scope::Pending
        )
    );
    assert!(s.dest.as_os_str().is_empty());
    assert_eq!(s.enlarge, Enlarge::None);
    assert_eq!(
        [1, 2, 8, 64].map(default_jobs),
        [1, 1, 4, 4],
        "min(4, max(1, cores / 2))"
    );
}

#[test]
fn s08_a2_quality_1_and_100_decode_and_differ_in_size() {
    let (lib, photos, dest) = fresh("quality");
    let k = png_photo(&lib, &photos.join("A.png"), 160, 120, 3);
    let mut sizes = Vec::new();
    for q in [1, 100] {
        let d = dest.join(format!("q{q}"));
        std::fs::create_dir_all(&d).unwrap();
        let mut s = settings(&d);
        s.quality = q;
        let (p, r) = export(&lib, std::slice::from_ref(&k), &s);
        assert_eq!(r.written.len(), 1, "{r:?}");
        let out = &p.items[0].target_path;
        assert_eq!(dims(out), (160, 120));
        image::open(out).unwrap();
        sizes.push(std::fs::metadata(out).unwrap().len());
    }
    assert!(sizes[0] < sizes[1], "{sizes:?}");
}

#[test]
fn s08_a5_a6_resize_rules() {
    let (lib, photos, dest) = fresh("resize");
    let a = png_photo(&lib, &photos.join("A.png"), 600, 400, 1);
    let small = png_photo(&lib, &photos.join("S.png"), 200, 160, 2);
    let exact = png_photo(&lib, &photos.join("E.png"), 256, 200, 3);
    let one = |k: &ItemKey, resize: Resize, tag: &str| {
        let d = dest.join(tag);
        std::fs::create_dir_all(&d).unwrap();
        let mut s = settings(&d);
        s.resize = resize;
        s.scope = Scope::All;
        let (p, r) = export(&lib, std::slice::from_ref(k), &s);
        assert_eq!(r.written.len(), 1, "{r:?}");
        p.items[0].target_path.clone()
    };
    // A: the long edge is n, the short edge round(short x n / long)
    let t = one(&a, Resize::LongEdge(256), "long");
    assert_eq!(dims(&t), (256, 171));
    // a crop of the left half: 300x400 after geometry, then 256 on the long (vertical) edge
    let mut doc = EditDoc::default();
    doc.set("crop", "0,0,0.5,1").unwrap();
    lib.commit(hex(&a), &doc, Origin::Edit, None).unwrap();
    assert_eq!(
        dims(&one(&a, Resize::LongEdge(256), "crop-long")),
        (192, 256)
    );
    assert_eq!(dims(&one(&a, Resize::Original, "crop-orig")), (300, 400));
    // never upscale; a photo already at n is the same as Original
    assert_eq!(
        dims(&one(&small, Resize::LongEdge(256), "small")),
        (200, 160)
    );
    let at_n = std::fs::read(one(&exact, Resize::LongEdge(256), "at-n")).unwrap();
    let orig = std::fs::read(one(&exact, Resize::Original, "at-n-orig")).unwrap();
    assert_eq!(b3(&at_n), b3(&orig));
}

/// S08-A59: an export that shrank the photo is `resize` plus a mild sharpening; one at full size, or already small
/// enough, is the frame itself.
#[test]
fn s08_a59_only_a_shrunk_export_is_sharpened() {
    let (lib, photos, dest) = fresh("sharpen");
    let path = photos.join("A.png");
    let a = png_photo(&lib, &path, 600, 400, 1);
    let look = rawflow_core::presets::find("true-natural").unwrap();
    let seed = render::grain_seed(hex(&a));
    let frame = || {
        render::frame(&path, &look, &EditDoc::default(), seed)
            .unwrap()
            .0
    };
    let one = |resize: Resize, tag: &str| {
        let d = dest.join(tag);
        std::fs::create_dir_all(&d).unwrap();
        let mut s = settings(&d);
        s.resize = resize;
        s.format = ExportFormat::Png16;
        let (p, r) = export(&lib, std::slice::from_ref(&a), &s);
        assert_eq!(r.written.len(), 1, "{r:?}");
        image::open(&p.items[0].target_path).unwrap().into_rgb16()
    };
    let full = render::quantize16(&frame());
    assert!(one(Resize::Original, "orig").as_raw() == &full);
    assert!(one(Resize::LongEdge(600), "same").as_raw() == &full);

    let plain = render::quantize16(&rawflow_core::geometry::resize(frame(), 256));
    let got = one(Resize::LongEdge(256), "small");
    assert_eq!(got.dimensions(), (256, 171));
    // Mean step between neighbours in a row, and the mean value.
    let measure = |px: &[u16]| {
        let step: f64 = px
            .windows(4)
            .map(|p| (f64::from(p[0]) - f64::from(p[3])).abs())
            .sum();
        let mean: f64 = px.iter().map(|v| f64::from(*v)).sum();
        (step / px.len() as f64, mean / px.len() as f64)
    };
    let ((s0, m0), (s1, m1)) = (measure(&plain), measure(got.as_raw()));
    eprintln!("S08-A59 step {s0:.0} -> {s1:.0}, mean {m0:.0} -> {m1:.0}");
    assert!(s1 > 1.1 * s0 && s1 < 1.4 * s0, "step {s0} -> {s1}");
    assert!((m1 - m0).abs() < 65.0, "mean {m0} -> {m1}");
}

#[test]
fn s08_a7_date_token_from_the_original_and_the_mtime() {
    let (lib, photos, dest) = fresh("datetok");
    let meta = camera_meta();
    let a = jpeg_photo(&lib, &photos.join("A1.jpg"), &meta, 1);
    let other = |iso| Meta {
        iso: Some(iso),
        ..meta.clone()
    };
    let b = jpeg_photo(&lib, &photos.join("A2.jpg"), &other(100), 1);
    let c = jpeg_photo(&lib, &photos.join("DSC01234.jpg"), &other(200), 1);
    let mut s = settings(&dest);
    s.name = "{name}_{seq}_{date}_{preset}".to_string();
    let p = plan(&lib, &[a, b, c], &s).unwrap();
    assert_eq!(
        target_names(&p)[2],
        "DSC01234_0003_2026-03-05_true-natural.jpg"
    );
    // no capture date anywhere: the file's mtime date
    let q = photos.join("NODATE.png");
    noise_png(&q, 16, 16, 1);
    let day = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_767_182_400); // 2025-12-31 12:00 UTC
    std::fs::File::options()
        .write(true)
        .open(&q)
        .unwrap()
        .set_modified(day)
        .unwrap();
    let k = ItemKey::Hash(lib.ensure_hashed(&q).unwrap());
    s.name = "{date}".to_string();
    assert_eq!(
        target_names(&plan(&lib, &[k], &s).unwrap()),
        ["2025-12-31.jpg"]
    );
}

#[test]
fn s08_a11_an_edit_is_exported_over_the_same_file() {
    let (lib, photos, dest) = fresh("a11");
    let a = png_photo(&lib, &photos.join("A.png"), 64, 48, 1);
    let s = settings(&dest);
    let (p, r) = export(&lib, std::slice::from_ref(&a), &s);
    assert_eq!(r.written.len(), 1);
    let old = std::fs::read(&p.items[0].target_path).unwrap();
    edit_exposure(&lib, &a, "0.6");
    let p2 = plan(&lib, std::slice::from_ref(&a), &s).unwrap();
    assert_eq!(p2.items.len(), 1);
    assert_eq!(p2.items[0].target_path, p.items[0].target_path, "no suffix");
    assert_eq!(p2.items[0].action, Action::Overwrite);
    assert_eq!(run_plan(&lib, &p2).written.len(), 1);
    let new = std::fs::read(&p2.items[0].target_path).unwrap();
    assert_ne!(old, new);
    assert_eq!(files(&dest), ["A.jpg"]);
    let rows = lib.export_rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].edit_hash.as_deref(),
        Some(p2.items[0].edit_hash.as_str())
    );
    assert_ne!(p2.items[0].edit_hash, p.items[0].edit_hash);
}

/// Fake photos exported through the seam: A, B and C with rows.
fn three_exported(tag: &str) -> (Library, PathBuf, [ItemKey; 3], ExportSettings) {
    let (lib, photos, dest) = fresh(tag);
    let keys = [
        photo(&lib, &photos.join("A.ARW"), 1),
        photo(&lib, &photos.join("B.ARW"), 2),
        photo(&lib, &photos.join("C.ARW"), 3),
    ];
    let s = settings(&dest);
    let p = plan(&lib, &keys, &s).unwrap();
    assert_eq!(go(&lib, &p, &writes(b"one")).written.len(), 3);
    (lib, dest, keys, s)
}

#[test]
fn s08_a17_a18_pending_and_all_after_an_edit() {
    let (lib, _dest, keys, s) = three_exported("a17");
    edit_exposure(&lib, &keys[1], "0.4");
    let p = plan(&lib, &keys, &s).unwrap();
    assert_eq!((p.items.len(), p.items[0].action), (1, Action::Overwrite));
    assert_eq!(p.items[0].hash, hex(&keys[1]));
    assert!(p.skipped.is_empty());
    let mut all = s.clone();
    all.scope = Scope::All;
    let p = plan(&lib, &keys, &all).unwrap();
    assert_eq!(p.items.len(), 3);
    assert!(p.items.iter().all(|i| i.action == Action::Overwrite));
}

#[test]
fn s08_a19_run_line_counts_written_and_skipped() {
    let (lib, photos, dest) = fresh("a19");
    let e = photo(&lib, &photos.join("E.ARW"), 5);
    let off = photo(&lib, &photos.join("off.ARW"), 1);
    let newer = photo(&lib, &photos.join("newer.ARW"), 2);
    let bad = photo(&lib, &photos.join("bad.ARW"), 3);
    let nop = photo(&lib, &photos.join("nop.ARW"), 4);
    std::fs::remove_file(photos.join("off.ARW")).unwrap();
    let db = rusqlite::Connection::open(dest.parent().unwrap().join("data/library.db")).unwrap();
    db.execute(
        "UPDATE state SET doc_json=?2 WHERE hash=?1",
        [hex(&newer), r#"{"v":4,"ops":[]}"#],
    )
    .unwrap();
    db.execute(
        "UPDATE state SET doc_json='not json' WHERE hash=?1",
        [hex(&bad)],
    )
    .unwrap();
    let doc = EditDoc {
        preset: Some("gone@1.0.0".to_string()),
        ..EditDoc::default()
    };
    lib.commit(hex(&nop), &doc, Origin::Preset, None).unwrap();
    let p = plan(&lib, &[off, newer, bad, nop, e], &settings(&dest)).unwrap();
    let codes: Vec<&str> = p.skipped.iter().map(|s| s.1.as_str()).collect();
    assert_eq!(
        codes,
        [
            "E_EXPORT_OFFLINE",
            "E_DOC_NEWER",
            "E_DOC_PARSE",
            "E_PRESET_MISSING"
        ]
    );
    assert_eq!(p.items.len(), 1);
    let r = go(&lib, &p, &writes(b"x"));
    let line = format!(
        "Exported {} photos. {} skipped — show details.",
        r.written.len(),
        p.skipped.len() + r.failed.len()
    );
    assert_eq!(line, "Exported 1 photos. 4 skipped — show details.");
}

#[test]
fn s08_a20_a_file_cut_after_the_plan_fails_alone() {
    let (lib, photos, dest) = fresh("a20");
    let a = png_photo(&lib, &photos.join("A.png"), 64, 48, 1);
    let b = png_photo(&lib, &photos.join("B.png"), 64, 48, 2);
    let c = png_photo(&lib, &photos.join("C.png"), 64, 48, 3);
    let p = plan(&lib, &[a, b.clone(), c], &settings(&dest)).unwrap();
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(photos.join("B.png"))
        .unwrap();
    f.set_len(100).unwrap();
    let r = run_plan(&lib, &p);
    assert_eq!(r.written.len(), 2, "{r:?}");
    assert_eq!(r.failed.len(), 1);
    assert_eq!(r.failed[0].0, hex(&b));
    // S04 item 10a: a changed file is not this photo any more, so it is not even decoded
    assert_eq!(r.failed[0].1, "E_FILE_UNREADABLE", "{r:?}");
    assert_eq!(files(&dest), ["A.jpg", "C.jpg"], "no tmp file");
}

#[test]
fn s08_a24_the_same_plan_again_writes_nothing() {
    let (lib, photos, dest) = fresh("a24");
    let keys: Vec<ItemKey> = (0..3)
        .map(|i| png_photo(&lib, &photos.join(format!("P{i}.png")), 64, 48, i + 1))
        .collect();
    let mut s = settings(&dest);
    s.scope = Scope::All;
    let p = plan(&lib, &keys, &s).unwrap();
    assert_eq!(run_plan(&lib, &p).written.len(), 3);
    let stamp = |n: &str| std::fs::metadata(dest.join(n)).unwrap().modified().unwrap();
    let before: Vec<_> = ["P0.jpg", "P1.jpg", "P2.jpg"].map(stamp).to_vec();
    let r = run_plan(&lib, &p);
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(before, ["P0.jpg", "P1.jpg", "P2.jpg"].map(stamp).to_vec());
    // another quality exports all three again
    let mut q = s.clone();
    q.quality = 80;
    assert_eq!(export(&lib, &keys, &q).1.written.len(), 3);
    // another size too
    let mut z = q.clone();
    z.resize = Resize::LongEdge(256);
    z.quality = 80;
    let big = png_photo(&lib, &photos.join("Big.png"), 600, 400, 9);
    let k2 = [keys[0].clone(), big];
    assert_eq!(
        export(&lib, &k2, &q).1.written.len(),
        1,
        "the new photo only"
    );
    assert_eq!(
        export(&lib, &k2, &z).1.written.len(),
        1,
        "the big one is resized"
    );
    assert_eq!(dims(&dest.join("Big.jpg")), (256, 171));
    assert_eq!(export(&lib, &k2, &z).1.written.len(), 0);
    assert_eq!(export(&lib, &k2, &q).1.written.len(), 1, "back to Original");
    assert_eq!(dims(&dest.join("Big.jpg")), (600, 400));
    // a target deleted, and one changed in size, are written again
    std::fs::remove_file(dest.join("P0.jpg")).unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(dest.join("P1.jpg"))
        .unwrap()
        .write_all(b"x")
        .unwrap();
    let p = plan(&lib, &keys, &q).unwrap();
    let r = run_plan(&lib, &p);
    assert_eq!(r.written.len(), 2, "{r:?}");
    // the file the user changed is kept; the new render goes next to it
    assert_eq!(
        files(&dest),
        ["Big.jpg", "P0.jpg", "P1-2.jpg", "P1.jpg", "P2.jpg"]
    );
}

#[test]
fn s08_a25_cancel_inside_progress_after_the_first_photo() {
    let (lib, photos, dest) = fresh("a25");
    let keys: Vec<ItemKey> = (0..10)
        .map(|i| photo(&lib, &photos.join(format!("P{i}.ARW")), i as u8 + 1))
        .collect();
    let mut s = settings(&dest);
    s.jobs = 1;
    let p = plan(&lib, &keys, &s).unwrap();
    let cancel = AtomicBool::new(false);
    let r = run_with(
        &lib,
        &p,
        &|_| cancel.store(true, Ordering::SeqCst),
        &cancel,
        &writes(b"x"),
    )
    .unwrap();
    assert_eq!((r.written.len(), r.cancelled), (1, true), "{r:?}");
    assert_eq!(files(&dest).len(), 1, "no tmp file");
    let left = keys
        .iter()
        .filter(|k| lib.export_state(hex(k)).unwrap() == ExportState::Left)
        .count();
    assert_eq!(left, 9);
}

#[test]
fn s08_a26_progress_after_each_photo() {
    let (lib, photos, dest) = fresh("a26");
    let keys: Vec<ItemKey> = (0..3)
        .map(|i| photo(&lib, &photos.join(format!("P{i}.ARW")), i as u8 + 1))
        .collect();
    let p = plan(&lib, &keys, &settings(&dest)).unwrap();
    let seen = std::sync::Mutex::new(Vec::new());
    run_with(
        &lib,
        &p,
        &|pr| seen.lock().unwrap().push((pr.done, pr.total, pr.current)),
        &AtomicBool::new(false),
        &writes(b"x"),
    )
    .unwrap();
    let seen = seen.into_inner().unwrap();
    assert_eq!(
        seen.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(),
        [(1, 3), (2, 3), (3, 3)]
    );
    let mut names: Vec<String> = seen
        .iter()
        .map(|s| s.2.clone().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["P0.jpg", "P1.jpg", "P2.jpg"]);
}

#[test]
fn s08_a28_an_edit_after_the_plan_is_a_stale_plan() {
    let (lib, photos, dest) = fresh("a28");
    let keys: Vec<ItemKey> = ["A", "B", "C"]
        .iter()
        .enumerate()
        .map(|(i, n)| png_photo(&lib, &photos.join(format!("{n}.png")), 48, 32, i as u32 + 1))
        .collect();
    let s = settings(&dest);
    let p = plan(&lib, &keys, &s).unwrap();
    edit_exposure(&lib, &keys[0], "0.7");
    let r = run_plan(&lib, &p);
    assert_eq!(r.written.len(), 2, "{r:?}");
    assert_eq!(
        r.failed,
        vec![(hex(&keys[0]).to_string(), "E_EXPORT_PLAN".to_string())]
    );
    assert_eq!(files(&dest), ["B.jpg", "C.jpg"], "A has no file");
    let next = plan(&lib, &keys, &s).unwrap();
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.items[0].hash, hex(&keys[0]));
    assert!(lib
        .export_rows()
        .unwrap()
        .iter()
        .all(|r| r.hash != hex(&keys[0])));
}

#[test]
fn s08_a30_the_same_bytes_for_any_jobs() {
    let (lib, photos, dest) = fresh("a30");
    let keys: Vec<ItemKey> = (0..3)
        .map(|i| png_photo(&lib, &photos.join(format!("P{i}.png")), 96, 64, i + 1))
        .collect();
    let mut bytes = Vec::new();
    for jobs in [1u8, 8] {
        let d = dest.join(format!("j{jobs}"));
        std::fs::create_dir_all(&d).unwrap();
        let mut s = settings(&d);
        s.jobs = jobs;
        let (p, r) = export(&lib, &keys, &s);
        assert_eq!(r.written.len(), 3, "{r:?}");
        let order: Vec<&String> = r.written.iter().collect();
        let plan_order: Vec<&String> = p.items.iter().map(|i| &i.hash).collect();
        assert_eq!(order, plan_order, "recorded in plan order");
        bytes.push(
            p.items
                .iter()
                .map(|i| std::fs::read(&i.target_path).unwrap())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(bytes[0], bytes[1]);
}

#[test]
fn s08_a31_rows_hold_what_was_written() {
    let (lib, photos, dest) = fresh("a31");
    let a = png_photo(&lib, &photos.join("A.png"), 80, 60, 1);
    let mut s = settings(&dest);
    s.quality = 70;
    s.metadata = MetadataMode::NoGps;
    let (p, _) = export(&lib, std::slice::from_ref(&a), &s);
    let out = &p.items[0].target_path;
    let bytes = std::fs::read(out).unwrap();
    let rows = lib.export_rows().unwrap();
    assert_eq!(rows.len(), 1);
    let m = &rows[0].meta;
    assert_eq!(m.state, ExportRowState::Done);
    assert_eq!((m.width, m.height), dims(out));
    assert_eq!(
        (m.quality, m.metadata, m.format_v),
        (70, MetadataMode::NoGps, 1)
    );
    assert_eq!(
        (m.file_hash.clone(), m.bytes, m.tmp.clone()),
        (b3(&bytes), bytes.len() as u64, None)
    );
    assert_eq!(m.format, ExportFormat::Jpeg);
    assert_eq!(lib.export_state(hex(&a)).unwrap(), ExportState::Exported);
    // another quality, the edit unchanged: still Exported
    s.quality = 60;
    s.scope = Scope::All;
    assert_eq!(
        export(&lib, std::slice::from_ref(&a), &s).1.written.len(),
        1
    );
    assert_eq!(lib.export_state(hex(&a)).unwrap(), ExportState::Exported);
    assert_eq!(lib.export_rows().unwrap()[0].meta.quality, 60);
}

#[test]
fn s08_a34_keys_sequence_and_the_ten_thousandth() {
    let (lib, photos, dest) = fresh("a34");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let b = photo(&lib, &photos.join("B.ARW"), 2);
    let c = photo(&lib, &photos.join("C.ARW"), 3);
    let mut s = settings(&dest);
    s.name = "{seq}".to_string();
    assert_eq!(
        target_names(&plan(&lib, &[a.clone(), b.clone(), a.clone()], &s).unwrap()),
        ["0001.jpg", "0002.jpg"],
        "A, B, A: two items, A first"
    );
    std::fs::remove_file(photos.join("B.ARW")).unwrap();
    let p = plan(&lib, &[a, b, c], &s).unwrap();
    assert_eq!(target_names(&p), ["0001.jpg", "0002.jpg"], "B offline");
    assert_eq!(p.skipped[0].1, "E_EXPORT_OFFLINE");
    // the 10000th item (5 digits) is in fp_export.rs: it needs a small presets folder, which is process-wide
}

#[test]
fn s08_a35_tmp_names_and_the_encoder_quality() {
    let (lib, photos, dest) = fresh("a35");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let mut s = settings(&dest);
    s.scope = Scope::All;
    let seen = std::sync::Mutex::new(Vec::new());
    let spy = |_: &Path, out: &Path| {
        seen.lock()
            .unwrap()
            .push(out.file_name().unwrap().to_string_lossy().into_owned());
        std::fs::write(out, b"x").map_err(|e| e.to_string())?;
        Ok((4, 3))
    };
    for q in [90, 91] {
        s.quality = q;
        let p = plan(&lib, std::slice::from_ref(&a), &s).unwrap();
        assert_eq!(go(&lib, &p, &spy).written.len(), 1);
    }
    let seen = seen.into_inner().unwrap();
    let ids: Vec<&str> = seen
        .iter()
        .map(|n| {
            n.strip_prefix("A.jpg.")
                .unwrap()
                .strip_suffix(".rawflow-tmp")
                .unwrap()
        })
        .collect();
    assert!(ids
        .iter()
        .all(|i| i.len() == 8 && i.chars().all(|c| c.is_ascii_hexdigit())));
    assert_ne!(ids[0], ids[1], "a new run id for each run");
    // the encoder gets the setting's quality: the file is the encoder's output at that quality
    let (lib, photos, dest) = fresh("a35q");
    let src = photos.join("Q.png");
    let k = png_photo(&lib, &src, 64, 48, 4);
    let frame = frame_of(&lib, &k, &src);
    let meta_none = exif::app1(&Meta::default(), MetadataMode::None);
    for q in [90u8, 50] {
        let mut s = settings(&dest.join(".."));
        s.dest = dest.clone();
        s.quality = q;
        s.metadata = MetadataMode::None;
        s.scope = Scope::All;
        let (p, _) = export(&lib, std::slice::from_ref(&k), &s);
        let want = encode_frame(frame.clone(), ExportFormat::Jpeg, q, Some(&meta_none)).unwrap();
        assert_eq!(
            std::fs::read(&p.items[0].target_path).unwrap(),
            want,
            "quality {q}"
        );
    }
}

#[test]
fn s08_a38_a39_a_changed_or_foreign_file_is_kept() {
    let (lib, photos, dest) = fresh("a38");
    let a = png_photo(&lib, &photos.join("A.png"), 48, 32, 1);
    let s = settings(&dest);
    export(&lib, std::slice::from_ref(&a), &s);
    std::fs::write(dest.join("A.jpg"), b"the user's edit").unwrap();
    edit_exposure(&lib, &a, "0.5");
    let (p, r) = export(&lib, std::slice::from_ref(&a), &s);
    assert_eq!(r.written.len(), 1, "{r:?}");
    assert_eq!(target_names(&p), ["A-2.jpg"]);
    assert_eq!(
        std::fs::read(dest.join("A.jpg")).unwrap(),
        b"the user's edit"
    );
    assert_eq!(files(&dest), ["A-2.jpg", "A.jpg"]);
    assert_eq!(
        lib.export_rows()
            .unwrap()
            .iter()
            .filter(|r| r.meta.state == ExportRowState::Done)
            .count(),
        2
    );
    // A39: a foreign file created between plan and run
    let (lib, photos, dest) = fresh("a39");
    let a = png_photo(&lib, &photos.join("A.png"), 48, 32, 1);
    let p = plan(&lib, std::slice::from_ref(&a), &settings(&dest)).unwrap();
    assert_eq!(
        (target_names(&p), p.items[0].action),
        (vec!["A.jpg".to_string()], Action::Write)
    );
    std::fs::write(dest.join("A.jpg"), b"foreign").unwrap();
    assert_eq!(run_plan(&lib, &p).written.len(), 1);
    assert_eq!(std::fs::read(dest.join("A.jpg")).unwrap(), b"foreign");
    assert_eq!(dims(&dest.join("A-2.jpg")), (48, 32));
}

#[test]
fn s08_a40_a41_pending_is_per_destination_and_stays_on_its_path() {
    let (lib, photos, dest) = fresh("a40");
    let keys: Vec<ItemKey> = ["A", "B", "C"]
        .iter()
        .enumerate()
        .map(|(i, n)| png_photo(&lib, &photos.join(format!("{n}.png")), 48, 32, i as u32 + 1))
        .collect();
    let d1 = dest.join("d1");
    let d2 = dest.join("d2");
    std::fs::create_dir_all(&d1).unwrap();
    std::fs::create_dir_all(&d2).unwrap();
    let mut s1 = settings(&d1);
    s1.name = "{seq}-{name}".to_string();
    let (p, _) = export(&lib, &keys, &s1);
    assert_eq!(target_names(&p), ["0001-A.jpg", "0002-B.jpg", "0003-C.jpg"]);
    let mut s2 = settings(&d2);
    s2.name = "{seq}-{name}".to_string();
    assert_eq!(plan(&lib, &keys, &s2).unwrap().items.len(), 3);
    edit_exposure(&lib, &keys[1], "0.5");
    let p = plan(&lib, &keys, &s1).unwrap();
    assert_eq!(p.items.len(), 1);
    assert_eq!(
        p.items[0].target_path,
        d1.join("0002-B.jpg"),
        "not 0001-B.jpg"
    );
    assert_eq!(run_plan(&lib, &p).written.len(), 1);
    assert_eq!(files(&d1), ["0001-A.jpg", "0002-B.jpg", "0003-C.jpg"]);
    // two photos exported to d1 are current, B is changed again: d2 has nothing yet
    edit_exposure(&lib, &keys[1], "0.9");
    let counts = lib.export_counts().unwrap();
    assert_eq!((counts.exported, counts.changed, counts.left), (2, 1, 0));
    assert_eq!(plan(&lib, &keys, &s2).unwrap().items.len(), 3);
}

#[test]
fn s08_a42_a_second_run_is_busy_and_stray_tmp_files_stay() {
    let (lib, photos, dest) = fresh("a42");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    let stray = dest.join("notes.rawflow-tmp");
    let stray2 = dest.join("X.jpg.1a2b3c4d.rawflow-tmp");
    std::fs::write(&stray, b"mine").unwrap();
    std::fs::write(&stray2, b"also mine").unwrap();
    let p = plan(&lib, &[a], &settings(&dest)).unwrap();
    let lock = std::fs::File::create(dest.join(".rawflow-export.lock")).unwrap();
    lock.try_lock().unwrap();
    let e = run_with(&lib, &p, &never, &AtomicBool::new(false), &writes(b"x")).unwrap_err();
    assert_eq!(e.code(), "E_EXPORT_BUSY");
    assert_eq!(
        files(&dest),
        [
            ".rawflow-export.lock",
            "X.jpg.1a2b3c4d.rawflow-tmp",
            "notes.rawflow-tmp"
        ]
    );
    drop(lock);
    std::fs::remove_file(dest.join(".rawflow-export.lock")).unwrap();
    assert_eq!(go(&lib, &p, &writes(b"x")).written.len(), 1);
    assert_eq!(std::fs::read(&stray).unwrap(), b"mine");
    assert_eq!(std::fs::read(&stray2).unwrap(), b"also mine");
    assert_eq!(
        files(&dest),
        ["A.jpg", "X.jpg.1a2b3c4d.rawflow-tmp", "notes.rawflow-tmp"]
    );
}

#[test]
fn s08_a10_a43_a_target_that_is_an_original_is_refused() {
    let (lib, photos, _dest) = fresh("a43");
    // A10: the originals' own folder as dest
    let img = photos.join("IMG.jpg");
    std::fs::write(&img, b"original jpeg").unwrap();
    let a = ItemKey::Hash(lib.ensure_hashed(&img).unwrap());
    let b = photo(&lib, &photos.join("B.ARW"), 2);
    let c = photo(&lib, &photos.join("C.ARW"), 3);
    let s = settings(&photos);
    let p = plan(&lib, &[a.clone(), b, c], &s).unwrap();
    assert_eq!(
        p.skipped,
        vec![(a.clone(), "E_EXPORT_WOULD_OVERWRITE".to_string())]
    );
    assert_eq!(target_names(&p), ["B.jpg", "C.jpg"]);
    assert_eq!(std::fs::read(&img).unwrap(), b"original jpeg");
    // A43: a symlink to that folder, an original `IMG.JPG`, and a case-insensitive match
    let root = photos.parent().unwrap().to_path_buf();
    let link = root.join("link");
    std::os::unix::fs::symlink(&photos, &link).unwrap();
    let up = photos.join("img2.JPG");
    std::fs::write(&up, b"original two").unwrap();
    let k = ItemKey::Hash(lib.ensure_hashed(&up).unwrap());
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    lib.add_folder(&elsewhere).unwrap();
    let other = photo(&lib, &elsewhere.join("IMG2.ARW"), 9);
    let p = plan(&lib, &[a, k, other], &settings(&link)).unwrap();
    assert!(p.items.is_empty(), "{:?}", p.items);
    assert_eq!(p.skipped.len(), 3, "{:?}", p.skipped);
    assert!(p.skipped.iter().all(|s| s.1 == "E_EXPORT_WOULD_OVERWRITE"));
}

#[test]
fn s08_a43_an_original_added_between_plan_and_run_is_refused_in_run() {
    let (lib, photos, _d) = fresh("a43run");
    let dest = photos.join("out");
    std::fs::create_dir_all(&dest).unwrap();
    let a = png_photo(&lib, &photos.join("A.png"), 48, 32, 1);
    let p = plan(&lib, std::slice::from_ref(&a), &settings(&dest)).unwrap();
    assert_eq!(target_names(&p), ["A.jpg"]);
    // an original appears at the target path and becomes a known photo
    let img = dest.join("A.jpg");
    jpeg_original(&img, 32, 32, &Meta::default(), 1);
    let before = std::fs::read(&img).unwrap();
    lib.ensure_hashed(&img).unwrap();
    lib.hash_pending(10, &[], &|_, _| {}, &|_| {}, &AtomicBool::new(false))
        .unwrap();
    let r = run_plan(&lib, &p);
    assert!(r.written.is_empty(), "{r:?}");
    assert_eq!(
        r.failed,
        vec![(hex(&a).to_string(), "E_EXPORT_WOULD_OVERWRITE".to_string())]
    );
    assert_eq!(std::fs::read(&img).unwrap(), before);
    assert_eq!(files(&dest), ["A.jpg"], "no tmp file");
}

// ---- metadata (item 4) ----

#[test]
fn s08_a13_a14_a15_a36_metadata_modes() {
    let (lib, photos, dest) = fresh("meta");
    let a = jpeg_photo(&lib, &photos.join("A.jpg"), &camera_meta(), 1);
    let ks = std::slice::from_ref(&a);
    let mut s = settings(&dest);
    s.scope = Scope::All;
    let out = dest.join("A.jpg");
    let blocks = |out: &Path| {
        let b = std::fs::read(out).unwrap();
        let t = exif_block(&b).unwrap();
        (b, t)
    };
    // All
    s.metadata = MetadataMode::All;
    export(&lib, ks, &s);
    let (_, t) = blocks(&out);
    let m = exif::read(&out).unwrap();
    assert_eq!(m.model.as_deref(), Some("ILCE-7M4"));
    assert_eq!(m.make.as_deref(), Some("SONY"));
    assert_eq!(m.captured_at.as_deref(), Some("2026-03-05T10:00:01"));
    assert_eq!(m.lens.as_deref(), Some("FE 35mm F1.8"));
    assert_eq!(
        (m.exposure_time, m.fnumber, m.focal_length),
        (Some((1, 250)), Some((28, 10)), Some((35, 1)))
    );
    assert_eq!(
        (m.iso, m.offset_time_original.as_deref()),
        (Some(400), Some("+01:00"))
    );
    assert_eq!(m.gps, camera_meta().gps, "the GPS IFD of the original");
    assert_eq!(m.artist, None, "a field the original lacks is absent");
    let tf = Tiff::new(&t).unwrap();
    assert!(tf.entry(tf.ifd0().unwrap(), 0x8825).is_some());
    assert_eq!(m.orientation, 1);
    // NoGps: the same without GPS; no IFD1
    s.metadata = MetadataMode::NoGps;
    assert_eq!(export(&lib, ks, &s).1.written.len(), 1);
    let (_, t) = blocks(&out);
    let tf = Tiff::new(&t).unwrap();
    let ifd0 = tf.ifd0().unwrap();
    assert!(tf.entry(ifd0, 0x8825).is_none(), "no GPS IFD");
    let n = tf.u16(ifd0).unwrap() as usize;
    assert_eq!(tf.u32(ifd0 + 2 + 12 * n), Some(0), "no IFD1 thumbnail");
    let m = exif::read(&out).unwrap();
    assert_eq!((m.model.as_deref(), m.gps), (Some("ILCE-7M4"), None));
    // None: only Orientation 1 and ColorSpace sRGB, and the file decodes (A36: rewritten, row `none`)
    s.metadata = MetadataMode::None;
    assert_eq!(export(&lib, ks, &s).1.written.len(), 1);
    let (_, t) = blocks(&out);
    let tf = Tiff::new(&t).unwrap();
    let ifd0 = tf.ifd0().unwrap();
    assert_eq!(
        tf.u16(ifd0),
        Some(2),
        "IFD0 holds Orientation and the Exif pointer"
    );
    assert!(tf.entry(ifd0, 0x0112).is_some() && tf.entry(ifd0, 0x8769).is_some());
    let ex = tf.u32(tf.entry(ifd0, 0x8769).unwrap().2).unwrap() as usize;
    assert_eq!(tf.u16(ex), Some(1));
    assert!(tf.entry(ex, 0xA001).is_some());
    let m = exif::read(&out).unwrap();
    assert_eq!(
        (m.model, m.captured_at, m.lens, m.gps),
        (None, None, None, None)
    );
    image::open(&out).unwrap();
    assert_eq!(
        lib.export_rows().unwrap()[0].meta.metadata,
        MetadataMode::None
    );
}

#[test]
fn s08_a16_the_pixels_are_upright_and_orientation_is_1() {
    let (lib, photos, dest) = fresh("orient");
    let a = jpeg_photo(&lib, &photos.join("A.jpg"), &camera_meta(), 6);
    let (p, r) = export(&lib, std::slice::from_ref(&a), &settings(&dest));
    assert_eq!(r.written.len(), 1, "{r:?}");
    let out = &p.items[0].target_path;
    assert_eq!(dims(out), (64, 96), "width and height swapped");
    assert_eq!(exif::read(out).unwrap().orientation, 1);
    // `None` still says Orientation 1
    let mut s = settings(&dest);
    s.metadata = MetadataMode::None;
    s.scope = Scope::All;
    export(&lib, std::slice::from_ref(&a), &s);
    assert_eq!(exif::read(out).unwrap().orientation, 1);
    assert_eq!(dims(out), (64, 96));
}

// ---- formats and the colour profile (items 2, 4) ----

#[test]
fn s08_a46_a_ramp_keeps_every_16_bit_level() {
    let n = 4096usize;
    let px: Vec<[f32; 3]> = (0..2 * n)
        .map(|i| {
            let v = (i % n) as f32 / (n - 1) as f32;
            [v, v, v]
        })
        .collect();
    let frame = Frame32 { px, w: n, h: 2 };
    let want = render::quantize16(&frame);
    for (f, kind) in [
        (ExportFormat::Tiff16, image::ImageFormat::Tiff),
        (ExportFormat::Png16, image::ImageFormat::Png),
    ] {
        let bytes = encode_frame(frame.clone(), f, 90, None).unwrap();
        let img = image::load_from_memory_with_format(&bytes, kind).unwrap();
        assert!(
            matches!(img, image::DynamicImage::ImageRgb16(_)),
            "{f:?}: 16-bit RGB"
        );
        let got = img.into_rgb16().into_raw();
        assert_eq!(got, want, "{f:?} equals quantize16");
        let mut levels: Vec<u16> = got.iter().step_by(3).copied().collect();
        levels.sort_unstable();
        levels.dedup();
        assert_eq!(levels.len(), 4096, "{f:?}");
    }
}

#[test]
fn s08_a47_a48_a49_one_frame_for_every_format() {
    let (lib, photos, dest) = fresh("formats");
    let src = photos.join("A.png");
    let a = png_photo(&lib, &src, 128, 96, 5);
    let mut s = settings(&dest);
    s.metadata = MetadataMode::None;
    let (p, _) = export(&lib, std::slice::from_ref(&a), &s);
    assert_eq!(files(&dest), ["A.jpg"]);
    // a Pending TIFF plan after only the JPEG export has 1 item; PNG too
    let mut t = s.clone();
    t.format = ExportFormat::Tiff16;
    let pt = plan(&lib, std::slice::from_ref(&a), &t).unwrap();
    assert_eq!((pt.items.len(), pt.items[0].action), (1, Action::Write));
    assert_eq!(run_plan(&lib, &pt).written.len(), 1);
    let mut g = s.clone();
    g.format = ExportFormat::Png16;
    export(&lib, std::slice::from_ref(&a), &g);
    assert_eq!(files(&dest), ["A.jpg", "A.png", "A.tif"]);
    assert_eq!(
        lib.export_rows().unwrap().len(),
        3,
        "three rows, three files"
    );
    assert!(plan(&lib, std::slice::from_ref(&a), &t)
        .unwrap()
        .items
        .is_empty());
    assert_eq!(p.items.len(), 1);
    // A47: the 16-bit file and quantize8 come from the same float frame
    let frame = frame_of(&lib, &a, &src);
    let q8 = render::quantize8(&frame).into_raw();
    let q16 = image::open(dest.join("A.tif"))
        .unwrap()
        .into_rgb16()
        .into_raw();
    assert_eq!(q8.len(), q16.len());
    let mut off = 0usize;
    for (a8, b16) in q8.iter().zip(&q16) {
        let re = (f64::from(*b16) / 65535.0 * 255.0 + 0.5).floor() as i32;
        let d = (re - i32::from(*a8)).abs();
        assert!(d <= 1, "differs by {d}");
        off += usize::from(d != 0);
    }
    assert!(
        off as f64 <= q8.len() as f64 * 0.001,
        "{off} of {} differ",
        q8.len()
    );
    // the PNG holds the same values as the TIFF
    let png16 = image::open(dest.join("A.png"))
        .unwrap()
        .into_rgb16()
        .into_raw();
    assert_eq!(png16, q16);
    assert_eq!(q16, render::quantize16(&frame));
    // A48: quality is ignored for 16-bit files
    for (f, name) in [
        (ExportFormat::Tiff16, "A.tif"),
        (ExportFormat::Png16, "A.png"),
    ] {
        let before = std::fs::read(dest.join(name)).unwrap();
        for q in [1u8, 100] {
            let d = dest.join(format!("{name}-{q}"));
            std::fs::create_dir_all(&d).unwrap();
            let mut s = settings(&d);
            s.format = f;
            s.quality = q;
            export(&lib, std::slice::from_ref(&a), &s);
            assert_eq!(
                std::fs::read(d.join(name)).unwrap(),
                before,
                "{name} at quality {q}"
            );
        }
    }
}

#[test]
fn s08_a50_16_bit_files_carry_no_exif_and_no_gps() {
    let (lib, photos, dest) = fresh("noexif");
    let a = jpeg_photo(&lib, &photos.join("A.jpg"), &camera_meta(), 1);
    for (f, name) in [
        (ExportFormat::Tiff16, "A.tif"),
        (ExportFormat::Png16, "A.png"),
    ] {
        let mut s = settings(&dest);
        s.format = f;
        s.metadata = MetadataMode::All;
        export(&lib, std::slice::from_ref(&a), &s);
        let bytes = std::fs::read(dest.join(name)).unwrap();
        assert!(
            !bytes.windows(4).any(|w| w == b"eXIf" || w == b"Exif"),
            "{name}"
        );
        if f == ExportFormat::Tiff16 {
            let t = Tiff::new(&bytes).unwrap();
            let ifd0 = t.ifd0().unwrap();
            assert!(t.entry(ifd0, 0x8769).is_none() && t.entry(ifd0, 0x8825).is_none());
        }
        let m = exif::read(&dest.join(name)).unwrap();
        assert_eq!((m.gps, m.model), (None, None), "{name}");
    }
}

#[test]
fn s08_a52_16_bit_names_follow_the_same_rules() {
    let (lib, photos, dest) = fresh("a52");
    let a = photo(&lib, &photos.join("A.ARW"), 1);
    std::fs::write(dest.join("A.tif"), b"foreign").unwrap();
    let mut s = settings(&dest);
    s.format = ExportFormat::Tiff16;
    let p = plan(&lib, std::slice::from_ref(&a), &s).unwrap();
    assert_eq!(target_names(&p), ["A-2.tif"]);
    assert_eq!(std::fs::read(dest.join("A.tif")).unwrap(), b"foreign");
    // an original `/p/A.png` with dest `/p` and Png16
    let png = photos.join("A.png");
    std::fs::write(&png, b"original png").unwrap();
    let k = ItemKey::Hash(lib.ensure_hashed(&png).unwrap());
    let mut s = settings(&photos);
    s.format = ExportFormat::Png16;
    let p = plan(&lib, std::slice::from_ref(&k), &s).unwrap();
    assert_eq!(p.skipped, vec![(k, "E_EXPORT_WOULD_OVERWRITE".to_string())]);
    assert_eq!(std::fs::read(&png).unwrap(), b"original png");
}

#[test]
fn s08_a53_every_format_carries_the_srgb_profile() {
    let (lib, photos, dest) = fresh("icc");
    let src = photos.join("A.jpg");
    jpeg_original(&src, 96, 64, &camera_meta(), 1);
    let a = ItemKey::Hash(lib.ensure_hashed(&src).unwrap());
    for mode in [MetadataMode::All, MetadataMode::None] {
        for (f, name) in [
            (ExportFormat::Jpeg, "A.jpg"),
            (ExportFormat::Tiff16, "A.tif"),
            (ExportFormat::Png16, "A.png"),
        ] {
            let mut s = settings(&dest);
            s.format = f;
            s.metadata = mode;
            s.scope = Scope::All;
            export(&lib, std::slice::from_ref(&a), &s);
            assert_eq!(
                icc_of(&dest.join(name)).as_deref(),
                Some(SRGB_ICC),
                "{name} {mode:?}"
            );
        }
    }
    // the profile changes no pixel: the same frame through the encoder without it
    let frame = frame_of(&lib, &a, &src);
    let mut plain = Vec::new();
    jpeg_encoder::Encoder::new(&mut plain, 90)
        .encode(
            &render::quantize8(&frame),
            96,
            64,
            jpeg_encoder::ColorType::Rgb,
        )
        .unwrap();
    let want = image::load_from_memory_with_format(&plain, image::ImageFormat::Jpeg)
        .unwrap()
        .into_rgb8();
    let got = image::open(dest.join("A.jpg")).unwrap().into_rgb8();
    assert_eq!(got.into_raw(), want.into_raw());
}

// ---- disk full (A27): a small volume of its own, macOS only ----

/// A mounted disk image, detached on drop (also when the test fails).
struct Volume {
    mount: PathBuf,
}

impl Drop for Volume {
    fn drop(&mut self) {
        // detach, once more after a second, then by force; a volume left mounted is reported
        let detach = |force: bool| {
            let mut c = std::process::Command::new("hdiutil");
            c.arg("detach");
            if force {
                c.arg("-force");
            }
            c.arg(&self.mount)
                .output()
                .is_ok_and(|o| o.status.success())
        };
        if detach(false) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        if !detach(false) && !detach(true) {
            eprintln!("could not detach {}", self.mount.display());
        }
    }
}

fn hdiutil(args: &[&std::ffi::OsStr]) {
    let o = std::process::Command::new("hdiutil")
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "hdiutil {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn s08_a27_a_full_disk_stops_the_run() {
    if !cfg!(target_os = "macos") {
        common::skip("platform", "A27 builds a disk image with hdiutil");
        return;
    }
    let (lib, photos, plain_dest) = fresh("a27");
    let keys: Vec<ItemKey> = (0..3)
        .map(|i| png_photo(&lib, &photos.join(format!("P{i}.png")), 300, 200, i + 1))
        .collect();
    let mut s = settings(&plain_dest);
    s.format = ExportFormat::Tiff16;
    let (p, r) = export(&lib, &keys[..1], &s);
    assert_eq!(r.written.len(), 1);
    let one = std::fs::metadata(&p.items[0].target_path).unwrap().len();
    // the volume: one file fits, three do not
    // On the system volume: hdiutil may refuse to attach an image that lives on an external disk
    // (TMPDIR on another volume), and the image is only 6 MB.
    let root = PathBuf::from("/private/tmp").join(format!("rawflow-a27-{}", std::process::id()));
    let (dmg, mnt) = (root.join("a27.dmg"), root.join("mnt"));
    std::fs::create_dir_all(&mnt).unwrap();
    hdiutil(&[
        "create".as_ref(),
        "-size".as_ref(),
        "6m".as_ref(),
        "-fs".as_ref(),
        "HFS+".as_ref(),
        "-volname".as_ref(),
        "rawflow-a27".as_ref(),
        dmg.as_os_str(),
    ]);
    hdiutil(&[
        "attach".as_ref(),
        "-nobrowse".as_ref(),
        "-mountpoint".as_ref(),
        mnt.as_os_str(),
        dmg.as_os_str(),
    ]);
    let _vol = Volume { mount: mnt.clone() };
    let dest = mnt.join("dest");
    std::fs::create_dir_all(&dest).unwrap();
    {
        // fill the volume, then give back room for one and a half files
        let mut f = std::fs::File::create(mnt.join("ballast")).unwrap();
        let chunk = [0u8; 4096];
        loop {
            match f.write_all(&chunk) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::StorageFull => break,
                Err(e) => panic!("{e}"),
            }
        }
        f.sync_all().unwrap();
        let len = f.metadata().unwrap().len();
        f.set_len(len - one * 3 / 2).unwrap();
        f.sync_all().unwrap();
    }
    let mut s = settings(&dest);
    s.format = ExportFormat::Tiff16;
    s.jobs = 1;
    let p = plan(&lib, &keys, &s).unwrap();
    assert_eq!(p.items.len(), 3);
    let r = run_plan(&lib, &p);
    assert_eq!(r.stopped.as_deref(), Some("E_EXPORT_DISK_FULL"), "{r:?}");
    assert_eq!(r.written.len(), 1);
    assert_eq!(files(&dest), ["P0.tif"], "one file, no tmp file");
    let rows: Vec<_> = lib
        .export_rows()
        .unwrap()
        .into_iter()
        .filter(|r| r.path.starts_with(&dest))
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].meta.state, ExportRowState::Done);
    let pending = plan(&lib, &keys, &s).unwrap();
    assert_eq!(pending.items.len(), 2, "the other two are still pending");
}

// ---- RAW originals (samples-gated) ----

fn sample_raw() -> Option<PathBuf> {
    let Some(dir) = common::samples_dir().unwrap() else {
        common::skip("samples", "RAWFLOW_SAMPLES not set");
        return None;
    };
    let mut raws: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("arw")))
        .collect();
    raws.sort();
    if raws.is_empty() {
        common::skip("samples", "no ARW in the sample folder");
    }
    raws.into_iter().next()
}

#[test]
fn s08_a13_a15_a50_a_raw_original_keeps_its_exif() {
    let Some(src) = sample_raw() else { return };
    let (lib, photos, dest) = fresh("rawexif");
    let a = photos.join(src.file_name().unwrap());
    std::fs::copy(&src, &a).unwrap();
    let want = exif::read(&a).unwrap();
    assert!(want.model.is_some(), "the sample has a camera model");
    let key = ItemKey::Pending(a);
    let mut s = settings(&dest);
    s.resize = Resize::LongEdge(256);
    s.scope = Scope::All;
    let (p, r) = export(&lib, std::slice::from_ref(&key), &s);
    assert_eq!(r.written.len(), 1, "{r:?}");
    let out = &p.items[0].target_path;
    let got = exif::read(out).unwrap();
    assert_eq!(got.model, want.model);
    assert_eq!(got.captured_at, want.captured_at);
    assert_eq!(got.gps, want.gps);
    assert_eq!(got.artist, want.artist);
    // NoGps: no GPS IFD, no IFD1, the model stays
    s.metadata = MetadataMode::NoGps;
    export(&lib, std::slice::from_ref(&key), &s);
    let b = std::fs::read(out).unwrap();
    let t = exif_block(&b).unwrap();
    let tf = Tiff::new(&t).unwrap();
    let ifd0 = tf.ifd0().unwrap();
    assert!(tf.entry(ifd0, 0x8825).is_none());
    let n = tf.u16(ifd0).unwrap() as usize;
    assert_eq!(tf.u32(ifd0 + 2 + 12 * n), Some(0));
    assert_eq!(exif::read(out).unwrap().model, want.model);
    // 16-bit: no EXIF block at all
    s.format = ExportFormat::Tiff16;
    export(&lib, std::slice::from_ref(&key), &s);
    let t16 = std::fs::read(out.with_extension("tif")).unwrap();
    let tf = Tiff::new(&t16).unwrap();
    assert!(tf.entry(tf.ifd0().unwrap(), 0x8769).is_none());
}

#[test]
fn s08_a16_a_raw_with_orientation_6_is_written_upright() {
    let Some(src) = sample_raw() else { return };
    let (lib, photos, dest) = fresh("rawupright");
    let a = photos.join(src.file_name().unwrap());
    std::fs::copy(&src, &a).unwrap();
    let meta = exif::read(&a).unwrap();
    let key = ItemKey::Pending(a);
    let mut s = settings(&dest);
    s.resize = Resize::LongEdge(512);
    let (p, r) = export(&lib, std::slice::from_ref(&key), &s);
    assert_eq!(r.written.len(), 1, "{r:?}");
    let (w, h) = dims(&p.items[0].target_path);
    // a portrait original (orientation 6 or 8) is written upright; a landscape one stays landscape
    assert_eq!(
        w > h,
        !(meta.orientation == 6 || meta.orientation == 8) || meta.width < meta.height
    );
    assert_eq!(exif::read(&p.items[0].target_path).unwrap().orientation, 1);
}

#[test]
fn s08_v1_render_keeps_the_exif_and_gps_of_the_original() {
    // `render::render` (the v1 CLI paths) writes the original's EXIF through `exif::with_exif`
    let (_lib, photos, dest) = fresh("v1render");
    let src = photos.join("A.jpg");
    jpeg_original(&src, 96, 64, &camera_meta(), 1);
    let doc = EditDoc::default();
    let (look, _) = rawflow_core::edit::to_v1(&doc).unwrap();
    let out = dest.join("out.jpg");
    render::render(&src, &look, &doc, &out, None, 1).unwrap();
    let m = exif::read(&out).unwrap();
    assert_eq!(m.model.as_deref(), Some("ILCE-7M4"));
    assert_eq!(m.make.as_deref(), Some("SONY"));
    assert_eq!(m.gps, camera_meta().gps);
    assert_eq!(m.captured_at.as_deref(), Some("2026-03-05T10:00:01"));
    assert_eq!(m.orientation, 1);
}

#[test]
fn s08_a7_the_mtime_date_is_the_utc_date() {
    let (lib, photos, dest) = fresh("utcdate");
    let q = photos.join("LATE.png");
    noise_png(&q, 16, 16, 2);
    // 2025-12-31 23:30:00 UTC
    let late = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_767_223_800);
    std::fs::File::options()
        .write(true)
        .open(&q)
        .unwrap()
        .set_modified(late)
        .unwrap();
    let k = ItemKey::Hash(lib.ensure_hashed(&q).unwrap());
    let mut s = settings(&dest);
    s.name = "{date}".to_string();
    assert_eq!(
        target_names(&plan(&lib, &[k], &s).unwrap()),
        ["2025-12-31.jpg"]
    );
}

#[test]
fn s08_dest_spelled_two_ways_is_one_destination() {
    let (lib, photos, dest) = fresh("twoways");
    let a = png_photo(&lib, &photos.join("A.png"), 48, 32, 1);
    let b = png_photo(&lib, &photos.join("B.png"), 48, 32, 2);
    let keys = [a, b];
    // `<dest>/../dest` is not the canonical spelling; the plan and the rows use the canonical folder
    let odd = dest.join("..").join("dest");
    let (p, r) = export(&lib, &keys, &settings(&odd));
    assert_eq!(r.written.len(), 2, "{r:?}");
    assert_eq!(p.items[0].target_path, dest.join("A.jpg"));
    assert!(lib
        .export_rows()
        .unwrap()
        .iter()
        .all(|r| r.path.starts_with(&dest) && !r.path.to_string_lossy().contains("..")));
    // the same destination spelled the canonical way: nothing pending, and the same plan writes nothing
    assert!(plan(&lib, &keys, &settings(&dest))
        .unwrap()
        .items
        .is_empty());
    let mut all = settings(&dest);
    all.scope = Scope::All;
    let p = plan(&lib, &keys, &all).unwrap();
    assert!(p.items.iter().all(|i| i.action == Action::Overwrite));
    let r = run_plan(&lib, &p);
    assert!(r.written.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(files(&dest), ["A.jpg", "B.jpg"]);
    // and the other way round
    let (lib, photos, dest) = fresh("twoways2");
    let a = png_photo(&lib, &photos.join("A.png"), 48, 32, 1);
    export(&lib, std::slice::from_ref(&a), &settings(&dest));
    let odd = dest.join("..").join("dest");
    assert!(plan(&lib, std::slice::from_ref(&a), &settings(&odd))
        .unwrap()
        .items
        .is_empty());
    assert_eq!(lib.export_rows().unwrap().len(), 1);
}

#[test]
fn fix2_prepare_dest_creates_for_a_run_and_only_reports_for_a_plan() {
    let (lib, photos, dest) = fresh("prepare");
    let k = photo(&lib, &photos.join("A.ARW"), 1);
    let keys = std::slice::from_ref(&k);
    let new = dest.join("a/b");
    // a plan: the missing folder is reported, nothing is made, and the plan names its targets
    assert!(prepare_dest(&new, false).unwrap());
    assert!(!new.exists());
    let p = plan_preview(&lib, keys, &settings(&new)).unwrap();
    assert_eq!(target_names(&p), ["A.jpg"]);
    assert!(!new.exists());
    // `plan` itself still refuses a missing folder
    assert_eq!(code(plan(&lib, keys, &settings(&new))), "E_EXPORT_DEST");
    // a run: the folder (and its parents) is made, once
    assert!(prepare_dest(&new, true).unwrap());
    assert!(new.is_dir());
    assert!(!prepare_dest(&new, true).unwrap());
    assert!(plan(&lib, keys, &settings(&new)).is_ok());
    // never an empty path, a file, or a folder under a file
    assert_eq!(
        prepare_dest(&photos.join("A.ARW/x"), true)
            .err()
            .unwrap()
            .code(),
        "E_EXPORT_DEST"
    );
    for bad in [PathBuf::new(), photos.join("A.ARW")] {
        for create in [false, true] {
            assert_eq!(
                prepare_dest(&bad, create).err().unwrap().code(),
                "E_EXPORT_DEST",
                "{bad:?}"
            );
        }
    }
    assert_eq!(
        code(plan_preview(&lib, keys, &settings(&photos.join("A.ARW")))),
        "E_EXPORT_DEST"
    );
}

// ---- S15: export presets, the sample, what became of each file ----

fn edited(s: &ExportSettings, f: impl Fn(&mut ExportSettings)) -> ExportSettings {
    let mut s = s.clone();
    f(&mut s);
    s
}

#[test]
fn s15_e18_a_preset_sets_every_choice_and_is_never_overwritten() {
    let (lib, _, dest) = fresh("s15-presets");
    let p = export_presets(&lib).unwrap();
    let names: Vec<&str> = p.presets.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Full size", "Messages", "Print"]);
    assert_eq!(p.current.as_deref(), Some("Full size"));

    // location was taken out and a folder chosen: a built-in preset leaves both alone
    let no_gps = edited(&settings(&dest), |s| s.metadata = MetadataMode::NoGps);
    lib.set_setting(Setting::ExportSettings(no_gps)).unwrap();
    lib.set_local_setting("export_dest", &serde_json::json!(dest))
        .unwrap();
    preset_use(&lib, "messages").unwrap();
    let p = export_presets(&lib).unwrap();
    assert_eq!(p.current.as_deref(), Some("Messages"));
    let used = p.settings;
    assert_eq!((used.quality, used.resize), (80, Resize::LongEdge(2048)));
    assert_eq!((used.metadata, &used.dest), (MetadataMode::NoGps, &dest));

    // a change of the choices changes no preset
    let changed = edited(&used, |s| s.quality = 70);
    lib.set_setting(Setting::ExportSettings(changed.clone()))
        .unwrap();
    let p = export_presets(&lib).unwrap();
    assert_eq!(
        (p.current, p.changed_from.as_deref()),
        (None, Some("Messages"))
    );
    assert_eq!(p.presets[1].quality, 80);

    // names: taken (also a built-in's, without case), empty, too long
    for name in ["PRINT", " messages ", "", "  ", &"x".repeat(41), "a\nb"] {
        let e = preset_save(&lib, name, &changed).unwrap_err();
        assert_eq!(e.code(), "E_EXPORT_SETTING", "{name:?}");
    }
    preset_save(&lib, " Oma ", &changed).unwrap();
    assert!(preset_save(&lib, "oma", &used).is_err());
    let p = export_presets(&lib).unwrap();
    assert_eq!(p.current.as_deref(), Some("Oma"));
    assert_eq!(p.presets.len(), 4);

    // an own preset sets location and folder too, and gives what the app then has
    let other = dest.parent().unwrap().join("other");
    preset_use(&lib, "Full size").unwrap();
    let elsewhere = edited(&used, |s| {
        s.dest = other.clone();
        s.metadata = MetadataMode::All;
        s.name = "{date}".into();
    });
    lib.set_setting(Setting::ExportSettings(elsewhere)).unwrap();
    lib.set_local_setting("export_dest", &serde_json::json!(other))
        .unwrap();
    let cli = preset_settings(&lib, "Oma").unwrap();
    preset_use(&lib, "Oma").unwrap();
    assert_eq!(cli, export_presets(&lib).unwrap().settings);
    assert_eq!((cli.metadata, &cli.dest), (MetadataMode::NoGps, &dest));
    assert_eq!(cli.name, "{date}", "the file names are not the preset's");

    // removing
    assert!(preset_remove(&lib, "Print").is_err());
    assert!(preset_remove(&lib, "nobody").is_err());
    preset_remove(&lib, "OMA").unwrap();
    let p = export_presets(&lib).unwrap();
    assert_eq!((p.presets.len(), p.changed_from), (3, None));
}

#[test]
fn s15_e18_a_list_that_cannot_be_read_is_not_saved_over() {
    let (lib, _, dest) = fresh("s15-unread");
    let db = rusqlite::Connection::open(lib.dir().join("library.db")).unwrap();
    let text = r#"[{"name":"New","format":"webp"}]"#;
    db.execute(
        "INSERT INTO local_settings(key, value) VALUES('export_presets', ?1)",
        [text],
    )
    .unwrap();
    assert!(preset_save(&lib, "Mine", &settings(&dest)).is_err());
    let now: String = db
        .query_row(
            "SELECT value FROM local_settings WHERE key = 'export_presets'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(now, text);
}

#[test]
fn s15_e18_the_sample_is_the_exported_file_and_the_estimate_counts_pixels() {
    let (lib, photos, dest) = fresh("s15-sample");
    let a = png_photo(&lib, &photos.join("A.png"), 900, 600, 1);
    let b = png_photo(&lib, &photos.join("B.png"), 450, 300, 2);
    edit_exposure(&lib, &a, "0.4");
    let cache = SampleCache::default();
    let all = [a.clone(), b];
    for (resize, quality) in [
        (Resize::LongEdge(300), 80),
        (Resize::LongEdge(300), 30), // the held picture, encoded again
        (Resize::Original, 90),
    ] {
        let s = edited(&settings(&dest), |s| {
            (s.resize, s.quality, s.scope) = (resize, quality, Scope::All);
        });
        export(&lib, std::slice::from_ref(&a), &s);
        let file = std::fs::read(dest.join("A.jpg")).unwrap();
        let r = sample(&lib, &cache, &a, &all, &s).unwrap();
        let p = r.picture.unwrap();
        assert_eq!(
            std::fs::read(&p.path).unwrap(),
            file,
            "{resize:?} {quality}"
        );
        assert_eq!((p.bytes, r.files), (file.len() as u64, 2));
    }
    // a TIFF: its own size, and a JPEG to look at
    let s = edited(&settings(&dest), |s| s.format = ExportFormat::Tiff16);
    export(&lib, std::slice::from_ref(&a), &s);
    let r = sample(&lib, &cache, &a, &all, &s).unwrap();
    let p = r.picture.unwrap();
    let tif = std::fs::metadata(dest.join("A.tif")).unwrap().len();
    assert_eq!((p.bytes, dims(&p.path)), (tif, (900, 600)));
    // B has a quarter of A's pixels
    assert_eq!(p.estimated_bytes, (tif as f64 * 1.25).round() as u64);

    // a photo that cannot be exported says why
    std::fs::remove_file(photos.join("A.png")).unwrap();
    let r = sample(&lib, &cache, &a, &all, &s).unwrap();
    assert_eq!(r.picture, None);
    assert_eq!(r.problem.as_deref(), Some("E_EXPORT_OFFLINE"));
    assert_eq!(export_presets(&lib).unwrap().recent_dests, [dest]);
}

#[test]
fn s15_e10_each_file_is_reported_after_it_was_written_or_failed() {
    let (lib, photos, dest) = fresh("s15-steps");
    let a = png_photo(&lib, &photos.join("A.png"), 40, 30, 1);
    let b = png_photo(&lib, &photos.join("B.png"), 40, 30, 2);
    let p = plan(&lib, &[a.clone(), b.clone()], &settings(&dest)).unwrap();
    std::fs::remove_file(photos.join("B.png")).unwrap();
    let steps = std::cell::RefCell::new(Vec::new());
    let hear = |s: FileStep, _: u64, total: u64| {
        assert_eq!(total, 2);
        if s.state == FileState::Written {
            assert!(dest.join("A.jpg").is_file());
        }
        steps
            .borrow_mut()
            .push((s.hash.unwrap(), s.state, s.reason));
    };
    let r = run_steps(&lib, &p, None, &never, &hear, &AtomicBool::new(false)).unwrap();
    let mut got = steps.take();
    got.sort_by_key(|s| s.0 == hex(&b));
    let code = r.failed[0].1.clone();
    assert_eq!(
        got,
        [
            (hex(&a).to_string(), FileState::Written, None),
            (hex(&b).to_string(), FileState::Failed, Some(code)),
        ]
    );
    // the same plan again: nothing is written, and nothing is said to be
    run_steps(&lib, &p, None, &never, &hear, &AtomicBool::new(false)).unwrap();
    assert!(steps.take().iter().any(|s| s.1 == FileState::Unchanged));
}
