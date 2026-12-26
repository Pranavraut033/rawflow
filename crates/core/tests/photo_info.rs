// SPDX-License-Identifier: GPL-3.0-or-later
//! What the person wrote about a photo (S04 items 31-33): stored per hash, written into exported JPEGs.

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::exif;
use rawflow_core::export::{
    plan, run, run_with, ExportFormat, ExportSettings, MetadataMode, Scope,
};
use rawflow_core::library::*;
use rawflow_core::tiff::Tiff;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("rawflow-info-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    temp::remove_at_end(&p);
    std::fs::create_dir_all(p.join("photos")).unwrap();
    std::fs::create_dir_all(p.join("dest")).unwrap();
    p.canonicalize().unwrap()
}

/// A library with one hashed JPEG whose own EXIF names an artist and a copyright.
fn one_photo(root: &Path) -> (Library, String) {
    let p = root.join("photos/a.jpg");
    image::RgbImage::from_pixel(32, 24, image::Rgb([90, 120, 60]))
        .save(&p)
        .unwrap();
    let meta = Meta {
        artist: Some("Camera owner".to_string()),
        copyright: Some("From the file".to_string()),
        ..Meta::default()
    };
    let seg = exif::app1(&meta, MetadataMode::All);
    std::fs::write(
        &p,
        exif::insert_app1(&std::fs::read(&p).unwrap(), &seg).unwrap(),
    )
    .unwrap();
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    lib.add_folder(&root.join("photos")).unwrap();
    let hash = lib.ensure_hashed(&p).unwrap();
    (lib, hash)
}

fn info() -> PhotoInfo {
    PhotoInfo {
        title: "Fjord, früh".to_string(),
        caption: "Nebel über dem Wasser 写 😀".to_string(),
        keywords: vec!["fjord".to_string(), "früh am Morgen".to_string()],
        creator: "Zoë Example".to_string(),
        copyright: "© 2026 Zoë Example".to_string(),
    }
}

fn info_rows(root: &Path) -> i64 {
    rusqlite::Connection::open(root.join("data/library.db"))
        .unwrap()
        .query_row("SELECT COUNT(*) FROM photo_info", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn s04_a61_get_set_replace_and_clear() {
    let root = tmp("a61");
    let (lib, h) = one_photo(&root);
    let original = std::fs::read(root.join("photos/a.jpg")).unwrap();
    assert_eq!(lib.info_get(&h).unwrap(), PhotoInfo::default());
    lib.info_set(&h, &info()).unwrap();
    assert_eq!(lib.info_get(&h).unwrap(), info());
    // the whole record is replaced, trimmed
    let only = PhotoInfo {
        title: "  B  ".to_string(),
        ..PhotoInfo::default()
    };
    lib.info_set(&h, &only).unwrap();
    assert_eq!(lib.info_get(&h).unwrap().title, "B");
    assert_eq!(lib.info_get(&h).unwrap().creator, "");
    // a refused record changes nothing
    let long = PhotoInfo {
        title: "x".repeat(201),
        ..PhotoInfo::default()
    };
    assert_eq!(lib.info_set(&h, &long).unwrap_err().code(), "E_ARG");
    assert_eq!(lib.info_get(&h).unwrap().title, "B");
    // an empty record deletes the row
    assert_eq!(info_rows(&root), 1);
    lib.info_set(&h, &PhotoInfo::default()).unwrap();
    assert_eq!(info_rows(&root), 0);
    let e = lib.info_get("nope").unwrap_err();
    assert_eq!(e.code(), "E_PHOTO_UNKNOWN");
    let e = lib.info_set("nope", &info()).unwrap_err();
    assert_eq!(e.code(), "E_PHOTO_UNKNOWN");
    let after = std::fs::read(root.join("photos/a.jpg")).unwrap();
    assert_eq!(after, original, "the original is never written");
}

#[test]
fn s04_a62_a_library_from_before_photo_info_opens_with_its_rows() {
    let root = tmp("a62");
    std::fs::create_dir_all(root.join("data")).unwrap();
    let old = rusqlite::Connection::open(root.join("data/library.db")).unwrap();
    old.execute_batch(include_str!("fixtures/library-before-photo-info.sql"))
        .unwrap();
    drop(old);
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    let h = "4b4581376a753af85dded1780dd463bb2a9ab44d72b0de73b6bf4bdd0a7b9b0a";
    assert_eq!(lib.state(h).unwrap().rating, 4);
    assert_eq!(lib.history(h).unwrap().len(), 2);
    assert_eq!(lib.info_get(h).unwrap(), PhotoInfo::default());
    lib.info_set(h, &info()).unwrap();
    drop(lib);
    let lib = Library::open_in(&root.join("data"), &root.join("cache")).unwrap();
    assert_eq!(lib.info_get(h).unwrap(), info());
}

/// `remove_folder` keeps a photo's rating and edits (S04-A18), so it keeps this too.
#[test]
fn s04_a63_info_stays_when_the_folder_is_removed() {
    let root = tmp("a63");
    let (lib, h) = one_photo(&root);
    lib.info_set(&h, &info()).unwrap();
    let id = lib.folders().unwrap()[0].id;
    lib.remove_folder(id).unwrap();
    assert_eq!(lib.info_get(&h).unwrap(), info());
}

/// The TIFF block of an exported JPEG, and IFD0's `tag` as raw bytes.
fn tag(jpeg: &Path, tag: u16) -> Option<Vec<u8>> {
    let b = std::fs::read(jpeg).unwrap();
    assert_eq!(b[2..4], [0xFF, 0xE1]);
    let tiff = &b[12..];
    let t = Tiff::new(tiff).unwrap();
    let (_, count, field) = t.entry(t.ifd0().unwrap(), tag)?;
    let n = count as usize;
    let at = if n <= 4 {
        field
    } else {
        t.u32(field).unwrap() as usize
    };
    Some(tiff[at..at + n].to_vec())
}

fn utf16(b: Option<Vec<u8>>) -> String {
    let b = b.unwrap();
    let units: Vec<u16> = b
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let (nul, text) = units.split_last().unwrap();
    assert_eq!(*nul, 0);
    String::from_utf16(text).unwrap()
}

#[test]
fn s04_a64_export_writes_the_info_and_a_change_makes_it_pending_again() {
    let root = tmp("a64");
    let (lib, h) = one_photo(&root);
    lib.info_set(&h, &info()).unwrap();
    let keys = [ItemKey::Hash(h.clone())];
    let s = ExportSettings {
        dest: root.join("dest"),
        ..ExportSettings::default()
    };
    let export = |s: &ExportSettings| {
        let p = plan(&lib, &keys, s).unwrap();
        let r = run(&lib, &p, &|_| {}, &AtomicBool::new(false)).unwrap();
        assert!(r.failed.is_empty(), "{r:?}");
        r.written.len()
    };
    assert_eq!(export(&s), 1);
    let out = root.join("dest/a.jpg");
    let meta = exif::read(&out).unwrap();
    assert_eq!(meta.artist.as_deref(), Some("Zoë Example"));
    assert_eq!(meta.copyright.as_deref(), Some("© 2026 Zoë Example"));
    assert_eq!(tag(&out, 0x010E).unwrap(), "Fjord, früh\0".as_bytes());
    assert_eq!(utf16(tag(&out, 0x9C9C)), info().caption);
    assert_eq!(utf16(tag(&out, 0x9C9E)), "fjord;früh am Morgen");
    assert_eq!(lib.export_state(&h).unwrap(), ExportState::Exported);

    // the same record again is no change; a real one is, and the same file is rewritten
    lib.info_set(&h, &info()).unwrap();
    assert_eq!(export(&s), 0);
    lib.info_set(&h, &PhotoInfo::default()).unwrap();
    assert_eq!(lib.export_state(&h).unwrap(), ExportState::Changed);
    assert_eq!(s.scope, Scope::Pending);
    assert_eq!(export(&s), 1);
    assert!(!root.join("dest/a-2.jpg").exists());
    let meta = exif::read(&out).unwrap();
    assert_eq!(meta.artist.as_deref(), Some("Camera owner"));
    assert_eq!(meta.copyright.as_deref(), Some("From the file"));
    assert_eq!(tag(&out, 0x010E), None);

    // files that carry no metadata hold none of it and stay current when it changes
    lib.info_set(&h, &info()).unwrap();
    export(&s);
    let bare = ExportSettings {
        dest: root.join("dest/bare"),
        metadata: MetadataMode::None,
        ..s.clone()
    };
    std::fs::create_dir_all(&bare.dest).unwrap();
    assert_eq!(export(&bare), 1);
    assert_eq!(tag(&bare.dest.join("a.jpg"), 0x010E), None);
    assert_eq!(tag(&bare.dest.join("a.jpg"), 0x013B), None);
    let png = ExportSettings {
        format: ExportFormat::Png16,
        ..s.clone()
    };
    assert_eq!(export(&png), 1);
    lib.info_set(&h, &PhotoInfo::default()).unwrap();
    assert_eq!((export(&bare), export(&png)), (0, 0));
}

/// S04-A67: a run that died after the rename left a `writing` row; the info changes before the next run repairs it.
#[test]
fn s04_a67_a_change_before_repair_is_exported() {
    let root = tmp("a67-repair");
    let (lib, h) = one_photo(&root);
    let keys = [ItemKey::Hash(h.clone())];
    let s = ExportSettings {
        dest: root.join("dest"),
        ..ExportSettings::default()
    };
    let export = || {
        let p = plan(&lib, &keys, &s).unwrap();
        run(&lib, &p, &|_| {}, &AtomicBool::new(false)).unwrap();
    };
    export();
    let row = lib.export_rows().unwrap().remove(0);
    let writing = ExportMeta {
        state: ExportRowState::Writing,
        tmp: Some(format!("{}.1a2b3c4d.rawflow-tmp", row.path.display())),
        ..row.meta
    };
    lib.record_export(&h, &row.path, &row.edit_hash.unwrap(), writing)
        .unwrap();
    lib.info_set(&h, &info()).unwrap();
    // the plan still sees the `writing` row, so this run may only repair it; the next one writes the file
    export();
    export();
    let out = root.join("dest/a.jpg");
    assert_eq!(tag(&out, 0x010E).unwrap(), "Fjord, früh\0".as_bytes());
    assert!(!root.join("dest/a-2.jpg").exists());
    assert_eq!(lib.export_state(&h).unwrap(), ExportState::Exported);
}

/// S04-A67: the info changes while the photo renders and the old file cannot be replaced: its restored row reads
/// as changed, also when this run's own output carries no metadata. A row without metadata keeps its hash.
#[test]
fn s04_a67_a_restored_row_does_not_undo_a_change() {
    for (before, now) in [
        (MetadataMode::All, MetadataMode::All),
        (MetadataMode::All, MetadataMode::None),
        (MetadataMode::None, MetadataMode::All),
    ] {
        let root = tmp("a67-restore");
        let (lib, h) = one_photo(&root);
        let keys = [ItemKey::Hash(h.clone())];
        let s = ExportSettings {
            dest: root.join("dest"),
            metadata: before,
            ..ExportSettings::default()
        };
        let p = plan(&lib, &keys, &s).unwrap();
        run(&lib, &p, &|_| {}, &AtomicBool::new(false)).unwrap();
        let out = root.join("dest/a.jpg");

        let s = ExportSettings {
            quality: 80,
            metadata: now,
            ..s
        };
        let p = plan(&lib, &keys, &s).unwrap();
        // during the render: the info changes, and the user saves over the old export so it is kept
        let render = |_: &Path, t: &Path| {
            lib.info_set(&h, &info()).unwrap();
            std::fs::write(&out, b"edited elsewhere").unwrap();
            std::fs::write(t, b"new").unwrap();
            Ok((32, 24))
        };
        let r = run_with(&lib, &p, &|_| {}, &AtomicBool::new(false), &render).unwrap();
        assert_eq!(r.written.len(), 1, "{r:?}");
        let current = |name: &str| {
            let rows = lib.export_rows().unwrap();
            let row = rows.iter().find(|r| r.path.ends_with(name)).unwrap();
            assert_eq!(row.meta.state, ExportRowState::Done);
            row.edit_hash.is_some()
        };
        assert_eq!(current("a.jpg"), before == MetadataMode::None);
        assert_eq!(current("a-2.jpg"), now == MetadataMode::None);
    }
}
