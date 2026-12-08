// SPDX-License-Identifier: GPL-3.0-or-later
//! Backup to any rclone remote (or a local folder), verified per file by hash (SPEC §3c #2).
//!
//! Layout: `<dest>/<shoot>/<file>` flat; rejects in `rejects/`, videos in `videos/` (SPEC §3).
//! Resumable: rclone skips files already there, and verification decides what counts.
//! Size-only is never a verification. Measured trap (rclone 1.73.1, docs/p4-plan.md §3): plain
//! `rclone check` against a crypt remote prints "N hashes could not be checked", calls the files
//! matching and exits 0. So: remotes without a hash get `cryptcheck`, and any "could not be
//! checked" count fails the whole batch.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::edit::EditError;
use crate::index::Index;
use crate::library::{Flag, Library};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// `rclone` on PATH, or `RAWFLOW_RCLONE` (a bundled copy later; a wrapper in tests).
pub fn rclone() -> String {
    std::env::var("RAWFLOW_RCLONE").unwrap_or_else(|_| "rclone".into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Arw,
    Jpg,
    Video,
}

/// One file on the card that rawflow knows, and where a verified local copy of it lives.
#[derive(Debug, Clone, Serialize)]
pub struct CardFile {
    pub card_path: String,
    /// File name on the card and on the remote.
    pub name: String,
    /// Copy that gets uploaded: the cache copy for photos, the card file itself for videos.
    pub local: PathBuf,
    pub size: u64,
    /// BLAKE3 from import (photos) or from the first backup read (videos).
    pub blake3: Option<String>,
    pub kind: Kind,
    pub photo: Option<String>,
    pub reject: bool,
}

/// The library, only when one exists (reading must not create it).
fn existing_library() -> Result<Option<Library>, Error> {
    existing_library_in(&crate::shoot::data_dir())
}

fn existing_library_in(data_dir: &Path) -> Result<Option<Library>, Error> {
    if !data_dir.join("library/library.db").exists() {
        return Ok(None);
    }
    Ok(Some(Library::open(&data_dir.join("library"))?))
}

/// S01-A37: a photo the library knows is a reject when the library says so (the v1 `cull`
/// column is ignored); one it does not know (or no library at all) keeps the v1 `cull`.
fn is_reject(lib: Option<&Library>, blake3: &str, cull: &str) -> Result<bool, Error> {
    let Some(lib) = lib else {
        return Ok(cull == "reject");
    };
    match lib.state(blake3) {
        Ok(s) => Ok(s.flag == Flag::Reject),
        Err(EditError::PhotoUnknown { .. }) => Ok(cull == "reject"),
        Err(e) => Err(e.into()),
    }
}

pub fn card_files(ix: &Index) -> Result<Vec<CardFile>, Error> {
    card_files_with(ix, existing_library()?.as_ref())
}

fn card_files_with(ix: &Index, lib: Option<&Library>) -> Result<Vec<CardFile>, Error> {
    let mut out = Vec::new();
    for p in ix.all()? {
        let reject = is_reject(lib, &p.blake3, &p.cull)?;
        let name = |s: &str| {
            Path::new(s)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        out.push(CardFile {
            name: name(&p.src_path),
            card_path: p.src_path.clone(),
            local: PathBuf::from(&p.cache_path),
            size: p.size,
            blake3: Some(p.blake3.clone()),
            kind: Kind::Arw,
            photo: Some(p.id.clone()),
            reject,
        });
        if let (Some(src), Some(size)) = (&p.jpg_src, p.jpg_size) {
            out.push(CardFile {
                name: name(src),
                card_path: src.clone(),
                local: Path::new(&p.cache_path).with_extension("JPG"),
                size,
                blake3: p.jpg_blake3.clone(),
                kind: Kind::Jpg,
                photo: Some(p.id.clone()),
                reject,
            });
        }
    }
    for (src, size, hash) in ix.videos()? {
        out.push(CardFile {
            name: Path::new(&src)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            local: PathBuf::from(&src),
            card_path: src,
            size,
            blake3: hash,
            kind: Kind::Video,
            photo: None,
            reject: false,
        });
    }
    Ok(out)
}

/// `remote:path` + `sub` (rclone syntax; a plain folder path is also a valid rclone remote).
pub fn join(remote: &str, sub: &str) -> String {
    if remote.ends_with(':') || remote.ends_with('/') {
        format!("{remote}{sub}")
    } else {
        format!("{remote}/{sub}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// `rclone check` (needs a hash both sides support).
    Check,
    /// `rclone cryptcheck` (crypt remotes: compares the encrypted hash with the base remote's).
    Cryptcheck,
}

/// Hash types the remote supports (`rclone backend features`). A crypt remote reports none.
pub fn remote_hashes(remote: &str) -> Result<Vec<String>, Error> {
    let o = Command::new(rclone())
        .args(["backend", "features", remote])
        .output()?;
    if !o.status.success() {
        return Err(format!(
            "rclone backend features {remote}: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        )
        .into());
    }
    let v: serde_json::Value = serde_json::from_slice(&o.stdout)?;
    Ok(v.get("Hashes")
        .and_then(|h| h.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|h| h.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default())
}

pub fn pick_method(remote: &str) -> Result<Method, Error> {
    Ok(if remote_hashes(remote)?.is_empty() {
        Method::Cryptcheck
    } else {
        Method::Check
    })
}

/// "N hashes could not be checked" from rclone's log; >0 means size-only happened.
pub fn unchecked_hashes(stderr: &str) -> u64 {
    stderr
        .lines()
        .filter_map(|l| {
            let i = l.find(" hashes could not be checked")?;
            l.get(..i)?
                .rsplit(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<u64>()
                .ok()
        })
        .sum()
}

/// Verify `names` in `src_dir` against `dst` by hash. Returns the names that verified.
/// Anything rclone could not hash-check fails the whole batch (never size-only).
pub fn verify(
    src_dir: &Path,
    dst: &str,
    names: &[String],
    m: Method,
) -> Result<Vec<String>, Error> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let tmp = tempfile_in_data("verify")?;
    let list = tmp.with_extension("list");
    let combined = tmp.with_extension("combined");
    std::fs::write(&list, names.join("\n") + "\n")?;
    let cmd = match m {
        Method::Check => "check",
        Method::Cryptcheck => "cryptcheck",
    };
    let o = Command::new(rclone())
        .arg(cmd)
        .arg(src_dir)
        .arg(dst)
        .args(["--one-way", "--files-from-raw"])
        .arg(&list)
        .arg("--combined")
        .arg(&combined)
        .output()?;
    let out = std::fs::read_to_string(&combined).unwrap_or_default();
    let _ = std::fs::remove_file(&list);
    let _ = std::fs::remove_file(&combined);
    let err = String::from_utf8_lossy(&o.stderr);
    if unchecked_hashes(&err) > 0 {
        return Ok(Vec::new());
    }
    Ok(out
        .lines()
        .filter_map(|l| l.strip_prefix("= "))
        .map(String::from)
        .collect())
}

fn tempfile_in_data(tag: &str) -> Result<PathBuf, Error> {
    let d = crate::shoot::data_dir().join("tmp");
    std::fs::create_dir_all(&d)?;
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    Ok(d.join(format!("{tag}-{}-{n}", std::process::id())))
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub dest: String,
    pub method: Option<Method>,
    pub selected: u64,
    pub bytes: u64,
    pub verified: u64,
    /// Already verified before this run (resume).
    pub already_verified: u64,
    pub failed: Vec<serde_json::Value>,
    /// Card layout for `card restore` (§3c); null when the card is not mounted.
    pub layout: Option<crate::card::LayoutReport>,
}

pub struct Opts {
    pub rejects: bool,
    pub videos: bool,
}

/// Which files go where: (sub-folder, file) for this run.
fn selection<'a>(files: &'a [CardFile], o: &Opts) -> Vec<(&'static str, &'a CardFile)> {
    files
        .iter()
        .filter_map(|f| match f.kind {
            Kind::Video => o.videos.then_some(("videos", f)),
            _ if f.reject => o.rejects.then_some(("rejects", f)),
            _ => Some(("", f)),
        })
        .collect()
}

/// Make sure the copy we upload is the photo we imported (BLAKE3), and hash videos once.
fn check_local(ix: &Index, f: &CardFile) -> Result<(), String> {
    let h = crate::shoot::hash_file(&f.local).map_err(|e| format!("{}: {e}", f.local.display()))?;
    match &f.blake3 {
        Some(want) if *want == h => Ok(()),
        Some(_) => Err(
            "local copy differs from the import hash; re-import the card to refill the cache"
                .into(),
        ),
        None if f.kind == Kind::Video => ix
            .set_video_hash(&f.card_path, &h)
            .map_err(|e| e.to_string()),
        None => Err("no import hash (re-import the card to record it)".into()),
    }
}

/// Upload + verify to an rclone remote. Idempotent: re-runs do only what's left.
pub fn backup_rclone(ix: &Index, shoot: &str, remote: &str, o: &Opts) -> Result<Report, Error> {
    let root = join(remote, shoot);
    let method = pick_method(remote)?;
    let done: std::collections::HashSet<String> = ix
        .backups()?
        .into_iter()
        .filter(|b| b.remote == remote && b.state == "verified")
        .map(|b| b.card_path)
        .collect();
    let files = card_files(ix)?;
    let mut rep = Report {
        dest: root.clone(),
        method: Some(method),
        ..Default::default()
    };
    // (sub, source dir) → names
    let mut groups: BTreeMap<(&str, PathBuf), Vec<&CardFile>> = BTreeMap::new();
    for (sub, f) in selection(&files, o) {
        rep.selected += 1;
        if done.contains(&f.card_path) {
            rep.already_verified += 1;
            continue;
        }
        if let Err(e) = check_local(ix, f) {
            rep.failed
                .push(serde_json::json!({ "file": f.card_path, "error": e }));
            continue;
        }
        let dir = f.local.parent().unwrap_or(Path::new("/")).to_path_buf();
        groups.entry((sub, dir)).or_default().push(f);
    }
    for ((sub, dir), fs) in groups {
        let dst = if sub.is_empty() {
            root.clone()
        } else {
            join(&root, sub)
        };
        let names: Vec<String> = fs
            .iter()
            .map(|f| {
                f.local
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let list = tempfile_in_data("copy")?.with_extension("list");
        std::fs::write(&list, names.join("\n") + "\n")?;
        // Failures here are fine to resume from; verification below decides per file.
        let copy = Command::new(rclone())
            .arg("copy")
            .arg(&dir)
            .arg(&dst)
            .args(["--files-from-raw"])
            .arg(&list)
            .args(["--no-traverse"])
            .output()?;
        let _ = std::fs::remove_file(&list);
        let ok: std::collections::HashSet<String> =
            verify(&dir, &dst, &names, method)?.into_iter().collect();
        for (f, n) in fs.iter().zip(&names) {
            let remote_path = join(&dst, n);
            if ok.contains(n) {
                ix.set_backup(
                    &f.card_path,
                    remote,
                    &remote_path,
                    "verified",
                    Some(method_name(method)),
                )?;
                rep.verified += 1;
                rep.bytes += f.size;
            } else {
                ix.set_backup(&f.card_path, remote, &remote_path, "unverified", None)?;
                let why = if copy.status.success() {
                    "uploaded but not verified by hash".to_string()
                } else {
                    format!(
                        "upload incomplete: {}",
                        String::from_utf8_lossy(&copy.stderr)
                            .lines()
                            .last()
                            .unwrap_or("rclone failed")
                    )
                };
                rep.failed
                    .push(serde_json::json!({ "file": f.card_path, "error": why }));
            }
        }
    }
    // The card's layout, so `card restore` can rebuild it (§3c). Needs the card mounted.
    rep.layout = crate::card::backup_layout(ix, shoot, remote, method)?;
    if let Some(l) = &rep.layout {
        rep.failed.extend(l.failed.iter().cloned());
    }
    Ok(rep)
}

fn method_name(m: Method) -> &'static str {
    match m {
        Method::Check => "rclone check",
        Method::Cryptcheck => "rclone cryptcheck",
    }
}

/// "Keep a local copy instead": copy into `<dir>/<shoot>/…` and re-hash with BLAKE3.
pub fn backup_local(ix: &Index, shoot: &str, dir: &Path, o: &Opts) -> Result<Report, Error> {
    let key = format!("local:{}", dir.display());
    let root = dir.join(shoot);
    let files = card_files(ix)?;
    let mut rep = Report {
        dest: root.display().to_string(),
        ..Default::default()
    };
    for (sub, f) in selection(&files, o) {
        rep.selected += 1;
        let dst = root.join(sub).join(&f.name);
        if let Err(e) = check_local(ix, f) {
            rep.failed
                .push(serde_json::json!({ "file": f.card_path, "error": e }));
            continue;
        }
        let want = match f.blake3.clone() {
            Some(h) => h,
            None => crate::shoot::hash_file(&f.local)?, // video hashed just now
        };
        let have = |p: &Path| crate::shoot::hash_file(p).ok();
        if dst.exists() && have(&dst).as_deref() == Some(want.as_str()) {
            rep.already_verified += 1;
        } else {
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let tmp = dst.with_extension("part");
            std::fs::copy(&f.local, &tmp)?;
            if have(&tmp).as_deref() != Some(want.as_str()) {
                let _ = std::fs::remove_file(&tmp); // our own partial copy
                rep.failed.push(
                    serde_json::json!({ "file": f.card_path, "error": "copy did not verify" }),
                );
                continue;
            }
            std::fs::rename(&tmp, &dst)?;
            rep.verified += 1;
            rep.bytes += f.size;
        }
        ix.set_backup(
            &f.card_path,
            &key,
            &dst.display().to_string(),
            "verified",
            Some("blake3"),
        )?;
    }
    Ok(rep)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn rejects(files: &[CardFile]) -> Vec<(String, bool)> {
        files
            .iter()
            .map(|f| (f.photo.clone().unwrap_or_default(), f.reject))
            .collect()
    }

    #[test]
    fn reject_flag_reads_the_library_and_falls_back_to_v1_cull() {
        let root = std::env::temp_dir().join(format!("rawflow-backup-unit-{}", std::process::id()));
        std::fs::create_dir_all(root.join("photos")).unwrap();
        // no library file: none is opened, none is created
        assert!(existing_library_in(&root).unwrap().is_none());
        assert!(!root.join("library").exists());
        let ix = Index::open_in_memory().unwrap();
        let add = |id: &str, hash: &str, cull: &str| {
            ix.add_photo(id, &format!("/card/{id}.ARW"), "/cache/x.ARW", 1, hash)
                .unwrap();
            ix.set_cull(id, cull).unwrap();
        };
        add("U1", &"a".repeat(64), "reject");
        assert_eq!(
            rejects(&card_files_with(&ix, None).unwrap()),
            [("U1".to_string(), true)]
        );
        // a library that does not know the photo: the v1 `cull` still decides
        let lib = Library::open_in(&root.join("library"), &root.join("cache")).unwrap();
        assert!(existing_library_in(&root).unwrap().is_some());
        assert_eq!(
            rejects(&card_files_with(&ix, Some(&lib)).unwrap()),
            [("U1".to_string(), true)]
        );
        // photos the library knows: its flag wins over `cull`, both ways
        let hashed = |name: &str, seed: u8| {
            let p = root.join("photos").join(name);
            std::fs::write(&p, [seed; 64]).unwrap();
            lib.add_folder(&root.join("photos")).ok();
            lib.ensure_hashed(&p).unwrap()
        };
        let (h2, h3) = (hashed("U2.ARW", 2), hashed("U3.ARW", 3));
        add("U2", &h2, "");
        add("U3", &h3, "reject");
        lib.set_flag(&h2, Flag::Reject).unwrap();
        lib.set_flag(&h3, Flag::None).unwrap();
        let mut got = rejects(&card_files_with(&ix, Some(&lib)).unwrap());
        got.sort();
        assert_eq!(
            got,
            [
                ("U1".to_string(), true),
                ("U2".to_string(), true),
                ("U3".to_string(), false)
            ]
        );
    }

    #[test]
    fn parses_unchecked_hashes_and_joins() {
        let e = "2026/11/26 21:16:59 NOTICE: Encrypted drive 'T:': 0 differences found\n\
                 2026/11/26 21:16:59 NOTICE: Encrypted drive 'T:': 12 hashes could not be checked\n";
        assert_eq!(unchecked_hashes(e), 12);
        assert_eq!(unchecked_hashes("0 differences found"), 0);
        assert_eq!(join("gdrive:", "s"), "gdrive:s");
        assert_eq!(join("gdrive:Photos", "s"), "gdrive:Photos/s");
        assert_eq!(join("/tmp/x/", "s"), "/tmp/x/s");
    }
}
