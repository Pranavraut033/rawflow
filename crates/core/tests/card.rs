// SPDX-License-Identifier: GPL-3.0-or-later
//! `card restore` (SPEC §3c): back up a fake card with Sony-style sidecars to an rclone `local`
//! remote, "format" it, restore, and compare the whole tree byte for byte. Offline: an empty
//! RCLONE_CONFIG, a temp card folder, nothing real is touched.

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::backup::{self, Opts};
use rawflow_core::{card, shoot};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn put(p: &Path, n: usize, seed: u32) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let mut x = seed.wrapping_mul(2654435761) | 1;
    let v: Vec<u8> = (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect();
    std::fs::write(p, v).unwrap();
}

/// Relative path → BLAKE3 of every file under `root` (dot files skipped, like import).
fn tree(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, shoot::hash_file(&p).unwrap());
            }
        }
    }
    out
}

#[test]
fn backup_then_restore_rebuilds_the_card() {
    if !std::process::Command::new("rclone")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        assert!(std::env::var_os("CI").is_none(), "rclone missing on CI");
        eprintln!("SKIP: rclone not on PATH");
        return;
    }
    let root: PathBuf = std::env::temp_dir().join(format!("rawflow-card-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // our own temp dir from an earlier run
    temp::remove_at_end(&root);
    let c = root.join("card");
    put(&c.join("DCIM/100MSDCF/DSC00001.ARW"), 200_000, 1);
    put(&c.join("DCIM/100MSDCF/DSC00001.JPG"), 80_000, 2);
    put(&c.join("DCIM/100MSDCF/DSC00002.ARW"), 200_000, 3); // rejected below
    put(&c.join("DCIM/100MSDCF/DSC00002.JPG"), 80_000, 4);
    put(&c.join("DCIM/100MSDCF/DSC00003.JPG"), 70_000, 5); // a photo of its own
    put(&c.join("DCIM/101MSDCF/DSC00001.ARW"), 200_000, 12); // the counter started again
    put(&c.join("DCIM/100MSDCF/DSC00001.XMP"), 900, 6);
    put(&c.join("PRIVATE/M4ROOT/CLIP/C0001.MP4"), 150_000, 7);
    put(&c.join("PRIVATE/M4ROOT/CLIP/C0001M01.XML"), 1_200, 8);
    put(&c.join("PRIVATE/M4ROOT/MEDIAPRO.XML"), 3_000, 9);
    put(&c.join("PRIVATE/AVCHD/BDMV/INDEX.BDM"), 120, 10);
    put(&c.join("AVF_INFO/AVIN0001.BNP"), 5_000, 11);
    std::fs::write(root.join("empty.conf"), b"").unwrap();
    // SAFETY: single test function in this binary; nothing else reads env concurrently.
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
    let remote = root.join("remote").display().to_string();

    shoot::import(&c, "t").unwrap();
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    ix.set_cull("DSC00002", "reject").unwrap();
    let o = Opts {
        rejects: true,
        videos: true,
    };
    let r = backup::backup_rclone(&ix, "t", &remote, &o).unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    let l = r.layout.expect("card mounted → layout backed up");
    assert_eq!(
        (l.manifest_files, l.extra_files, l.extra_verified),
        (12, 6, 6)
    );
    let lay = root.join("remote/t/layout");
    assert!(lay.join("files/AVF_INFO/AVIN0001.BNP").exists());
    assert!(root.join("remote/t/DSC00003.JPG").exists());
    assert!(
        !lay.join("files/DCIM/100MSDCF/DSC00003.JPG").exists(),
        "a lone JPG is a photo"
    );
    assert!(
        lay.join("files/DCIM/101MSDCF/DSC00001.ARW").exists(),
        "its flat copy has another name, so restore needs this one"
    );
    assert!(
        !lay.join("files/DCIM/100MSDCF/DSC00001.ARW").exists(),
        "photos stay flat only"
    );

    // "Format" the card (our temp folder) and restore.
    let before = tree(&c);
    std::fs::rename(&c, root.join("card-before")).unwrap();
    std::fs::create_dir_all(&c).unwrap();
    let rr = card::restore(&remote, "t", &c).unwrap();
    assert_eq!((rr.restored, rr.already_present), (12, 0), "{rr:?}");
    assert!(rr.conflicts.is_empty() && rr.missing.is_empty() && rr.wrong_size.is_empty());
    assert_eq!(
        tree(&c),
        before,
        "restored card is identical, byte for byte"
    );

    // Running it again adds nothing.
    let again = card::restore(&remote, "t", &c).unwrap();
    assert_eq!((again.restored, again.already_present), (0, 12));

    // A different file already at a path is never overwritten.
    let c2 = root.join("card2");
    put(&c2.join("DCIM/100MSDCF/DSC00001.ARW"), 1_000, 99);
    let keep = shoot::hash_file(&c2.join("DCIM/100MSDCF/DSC00001.ARW")).unwrap();
    let rc = card::restore(&remote, "t", &c2).unwrap();
    assert_eq!(rc.conflicts, vec!["DCIM/100MSDCF/DSC00001.ARW".to_string()]);
    assert_eq!(rc.restored, 11);
    assert_eq!(
        shoot::hash_file(&c2.join("DCIM/100MSDCF/DSC00001.ARW")).unwrap(),
        keep
    );

    // A later backup (e.g. after a free-card removed photos) keeps them in the manifest.
    std::fs::remove_file(c.join("DCIM/100MSDCF/DSC00001.ARW")).unwrap(); // our temp card
    let r2 = backup::backup_rclone(&ix, "t", &remote, &o).unwrap();
    assert_eq!(
        r2.layout.unwrap().manifest_files,
        12,
        "freed file still listed"
    );
    let m = std::fs::read_to_string(lay.join("manifest.tsv")).unwrap();
    assert!(m.contains("DCIM/100MSDCF/DSC00001.ARW"));

    // Without the shoot on the remote: a clear error, nothing written.
    let empty = root.join("card3");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(card::restore(&remote, "nope", &empty).is_err());
    assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0);
}
