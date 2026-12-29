// SPDX-License-Identifier: GPL-3.0-or-later
//! Restore a card's original layout (SPEC §3c "Restore to card").
//!
//! The photo backup is flat (`<remote>/<shoot>/<file>`, plus `rejects/` and `videos/`), which
//! is not enough to rebuild a card the camera can read: it also needs the folder structure and
//! the files that are neither photos nor videos (XMP sidecars, `AVF_INFO/*`,
//! `PRIVATE/M4ROOT/*.XML`, `PRIVATE/AVCHD/BDMV/*`). So every backup also writes, under
//! `<dest>/<shoot>/layout/` (a remote or a folder):
//! - `manifest.tsv`: `size<TAB>path` for every file on the card, path relative to the card root;
//! - `files/<path>`: every card file rawflow does not back up as a photo or video, and every photo or video that is
//!   in the backup under another name (its name was taken).
//!
//! `restore` puts each manifest entry back at its path, taking it from `layout/files/`, the
//! flat folder, `rejects/` or `videos/`. It only adds: an existing file is never overwritten
//! (same size = already there, different size = conflict, reported). Then it checks every size
//! against the manifest. Ported from the prototype `scripts/restore-card.sh`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::backup::{self, join, rclone, Dest, Kind, Method};
use crate::index::Index;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub const RECOVER_HINT: &str = "Put the card back in the camera and run Menu > Setup > Recover Image DB (Sony) so the camera rebuilds its database and can play the clips again.";

/// `size<TAB>path` lines, sorted by path.
pub fn manifest_text(entries: &BTreeMap<String, u64>) -> String {
    entries.iter().map(|(p, s)| format!("{s}\t{p}\n")).collect()
}

pub fn parse_manifest(text: &str) -> BTreeMap<String, u64> {
    text.lines()
        .filter_map(|l| {
            let (s, p) = l.split_once('\t')?;
            Some((p.to_string(), s.trim().parse().ok()?))
        })
        .collect()
}

fn rclone_out(args: &[&str]) -> Result<std::process::Output, Error> {
    Ok(Command::new(rclone()).args(args).output()?)
}

/// Relative path with `/` separators, or None if `p` is not under `root`.
fn rel(root: &Path, p: &Path) -> Option<String> {
    let r = p.strip_prefix(root).ok()?;
    Some(
        r.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// A file the camera writes for itself, by its path below the import's source: Sony's video thumbnails (JPEGs), sidecars
/// and catalogue files, and database files in the camera's own folders. Not worth a line in an import report. Never a
/// photo or video by its folder alone: those must be imported or counted.
pub(crate) fn is_housekeeping(rel: &Path) -> bool {
    const SIDECARS: [&str; 6] = ["xmp", "thm", "ctg", "dat", "dsc", "lrv"];
    const DATABASE: [&str; 12] = [
        "xml", "bin", "ind", "bnp", "inp", "int", "bdm", "cpi", "mpl", "tdt", "tid", "mrk",
    ];
    let ext = crate::shoot::ext(rel);
    let dirs: Vec<String> = rel
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .map(|c| c.as_os_str().to_string_lossy().to_uppercase())
        .collect();
    let own = |d: &String| ["PRIVATE", "AVF_INFO", "MISC"].contains(&d.as_str());
    SIDECARS.contains(&ext.as_str())
        || dirs.windows(2).any(|w| w == ["M4ROOT", "THMBNL"])
        || (DATABASE.contains(&ext.as_str()) && dirs.iter().any(own))
}

#[derive(Debug, Default, Serialize)]
pub struct LayoutReport {
    pub card_root: String,
    /// Files in the uploaded manifest (merged with an earlier one on the remote).
    pub manifest_files: u64,
    /// Card files the flat backup does not hold under their own name, uploaded at their original path.
    pub extra_files: u64,
    pub extra_verified: u64,
    pub failed: Vec<serde_json::Value>,
}

/// Whether the card mounted at `root` is the one this trip came from: another card can have the same path and the
/// same file names, so one of the trip's files must still be there with its import hash (the three smallest are tried).
fn is_trips_card(ix: &Index, root: &Path) -> Result<bool, Error> {
    let mut here: Vec<_> = backup::card_files(ix)?
        .into_iter()
        .filter(|f| {
            let m = std::fs::metadata(&f.card_path);
            Path::new(&f.card_path).starts_with(root) && m.is_ok_and(|m| m.len() == f.size)
        })
        .filter_map(|f| Some((f.size, f.card_path, f.blake3?)))
        .collect();
    here.sort();
    Ok(here
        .iter()
        .take(3)
        .any(|(_, p, want)| crate::shoot::hash_file(Path::new(p)).is_ok_and(|h| h == *want)))
}

/// Back up the card's layout. Reads the card (read-only); returns None when the card root
/// recorded at import is not mounted or holds no file of this trip (another card, or one freed of all of them), so a
/// backup from the cache alone still works. A folder destination is
/// written without rclone; `method` is only for a remote (None: ask rclone).
pub fn backup_layout(
    ix: &Index,
    shoot: &str,
    dest: &Dest,
    method: Option<Method>,
) -> Result<Option<LayoutReport>, Error> {
    let Some(root) = ix.meta("card_root")?.map(PathBuf::from) else {
        return Ok(None);
    };
    if !root.is_dir() || !is_trips_card(ix, &root)? {
        return Ok(None);
    }
    let layout = join(&join(&dest.root(), shoot), "layout");
    let mut files = Vec::new();
    crate::shoot::walk(&root, &mut files)?;
    let tracked = tracked_on_card(ix, &root, dest)?;
    // Merge with the manifest already on the remote: after a free-card the photos are gone
    // from the card, but they must stay in the manifest to be restorable.
    let manifest = join(&layout, "manifest.tsv");
    let mut entries = match dest {
        Dest::Local(_) => match std::fs::read_to_string(&manifest) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // written anew it would lose the freed photos
            Err(e) => {
                return Ok(Some(LayoutReport {
                    card_root: root.display().to_string(),
                    failed: vec![serde_json::json!({ "file": manifest, "error": e.to_string() })],
                    ..Default::default()
                }))
            }
        },
        Dest::Remote(_) => rclone_out(&["cat", &manifest])
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()),
    }
    .map(|t| parse_manifest(&t))
    .unwrap_or_default();
    let mut extra = Vec::new();
    for f in &files {
        let Some(r) = rel(&root, f) else { continue };
        entries.insert(r.clone(), std::fs::metadata(f)?.len());
        if !tracked.contains(&f.display().to_string()) {
            extra.push(r);
        }
    }
    let mut rep = LayoutReport {
        card_root: root.display().to_string(),
        manifest_files: entries.len() as u64,
        extra_files: extra.len() as u64,
        ..Default::default()
    };
    if let Dest::Local(_) = dest {
        local_layout(&root, Path::new(&layout), &mut entries, &extra, &mut rep)?;
        ix.set_meta(
            &format!("layout:{}", dest.root()),
            &entries.len().to_string(),
        )?;
        return Ok(Some(rep));
    }
    let method = method.map_or_else(|| backup::pick_method(&dest.root()), Ok)?;
    let tmp = crate::shoot::data_dir().join("tmp");
    std::fs::create_dir_all(&tmp)?;
    let mpath = tmp.join(format!("manifest-{}.tsv", std::process::id()));
    std::fs::write(&mpath, manifest_text(&entries))?;
    let up = rclone_out(&["copyto", &mpath.display().to_string(), &manifest])?;
    let _ = std::fs::remove_file(&mpath);
    if !up.status.success() {
        return Err(format!(
            "uploading the layout manifest failed: {}",
            String::from_utf8_lossy(&up.stderr).trim()
        )
        .into());
    }
    if !extra.is_empty() {
        let list = tmp.join(format!("layout-{}.list", std::process::id()));
        std::fs::write(&list, extra.join("\n") + "\n")?;
        let dst = join(&layout, "files");
        let _ = Command::new(rclone())
            .arg("copy")
            .arg(&root)
            .arg(&dst)
            .arg("--files-from-raw")
            .arg(&list)
            .arg("--no-traverse")
            .output()?;
        let _ = std::fs::remove_file(&list);
        let ok: HashSet<String> = backup::verify(&root, &dst, &extra, method)?
            .into_iter()
            .collect();
        for r in &extra {
            if ok.contains(r) {
                rep.extra_verified += 1;
            } else {
                rep.failed.push(
                    serde_json::json!({ "file": r, "error": "layout file not verified by hash" }),
                );
            }
        }
    }
    ix.set_meta(
        &format!("layout:{}", dest.root()),
        &entries.len().to_string(),
    )?;
    Ok(Some(rep))
}

/// The layout in a plain folder: the extras copied and checked by BLAKE3, then the manifest. An extra that changed on
/// the card goes beside the one saved first, which stays the one `restore` puts back.
fn local_layout(
    card: &Path,
    layout: &Path,
    entries: &mut BTreeMap<String, u64>,
    extra: &[String],
    rep: &mut LayoutReport,
) -> Result<(), Error> {
    std::fs::create_dir_all(layout)?;
    for r in extra {
        let (src, first) = (card.join(r), layout.join("files").join(r));
        let mut copied = || -> Result<(), Error> {
            let mut dst = first.clone();
            if first.exists() {
                let want = crate::shoot::hash_file(&src)?;
                if crate::shoot::hash_file(&first)? == want {
                    return Ok(());
                }
                entries.insert(r.clone(), first.metadata()?.len());
                dst = layout.join("files").join(backup::hashed_name(r, &want));
                if dst.exists() {
                    return match crate::shoot::hash_file(&dst)? == want {
                        true => Ok(()),
                        false => Err("another file has this name in the backup".into()),
                    };
                }
            }
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            crate::shoot::copy_verified(&src, &dst).map(|_| ())
        };
        match copied() {
            Ok(()) => rep.extra_verified += 1,
            Err(e) => rep
                .failed
                .push(serde_json::json!({ "file": r, "error": e.to_string() })),
        }
    }
    let tmp = layout.join("manifest.part");
    std::fs::write(&tmp, manifest_text(entries))?;
    std::fs::rename(&tmp, layout.join("manifest.tsv"))?;
    Ok(())
}

/// Card paths of every shoot imported from the card at `root` (this one and its other trips,
/// S13 §3.5), so another trip's photos are never uploaded as layout extras. `restore` finds a flat copy by the card
/// file's name, so two kinds of file are left out here and saved as extras: this trip's whose copy has another name,
/// and any other with the name of a copy of this trip (its path would get this trip's file).
fn tracked_on_card(ix: &Index, root: &Path, dest: &Dest) -> Result<HashSet<String>, Error> {
    let mine = backup::card_files(ix)?;
    // where this trip's files are at `dest`, by the name they have there
    let key = backup::dest_key(dest);
    let copies: HashMap<String, String> = ix
        .backups()?
        .into_iter()
        .filter(|b| b.remote == key && b.state == "verified")
        .filter_map(|b| Some((b.card_path, b.remote_path.rsplit('/').next()?.to_string())))
        .collect();
    let videos: HashSet<&String> = mine
        .iter()
        .filter(|f| f.kind == Kind::Video)
        .filter_map(|f| copies.get(&f.card_path))
        .collect();
    let mut tracked: HashSet<String> = mine.iter().map(|f| f.card_path.clone()).collect();
    let names: HashSet<&str> = mine
        .iter()
        .filter(|f| f.kind != Kind::Video)
        .map(|f| f.name.as_str())
        .collect();
    let clashes = |f: &backup::CardFile| {
        let name = Path::new(&f.card_path).file_name();
        name.is_some_and(|n| match (f.kind, n.to_string_lossy().into_owned()) {
            (Kind::Video, n) => copies
                .get(&f.card_path)
                .map_or(videos.contains(&n), |copy| *copy != n),
            (_, n) => names.contains(n.as_str()),
        })
    };
    let want = root.display().to_string();
    let rd = match std::fs::read_dir(crate::shoot::data_dir()) {
        Ok(rd) => Some(rd),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    for e in rd.into_iter().flatten() {
        let p = e?.path();
        if p.extension().is_none_or(|x| x != "sqlite") {
            continue;
        }
        let same_card = crate::index::peek(&p)
            .ok()
            .is_some_and(|pk| pk.meta.get("card_root") == Some(&want));
        if same_card {
            let other = Index::open(&p)?;
            for f in backup::card_files(&other)? {
                if !clashes(&f) {
                    tracked.insert(f.card_path);
                }
            }
        }
    }
    for f in &mine {
        let renamed = !Path::new(&f.card_path).ends_with(&f.name);
        if renamed || (f.kind == Kind::Video && clashes(f)) {
            tracked.remove(&f.card_path);
        }
    }
    Ok(tracked)
}

#[derive(Debug, Default, Serialize)]
pub struct RestoreReport {
    pub source: String,
    pub card: String,
    pub manifest_files: u64,
    pub restored: u64,
    /// Already on the card with the right size (left untouched).
    pub already_present: u64,
    /// A different file (other size) is already at this path; left untouched.
    pub conflicts: Vec<String>,
    /// In the manifest but in no backup folder (e.g. videos backed up without --videos).
    pub missing: Vec<String>,
    /// Copied but the size on the card doesn't match the manifest.
    pub wrong_size: Vec<String>,
    pub hint: &'static str,
}

/// Names (or relative paths, with `recursive`) of files in a remote folder; empty if none.
pub(crate) fn lsf(dir: &str, recursive: bool) -> Result<BTreeSet<String>, Error> {
    let mut args = vec!["lsf", "--files-only", dir];
    if recursive {
        args.push("-R");
    }
    let o = rclone_out(&args)?;
    Ok(if o.status.success() {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(String::from)
            .collect()
    } else {
        BTreeSet::new()
    })
}

/// Put `<remote>/<shoot>` back onto `card` at the original paths. Adds files only.
pub fn restore(remote: &str, shoot: &str, card: &Path) -> Result<RestoreReport, Error> {
    if !card.is_dir() {
        return Err(format!("{} is not a folder (is the card mounted?)", card.display()).into());
    }
    let root = join(remote, shoot);
    let layout = join(&root, "layout");
    let m = rclone_out(&["cat", &join(&layout, "manifest.tsv")])?;
    if !m.status.success() {
        return Err(format!(
            "no layout manifest at {layout}: back this shoot up with a rawflow that writes one first"
        )
        .into());
    }
    let manifest = parse_manifest(&String::from_utf8_lossy(&m.stdout));
    let layout_files = lsf(&join(&layout, "files"), true)?;
    let flat_dirs = [
        (root.clone(), lsf(&root, false)?),
        (join(&root, "rejects"), lsf(&join(&root, "rejects"), false)?),
        (join(&root, "videos"), lsf(&join(&root, "videos"), false)?),
    ];
    let mut rep = RestoreReport {
        source: root.clone(),
        card: card.display().to_string(),
        manifest_files: manifest.len() as u64,
        hint: RECOVER_HINT,
        ..Default::default()
    };
    // (source folder, card folder) → names; layout files keep their relative paths.
    let mut groups: BTreeMap<(String, PathBuf), Vec<String>> = BTreeMap::new();
    let mut todo = Vec::new();
    for (path, size) in &manifest {
        let dest = card.join(path);
        if let Ok(md) = std::fs::metadata(&dest) {
            if md.len() == *size {
                rep.already_present += 1;
            } else {
                rep.conflicts.push(path.clone());
            }
            continue;
        }
        if layout_files.contains(path) {
            groups
                .entry((join(&layout, "files"), card.to_path_buf()))
                .or_default()
                .push(path.clone());
        } else {
            let name = path.rsplit('/').next().unwrap_or(path);
            let parent = Path::new(path)
                .parent()
                .map(|p| card.join(p))
                .unwrap_or(card.to_path_buf());
            match flat_dirs.iter().find(|(_, names)| names.contains(name)) {
                Some((src, _)) => groups
                    .entry((src.clone(), parent))
                    .or_default()
                    .push(name.to_string()),
                None => {
                    rep.missing.push(path.clone());
                    continue;
                }
            }
        }
        todo.push(path.clone());
    }
    let tmp = crate::shoot::data_dir().join("tmp");
    std::fs::create_dir_all(&tmp)?;
    for ((src, dest), names) in groups {
        std::fs::create_dir_all(&dest)?;
        let list = tmp.join(format!("restore-{}.list", std::process::id()));
        std::fs::write(&list, names.join("\n") + "\n")?;
        // --ignore-existing: never overwrite anything already on the card.
        let _ = Command::new(rclone())
            .arg("copy")
            .arg(&src)
            .arg(&dest)
            .arg("--files-from-raw")
            .arg(&list)
            .args(["--ignore-existing", "--no-traverse"])
            .output()?;
        let _ = std::fs::remove_file(&list);
    }
    for path in todo {
        match std::fs::metadata(card.join(&path)) {
            Ok(md) if manifest.get(&path) == Some(&md.len()) => rep.restored += 1,
            Ok(_) => rep.wrong_size.push(path),
            Err(_) => rep.missing.push(path),
        }
    }
    Ok(rep)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn manifest_round_trip() {
        let m: BTreeMap<String, u64> = [
            ("DCIM/100MSDCF/DSC00001.ARW".to_string(), 200_000),
            ("PRIVATE/M4ROOT/STATUS.BIN".to_string(), 12),
        ]
        .into();
        let t = manifest_text(&m);
        assert_eq!(
            t,
            "200000\tDCIM/100MSDCF/DSC00001.ARW\n12\tPRIVATE/M4ROOT/STATUS.BIN\n"
        );
        assert_eq!(parse_manifest(&t), m);
        assert_eq!(
            rel(Path::new("/c"), Path::new("/c/A/b.x")).as_deref(),
            Some("A/b.x")
        );
    }
}
