// SPDX-License-Identifier: GPL-3.0-or-later
//! Shoot locations (index, cache, export) and import.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::index::{Index, Photo};
use crate::library::{camera_jpegs, kind_of, FileKind, FileState, FileStep, OnFile, Progress};
use serde::Serialize;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub(crate) fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

// ponytail: macOS paths only; add Linux/Windows dirs when those platforms start.
/// Index dir; override with RAWFLOW_DATA_DIR (tests, exit-check script).
pub fn data_dir() -> PathBuf {
    std::env::var_os("RAWFLOW_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("Library/Application Support/rawflow"))
}
/// Working-copy cache root; override with RAWFLOW_CACHE_DIR.
pub fn cache_dir() -> PathBuf {
    std::env::var_os("RAWFLOW_CACHE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("Library/Caches/rawflow"))
}
/// `<photo root>/Exports/<shoot>`: exports never land inside a trip folder (S13 §2 item 3).
pub fn default_export_dir(shoot: &str) -> PathBuf {
    crate::trips::default_root().join("Exports").join(shoot)
}

pub fn index_path(shoot: &str) -> PathBuf {
    data_dir().join(format!("{shoot}.sqlite"))
}

/// Open an existing shoot's index; with `None`, the most recently modified one.
pub fn open_shoot(shoot: Option<&str>) -> Result<(String, Index), Error> {
    let name = match shoot {
        Some(s) => s.to_string(),
        None => {
            let newest = std::fs::read_dir(data_dir())
                .map_err(|_| "no shoots imported yet")?
                .filter_map(|e| e.ok())
                .filter(|e| e.path().extension().is_some_and(|x| x == "sqlite"))
                .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
                .ok_or("no shoots imported yet")?;
            newest
                .path()
                .file_stem()
                .ok_or("shoot file has no name")?
                .to_string_lossy()
                .into_owned()
        }
    };
    let p = index_path(&name);
    if !p.exists() {
        return Err(format!("no shoot named {name:?}").into());
    }
    let mut ix = Index::open(&p)?;
    ix.set_fingerprints(crate::presets::fingerprints());
    ix.rehash()?; // cheap; makes a PIPELINE_VERSION bump show up as "changed"
    Ok((name, ix))
}

#[derive(Debug, Default, Serialize)]
pub struct ImportReport {
    pub shoot: String,
    pub cache_dir: String,
    pub photos_found: u64,
    pub imported: u64,
    pub already_imported: u64,
    pub jpeg_pairs: u64,
    pub videos: u64,
    pub video_bytes: u64,
    pub bytes_copied: u64,
    /// The trip folder already holds other files under every name this one could get. Not imported.
    pub conflicts: Vec<String>,
    /// Stopped early on request; what was copied stays, a re-run does the rest.
    pub cancelled: bool,
    /// Files whose format rawflow does not import, by lower-case extension ("no extension" without one).
    /// They stay on the card: free-card only ever lists files it knows from an import.
    pub left_out: BTreeMap<String, u64>,
}

pub(crate) const VIDEO_EXT: [&str; 3] = ["mp4", "mts", "mov"];

pub(crate) fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue; // .Spotlight-V100, .Trashes, ._ files
        }
        if e.file_type()?.is_dir() {
            walk(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

pub(crate) fn ext(p: &Path) -> String {
    p.extension()
        .map(|x| x.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Copy `src` to `dst` while hashing, then re-read `dst` and check the hash matches.
/// The source is only ever opened for reading.
pub(crate) fn copy_verified(src: &Path, dst: &Path) -> Result<(String, u64), Error> {
    copy_verified_with(src, dst, &|| {})
}

/// `copy_verified`; `copied` is called when the copy is written and not yet read back.
fn copy_verified_with(src: &Path, dst: &Path, copied: &dyn Fn()) -> Result<(String, u64), Error> {
    let tmp = dst.with_extension("part");
    let mut r = File::open(src)?;
    let mut w = File::create(&tmp)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut n = 0u64;
    loop {
        let k = r.read(&mut buf)?;
        if k == 0 {
            break;
        }
        let chunk = buf
            .get(..k)
            .ok_or("reader returned more bytes than the buffer holds")?;
        h.update(chunk);
        w.write_all(chunk)?;
        n += k as u64;
    }
    w.sync_all()?;
    drop(w);
    copied();
    let want = h.finalize().to_hex().to_string();
    if hash_file(&tmp)? != want {
        std::fs::remove_file(&tmp)?; // our own partial copy, never the source
        return Err(format!("copy of {} did not verify", src.display()).into());
    }
    std::fs::rename(&tmp, dst)?;
    Ok((want, n))
}

/// `dst` is free, or already holds exactly `src` (a copy left by an interrupted run).
fn may_write(src: &Path, dst: &Path) -> Result<bool, Error> {
    if !dst.exists() {
        return Ok(true);
    }
    Ok(src.metadata()?.len() == dst.metadata()?.len() && hash_file(src)? == hash_file(dst)?)
}

/// `copy_verified`, or the hash of the identical file already at `dst` (0 bytes copied).
fn copy_or_adopt(src: &Path, dst: &Path, copied: &dyn Fn()) -> Result<(String, u64), Error> {
    if dst.exists() {
        return Ok((hash_file(dst)?, 0));
    }
    copy_verified_with(src, dst, copied)
}

pub fn hash_file(p: &Path) -> std::io::Result<String> {
    let mut h = blake3::Hasher::new();
    h.update_reader(File::open(p)?)?;
    Ok(h.finalize().to_hex().to_string())
}

/// A photo or video on a card. `jpg` is the camera JPEG of a RAW.
#[derive(Debug, Clone)]
pub(crate) struct CardItem {
    pub path: PathBuf,
    pub video: bool,
    pub jpg: Option<PathBuf>,
}

/// The photos and videos under `src` in path order, and the files rawflow cannot import. A JPEG with a RAW beside it is
/// that RAW's camera JPEG (the library's rule, S04 item 19), any other one a photo of its own. What the camera writes for
/// itself is in neither list, except RAWs and videos, which are always wanted.
pub(crate) fn list_card(src: &Path) -> std::io::Result<(Vec<CardItem>, Vec<PathBuf>)> {
    let mut files = Vec::new();
    walk(src, &mut files)?;
    files.sort();
    let own = |f: &Path| {
        crate::card::is_housekeeping(f.strip_prefix(src).unwrap_or(f))
            || f.parent().is_some_and(|d| d.ends_with("M4ROOT/THMBNL")) // `src` can be M4ROOT itself
    };
    let photos: Vec<(&Path, FileKind)> = files
        .iter()
        .filter_map(|f| Some((f.as_path(), kind_of(f)?)))
        .filter(|(f, k)| *k == FileKind::Raw || !own(f))
        .collect();
    // RAW → its one camera JPEG, `.JPG` before `.JPEG`; the index holds one, so another is its own photo
    let pairs = camera_jpegs(&photos);
    let mut jpgs: HashMap<&Path, &Path> = HashMap::new();
    for (f, _) in &photos {
        if let Some(raw) = pairs.get(f) {
            let jpg = jpgs.entry(*raw).or_insert(*f);
            if ext(jpg) != "jpg" && ext(f) == "jpg" {
                *jpg = *f;
            }
        }
    }
    let paired: HashSet<&Path> = jpgs.values().copied().collect();
    let photos: HashSet<&Path> = photos.iter().map(|(f, _)| *f).collect();
    let (mut items, mut other) = (Vec::new(), Vec::new());
    for f in &files {
        let p = f.as_path();
        let video = VIDEO_EXT.contains(&ext(p).as_str());
        if video || photos.contains(p) {
            if !paired.contains(p) {
                items.push(CardItem {
                    path: f.clone(),
                    video,
                    jpg: jpgs.get(p).map(|j| j.to_path_buf()),
                });
            }
        } else if kind_of(p).is_none() && !own(p) {
            other.push(f.clone());
        }
    }
    Ok((items, other))
}

/// Files per lower-case extension.
pub(crate) fn by_extension<'a>(files: impl Iterator<Item = &'a PathBuf>) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for f in files {
        let e = match ext(f) {
            e if e.is_empty() => "no extension".to_string(),
            e => e,
        };
        *out.entry(e).or_default() += 1;
    }
    out
}

/// `YYYY-MM-DD` of the oldest RAW's mtime (camera clock), else of the oldest other photo's, else the folder name.
pub fn default_name(src: &Path) -> String {
    use std::time::SystemTime;
    fn oldest(dir: &Path, best: &mut Option<SystemTime>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                oldest(&p, best);
            } else if kind_of(&p) == Some(FileKind::Raw) {
                if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                    *best = Some(best.map_or(m, |b| b.min(m)));
                }
            }
        }
    }
    let mut best = None;
    oldest(src, &mut best);
    // a lone JPEG never changes the name of a card with RAWs
    let best = best.or_else(|| {
        let (items, _) = list_card(src).ok()?;
        items
            .iter()
            .filter(|i| !i.video)
            .filter_map(|i| i.path.metadata().ok()?.modified().ok())
            .min()
    });
    match best {
        Some(t) => {
            let days = t
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                / 86_400;
            civil_date(days as i64)
        }
        None => src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "shoot".into()),
    }
}

/// The volume that holds `dir` (or its nearest existing parent) and its free bytes; `None` when the system does not say.
// ponytail: `df` (POSIX format) instead of a statvfs dependency.
fn free_space(dir: &Path) -> Option<(String, u64)> {
    let there = dir.ancestors().find(|p| p.exists())?;
    let o = std::process::Command::new("df")
        .arg("-Pk")
        .arg(there)
        .output()
        .ok()?;
    parse_df(&String::from_utf8_lossy(&o.stdout))
}

/// The last line of `df -Pk`: `<device> <blocks> <used> <free> <use>% <mount point>`; device and mount may hold spaces.
fn parse_df(text: &str) -> Option<(String, u64)> {
    let words: Vec<&str> = text.lines().last()?.split_whitespace().collect();
    let free_at = words.windows(4).position(|w| {
        matches!(w, [a, b, c, used] if [a, b, c].iter().all(|n| n.parse::<u64>().is_ok())
            && used.strip_suffix('%').is_some_and(|u| u.parse::<u64>().is_ok()))
    })? + 2;
    // some mounts report 0 blocks in all: the size is unknown, not full
    if words.get(free_at - 2)?.parse::<u64>() == Ok(0) {
        return None;
    }
    let free = words.get(free_at)?.parse::<u64>().ok()?;
    let mount = words.get(free_at + 2..)?.join(" ");
    Some((mount, free.saturating_mul(1024)))
}

/// The free bytes macOS gives for `dir`, with what it would purge for a copy (`df` leaves that out). `None` elsewhere.
// ponytail: `osascript` ships with macOS and saves a Foundation dependency; asked only when `df` says too little.
fn purgeable_space(dir: &Path) -> Option<u64> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    const ASK: &str = "ObjC.import('Foundation'); function run(a) { const r = Ref(); \
        $.NSURL.fileURLWithPath(a[0]).getResourceValueForKeyError(r, \
        'NSURLVolumeAvailableCapacityForImportantUsageKey', null); return r[0].js }";
    let o = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", ASK])
        .arg(dir.ancestors().find(|p| p.exists())?)
        .output()
        .ok()?;
    String::from_utf8_lossy(&o.stdout).trim().parse().ok()
}

/// Refuse when a volume has less free space than what goes to its folders (`(folder, bytes)`) needs.
pub(crate) fn check_space(needs: &[(PathBuf, u64)]) -> Result<(), Error> {
    let mut volumes: BTreeMap<String, (u64, u64, &Path)> = BTreeMap::new(); // mount → (needed, free, a folder on it)
    for (dir, bytes) in needs.iter().filter(|(_, b)| *b > 0) {
        let Some((mount, free)) = free_space(dir) else {
            log::warn!("free space for {} is unknown", dir.display());
            continue;
        };
        let v = volumes.entry(mount).or_insert((0, free, dir.as_path()));
        v.0 = v.0.saturating_add(*bytes);
    }
    for (mount, (need, mut free, dir)) in volumes {
        if need > free {
            free = free.max(purgeable_space(dir).unwrap_or(0));
        }
        if need > free {
            return Err(format!(
                "Not enough space on {mount}: this needs {need} bytes and {free} bytes are free. Free some space or choose another folder."
            )
            .into());
        }
    }
    Ok(())
}

/// Bytes an import of `photos` (with their camera JPEGs) writes into the trip folder `dest` at least. Not counted: a file
/// whose copy is there, under its own name or `<stem>-<8 hex>` with the same size, and a second one alike on the card.
/// The extension counts: a RAW and its JPEG can have one size.
/// So a re-import is not refused, and one that refills an emptied folder counts everything again.
pub(crate) fn bytes_to_copy<'a>(
    dest: &Path,
    photos: impl Iterator<Item = (&'a Path, Option<&'a Path>)>,
) -> Result<u64, Error> {
    let mut there: HashSet<(String, u64, String)> = HashSet::new();
    let copies = match std::fs::read_dir(dest) {
        Ok(rd) => Some(rd),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    for e in copies.into_iter().flatten() {
        let e = e?;
        let ((stem, size), x) = (key(&e.path(), e.metadata()?.len()), ext(&e.path()));
        if let Some((card_stem, tag)) = stem.rsplit_once('-') {
            if tag.len() == 8 && tag.chars().all(|c| c.is_ascii_hexdigit()) {
                there.insert((card_stem.to_string(), size, x.clone()));
            }
        }
        there.insert((stem, size, x));
    }
    let mut need = 0u64;
    for f in photos.flat_map(|(p, j)| std::iter::once(p).chain(j)) {
        let size = f.metadata()?.len();
        let (stem, _) = key(f, size);
        if there.insert((stem, size, ext(f))) {
            need = need.saturating_add(size);
        }
    }
    Ok(need)
}

/// Days since 1970-01-01 → `YYYY-MM-DD` (UTC; Howard Hinnant's algorithm).
pub(crate) fn civil_date(z: i64) -> String {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Import every photo under `src` (recursively) into the shoot's cache + index. Idempotent.
pub fn import(src: &Path, shoot: &str) -> Result<ImportReport, Error> {
    import_with(src, shoot, &|_| {}, &AtomicBool::new(false))
}

/// `import` with a progress call per photo file and a cancel flag checked between files.
/// Cancelled → `Ok` with what was copied (`cancelled: true`); a re-run copies only the rest.
pub fn import_with(
    src: &Path,
    shoot: &str,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<ImportReport, Error> {
    import_steps(src, shoot, progress, &|_, _, _| {}, cancel)
}

/// `import_with` that also says when each photo is copied and when its copy is checked.
pub fn import_steps(
    src: &Path,
    shoot: &str,
    progress: &dyn Fn(Progress),
    on_file: OnFile,
    cancel: &AtomicBool,
) -> Result<ImportReport, Error> {
    // a trip's own folder (S13 §2 item 2); `cache_dir()/<shoot>` for every shoot from before trips
    let dest = crate::trips::dir_of(shoot);
    import_into(src, shoot, &dest, &|_| true, progress, on_file, cancel)
}

/// What tells two card files apart before anything is hashed: lower-case stem and size.
fn key(f: &Path, size: u64) -> (String, u64) {
    let stem = f.file_stem().map(|s| s.to_string_lossy().to_lowercase());
    (stem.unwrap_or_default(), size)
}

/// A card file the shoot holds: a photo, or the camera JPEG of one.
#[derive(Debug, Clone)]
struct Held {
    id: String,
    src: String,
    hash: String,
    local: PathBuf,
    photo: bool,
}

/// Everything the shoot holds, to recognise it on a card.
#[derive(Default)]
struct Known {
    files: HashMap<(String, u64), Vec<Held>>,
    /// Card path → hash of the file it stands for.
    paths: HashMap<String, String>,
    /// Lower-case: two ids that differ only in case are one file on most disks.
    ids: HashSet<String>,
}

impl Known {
    fn load(ix: &Index) -> Result<Self, Error> {
        let mut out = Self::default();
        for p in ix.all()? {
            out.add_photo(&p);
        }
        Ok(out)
    }

    fn add_photo(&mut self, p: &Photo) {
        self.ids.insert(p.id.to_lowercase());
        self.add(
            p.size,
            &p.id,
            &p.src_path,
            &p.blake3,
            (&p.cache_path).into(),
            true,
        );
        if let (Some(src), Some(size), Some(hash)) = (&p.jpg_src, p.jpg_size, &p.jpg_blake3) {
            self.add(size, &p.id, src, hash, p.jpg_path(), false);
        }
    }

    fn add(&mut self, size: u64, id: &str, src: &str, hash: &str, local: PathBuf, photo: bool) {
        self.paths.insert(src.into(), hash.into());
        let same = self.files.entry(key(Path::new(src), size)).or_default();
        same.push(Held {
            id: id.into(),
            src: src.into(),
            hash: hash.into(),
            local,
            photo,
        });
    }

    /// The file `f` was imported as. The same path, size and beginning is taken as the same file without hashing it.
    // ponytail: RAW sizes repeat (every uncompressed one has the same), and another camera's card can be mounted at the
    // same path, so the first 64 KB (EXIF time, preview) are compared too.
    fn find(&self, f: &Path) -> Result<Option<Held>, Error> {
        let at = f.display().to_string();
        let Some(same) = self.files.get(&key(f, f.metadata()?.len())) else {
            return Ok(None);
        };
        if let Some(h) = same.iter().find(|h| h.src == at && same_start(f, &h.local)) {
            return Ok(Some(h.clone()));
        }
        let mine = hash_file(f)?;
        Ok(same.iter().find(|h| h.hash == mine).cloned())
    }

    /// Make the card path `at` stand for the file with `hash`. When it stands for another one (a second card mounted at
    /// the same place), that one's index rows move to a path of its own first: backups are kept by card path, so the
    /// new file would count as backed up when only the old one is.
    fn claim(&mut self, ix: &Index, at: &str, hash: &str) -> Result<(), Error> {
        match self.paths.get(at).cloned() {
            Some(old) if old != hash => self.rename(ix, at, &replaced_path(at, &old)),
            _ => Ok(()),
        }
    }

    /// `h` was seen at `at` again: when another card's file had taken that path, `h` gets it back.
    fn put_back(&mut self, ix: &Index, at: &str, h: &Held) -> Result<(), Error> {
        if h.src != replaced_path(at, &h.hash) {
            return Ok(());
        }
        self.claim(ix, at, &h.hash)?;
        self.rename(ix, &h.src, at)
    }

    fn rename(&mut self, ix: &Index, from: &str, to: &str) -> Result<(), Error> {
        ix.move_card_path(from, to)?;
        for h in self.files.values_mut().flatten().filter(|h| h.src == from) {
            h.src = to.into();
        }
        if let Some(hash) = self.paths.remove(from) {
            self.paths.insert(to.into(), hash);
        }
        Ok(())
    }
}

/// Where the index keeps a photo whose card path another card's file has taken. No such file exists; the file name stays,
/// so the photo is still recognised, and its card's next import moves it back.
fn replaced_path(at: &str, hash: &str) -> String {
    let p = Path::new(at);
    p.with_file_name(format!(".rawflow-replaced-{hash}"))
        .join(p.file_name().unwrap_or_default())
        .display()
        .to_string()
}

/// Note the video `f`, found at the card path `at`. When that path stands for another clip (another card, or one
/// formatted since), the other one's rows move aside first, and `f` gets its own back when they were moved before.
/// A clip has a hash once a backup read it; without one only the size tells two apart, and no backup row counts.
// ponytail: videos have no copy in the trip to compare with, so a clip backed up before is hashed again on each import.
fn note_video(ix: &Index, f: &Path, at: &str, size: u64) -> Result<(), Error> {
    let aside = |hash: &Option<String>, size: u64| {
        replaced_path(at, &hash.clone().unwrap_or_else(|| size.to_string()))
    };
    let mut rows = ix.videos()?;
    rows.retain(|(p, s, h)| p == at || *p == aside(h, *s));
    let mine = match rows.iter().any(|(_, s, h)| *s == size && h.is_some()) {
        true => Some(hash_file(f)?),
        false => None,
    };
    let known = rows
        .iter()
        .filter(|(_, s, h)| *s == size && (h.is_none() || *h == mine))
        .min_by_key(|(p, _, h)| (h.is_none(), p != at));
    if known.is_none_or(|(p, ..)| p != at) {
        if let Some((_, s, h)) = rows.iter().find(|(p, ..)| p == at) {
            ix.move_card_path(at, &aside(h, *s))?;
        }
        if let Some((p, ..)) = known {
            ix.move_card_path(p, at)?;
        }
    }
    ix.add_video(at, size)?;
    Ok(())
}

/// The first 64 KB of both files are equal.
fn same_start(a: &Path, b: &Path) -> bool {
    let start = |p: &Path| -> std::io::Result<Vec<u8>> {
        let mut v = Vec::new();
        File::open(p)?.take(1 << 16).read_to_end(&mut v)?;
        Ok(v)
    };
    matches!((start(a), start(b)), (Ok(x), Ok(y)) if x == y)
}

/// `<id>.<extension of f as it is on the card>`.
fn named(id: &str, f: &Path) -> String {
    match f.extension() {
        Some(e) => format!("{id}.{}", e.to_string_lossy()),
        None => id.into(),
    }
}

/// The camera JPEG `j` of the photo `h`, which was imported before and is now at `at`: copy it again when its copy is
/// gone, or record it when the index has none (a trip from before P4, or a JPEG the old pairing did not see). Only a
/// JPEG beside the RAW's own card file is recorded, because free-card deletes the recorded one. False when another file
/// has its name in the trip.
fn refill_pair(ix: &Index, known: &mut Known, h: &Held, at: &str, j: &Path) -> Result<bool, Error> {
    let Some(p) = ix.get(&h.id)? else {
        return Ok(true);
    };
    if let Some(want) = &p.jpg_blake3 {
        if !p.jpg_path().exists() && hash_file(j)? == *want {
            copy_verified(j, &p.jpg_path())?;
        }
        return Ok(true);
    }
    if p.src_path != at {
        return Ok(true); // the same RAW in another folder
    }
    // older trips hold it as `.JPG` whatever the card says; ask the disk for the exact name
    let dst = std::fs::canonicalize(h.local.with_extension("JPG"))
        .ok()
        .and_then(|p| Some(h.local.with_file_name(p.file_name()?)))
        .unwrap_or_else(|| h.local.with_file_name(named(&h.id, j)));
    if !may_write(j, &dst)? {
        return Ok(false);
    }
    let (hash, _) = copy_or_adopt(j, &dst, &|| {})?;
    let name = dst.file_name().unwrap_or_default().to_string_lossy();
    let (at, size) = (j.display().to_string(), j.metadata()?.len());
    known.claim(ix, &at, &hash)?;
    ix.set_jpg(&h.id, &at, size, &hash, &name)?;
    known.add(size, &h.id, &at, &hash, dst.clone(), false);
    Ok(true)
}

/// `import_with` into the folder `dest` (a trip folder, S13 §3.2), taking only the card files
/// `keep` accepts (photos and videos; a photo's camera JPG goes with it). A photo's id is its file stem; when that is
/// taken by another photo or file, `<stem>-<8 characters of its BLAKE3>`, so any run gives the same id. A file already
/// at its destination with no index row is adopted when its hash matches: nothing is ever overwritten.
pub fn import_into(
    src: &Path,
    shoot: &str,
    dest: &Path,
    keep: &dyn Fn(&Path) -> bool,
    progress: &dyn Fn(Progress),
    on_file: OnFile,
    cancel: &AtomicBool,
) -> Result<ImportReport, Error> {
    let cache = dest.to_path_buf();
    // pairs are made from the whole card, before `keep`
    let (mut items, other) = list_card(src)?;
    items.retain(|i| keep(&i.path));
    let photos = || items.iter().filter(|i| !i.video);
    let need = bytes_to_copy(
        &cache,
        photos().map(|i| (i.path.as_path(), i.jpg.as_deref())),
    )?;
    check_space(&[(cache.clone(), need)])?;
    std::fs::create_dir_all(&cache)?;
    std::fs::create_dir_all(data_dir())?;
    let mut ix = Index::open(&index_path(shoot))?;
    ix.set_fingerprints(crate::presets::fingerprints());
    // Card root, for the layout backup that lets `card restore` rebuild the card (§3c).
    ix.set_meta("card_root", &src.display().to_string())?;
    let mut known = Known::load(&ix)?;
    let mut rep = ImportReport {
        shoot: shoot.into(),
        cache_dir: cache.display().to_string(),
        left_out: by_extension(other.iter().filter(|f| keep(f))),
        ..Default::default()
    };

    let total = photos().count() as u64;
    let done = Cell::new(0u64);
    let tick = |f: &Path| {
        done.set(done.get() + 1);
        progress(Progress {
            done: done.get(),
            total,
            current: Some(f.to_path_buf()),
        });
    };
    let step = |f: &Path, state: FileState, reason: Option<&str>| {
        let told = FileStep {
            path: f.to_path_buf(),
            state,
            hash: None,
            version: None,
            reason: reason.map(str::to_string),
        };
        on_file(told, done.get(), total);
    };
    let say = |f: &Path, state: FileState| {
        step(
            f,
            state,
            (state == FileState::Failed).then_some("name_taken"),
        );
    };

    for item in &items {
        if cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            break;
        }
        let f = item.path.as_path();
        let at = f.display().to_string();
        let size = f.metadata()?.len();
        if item.video {
            rep.videos += 1;
            rep.video_bytes += size;
            note_video(&ix, f, &at, size)?;
            continue;
        }
        rep.photos_found += 1;
        let held_jpg = item.jpg.as_deref().map(|j| known.find(j)).transpose()?;
        let held_jpg = held_jpg.flatten();
        // a JPEG imported as a photo of its own before its RAW came stays that photo
        let own = held_jpg.as_ref().is_some_and(|h| h.photo);
        let pair = item.jpg.as_deref().filter(|_| !own);
        if pair.is_some() {
            rep.jpeg_pairs += 1;
        }
        if let Some(h) = known.find(f)? {
            known.put_back(&ix, &at, &h)?;
            if let (Some(j), Some(hj)) = (pair, &held_jpg) {
                known.put_back(&ix, &j.display().to_string(), hj)?;
            }
            let gone = !h.local.exists();
            if gone {
                // cache was purged; refill it
                copy_verified_with(f, &h.local, &|| say(f, FileState::Copied))
                    .inspect_err(|_| step(f, FileState::Failed, Some("copy_failed")))?;
            }
            let mut state = match gone {
                true => FileState::Checked,
                false => FileState::Already,
            };
            if let Some(j) = pair.filter(|_| h.photo) {
                if !refill_pair(&ix, &mut known, &h, &at, j)? {
                    rep.conflicts.push(j.display().to_string());
                    state = FileState::Failed;
                }
            }
            rep.already_imported += 1;
            say(f, state);
            tick(f);
            continue;
        }
        let stem = f
            .file_stem()
            .ok_or_else(|| format!("{} has no file name", f.display()))?
            .to_string_lossy()
            .into_owned();
        let mut free = None;
        for clash in [false, true] {
            let id = if clash {
                hash_file(f)?
                    .get(..8)
                    .map_or_else(|| stem.clone(), |tag| format!("{stem}-{tag}"))
            } else {
                stem.clone()
            };
            let dst = cache.join(named(&id, f));
            let jpg = pair.map(|j| (j, cache.join(named(&id, j))));
            if !known.ids.contains(&id.to_lowercase())
                && may_write(f, &dst)?
                && jpg
                    .as_ref()
                    .is_none_or(|(j, d)| may_write(j, d).unwrap_or(false))
            {
                free = Some((id, dst, jpg));
                break;
            }
        }
        let Some((id, dst, jpg)) = free else {
            rep.conflicts.push(at); // never overwrite a different file
            say(f, FileState::Failed);
            tick(f);
            continue;
        };
        let (hash, n) = copy_or_adopt(f, &dst, &|| say(f, FileState::Copied))
            .inspect_err(|_| step(f, FileState::Failed, Some("copy_failed")))?;
        rep.bytes_copied += n;
        known.claim(&ix, &at, &hash)?;
        ix.add_photo(&id, &at, &dst.display().to_string(), size, &hash)?;
        if let Some((j, jdst)) = &jpg {
            let (jh, jn) = copy_or_adopt(j, jdst, &|| {})?;
            rep.bytes_copied += jn;
            let jat = j.display().to_string();
            known.claim(&ix, &jat, &jh)?;
            ix.set_jpg(&id, &jat, j.metadata()?.len(), &jh, &named(&id, j))?;
        }
        if let Some(p) = ix.get(&id)? {
            known.add_photo(&p);
        }
        rep.imported += 1;
        say(f, FileState::Checked);
        tick(f);
    }
    Ok(rep)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_known_days() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_708), "2026-09-12");
    }

    #[test]
    fn df_lines() {
        let head = "Filesystem 1024-blocks Used Available Capacity Mounted on\n";
        let of = |line: &str| parse_df(&format!("{head}{line}\n"));
        assert_eq!(
            of("/dev/disk3s5 482797652 440112616 9148020 98% /System/Volumes/Data"),
            Some(("/System/Volumes/Data".into(), 9_148_020 * 1024))
        );
        assert_eq!(
            of("//me@nas/My Photos 100 90 10 90% /Volumes/My Photos 2"),
            Some(("/Volumes/My Photos 2".into(), 10_240))
        );
        assert_eq!(
            of("map auto_home 0 0 0 100% /System/Volumes/Data/home"),
            None
        );
        assert_eq!(parse_df(head), None);
        assert_eq!(parse_df(""), None);
    }

    #[test]
    fn space_is_counted_for_what_the_folder_lacks() {
        let root = std::env::temp_dir().join(format!("rawflow-need-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root); // our own temp dir from an earlier run
        let (card, dest) = (root.join("card"), root.join("trip"));
        std::fs::create_dir_all(&card).unwrap();
        let (raw, jpg, clash) = (card.join("A.CR3"), card.join("A.jpg"), card.join("B.CR3"));
        std::fs::write(&raw, b"raw").unwrap();
        std::fs::write(&jpg, b"jpeg").unwrap();
        std::fs::write(&clash, b"clash").unwrap();
        let need = || {
            let photos = [
                (raw.as_path(), Some(jpg.as_path())),
                (clash.as_path(), None),
            ];
            bytes_to_copy(&dest, photos.into_iter()).unwrap()
        };
        assert_eq!(need(), 3 + 4 + 5);
        std::fs::create_dir_all(&dest).unwrap();
        assert_eq!(need(), 12, "an emptied folder is filled again");
        std::fs::write(dest.join("A.CR3"), b"raw").unwrap();
        std::fs::write(dest.join("A.jpg"), b"jpeg").unwrap();
        assert_eq!(need(), 5);
        std::fs::write(dest.join("B.CR3"), b"other photo").unwrap();
        assert_eq!(need(), 5);
        std::fs::write(dest.join("B-0123abcd.CR3"), b"clash").unwrap();
        assert_eq!(need(), 0);
        std::fs::write(&jpg, b"JPG").unwrap(); // as large as its RAW, whose copy is there
        assert_eq!(need(), 3);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Fake ARWs (import doesn't decode): pairs, videos, re-import, and a name clash.
    #[test]
    fn import_is_idempotent_and_never_overwrites() {
        let root = std::env::temp_dir().join(format!("rawflow-test-{}", std::process::id()));
        let card = root.join("card/DCIM");
        std::fs::create_dir_all(card.join("100MSDCF")).unwrap();
        std::fs::create_dir_all(card.join("101MSDCF")).unwrap();
        std::fs::write(card.join("100MSDCF/DSC00001.ARW"), b"raw-one").unwrap();
        std::fs::write(card.join("100MSDCF/DSC00001.JPG"), b"jpg-one").unwrap();
        std::fs::write(card.join("100MSDCF/DSC00002.ARW"), b"raw-two").unwrap();
        std::fs::write(card.join("100MSDCF/C0001.MP4"), b"video").unwrap();
        // SAFETY: test-only env, single-threaded use of these vars within this test.
        unsafe {
            std::env::set_var("RAWFLOW_DATA_DIR", root.join("data"));
            std::env::set_var("RAWFLOW_CACHE_DIR", root.join("cache"));
        }
        let r = import(&root.join("card"), "t").unwrap();
        assert_eq!(
            (
                r.photos_found,
                r.imported,
                r.jpeg_pairs,
                r.videos,
                r.video_bytes
            ),
            (2, 2, 1, 1, 5)
        );
        assert!(root.join("cache/t/DSC00001.JPG").exists());

        let r = import(&root.join("card"), "t").unwrap();
        assert_eq!((r.imported, r.already_imported, r.bytes_copied), (0, 2, 0));

        std::fs::write(card.join("101MSDCF/DSC00002.ARW"), b"raw-TWO").unwrap(); // same name+size, new content
        let r = import(&root.join("card"), "t").unwrap();
        assert_eq!(
            (r.imported, r.already_imported, r.conflicts.len()),
            (1, 2, 0)
        );
        let hash = hash_file(&card.join("101MSDCF/DSC00002.ARW")).unwrap();
        let id = format!("DSC00002-{}", &hash[..8]);
        assert_eq!(
            std::fs::read(root.join(format!("cache/t/{id}.ARW"))).unwrap(),
            b"raw-TWO"
        );

        // other files under both names it could get: a conflict, and neither is overwritten
        let new = card.join("101MSDCF/DSC00009.ARW");
        std::fs::write(&new, b"raw-nine").unwrap();
        let tag = hash_file(&new).unwrap()[..8].to_string();
        let taken = ["DSC00009.ARW".to_string(), format!("DSC00009-{tag}.ARW")];
        for n in &taken {
            std::fs::write(root.join("cache/t").join(n), b"mine").unwrap();
        }
        let r = import(&root.join("card"), "t").unwrap();
        assert_eq!((r.imported, r.conflicts.len()), (0, 1));
        for n in &taken {
            assert_eq!(
                std::fs::read(root.join("cache/t").join(n)).unwrap(),
                b"mine"
            );
        }
        assert_eq!(
            std::fs::read(card.join("100MSDCF/DSC00001.ARW")).unwrap(),
            b"raw-one",
            "source untouched"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
