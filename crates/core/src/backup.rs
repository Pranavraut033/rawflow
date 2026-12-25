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
use crate::library::{Flag, Library, Progress};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

mod runs;
pub use runs::*;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// `RAWFLOW_RCLONE` (a bundled copy later; a wrapper in tests), else `rclone` on PATH, else Homebrew's: an app
/// opened from Finder gets a PATH without /opt/homebrew/bin.
pub fn rclone() -> String {
    std::env::var("RAWFLOW_RCLONE").unwrap_or_else(|_| {
        find_rclone(
            std::env::var_os("PATH"),
            &["/opt/homebrew/bin/rclone", "/usr/local/bin/rclone"],
        )
        .unwrap_or_else(|| "rclone".into())
    })
}

/// The first `rclone` file in `path`'s folders, then in `fallbacks`.
fn find_rclone(path: Option<std::ffi::OsString>, fallbacks: &[&str]) -> Option<String> {
    path.iter()
        .flat_map(std::env::split_paths)
        .map(|d| d.join("rclone"))
        .chain(fallbacks.iter().map(PathBuf::from))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The photo's own file, whatever its format. Stored as `arw` in saved plans: never rename it.
    Arw,
    /// A RAW's camera JPEG.
    Jpg,
    Video,
}

/// One file on the card that rawflow knows, and where a verified local copy of it lives.
#[derive(Debug, Clone, Serialize)]
pub struct CardFile {
    pub card_path: String,
    /// File name in a backup: the card's, or the trip's when the photo got another one because its name was taken.
    /// A video whose name is taken in the backup is stored there as `hashed_name`; its row says where.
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
    card_files_by(ix, |blake3, cull| is_reject(lib, blake3, cull))
}

/// `card_files`, with `reject` deciding from a photo's BLAKE3 and its v1 `cull`.
pub(crate) fn card_files_by(
    ix: &Index,
    reject: impl Fn(&str, &str) -> Result<bool, Error>,
) -> Result<Vec<CardFile>, Error> {
    let mut out = Vec::new();
    for p in ix.all()? {
        let reject = reject(&p.blake3, &p.cull)?;
        let name = |src: &str, local: &Path| {
            let card = Path::new(src);
            let same = card.file_stem() == local.file_stem();
            let named = if same { card } else { local };
            named
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        out.push(CardFile {
            name: name(&p.src_path, Path::new(&p.cache_path)),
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
                name: name(src, &p.jpg_path()),
                card_path: src.clone(),
                local: p.jpg_path(),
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
    Ok(features(remote)?.0)
}

/// The remote's hash types, and whether it is a crypt remote.
fn features(remote: &str) -> Result<(Vec<String>, bool), Error> {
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
    let hashes = v
        .get("Hashes")
        .and_then(|h| h.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|h| h.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let crypt = v
        .get("String")
        .and_then(|s| s.as_str())
        .is_some_and(|s| s.starts_with("Encrypted drive"));
    Ok((hashes, crypt))
}

/// A remote that is neither (Google Photos, iCloud through rclone, Mega) cannot prove a copy: refused before
/// anything is uploaded.
pub fn pick_method(remote: &str) -> Result<Method, Error> {
    match features(remote)? {
        (h, _) if !h.is_empty() => Ok(Method::Check),
        (_, true) => Ok(Method::Cryptcheck),
        _ => Err(format!(
            "{remote} gives no hashes, so a copy there cannot be checked. Choose another place for backups."
        )
        .into()),
    }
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

pub(crate) fn tempfile_in_data(tag: &str) -> Result<PathBuf, Error> {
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
    /// Stopped early on request; a re-run does only the rest.
    pub cancelled: bool,
    /// Edit files and exported files now at their destination, hash-checked (S13 §3.9).
    pub edits: u64,
    pub exports: u64,
    /// The `backup_runs` rows this backup wrote, one per trip.
    pub runs: Vec<i64>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Opts {
    pub rejects: bool,
    pub videos: bool,
}

/// Where a backup goes: an rclone remote (or any path rclone accepts) or a local folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "CardDest"))]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(rename = "CardDest")
)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Dest {
    Local(PathBuf),
    Remote(String),
}

impl Dest {
    /// The destination's root in rclone syntax (a folder path is a valid one).
    pub(crate) fn root(&self) -> String {
        match self {
            Dest::Remote(r) => r.clone(),
            Dest::Local(d) => d.display().to_string(),
        }
    }
}

/// One file a backup would cover. `sub` is "", "rejects" or "videos".
#[derive(Debug, Clone, Serialize)]
pub struct PlanEntry {
    pub name: String,
    pub size: u64,
    pub sub: String,
}

/// What a backup would do now. Nothing was written or uploaded to make it.
#[derive(Debug, Default, Serialize)]
pub struct BackupPlan {
    pub dest: String,
    /// Files the options select (`files.len()`), and their bytes.
    pub selected: u64,
    pub bytes: u64,
    pub rejects_left_out: u64,
    pub videos_left_out: u64,
    /// Of `selected`, already verified at this destination.
    pub already_verified: u64,
    pub files: Vec<PlanEntry>,
    /// Photos whose edit would be backed up; exported files, their bytes and where they would go (S13 §3.9).
    pub edits: u64,
    pub exports: u64,
    pub exports_bytes: u64,
    pub exports_dest: Option<String>,
}

/// Card paths already verified on `remote` (the rclone done-set; local uses a key `local:<dir>`).
pub(crate) fn verified_on(ix: &Index, remote: &str) -> Result<HashSet<String>, Error> {
    Ok(ix
        .backups()?
        .into_iter()
        .filter(|b| b.remote == remote && b.state == "verified")
        .map(|b| b.card_path)
        .collect())
}

/// `dst` (a path, or an rclone remote, which never matches) is the file `src` itself: no second copy.
pub(crate) fn is_source(src: &Path, dst: &str) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    real(Path::new(dst)).is_some_and(|d| real(src) == Some(d))
}
pub(crate) const IS_SOURCE: &str =
    "this folder holds the original itself, not a copy; choose another folder";
const TAKEN: &str =
    "the backup has another file with this name, which was not replaced; choose another folder";

/// Local copy at `dst` exists and hashes to `want`.
fn local_has(dst: &Path, want: &str) -> bool {
    dst.exists() && crate::shoot::hash_file(dst).ok().as_deref() == Some(want)
}

/// Key the index files a destination's verified rows under.
pub(crate) fn dest_key(dest: &Dest) -> String {
    match dest {
        Dest::Remote(r) => r.clone(),
        Dest::Local(d) => format!("local:{}", d.display()),
    }
}

/// A selection preview: which files `run` would cover and which the index already has verified
/// at `dest`. Read-only and quick: no hashing, no index write, no copy, no rclone call. So a
/// missing or changed cache copy, an unreachable folder or a missing rclone shows only at `run`.
pub fn plan(ix: &Index, shoot: &str, dest: &Dest, o: &Opts) -> Result<BackupPlan, Error> {
    let files = card_files(ix)?;
    let done = verified_on(ix, &dest_key(dest))?;
    let root = match dest {
        Dest::Remote(r) => join(r, shoot),
        Dest::Local(d) => d.join(shoot).display().to_string(),
    };
    let mut p = BackupPlan {
        dest: root,
        rejects_left_out: files
            .iter()
            .filter(|f| f.kind != Kind::Video && f.reject && !o.rejects)
            .count() as u64,
        videos_left_out: files
            .iter()
            .filter(|f| f.kind == Kind::Video && !o.videos)
            .count() as u64,
        ..Default::default()
    };
    for (sub, f) in selection(&files, o) {
        p.selected += 1;
        p.bytes += f.size;
        if done.contains(&f.card_path) {
            p.already_verified += 1;
        }
        p.files.push(PlanEntry {
            name: f.name.clone(),
            size: f.size,
            sub: sub.into(),
        });
    }
    Ok(p)
}

/// Back up to `dest`; progress per verified file, cancel checked between files (between
/// rclone batches for a remote). Cancelled → `Ok` with `cancelled: true`; a re-run does the rest.
pub fn run(
    ix: &Index,
    shoot: &str,
    dest: &Dest,
    o: &Opts,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Report, Error> {
    match dest {
        Dest::Remote(r) => backup_rclone_with(ix, shoot, r, o, progress, cancel),
        Dest::Local(d) => {
            let mut rep = backup_local_with(ix, shoot, d, o, progress, cancel)?;
            if !rep.cancelled {
                rep.layout = crate::card::backup_layout(ix, shoot, dest, None)?;
                if let Some(l) = &rep.layout {
                    rep.failed.extend(l.failed.iter().cloned());
                }
            }
            Ok(rep)
        }
    }
}

/// Which files go where: (sub-folder, file) for this run.
pub(crate) fn selection<'a>(files: &'a [CardFile], o: &Opts) -> Vec<(&'static str, &'a CardFile)> {
    files
        .iter()
        .filter_map(|f| match f.kind {
            Kind::Video => o.videos.then_some(("videos", f)),
            _ if f.reject => o.rejects.then_some(("rejects", f)),
            _ => Some(("", f)),
        })
        .collect()
}

/// Make sure the copy we upload is the photo we imported (BLAKE3), and note a video's hash once. Returns the hash.
fn check_local(ix: &Index, f: &CardFile) -> Result<String, String> {
    let h = crate::shoot::hash_file(&f.local).map_err(|e| format!("{}: {e}", f.local.display()))?;
    match &f.blake3 {
        Some(want) if *want == h => Ok(h),
        Some(_) => Err(
            "local copy differs from the import hash; re-import the card to refill the cache"
                .into(),
        ),
        None if f.kind == Kind::Video => ix
            .set_video_hash(&f.card_path, &h)
            .map(|()| h)
            .map_err(|e| e.to_string()),
        None => Err("no import hash (re-import the card to record it)".into()),
    }
}

/// Where the index says each card file's copy on `remote` is, verified or not. Only a copy that was put there has a
/// row, so a file at that path with other content is this file's damaged copy and may be replaced.
fn placed_on(ix: &Index, remote: &str) -> Result<HashMap<String, String>, Error> {
    let rows = ix.backups()?.into_iter().filter(|b| b.remote == remote);
    Ok(rows.map(|b| (b.card_path, b.remote_path)).collect())
}

/// A folder in `stage` with a link to `file` under `name`, as an rclone path that follows links only there: rclone
/// copies and compares files of one name.
pub(crate) fn linked(stage: &Path, file: &Path, name: &str) -> Result<PathBuf, Error> {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file as symlink;
    std::fs::create_dir_all(stage)?;
    symlink(std::path::absolute(file)?, stage.join(name))?;
    Ok(format!(":local,copy_links=true:{}", stage.display()).into())
}

/// Uploads videos from the card to `dst`, each under its own name or, when other content has that name there, as
/// `hashed_name`. Nothing there is replaced. Returns each one's path in the backup, `None` when it did not verify.
fn put_videos<'a>(
    dst: &str,
    videos: Vec<(&'a CardFile, String)>,
    method: Method,
    cancel: &AtomicBool,
) -> Result<Vec<(&'a CardFile, Option<String>)>, Error> {
    let mut out = Vec::new();
    let mut left = videos;
    for clash in [false, true] {
        if left.is_empty() || cancel.load(Ordering::Relaxed) {
            break;
        }
        let stage = Staging::new()?;
        let mut src = PathBuf::new();
        let mut later = Vec::new();
        // lower-case name → (name, hash); the same clip in two folders needs one copy
        let mut names: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut now = Vec::new();
        for (f, hash) in left {
            let name = match clash {
                true => hashed_name(&f.name, &hash),
                false => f.name.clone(),
            };
            match names.get(&name.to_lowercase()) {
                Some((n, h)) if *h == hash => now.push((f, hash, n.clone())),
                Some(_) => later.push((f, hash)),
                None => {
                    src = linked(&stage.0, &f.local, &name)?;
                    names.insert(name.to_lowercase(), (name.clone(), hash.clone()));
                    now.push((f, hash, name));
                }
            }
        }
        let names: Vec<String> = names.into_values().map(|(n, _)| n).collect();
        // A failure shows below: only what verifies counts.
        copy_listed(&src.to_string_lossy(), dst, &names, &["--ignore-existing"])?;
        let ok: HashSet<String> = verify(&src, dst, &names, method)?.into_iter().collect();
        for (f, hash, name) in now {
            match ok.contains(&name) {
                true => out.push((f, Some(join(dst, &name)))),
                false => later.push((f, hash)),
            }
        }
        left = later;
    }
    out.extend(left.into_iter().map(|(f, _)| (f, None)));
    Ok(out)
}

/// Upload + verify to an rclone remote. Idempotent: re-runs do only what's left. A file there with other content is
/// never replaced, except the damaged copy of the same photo.
pub fn backup_rclone(ix: &Index, shoot: &str, remote: &str, o: &Opts) -> Result<Report, Error> {
    backup_rclone_with(ix, shoot, remote, o, &|_| {}, &AtomicBool::new(false))
}

/// `backup_rclone` with progress per file worked on and a cancel flag checked before each rclone
/// batch (one per sub-folder and source folder). A running rclone call is not interrupted, so
/// cancel can wait for a whole batch.
pub fn backup_rclone_with(
    ix: &Index,
    shoot: &str,
    remote: &str,
    o: &Opts,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Report, Error> {
    backup_rclone_files(ix, shoot, remote, o, progress, cancel, true)
}

/// `backup_rclone_with`; `layout: false` leaves out the card layout backup, which a backup of
/// several trips runs once per card instead (S13 §3.5).
pub(crate) fn backup_rclone_files(
    ix: &Index,
    shoot: &str,
    remote: &str,
    o: &Opts,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
    layout: bool,
) -> Result<Report, Error> {
    let root = join(remote, shoot);
    let method = pick_method(remote)?;
    let done = verified_on(ix, remote)?;
    let placed = placed_on(ix, remote)?;
    let files = card_files(ix)?;
    let mut rep = Report {
        dest: root.clone(),
        method: Some(method),
        ..Default::default()
    };
    // Progress counts the files this run works on (not the already verified), failures included.
    let sel = selection(&files, o);
    let total = sel
        .iter()
        .filter(|(_, f)| !done.contains(&f.card_path))
        .count() as u64;
    let mut seen = 0u64;
    let mut tick = |f: &CardFile| {
        seen += 1;
        progress(Progress {
            done: seen,
            total,
            current: Some(PathBuf::from(&f.card_path)),
        });
    };
    // (sub, source dir) → names
    let mut groups: BTreeMap<(&str, PathBuf), Vec<&CardFile>> = BTreeMap::new();
    let mut videos = Vec::new();
    for (sub, f) in sel {
        rep.selected += 1;
        if done.contains(&f.card_path) {
            rep.already_verified += 1;
            continue;
        }
        let hash = match check_local(ix, f) {
            Ok(h) => h,
            Err(e) => {
                rep.failed
                    .push(serde_json::json!({ "file": f.card_path, "error": e }));
                tick(f);
                continue;
            }
        };
        let at = join(&join(&root, sub), &f.name);
        if is_source(&f.local, &at) {
            ix.set_backup(&f.card_path, remote, &at, "unverified", None)?;
            rep.failed
                .push(serde_json::json!({ "file": f.card_path, "error": IS_SOURCE }));
            tick(f);
            continue;
        }
        if f.kind == Kind::Video {
            videos.push((f, hash));
            continue;
        }
        let dir = f.local.parent().unwrap_or(Path::new("/")).to_path_buf();
        groups.entry((sub, dir)).or_default().push(f);
    }
    for ((sub, dir), fs) in groups {
        if cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            return Ok(rep); // layout backup waits for the re-run
        }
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
        // Failures here are fine to resume from; verification below decides per file.
        let from = dir.to_string_lossy();
        let mut why = copy_listed(&from, &dst, &names, &["--ignore-existing"])?;
        let mut ok: HashSet<String> = verify(&dir, &dst, &names, method)?.into_iter().collect();
        let damaged: Vec<String> = fs
            .iter()
            .zip(&names)
            .filter(|(f, n)| !ok.contains(*n) && placed.get(&f.card_path) == Some(&join(&dst, n)))
            .map(|(_, n)| n.clone())
            .collect();
        if !damaged.is_empty() {
            why = copy_listed(&from, &dst, &damaged, &[])?.or(why);
            ok.extend(verify(&dir, &dst, &damaged, method)?);
        }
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
                tick(f);
            } else {
                // no row: the file with this name there may be another one, which a later run must not replace
                let why = match &why {
                    Some(e) => format!("upload incomplete: {e}"),
                    None => "not verified by hash; if the backup has another file with this name, it was not replaced"
                        .to_string(),
                };
                rep.failed
                    .push(serde_json::json!({ "file": f.card_path, "error": why }));
                tick(f);
            }
        }
    }
    for (f, at) in put_videos(&join(&root, "videos"), videos, method, cancel)? {
        if let Some(at) = at {
            let by = Some(method_name(method));
            ix.set_backup(&f.card_path, remote, &at, "verified", by)?;
            rep.verified += 1;
            rep.bytes += f.size;
        } else if cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            continue;
        } else {
            let why = "the upload did not verify by hash";
            rep.failed
                .push(serde_json::json!({ "file": f.card_path, "error": why }));
        }
        tick(f);
    }
    if rep.cancelled {
        return Ok(rep);
    }
    // The card's layout, so `card restore` can rebuild it (§3c). Needs the card mounted.
    if !layout {
        return Ok(rep);
    }
    rep.layout = crate::card::backup_layout(ix, shoot, &Dest::Remote(remote.into()), Some(method))?;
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
    backup_local_with(ix, shoot, dir, o, &|_| {}, &AtomicBool::new(false))
}

/// `backup_local` with progress per verified file and a cancel flag checked between files. As on a remote, a file with
/// other content is never replaced, except the damaged copy of the same photo; a video goes beside it (`hashed_name`).
pub fn backup_local_with(
    ix: &Index,
    shoot: &str,
    dir: &Path,
    o: &Opts,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Report, Error> {
    let key = format!("local:{}", dir.display());
    let root = dir.join(shoot);
    let files = card_files(ix)?;
    let (placed, done) = (placed_on(ix, &key)?, verified_on(ix, &key)?);
    let sel = selection(&files, o);
    let total = sel.len() as u64;
    let mut seen = 0u64;
    let mut tick = |f: &CardFile| {
        seen += 1;
        progress(Progress {
            done: seen,
            total,
            current: Some(PathBuf::from(&f.card_path)),
        });
    };
    let mut rep = Report {
        dest: root.display().to_string(),
        ..Default::default()
    };
    for (sub, f) in sel {
        if cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            break;
        }
        rep.selected += 1;
        let mut dst = root.join(sub).join(&f.name);
        let before = placed.get(&f.card_path).map(PathBuf::from);
        // a video has no copy in the trip: with its card out, the verified one here is read instead
        if let (Kind::Video, false, Some(want), Some(p)) =
            (f.kind, f.local.exists(), &f.blake3, &before)
        {
            if done.contains(&f.card_path) && local_has(p, want) {
                rep.already_verified += 1;
                tick(f);
                continue;
            }
        }
        let want = match check_local(ix, f) {
            Ok(h) => h,
            Err(e) => {
                rep.failed
                    .push(serde_json::json!({ "file": f.card_path, "error": e }));
                tick(f);
                continue;
            }
        };
        let at = dst.display().to_string();
        if is_source(&f.local, &at) {
            ix.set_backup(&f.card_path, &key, &at, "unverified", None)?;
            rep.failed
                .push(serde_json::json!({ "file": f.card_path, "error": IS_SOURCE }));
            tick(f);
            continue;
        }
        let have = |p: &Path| crate::shoot::hash_file(p).ok();
        let mut there = local_has(&dst, &want);
        if !there && dst.exists() {
            if f.kind == Kind::Video {
                dst = dst.with_file_name(hashed_name(&f.name, &want));
                there = local_has(&dst, &want);
            }
            if !there && dst.exists() && before.as_ref() != Some(&dst) {
                rep.failed
                    .push(serde_json::json!({ "file": f.card_path, "error": TAKEN }));
                tick(f);
                continue;
            }
        }
        if there {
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
                tick(f);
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
        tick(f);
    }
    Ok(rep)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn rclone_is_found_on_path_then_in_fallbacks() {
        let dir = std::env::temp_dir().join(format!("rawflow-rclone-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("rclone"), "").unwrap();
        let fb = b.join("rclone").to_string_lossy().into_owned();
        let path = std::env::join_paths([&a, &b]).ok();
        assert_eq!(find_rclone(path, &[]), Some(fb.clone()));
        let only_a = std::env::join_paths([&a]).ok();
        assert_eq!(find_rclone(only_a.clone(), &[&fb]), Some(fb));
        assert_eq!(find_rclone(only_a, &["/nonexistent/rclone"]), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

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
