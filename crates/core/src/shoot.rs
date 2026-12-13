// SPDX-License-Identifier: GPL-3.0-or-later
//! Shoot locations (index, cache, export) and import.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use crate::index::Index;
use crate::library::Progress;
use serde::Serialize;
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
    /// Same file name, different content (e.g. Sony counter reset). Not imported.
    pub conflicts: Vec<String>,
    /// Stopped early on request; what was copied stays, a re-run does the rest.
    pub cancelled: bool,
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
fn copy_or_adopt(src: &Path, dst: &Path) -> Result<(String, u64), Error> {
    if dst.exists() {
        return Ok((hash_file(dst)?, 0));
    }
    copy_verified(src, dst)
}

pub fn hash_file(p: &Path) -> std::io::Result<String> {
    let mut h = blake3::Hasher::new();
    h.update_reader(File::open(p)?)?;
    Ok(h.finalize().to_hex().to_string())
}

/// `YYYY-MM-DD` of the oldest ARW's mtime (camera clock), else the folder name.
pub fn default_name(src: &Path) -> String {
    fn oldest(dir: &Path, best: &mut Option<std::time::SystemTime>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                oldest(&p, best);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("arw")) {
                if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                    *best = Some(best.map_or(m, |b| b.min(m)));
                }
            }
        }
    }
    let mut best = None;
    oldest(src, &mut best);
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

/// Import every ARW under `src` (recursively) into the shoot's cache + index. Idempotent.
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
    // a trip's own folder (S13 §2 item 2); `cache_dir()/<shoot>` for every shoot from before trips
    let dest = crate::trips::dir_of(shoot);
    import_into(src, shoot, &dest, &|_| true, progress, cancel)
}

/// `import_with` into the folder `dest` (a trip folder, S13 §3.2), taking only the card files
/// `keep` accepts (photos and videos; a photo's camera JPG goes with it). A file already at its
/// destination with no index row is adopted when its hash matches and is a conflict otherwise:
/// nothing is ever overwritten.
pub fn import_into(
    src: &Path,
    shoot: &str,
    dest: &Path,
    keep: &dyn Fn(&Path) -> bool,
    progress: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<ImportReport, Error> {
    let cache = dest.to_path_buf();
    std::fs::create_dir_all(&cache)?;
    std::fs::create_dir_all(data_dir())?;
    let mut ix = Index::open(&index_path(shoot))?;
    ix.set_fingerprints(crate::presets::fingerprints());
    // Card root, for the layout backup that lets `card restore` rebuild the card (§3c).
    ix.set_meta("card_root", &src.display().to_string())?;
    let mut files = Vec::new();
    walk(src, &mut files)?;
    files.retain(|f| keep(f));
    files.sort();
    let mut rep = ImportReport {
        shoot: shoot.into(),
        cache_dir: cache.display().to_string(),
        ..Default::default()
    };

    let total = files.iter().filter(|f| ext(f) == "arw").count() as u64;
    let mut done = 0u64;
    let mut tick = |f: &Path| {
        done += 1;
        progress(Progress {
            done,
            total,
            current: Some(f.to_path_buf()),
        });
    };

    for f in &files {
        if cancel.load(Ordering::Relaxed) {
            rep.cancelled = true;
            break;
        }
        let e = ext(f);
        if VIDEO_EXT.contains(&e.as_str()) {
            rep.videos += 1;
            rep.video_bytes += f.metadata()?.len();
            ix.add_video(&f.display().to_string(), f.metadata()?.len())?;
        }
        if e != "arw" {
            continue;
        }
        rep.photos_found += 1;
        let id = f
            .file_stem()
            .ok_or_else(|| format!("{} has no file name", f.display()))?
            .to_string_lossy()
            .into_owned();
        let size = f.metadata()?.len();
        let pair = ["JPG", "jpg"]
            .iter()
            .map(|x| f.with_extension(x))
            .find(|p| p.exists());
        if pair.is_some() {
            rep.jpeg_pairs += 1;
        }
        let dst = cache.join(format!("{id}.ARW"));
        if let Some(existing) = ix.get(&id)? {
            // Quick check by size (SPEC §5a #2), hash only when sizes match but we must be sure.
            // ponytail: ARW sizes repeat often (69 of 259 in one shoot), so size alone only
            // short-cuts a re-import of the very same source path; anything else is hashed.
            let same_src = existing.src_path == f.display().to_string();
            if existing.size == size && same_src && Path::new(&existing.cache_path).exists() {
                if let (Some(j), None) = (&pair, &existing.jpg_blake3) {
                    // Index from before P4: record the JPG now (hash the card copy, read-only).
                    ix.set_jpg(
                        &id,
                        &j.display().to_string(),
                        j.metadata()?.len(),
                        &hash_file(j)?,
                    )?;
                }
                rep.already_imported += 1;
            } else if existing.size == size && hash_file(f)? == existing.blake3 {
                if !Path::new(&existing.cache_path).exists() {
                    copy_verified(f, &dst)?; // cache was purged; refill it
                }
                rep.already_imported += 1;
            } else {
                rep.conflicts.push(f.display().to_string());
            }
            tick(f);
            continue;
        }
        let jdst = cache.join(format!("{id}.JPG"));
        if !may_write(f, &dst)?
            || pair
                .as_ref()
                .is_some_and(|j| !may_write(j, &jdst).unwrap_or(false))
        {
            rep.conflicts.push(f.display().to_string()); // never overwrite a different file
            tick(f);
            continue;
        }
        let (hash, n) = copy_or_adopt(f, &dst)?;
        rep.bytes_copied += n;
        ix.add_photo(
            &id,
            &f.display().to_string(),
            &dst.display().to_string(),
            size,
            &hash,
        )?;
        if let Some(j) = &pair {
            let (jh, jn) = copy_or_adopt(j, &jdst)?;
            rep.bytes_copied += jn;
            ix.set_jpg(&id, &j.display().to_string(), j.metadata()?.len(), &jh)?;
        }
        rep.imported += 1;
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

    /// Fake ARWs (import doesn't decode): pairs, videos, re-import, and a name clash.
    #[test]
    fn import_is_idempotent_and_flags_conflicts() {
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
        assert_eq!(r.conflicts.len(), 1);
        assert_eq!(
            std::fs::read(card.join("100MSDCF/DSC00001.ARW")).unwrap(),
            b"raw-one",
            "source untouched"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
