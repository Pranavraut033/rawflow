// SPDX-License-Identifier: GPL-3.0-or-later
//! Cloud accounts and albums against a fake rclone (a shell script over a folder): no network, and no rclone config.
//! One test function: it sets process-wide environment variables.

#[path = "common/temp.rs"]
mod temp;

use rawflow_core::backup;
use rawflow_core::cloud::{self, Provider};
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::AtomicBool;

/// Remotes are lines `name type` in $FAKE/remotes; an album is a folder in $FAKE/album. With $FAKE/refuse a sign-in
/// writes the remote, then fails, as a sign-in that is turned down in the browser may.
const FAKE: &str = r#"#!/bin/sh
[ "$1" = --ask-password=false ] && shift
F="$FAKE"
case "$1 $2" in
  "listremotes --json")
    awk 'BEGIN{printf "["} {printf "%s{\"name\":\"%s\",\"type\":\"%s\"}", (NR>1?",":""), $1, $2 ($3 ? " " $3 : "")} END{print "]"}' "$F/remotes";;
  "config create") echo "$3 $4" >> "$F/remotes"; echo '{"token":"SECRET"}'
    [ -e "$F/hang" ] && exec sleep 60
    [ -e "$F/refuse" ] && { echo "access denied" >&2; exit 1; }; exit 0;;
  "config delete") grep -v "^$3 " "$F/remotes" > "$F/r2"; mv "$F/r2" "$F/remotes";;
  "backend features") echo '{"String":"Google Photos path \"\"","Hashes":[]}';;
  "copy --ignore-existing") [ -e "$F/quota" ] && { echo "quota" >&2; exit 1; }; d="$F/album/${4##*:album/}"; mkdir -p "$d"; cp "$3"/* "$d/";;
  "lsf --files-only") d="$F/album/${3##*:album/}"; [ -d "$d" ] || exit 3; ls "$d";;
esac
"#;

#[test]
fn accounts_sign_in_and_albums() {
    let root = std::env::temp_dir().join(format!("rawflow-cloud-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // our own temp dir from an earlier run
    std::fs::create_dir_all(&root).unwrap();
    temp::remove_at_end(&root);
    let bin = root.join("rclone");
    std::fs::write(&bin, FAKE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let remotes = root.join("remotes");
    std::fs::write(&remotes, "rawflow-drive drive\nmine crypt\n").unwrap();
    let rows = || std::fs::read_to_string(root.join("remotes")).unwrap();
    // SAFETY: the only test in this binary.
    unsafe {
        std::env::set_var("RAWFLOW_RCLONE", &bin);
        std::env::set_var("FAKE", &root);
        std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
    }
    let go = AtomicBool::new(false);

    // a taken name is left alone; a refused sign-in removes only its own remote
    std::fs::write(root.join("refuse"), "").unwrap();
    let e = cloud::connect(Provider::GoogleDrive, None, &go).unwrap_err();
    assert_eq!(e.to_string(), "access denied");
    assert_eq!(rows(), "rawflow-drive drive\nmine crypt\n");
    std::fs::remove_file(root.join("refuse")).unwrap();
    let a = cloud::connect(Provider::GoogleDrive, None, &go).unwrap();
    assert_eq!(a.name, "rawflow-drive-2");

    // a stopped sign-in ends at once and leaves nothing
    let before = rows();
    std::fs::write(root.join("hang"), "").unwrap();
    let start = std::time::Instant::now();
    let e = cloud::connect(Provider::Dropbox, None, &AtomicBool::new(true)).unwrap_err();
    assert_eq!(e.to_string(), "The sign-in was stopped.");
    assert!(start.elapsed().as_secs() < 30);
    assert_eq!(rows(), before);
    std::fs::remove_file(root.join("hang")).unwrap();

    // Google Photos is never a place for a backup
    let photos = cloud::connect(Provider::GooglePhotos, None, &go).unwrap();
    assert_eq!(photos.backup, None);
    assert!(backup::pick_method("rawflow-gphotos:").is_err());

    // a second upload sends nothing; a changed picture is added beside the old one
    let (jpg, tif) = (root.join("a.jpg"), root.join("a.tif"));
    std::fs::write(&jpg, "one").unwrap();
    std::fs::write(&tif, "tif").unwrap();
    let files = [jpg.clone(), tif];
    let up = || cloud::upload_album(&photos.name, "Rome/1", &files, &|_| {}, &go).unwrap();
    let r = up();
    assert_eq!((r.uploaded, r.already_there, r.left_out), (1, 0, 1));
    assert_eq!(r.album, "Rome-1");
    assert_eq!((up().uploaded, up().already_there), (0, 1));
    std::fs::write(&jpg, "two").unwrap();
    assert_eq!(up().uploaded, 1);
    let n = std::fs::read_dir(root.join("album/Rome-1"))
        .unwrap()
        .count();
    assert_eq!(n, 2);
    // a failed upload is said, and the same call sends it later; the same picture twice counts once
    std::fs::write(&jpg, "three").unwrap();
    std::fs::write(root.join("quota"), "").unwrap();
    let r = up();
    assert_eq!((r.uploaded, r.failed.len()), (0, 1));
    assert_eq!(r.failed[0].1, "quota");
    std::fs::remove_file(root.join("quota")).unwrap();
    let twice = [jpg.clone(), jpg.clone()];
    let r = cloud::upload_album(&photos.name, "Rome/1", &twice, &|_| {}, &go).unwrap();
    assert_eq!((r.uploaded, r.already_there), (1, 1));
    // an account made in rclone's own setup has the type's long name
    std::fs::write(&remotes, "byhand google photos\n").unwrap();
    assert_eq!(
        cloud::accounts().unwrap()[0].provider,
        Some(Provider::GooglePhotos)
    );
    assert!(cloud::upload_album("mine", "x", &files, &|_| {}, &go).is_err());
}
