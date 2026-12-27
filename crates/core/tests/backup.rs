// SPDX-License-Identifier: GPL-3.0-or-later
//! P4 exit criterion (SPEC §5), offline: rclone `local` and a crypt remote, both defined only
//! through env vars with an empty RCLONE_CONFIG, so the owner's real remotes are unreachable.
//! - free-card never deletes an unverified file;
//! - a plan refuses after a change (card file or remote copy);
//! - an interrupted backup resumes.
//!
//! One test function: the scenario shares env vars (data dir, rclone), which are process-wide.

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::backup::{self, Method, Opts};
use rawflow_core::{freecard, shoot};
use std::path::{Path, PathBuf};
use std::process::Command;

fn write_rand(p: &Path, n: usize, seed: u8) {
    let mut v = Vec::with_capacity(n);
    let mut x = (seed as u32).wrapping_mul(2654435761) | 1;
    for _ in 0..n {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        v.push(x as u8);
    }
    std::fs::write(p, v).unwrap();
}

/// Flip one byte, keeping size and mtime (so only a re-hash can notice).
fn flip_byte(p: &Path) {
    let m = std::fs::metadata(p).unwrap().modified().unwrap();
    let mut b = std::fs::read(p).unwrap();
    b[1000] ^= 0xff;
    std::fs::write(p, b).unwrap();
    std::fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(m)
        .unwrap();
}

fn rclone_ok() -> bool {
    Command::new("rclone")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn backup_and_free_card_exit_criterion() {
    if !rclone_ok() {
        assert!(
            std::env::var_os("CI").is_none(),
            "rclone missing on CI: the exit tests would not run"
        );
        eprintln!("SKIP: rclone not on PATH");
        return;
    }
    let root: PathBuf = std::env::temp_dir().join(format!("rawflow-p4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // our own temp dir from an earlier run
    temp::remove_at_end(&root);
    let card = root.join("card");
    let dcim = card.join("DCIM/100MSDCF");
    let clip = card.join("PRIVATE/M4ROOT/CLIP");
    std::fs::create_dir_all(&dcim).unwrap();
    std::fs::create_dir_all(&clip).unwrap();
    for (i, n) in [1u8, 2, 3].iter().enumerate() {
        write_rand(
            &dcim.join(format!("DSC0000{n}.ARW")),
            200_000,
            i as u8 * 2 + 1,
        );
        write_rand(
            &dcim.join(format!("DSC0000{n}.JPG")),
            80_000,
            i as u8 * 2 + 2,
        );
    }
    write_rand(&clip.join("C0001.MP4"), 150_000, 9);
    std::fs::write(card.join("NOTES.TXT"), b"not ours").unwrap();

    std::fs::write(root.join("empty.conf"), b"").unwrap();
    let obscured = String::from_utf8(
        Command::new("rclone")
            .args(["obscure", "test-password"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    // SAFETY: single test function in this binary; nothing else reads env concurrently.
    unsafe {
        std::env::set_var("RCLONE_CONFIG", root.join("empty.conf"));
        std::env::set_var("RCLONE_CONFIG_TCRYPT_TYPE", "crypt");
        std::env::set_var("RCLONE_CONFIG_TCRYPT_REMOTE", root.join("crypt-base"));
        std::env::set_var("RCLONE_CONFIG_TCRYPT_PASSWORD", obscured.trim());
        std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
        std::env::set_var("RAWFLOW_CACHE_DIR", root.join("cache"));
        std::env::set_var(
            "RAWFLOW_PRESETS_DIR",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets"),
        );
        std::env::remove_var("RAWFLOW_RCLONE");
    }

    let rep = shoot::import(&card, "t").unwrap();
    assert_eq!((rep.imported, rep.jpeg_pairs, rep.videos), (3, 3, 1));
    let (_, ix) = shoot::open_shoot(Some("t")).unwrap();
    ix.set_cull("DSC00003", "reject").unwrap();
    let local_remote = root.join("remote-local").display().to_string();

    // 1. Nothing backed up → nothing to free.
    let p = freecard::plan(&ix, "t", false).unwrap();
    assert!(p.files.is_empty(), "plan before backup: {:?}", p.files);

    // 2. Hashless trap: plain `check` against crypt verifies nothing, even though rclone exits 0.
    assert_eq!(backup::pick_method("tcrypt:").unwrap(), Method::Cryptcheck);
    let o = Opts {
        rejects: true,
        videos: true,
    };
    let r = backup::backup_rclone(&ix, "t", "tcrypt:", &o).unwrap();
    assert_eq!((r.verified, r.failed.len()), (7, 0), "crypt backup: {r:?}");
    let cache = root.join("cache/t");
    let names = vec!["DSC00001.ARW".to_string()];
    assert!(
        backup::verify(&cache, "tcrypt:t", &names, Method::Check)
            .unwrap()
            .is_empty(),
        "plain check on crypt must not count as verified"
    );
    assert_eq!(
        backup::verify(&cache, "tcrypt:t", &names, Method::Cryptcheck).unwrap(),
        names
    );

    // 3. Interrupted backup resumes: a wrapper stops rclone copy after ~1 file.
    let wrapper = root.join("rclone-cut.sh");
    std::fs::write(
        &wrapper,
        "#!/bin/sh\nif [ \"$1\" = copy ]; then exec rclone \"$@\" --transfers 1 --max-transfer 250K --cutoff-mode hard; fi\nexec rclone \"$@\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let o2 = Opts {
        rejects: false,
        videos: false,
    };
    unsafe { std::env::set_var("RAWFLOW_RCLONE", &wrapper) };
    let r1 = backup::backup_rclone(&ix, "t", &local_remote, &o2).unwrap();
    unsafe { std::env::remove_var("RAWFLOW_RCLONE") };
    assert!(
        r1.verified >= 1 && !r1.failed.is_empty(),
        "interrupted run: {r1:?}"
    );
    let r2 = backup::backup_rclone(&ix, "t", &local_remote, &o2).unwrap();
    assert_eq!(r2.failed.len(), 0, "resumed run: {r2:?}");
    assert_eq!(
        r2.already_verified, r1.verified,
        "resume skips what was verified"
    );
    assert_eq!(r1.verified + r2.verified, 4, "2 kept photos × ARW+JPG");

    // 4. An unverified file is never planned: a new photo imported after the backups.
    write_rand(&dcim.join("DSC00004.ARW"), 200_000, 42);
    shoot::import(&card, "t").unwrap();
    let p = freecard::plan(&ix, "t", false).unwrap();
    let planned: Vec<&str> = p.files.iter().map(|f| f.card_path.as_str()).collect();
    assert_eq!(p.files.len(), 7, "{planned:?}");
    assert!(!planned.iter().any(|f| f.ends_with("DSC00004.ARW")));
    assert!(p
        .skipped
        .iter()
        .any(|s| s.card_path.ends_with("DSC00004.ARW")));

    // A RAW+JPG pair goes together: only the ARW of DSC00005 is (said to be) backed up.
    write_rand(&dcim.join("DSC00005.ARW"), 200_000, 50);
    write_rand(&dcim.join("DSC00005.JPG"), 80_000, 51);
    shoot::import(&card, "t").unwrap();
    let arw5 = dcim.join("DSC00005.ARW").display().to_string();
    ix.set_backup(
        &arw5,
        "tcrypt:",
        "tcrypt:t/DSC00005.ARW",
        "verified",
        Some("test"),
    )
    .unwrap();
    let p5 = freecard::plan(&ix, "t", false).unwrap();
    assert!(!p5.files.iter().any(|f| f.card_path.contains("DSC00005")));
    assert!(p5
        .skipped
        .iter()
        .any(|s| s.card_path == arw5 && s.why.contains("partner")));

    // 5. Change after plan → refused, nothing deleted.
    let jpg1 = dcim.join("DSC00001.JPG");
    flip_byte(&jpg1);
    let refused = freecard::apply(&ix, &freecard::load(&p.id).unwrap())
        .unwrap()
        .unwrap_err();
    assert!(refused
        .iter()
        .any(|s| s.card_path.ends_with("DSC00001.JPG") && s.why.contains("hash")));
    assert!(
        planned.iter().all(|f| Path::new(f).exists()),
        "nothing deleted"
    );
    flip_byte(&jpg1); // back to the original bytes

    // 6. Remote copy corrupted after plan → refused.
    let remote_arw = root.join("remote-local/t/DSC00002.ARW");
    flip_byte(&remote_arw);
    let refused = freecard::apply(&ix, &p).unwrap().unwrap_err();
    assert!(
        refused
            .iter()
            .any(|s| s.card_path.ends_with("DSC00002.ARW") && s.why.contains("no longer verifies")),
        "{refused:?}"
    );
    assert!(
        planned.iter().all(|f| Path::new(f).exists()),
        "nothing deleted"
    );
    flip_byte(&remote_arw);

    // 6b. Index changed after plan: one verified copy is no longer recorded → refused.
    let arw1 = dcim.join("DSC00001.ARW").display().to_string();
    let local_row = ix
        .backups()
        .unwrap()
        .into_iter()
        .find(|b| b.card_path == arw1 && b.remote == local_remote)
        .unwrap();
    ix.set_backup(
        &arw1,
        &local_remote,
        &local_row.remote_path,
        "unverified",
        None,
    )
    .unwrap();
    let refused = freecard::apply(&ix, &p).unwrap().unwrap_err();
    assert!(
        refused.iter().any(|s| s.why.contains("index changed")),
        "{refused:?}"
    );
    assert!(
        planned.iter().all(|f| Path::new(f).exists()),
        "nothing deleted"
    );
    ix.set_backup(
        &arw1,
        &local_remote,
        &local_row.remote_path,
        "verified",
        local_row.method.as_deref(),
    )
    .unwrap();

    // 6c. A plan file edited by hand is rejected on load.
    let pf = freecard::plans_dir().join(format!("{}.json", p.id));
    let orig = std::fs::read_to_string(&pf).unwrap();
    std::fs::write(
        &pf,
        orig.replacen("\"size\": 200000", "\"size\": 200001", 1),
    )
    .unwrap();
    assert!(
        freecard::load(&p.id).is_err(),
        "tampered plan must not load"
    );
    std::fs::write(&pf, orig).unwrap();

    // 7. Everything verified again → deletes exactly the plan, nothing else.
    let out = freecard::apply(&ix, &p).unwrap().unwrap();
    assert_eq!(out.deleted.len(), 7);
    assert!(planned.iter().all(|f| !Path::new(f).exists()));
    assert!(dcim.join("DSC00004.ARW").exists(), "unverified file kept");
    assert!(card.join("NOTES.TXT").exists(), "unknown file kept");

    // 8. Applying the same plan again refuses (files gone).
    assert!(freecard::apply(&ix, &p).unwrap().is_err());

    // 9. Rejects without backup: only with the explicit flag, and un-rejecting refuses.
    write_rand(&dcim.join("DSC00006.ARW"), 200_000, 60);
    shoot::import(&card, "t").unwrap();
    ix.set_cull("DSC00006", "reject").unwrap();
    let no = freecard::plan(&ix, "t", false).unwrap();
    assert!(!no
        .files
        .iter()
        .any(|f| f.card_path.ends_with("DSC00006.ARW")));
    let yes = freecard::plan(&ix, "t", true).unwrap();
    assert!(yes
        .files
        .iter()
        .any(|f| f.card_path.ends_with("DSC00006.ARW") && f.copies.is_empty()));
    ix.set_cull("DSC00006", "keep").unwrap(); // changed their mind after the plan
    assert!(freecard::apply(&ix, &yes).unwrap().is_err());
    assert!(
        dcim.join("DSC00006.ARW").exists(),
        "kept photo with no backup survives"
    );

    // 10. Other cameras: two photos with one name, a lone JPEG, and a file rawflow does not import.
    let canon = root.join("canon");
    let (a, b) = (canon.join("DCIM/100CANON"), canon.join("DCIM/101CANON"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let (first, second) = (a.join("IMG_0001.CR3"), b.join("IMG_0001.CR3"));
    let lone = a.join("IMG_0002.JPG");
    write_rand(&first, 50_000, 71);
    write_rand(&second, 50_000, 72);
    write_rand(&lone, 50_000, 73);
    write_rand(&a.join("IMG_0003.HIF"), 50_000, 74);
    let rep = shoot::import(&canon, "mix").unwrap();
    assert_eq!((rep.imported, rep.jpeg_pairs), (3, 0));
    assert_eq!(rep.left_out, [("hif".to_string(), 1)].into());
    let (_, ix) = shoot::open_shoot(Some("mix")).unwrap();
    assert!(freecard::plan(&ix, "mix", false).unwrap().files.is_empty());
    let r = backup::backup_rclone(&ix, "mix", &local_remote, &o).unwrap();
    assert_eq!((r.verified, r.failed.len()), (3, 0), "{r:?}");
    let name = format!("IMG_0001-{}.CR3", &shoot::hash_file(&second).unwrap()[..8]);
    let (trip_copy, remote_copy) = (
        root.join("cache/mix").join(&name),
        root.join("remote-local/mix").join(&name),
    );
    assert_eq!(
        shoot::hash_file(&remote_copy).unwrap(),
        shoot::hash_file(&second).unwrap(),
        "both photos are in the backup, each under its own name"
    );
    let p = freecard::plan(&ix, "mix", false).unwrap();
    assert_eq!(p.files.len(), 3);
    assert!(!p.files.iter().any(|f| f.card_path.ends_with(".HIF")));

    // Each of these changes alone refuses the whole plan: the card's JPEG or CR3, the copy, and the trip's copy
    // through which a renamed photo is compared.
    for (changed, card_file, why) in [
        (&lone, "IMG_0002.JPG", "hash"),
        (&second, "101CANON/IMG_0001.CR3", "hash"),
        (&remote_copy, "101CANON/IMG_0001.CR3", "no longer verifies"),
        (&trip_copy, "101CANON/IMG_0001.CR3", "no unchanged copy"),
    ] {
        flip_byte(changed);
        let refused = freecard::apply(&ix, &p).unwrap().unwrap_err();
        assert!(
            refused
                .iter()
                .any(|s| s.card_path.ends_with(card_file) && s.why.contains(why)),
            "{why}: {refused:?}"
        );
        assert!([&first, &second, &lone].iter().all(|f| f.exists()));
        flip_byte(changed);
    }
    let out = freecard::apply(&ix, &p).unwrap().unwrap();
    assert_eq!(out.deleted.len(), 3);
    assert!(
        a.join("IMG_0003.HIF").exists(),
        "never offered, never deleted"
    );
}
