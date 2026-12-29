// SPDX-License-Identifier: GPL-3.0-or-later
//! Past backups (S13 §3.9-3.11): putting edits and exports beside the RAWs, checking a run again, and restoring
//! one to a folder on this computer. A backup is only ever added to; a restore only reads it.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::{
    dest_key, is_source, join, pick_method, rclone, tempfile_in_data, verify, Dest, Error, Method,
    IS_SOURCE,
};
use crate::card::lsf;
use crate::edit::EditError;
use crate::failpoint;
use crate::index::Index;
use crate::library::{now, EditBackup, FolderId, Library, Progress, Put};
use crate::shoot::{self, copy_verified, hash_file};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// Files per rclone call that copies: progress and cancel come between calls.
const CHUNK: usize = 32;

/// What a backup covers. Videos and rejects are options of the RAW part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BackupParts {
    pub raws: bool,
    pub edits: bool,
    pub exports: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Part {
    Raws,
    Videos,
    Edits,
    Exports,
}

/// `unreachable`: the drive or remote did not answer at the last check, so nothing is known to be wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Verified,
    Incomplete,
    Damaged,
    Unreachable,
}

/// One backup of one trip, as the run log keeps it. Counts are files whose copy verified.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BackupRun {
    pub id: i64,
    pub at: String,
    pub trip: String,
    /// The library folder of a trip without a card (added with "Add folder"); null for an imported one.
    pub folder: Option<PathBuf>,
    /// Where RAWs, videos and edits are; null when the run holds none. `exports_dest` likewise.
    pub dest: Option<Dest>,
    pub exports_dest: Option<Dest>,
    pub parts: BackupParts,
    /// RAW and camera JPEG files.
    pub raws: u64,
    pub videos: u64,
    pub edits: u64,
    pub exports: u64,
    pub bytes: u64,
    /// Files that did not get there (a run again does them).
    pub failed: u64,
    /// Files missing or changed at the last check.
    pub damaged: u64,
    /// When the copies were last read; the oldest time when a backup skipped files verified before.
    pub verified_at: Option<String>,
    pub state: RunState,
    /// Whether the destination folders are there now; null when they are only remotes, which `check` asks.
    pub connected: Option<bool>,
}

impl BackupRun {
    /// What tells one copy from another over all runs: (destination, path, hash).
    fn copy_key(&self, f: &RunFile) -> Option<(String, String, String)> {
        let dest = match f.part {
            Part::Exports => &self.exports_dest,
            _ => &self.dest,
        };
        Some((dest_key(dest.as_ref()?), f.rel.clone(), f.hash.clone()))
    }
    fn with_connected(mut self) -> Self {
        for d in [&self.dest, &self.exports_dest].into_iter().flatten() {
            if let Dest::Local(d) = d {
                self.connected = Some(self.connected != Some(false) && d.is_dir());
            }
        }
        self
    }
}

/// A verified copy in a backup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct RunFile {
    pub part: Part,
    /// Path below the destination, the trip folder included.
    pub rel: String,
    /// BLAKE3.
    pub hash: String,
    pub size: u64,
    /// The photo (BLAKE3 of its RAW) this file belongs to.
    pub photo: Option<String>,
    /// The file on this computer it was copied from.
    pub src: Option<PathBuf>,
    /// What the last check found wrong with the copy; absent: nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad: Option<CopyState>,
}

/// A copy in a backup, as the backup or the last check that could read it left it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CopyState {
    /// It had the hash of the original.
    Matches,
    /// The backup is damaged, but the check that found it did not note which files or how: check it again.
    Unknown,
    /// It is there and is not the same any more, or cannot be read.
    Changed,
    Missing,
}

/// A photo in a backup with its copies: RAW, camera JPEG, edit and exports, as far as the backup holds them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BackupPhoto {
    /// The photo; null for a video, which has a row of its own.
    pub photo: Option<String>,
    /// The file name of its first copy (the RAW, when the backup holds it).
    pub name: String,
    /// The worst state of its copies.
    pub state: CopyState,
    /// How many copies it has in the backup.
    pub files: u64,
    /// The copies that are not `Matches`.
    pub bad: Vec<BadCopy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BadCopy {
    /// Its path in the backup, from the trip's folder on.
    pub path: String,
    pub state: CopyState,
}

impl RunFile {
    fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or(&self.rel)
    }
    fn folder(&self) -> &str {
        self.rel.rsplit_once('/').map_or("", |(d, _)| d)
    }
}

/// `a/b.ext` with 8 characters of `hash` before the extension: where a file goes when its name is taken.
pub(crate) fn hashed_name(rel: &str, hash: &str) -> String {
    let tag = hash.get(..8).unwrap_or(hash);
    let (dir, name) = match rel.rsplit_once('/') {
        Some((d, n)) => (format!("{d}/"), n),
        None => (String::new(), rel),
    };
    match name.rsplit_once('.') {
        Some((stem, ext)) => format!("{dir}{stem}-{tag}.{ext}"),
        None => format!("{dir}{name}-{tag}"),
    }
}

fn fail(file: &str, error: impl std::fmt::Display) -> serde_json::Value {
    serde_json::json!({ "file": file, "error": error.to_string() })
}

/// A folder for files on their way, deleted on drop.
pub(crate) struct Staging(pub PathBuf);
impl Staging {
    pub(crate) fn new() -> Result<Self, Error> {
        let d = tempfile_in_data("stage")?;
        std::fs::create_dir_all(&d)?;
        Ok(Self(d))
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------- edits and exports into a backup ----------

/// What `put_files` did: the verified copies, the failures, and how many bytes were new.
#[derive(Default)]
pub(crate) struct Added {
    pub files: Vec<RunFile>,
    pub failed: Vec<serde_json::Value>,
    pub bytes: u64,
    pub cancelled: bool,
}

/// Copies `items` (`src` set) below `dest`, each checked by hash. A name that holds other content is left alone and
/// the file goes beside it (`hashed_name`): a backup never overwrites.
pub(crate) fn put_files(
    dest: &Dest,
    mut items: Vec<RunFile>,
    tick: &mut dyn FnMut(&RunFile),
    cancel: &AtomicBool,
) -> Result<Added, Error> {
    let mut out = Added::default();
    if items.is_empty() {
        return Ok(out);
    }
    let mut names = HashSet::new();
    for i in &mut items {
        if !names.insert(i.rel.to_lowercase()) {
            i.rel = hashed_name(&i.rel, &i.hash);
        }
    }
    let root = dest.root();
    items.retain(|i| {
        let src = i.src.as_deref();
        let itself = src.is_some_and(|s| is_source(s, &join(&root, &i.rel)));
        if itself {
            out.failed.push(fail(&i.rel, IS_SOURCE));
            tick(i);
        }
        !itself
    });
    let method = match dest {
        Dest::Local(_) => None,
        Dest::Remote(r) => Some(pick_method(r)?),
    };
    for chunk in items.chunks(if method.is_some() { CHUNK } else { 1 }) {
        if cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            break;
        }
        if let Some(method) = method {
            let again: Vec<RunFile> = put_remote(&root, chunk, method, &mut out)?
                .into_iter()
                .map(|f| RunFile {
                    rel: hashed_name(&f.rel, &f.hash),
                    ..f
                })
                .collect();
            // the name was taken by other content, or the upload failed: once more under its own name
            for f in put_remote(&root, &again, method, &mut out)? {
                out.failed
                    .push(fail(&f.rel, "uploaded but not verified by hash"));
            }
        } else {
            for f in chunk {
                match put_local(Path::new(&root), f) {
                    Ok((f, copied)) => {
                        out.bytes += if copied { f.size } else { 0 };
                        out.files.push(f);
                    }
                    Err(e) => out.failed.push(fail(&f.rel, e)),
                }
            }
        }
        chunk.iter().for_each(&mut *tick);
    }
    Ok(out)
}

fn put_local(root: &Path, f: &RunFile) -> Result<(RunFile, bool), Error> {
    let src = f.src.as_deref().ok_or("no source file")?;
    for rel in [f.rel.clone(), hashed_name(&f.rel, &f.hash)] {
        let dst = root.join(&rel);
        let done = RunFile { rel, ..f.clone() };
        if dst.exists() {
            if hash_file(&dst)? == f.hash {
                return Ok((done, false));
            }
            continue;
        }
        if let Some(d) = dst.parent() {
            std::fs::create_dir_all(d)?;
        }
        if copy_verified(src, &dst)?.0 != f.hash {
            std::fs::remove_file(&dst)?; // written just now, from a file that changed meanwhile
            return Err("the file changed during the backup".into());
        }
        return Ok((done, true));
    }
    Err("another file has this name in the backup".into())
}

/// Uploads `items` of one chunk and returns those that did not verify at their path.
fn put_remote(
    root: &str,
    items: &[RunFile],
    method: Method,
    out: &mut Added,
) -> Result<Vec<RunFile>, Error> {
    let mut left = Vec::new();
    if items.is_empty() {
        return Ok(left);
    }
    let stage = Staging::new()?;
    let mut staged: Vec<&RunFile> = Vec::new();
    for f in items {
        let put = || -> Result<(), Error> {
            let dst = stage.0.join(&f.rel);
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d)?;
            }
            let src = f.src.as_deref().ok_or("no source file")?;
            match copy_verified(src, &dst)?.0 == f.hash {
                true => Ok(()),
                false => Err("the file changed during the backup".into()),
            }
        };
        match put() {
            Ok(()) => staged.push(f),
            Err(e) => out.failed.push(fail(&f.rel, e)),
        }
    }
    let rels: Vec<String> = staged.iter().map(|f| f.rel.clone()).collect();
    // A failure shows below: only what verifies counts.
    copy_listed(
        &stage.0.to_string_lossy(),
        root,
        &rels,
        &["--ignore-existing"],
    )?;
    let ok: HashSet<String> = verify(&stage.0, root, &rels, method)?.into_iter().collect();
    for f in staged {
        if ok.contains(&f.rel) {
            out.bytes += f.size;
            out.files.push(f.clone());
        } else {
            left.push(f.clone());
        }
    }
    Ok(left)
}

/// `rclone copy` of the files `rels` from one root to another; rclone's last line when it failed.
pub(super) fn copy_listed(
    from: &str,
    to: &str,
    rels: &[String],
    more: &[&str],
) -> Result<Option<String>, Error> {
    if rels.is_empty() {
        return Ok(None);
    }
    let list = tempfile_in_data("copy")?.with_extension("list");
    std::fs::write(&list, rels.join("\n") + "\n")?;
    let o = Command::new(rclone())
        .args(["copy", from, to, "--no-traverse"])
        .args(more)
        .arg("--files-from-raw")
        .arg(&list)
        .output();
    let _ = std::fs::remove_file(&list);
    let o = o?;
    let log = String::from_utf8_lossy(&o.stderr);
    Ok((!o.status.success()).then(|| log.lines().last().unwrap_or("rclone failed").to_string()))
}

// ---------- the run log ----------

/// Every past backup, newest first.
pub fn runs(lib: &Library) -> Result<Vec<BackupRun>, Error> {
    let runs = lib.runs()?;
    Ok(runs.into_iter().map(BackupRun::with_connected).collect())
}

/// The photos of the backup `run` with the state of their copies, in the order they were backed up. Reads the run log
/// only: what `check` found last, or the backup itself, which verified each copy (`BackupRun::verified_at` says when).
pub fn photos(lib: &Library, run: i64) -> Result<Vec<BackupPhoto>, Error> {
    let (run, files) = lib.run(run)?;
    // The notes do not explain the count: a rawflow that kept only the count checked it.
    let with_note = files.iter().filter(|f| f.bad.is_some()).count() as u64;
    let unnoted = run.state == RunState::Damaged && with_note < run.damaged;
    let mut out: Vec<BackupPhoto> = Vec::new();
    let mut rows: HashMap<String, usize> = HashMap::new();
    for f in files {
        let fallback = match unnoted {
            true => CopyState::Unknown,
            false => CopyState::Matches,
        };
        let state = f.bad.unwrap_or(fallback);
        let i = *rows
            .entry(f.photo.clone().unwrap_or_else(|| f.rel.clone()))
            .or_insert(out.len());
        if i == out.len() {
            out.push(BackupPhoto {
                photo: f.photo.clone(),
                name: f.name().to_string(),
                state,
                files: 0,
                bad: Vec::new(),
            });
        }
        if let Some(row) = out.get_mut(i) {
            row.files += 1;
            row.state = row.state.max(state);
            if state != CopyState::Matches {
                row.bad.push(BadCopy { path: f.rel, state });
            }
        }
    }
    Ok(out)
}

/// Whether the destination answers now. A remote without the folder still answers.
fn reachable(dest: &Dest) -> bool {
    match dest {
        Dest::Local(d) => d.is_dir(),
        Dest::Remote(r) => Command::new(rclone())
            .args(["lsf", "--max-depth", "1", "--contimeout", "10s"])
            .args(["--retries", "1", "--low-level-retries", "1", r])
            .output()
            // 3 = directory not found: the remote answered
            .is_ok_and(|o| o.status.success() || o.status.code() == Some(3)),
    }
}

/// Reads every file of the runs `ids` (empty = all) again and compares hashes, then records the outcome. A
/// destination that does not answer gives `unreachable` and keeps the last verified time. A RAW found damaged is no
/// longer counted as backed up, so the next backup copies it again and the card cannot be freed on its account. Other
/// runs that list a damaged copy become damaged too, and a run stays damaged while its destination does not answer.
pub fn check(
    lib: &Library,
    ids: &[i64],
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Vec<BackupRun>, Error> {
    let ids: Vec<i64> = match ids {
        [] => lib.runs()?.iter().map(|r| r.id).collect(),
        ids => ids.to_vec(),
    };
    let work = ids
        .iter()
        .map(|id| lib.run(*id))
        .collect::<Result<Vec<_>, _>>()?;
    let report = || -> Result<Vec<BackupRun>, Error> {
        let mut all = runs(lib)?;
        all.retain(|r| ids.contains(&r.id));
        Ok(all)
    };
    let total = work.iter().map(|(_, f)| f.len() as u64).sum();
    let mut done = 0;
    let mut tick = |f: &RunFile| {
        done += 1;
        progress(Progress {
            done,
            total,
            current: Some(PathBuf::from(&f.rel)),
        });
    };
    let mut answers: HashMap<String, bool> = HashMap::new();
    // Runs of one trip share most files: each copy is read once. (destination, path, hash) → what is wrong with it.
    let mut read: HashMap<(String, String, String), Option<CopyState>> = HashMap::new();
    let all = lib.runs_with_files()?;
    let mut checked = HashSet::new();
    for (run, files) in &work {
        let (exports, rest): (Vec<&RunFile>, Vec<&RunFile>) =
            files.iter().partition(|f| f.part == Part::Exports);
        let mut damaged = 0;
        let mut away = false;
        for (dest, files) in [(&run.dest, rest), (&run.exports_dest, exports)] {
            let Some(dest) = dest.as_ref().filter(|_| !files.is_empty()) else {
                continue;
            };
            let key = dest_key(dest);
            let at = |f: &RunFile| (key.clone(), f.rel.clone(), f.hash.clone());
            let up = *answers
                .entry(key.clone())
                .or_insert_with(|| reachable(dest));
            if !up {
                away = true;
                files.into_iter().for_each(&mut tick);
                continue;
            }
            let (known, new): (Vec<&RunFile>, Vec<&RunFile>) =
                files.iter().partition(|f| read.contains_key(&at(f)));
            known.into_iter().for_each(&mut tick);
            let Some(ok) = verified_now(dest, &new, &mut tick, cancel)? else {
                return report(); // cancelled: this run keeps its last state
            };
            // a drive pulled out half-way is not damage
            if ok.len() < new.len() && !reachable(dest) {
                answers.insert(key.clone(), false);
                away = true;
                continue;
            }
            let ok: HashSet<_> = ok.into_iter().map(at).collect();
            let bad: Vec<&RunFile> = new
                .iter()
                .filter(|f| !ok.contains(&at(f)))
                .copied()
                .collect();
            read.extend(ok.into_iter().map(|k| (k, None)));
            // only a label: a listing that fails must not keep the damage itself from being recorded
            let why =
                whats_wrong(dest, &bad).unwrap_or_else(|_| vec![CopyState::Unknown; bad.len()]);
            for (f, why) in bad.iter().zip(why) {
                read.insert(at(f), Some(why));
            }
            for f in files {
                if read.get(&at(f)) != Some(&None) {
                    damaged += 1;
                    if matches!(f.part, Part::Raws | Part::Videos) {
                        unverify(&run.trip, dest, f)?;
                    }
                }
            }
        }
        checked.insert(run.id);
        // read again: an earlier run of this check may have marked it
        let before = lib.run(run.id)?.0;
        if away && before.state == RunState::Damaged {
            damaged = damaged.max(before.damaged);
        }
        let state = match (damaged, away, run.failed) {
            (1.., ..) => RunState::Damaged,
            (_, true, _) => RunState::Unreachable,
            (.., 0) => RunState::Verified,
            _ => RunState::Incomplete,
        };
        let at = matches!(state, RunState::Verified | RunState::Incomplete).then(now);
        lib.set_run_state(
            run.id,
            state,
            damaged,
            at.as_deref(),
            noted(run, files, &read),
        )?;
        if damaged == 0 {
            continue;
        }
        for (other, files) in all.iter().filter(|(r, _)| !checked.contains(&r.id)) {
            let bad = |f: &&RunFile| {
                let key = other.copy_key(f);
                key.is_some_and(|k| matches!(read.get(&k), Some(Some(_))))
            };
            let n = files.iter().filter(bad).count() as u64;
            if n > 0 {
                let n = n.max(other.damaged);
                let files = noted(other, files, &read);
                lib.set_run_state(other.id, RunState::Damaged, n, None, files)?;
            }
        }
    }
    report()
}

/// The files of `run` with what a check read of them; a copy it did not read keeps its earlier note.
fn noted(
    run: &BackupRun,
    files: &[RunFile],
    read: &HashMap<(String, String, String), Option<CopyState>>,
) -> Vec<RunFile> {
    let now = |f: &RunFile| read.get(&run.copy_key(f)?).copied();
    files
        .iter()
        .map(|f| RunFile {
            bad: now(f).unwrap_or(f.bad),
            ..f.clone()
        })
        .collect()
}

/// Of copies at `dest` that did not verify, which are gone and which are not the same.
fn whats_wrong(dest: &Dest, files: &[&RunFile]) -> Result<Vec<CopyState>, Error> {
    let mut folders: HashMap<&str, BTreeSet<String>> = HashMap::new();
    let mut out = Vec::new();
    for f in files {
        let there = match dest {
            Dest::Local(d) => std::fs::symlink_metadata(d.join(&f.rel)).is_ok(),
            Dest::Remote(r) => {
                let names = match folders.entry(f.folder()) {
                    Entry::Occupied(e) => e.into_mut(),
                    Entry::Vacant(e) => e.insert(lsf(&join(r, f.folder()), false)?),
                };
                names.contains(f.name())
            }
        };
        out.push(match there {
            true => CopyState::Changed,
            false => CopyState::Missing,
        });
    }
    Ok(out)
}

/// The index row of a damaged copy goes back to unverified.
fn unverify(trip: &str, dest: &Dest, f: &RunFile) -> Result<(), Error> {
    let path = shoot::index_path(trip);
    if !path.exists() {
        return Ok(());
    }
    let ix = Index::open(&path)?;
    let (key, at) = (dest_key(dest), join(&dest.root(), &f.rel));
    for b in ix.backups()? {
        if b.remote == key && b.remote_path == at {
            ix.set_backup(&b.card_path, &key, &at, "unverified", None)?;
        }
    }
    Ok(())
}

/// The `files` whose copy at `dest` still has the recorded hash; None when cancelled.
fn verified_now<'a>(
    dest: &Dest,
    files: &[&'a RunFile],
    tick: &mut dyn FnMut(&RunFile),
    cancel: &AtomicBool,
) -> Result<Option<Vec<&'a RunFile>>, Error> {
    let stop = || cancel.load(Ordering::Relaxed);
    let mut ok = Vec::new();
    let root = match dest {
        Dest::Local(d) => {
            for f in files {
                if stop() {
                    return Ok(None);
                }
                if hash_file(&d.join(&f.rel)).is_ok_and(|h| h == f.hash) {
                    ok.push(*f);
                }
                tick(f);
            }
            return Ok(Some(ok));
        }
        Dest::Remote(r) => r,
    };
    // The file it was copied from is still here unchanged: rclone compares the two without a download.
    let mut groups: BTreeMap<(&Path, &str), Vec<&'a RunFile>> = BTreeMap::new();
    let mut fetch = Vec::new();
    for f in files {
        if stop() {
            return Ok(None);
        }
        let here = f
            .src
            .as_deref()
            .filter(|s| s.ends_with(f.name()) && hash_file(s).is_ok_and(|h| h == f.hash));
        match here.and_then(Path::parent) {
            Some(dir) => groups.entry((dir, f.folder())).or_default().push(f),
            None => fetch.push(*f),
        }
    }
    if !groups.is_empty() {
        let method = pick_method(root)?;
        for ((dir, folder), fs) in groups {
            if stop() {
                return Ok(None);
            }
            let names: Vec<String> = fs.iter().map(|f| f.name().to_string()).collect();
            let good: HashSet<String> = verify(dir, &join(root, folder), &names, method)?
                .into_iter()
                .collect();
            for f in fs {
                if good.contains(f.name()) {
                    ok.push(f);
                }
                tick(f);
            }
        }
    }
    for chunk in fetch.chunks(CHUNK) {
        if stop() {
            return Ok(None);
        }
        let stage = Staging::new()?;
        let rels: Vec<String> = chunk.iter().map(|f| f.rel.clone()).collect();
        copy_listed(root, &stage.0.to_string_lossy(), &rels, &[])?;
        for f in chunk {
            if hash_file(&stage.0.join(&f.rel)).is_ok_and(|h| h == f.hash) {
                ok.push(*f);
            }
            tick(f);
        }
    }
    Ok(Some(ok))
}

// ---------- restore ----------

/// What `restore_apply` would copy where. Nothing was copied to make it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RestorePlan {
    pub id: String,
    pub run: i64,
    pub trip: String,
    /// The chosen folder: photos go to `dir` in it, exports to `exports_dir`.
    pub target: PathBuf,
    pub dir: PathBuf,
    pub exports_dir: PathBuf,
    pub raws: u64,
    pub videos: u64,
    pub edits: u64,
    pub exports: u64,
    pub bytes: u64,
    /// Files with this name and size are there already; `restore_apply` compares their content.
    pub already_there: u64,
    /// Photos in the library with an edit of their own, which they keep.
    pub edits_kept: u64,
}

/// What a restore did. After a failure or a cancel, the same plan applied again does the rest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RestoreReport {
    pub plan: String,
    pub trip: String,
    pub dir: PathBuf,
    pub exports_dir: PathBuf,
    pub copied: u64,
    pub already_there: u64,
    pub bytes: u64,
    pub failed: Vec<RestoreFailure>,
    /// The library folder that shows the restored photos.
    pub folder: Option<FolderId>,
    pub edits_applied: u64,
    pub edits_kept: u64,
    /// Edits of photos that are neither in this backup nor in the library, such as rejects: not used.
    pub edits_no_photo: u64,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RestoreFailure {
    pub file: String,
    pub error: String,
}

/// The plan as saved in `plans/<id>.restore.json`.
#[derive(Serialize, Deserialize)]
struct Saved {
    schema: u32,
    plan: RestorePlan,
    dest: Option<Dest>,
    exports_dest: Option<Dest>,
    files: Vec<ToRestore>,
}

/// One file to restore and its place below the target.
#[derive(Serialize, Deserialize)]
struct ToRestore {
    to: PathBuf,
    file: RunFile,
}

impl Saved {
    fn id(&self) -> Result<String, Error> {
        let mut plan = self.plan.clone();
        plan.id.clear();
        let what = (plan, &self.dest, &self.exports_dest, &self.files);
        let h = blake3::hash(serde_json::to_string(&what)?.as_bytes());
        Ok(h.to_hex().chars().take(16).collect())
    }

    /// Every path stays below the backup or the target, whatever the run log or the plan file says.
    fn check_paths(&self) -> Result<(), Error> {
        let plain = |p: &Path| {
            p.file_name().is_some() && p.components().all(|c| matches!(c, Component::Normal(_)))
        };
        let (p, trip) = (&self.plan, Path::new(&self.plan.trip));
        let ok = plain(trip)
            && trip.components().count() == 1
            && p.dir == p.target.join(trip)
            && p.exports_dir == p.target.join("Exports").join(trip)
            && self
                .files
                .iter()
                .all(|f| plain(&f.to) && plain(Path::new(&f.file.rel)));
        match ok {
            true => Ok(()),
            false => Err("this backup's file list has a path outside its folder".into()),
        }
    }
}

fn saved_path(id: &str) -> PathBuf {
    crate::freecard::plans_dir().join(format!("{id}.restore.json"))
}

/// `p` with its existing part resolved.
fn resolved(p: &Path) -> PathBuf {
    match (std::fs::canonicalize(p), p.parent(), p.file_name()) {
        (Ok(c), ..) => c,
        (_, Some(up), Some(name)) => resolved(up).join(name),
        _ => p.to_path_buf(),
    }
}

/// Lists what restoring `run` into `target` would do, and saves it under `plans/` for `restore_apply`. RAWs go to
/// `<target>/<trip>/`, exports to `<target>/Exports/<trip>/`.
pub fn restore_plan(lib: &Library, run: i64, target: &Path) -> Result<RestorePlan, Error> {
    if !target.is_absolute() || target.components().any(|c| c == Component::ParentDir) {
        return Err("choose a folder by its full path".into());
    }
    let (r, files) = lib.run(run)?;
    if files.is_empty() {
        return Err("this backup holds no files".into());
    }
    let (dir, exports_dir) = (target.join(&r.trip), target.join("Exports").join(&r.trip));
    for d in [&r.dest, &r.exports_dest].into_iter().flatten() {
        let Dest::Local(root) = d else { continue };
        if !root.is_dir() {
            return Err(format!(
                "the backup folder {} is not there; connect its drive",
                root.display()
            )
            .into());
        }
        let root = resolved(root);
        let into = |d: &Path| root.starts_with(resolved(d));
        if resolved(target).starts_with(&root) || into(&dir) || into(&exports_dir) {
            return Err("choose a folder outside the backup".into());
        }
    }
    let n = |p: Part| files.iter().filter(|f| f.part == p).count() as u64;
    let mut plan = RestorePlan {
        id: String::new(),
        run,
        trip: r.trip.clone(),
        target: target.to_path_buf(),
        dir,
        exports_dir,
        raws: n(Part::Raws),
        videos: n(Part::Videos),
        edits: n(Part::Edits),
        exports: n(Part::Exports),
        bytes: files.iter().map(|f| f.size).sum(),
        already_there: 0,
        edits_kept: 0,
    };
    let edits = files.iter().filter(|f| f.part == Part::Edits);
    for h in edits.filter_map(|f| f.photo.as_deref()) {
        plan.edits_kept += u64::from(lib.has_edit(h)?);
    }
    let trip = Path::new(&r.trip);
    let files: Vec<ToRestore> = files
        .into_iter()
        .map(|file| ToRestore {
            to: match file.part {
                Part::Raws => trip.join(file.name()),
                Part::Videos => trip.join("videos").join(file.name()),
                Part::Edits => trip.join("edits").join(file.name()),
                Part::Exports => Path::new("Exports").join(trip).join(file.name()),
            },
            file,
        })
        .collect();
    let there = |c: &&ToRestore| {
        let m = target.join(&c.to).metadata();
        m.is_ok_and(|m| m.len() == c.file.size)
    };
    plan.already_there = files.iter().filter(there).count() as u64;
    let mut saved = Saved {
        schema: 1,
        plan,
        dest: r.dest,
        exports_dest: r.exports_dest,
        files,
    };
    saved.check_paths()?;
    saved.plan.id = saved.id()?;
    std::fs::create_dir_all(crate::freecard::plans_dir())?;
    std::fs::write(
        saved_path(&saved.plan.id),
        serde_json::to_string_pretty(&saved)?,
    )?;
    Ok(saved.plan)
}

fn load_restore(id: &str) -> Result<Saved, Error> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("bad plan id {id}").into());
    }
    let p = saved_path(id);
    let s: Saved = serde_json::from_str(
        &std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?,
    )?;
    if s.plan.id != id || s.id()? != id {
        return Err("plan file was changed after it was written".into());
    }
    s.check_paths()?;
    Ok(s)
}

const TAKEN: &str = "another file with this name is there; it was left alone";

/// Copies the plan's files out of the backup, each checked by hash, adds the photo folder to the library and puts
/// the backed-up edits on photos that have none. Never overwrites a file or an edit. A failure is reported per file
/// and leaves what was copied.
pub fn restore_apply(
    lib: &Library,
    id: &str,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<RestoreReport, Error> {
    let s = load_restore(id)?;
    let target = &s.plan.target;
    let mut rep = RestoreReport {
        plan: s.plan.id.clone(),
        trip: s.plan.trip.clone(),
        dir: s.plan.dir.clone(),
        exports_dir: s.plan.exports_dir.clone(),
        copied: 0,
        already_there: 0,
        bytes: 0,
        failed: Vec::new(),
        folder: None,
        edits_applied: 0,
        edits_kept: 0,
        edits_no_photo: 0,
        cancelled: false,
    };
    let failure = |c: &ToRestore, e: Error| RestoreFailure {
        file: c.to.display().to_string(),
        error: e.to_string(),
    };
    let mut done = 0u64;
    let total = s.files.len() as u64;
    let mut here: Vec<&ToRestore> = Vec::new();
    let (exports, rest): (Vec<&ToRestore>, Vec<&ToRestore>) =
        s.files.iter().partition(|c| c.file.part == Part::Exports);
    let chunks = rest
        .chunks(CHUNK)
        .map(|c| (&s.dest, c))
        .chain(exports.chunks(CHUNK).map(|c| (&s.exports_dest, c)));
    for (dest, chunk) in chunks {
        if cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            break;
        }
        let dest = dest.as_ref().ok_or("this backup has no destination")?;
        let mut need = Vec::new();
        for c in chunk.iter().copied() {
            let to = target.join(&c.to);
            if !to.exists() {
                need.push(c);
            } else if hash_file(&to).is_ok_and(|h| h == c.file.hash) {
                rep.already_there += 1;
                here.push(c);
            } else {
                rep.failed.push(failure(c, TAKEN.into()));
            }
        }
        // On the target's volume, so the last step is a rename.
        let stage = Staging(target.join(format!(".rawflow-restore-{id}")));
        let mut why = None;
        if let (Dest::Remote(root), false) = (dest, need.is_empty()) {
            std::fs::create_dir_all(&stage.0)?;
            let rels: Vec<String> = need.iter().map(|c| c.file.rel.clone()).collect();
            why = copy_listed(root, &stage.0.to_string_lossy(), &rels, &[])?;
        }
        for c in need {
            let (to, got) = (target.join(&c.to), stage.0.join(&c.file.rel));
            let put = || -> Result<(), Error> {
                for d in [&to, &got].into_iter().filter_map(|p| p.parent()) {
                    std::fs::create_dir_all(d)?;
                }
                if let Dest::Local(root) = dest {
                    copy_verified(&root.join(&c.file.rel), &got)?;
                }
                if !got.exists() {
                    return Err(why.clone().unwrap_or("not in the backup".into()).into());
                }
                if hash_file(&got)? != c.file.hash {
                    return Err("the copy in the backup is damaged".into());
                }
                if to.exists() {
                    return Err(TAKEN.into());
                }
                Ok(std::fs::rename(&got, &to)?)
            };
            match put() {
                Ok(()) => {
                    rep.copied += 1;
                    rep.bytes += c.file.size;
                    here.push(c);
                }
                Err(e) => rep.failed.push(failure(c, e)),
            }
            failpoint!("backup.restore.mid", "failpoint backup.restore.mid");
        }
        done += chunk.len() as u64;
        progress(Progress {
            done,
            total,
            current: chunk.last().map(|c| target.join(&c.to)),
        });
    }
    let part = |p: Part| here.iter().copied().filter(move |c| c.file.part == p);
    if part(Part::Raws).next().is_some() {
        match crate::trips::add_and_scan(lib, &s.plan.dir) {
            Ok(id) => rep.folder = Some(id),
            Err(e) => rep.failed.push(RestoreFailure {
                file: s.plan.dir.display().to_string(),
                error: e.to_string(),
            }),
        }
    }
    let raws: HashMap<&str, &ToRestore> = part(Part::Raws)
        .map(|c| (c.file.hash.as_str(), c))
        .collect();
    for c in part(Part::Edits) {
        let put = || -> Result<Put, Error> {
            // the library knows a photo once it is hashed
            let raw = c.file.photo.as_deref().and_then(|h| raws.get(h));
            if let Some(raw) = raw {
                lib.ensure_hashed(&target.join(&raw.to))?;
            }
            let text = std::fs::read_to_string(target.join(&c.to))?;
            match lib.restore_edit(&serde_json::from_str::<EditBackup>(&text)?) {
                // a reject's RAW is left out of a backup by default
                Err(EditError::PhotoUnknown { .. }) if raw.is_none() => Ok(Put::NoPhoto),
                put => Ok(put?),
            }
        };
        match put() {
            Ok(Put::Applied) => rep.edits_applied += 1,
            Ok(Put::Kept) => rep.edits_kept += 1,
            Ok(Put::NoPhoto) => rep.edits_no_photo += 1,
            Ok(Put::Nothing) => {}
            Err(e) => rep.failed.push(failure(c, e)),
        }
    }
    Ok(rep)
}
